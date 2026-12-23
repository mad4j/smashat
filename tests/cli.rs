#![cfg(feature = "cli")]

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn run(arguments: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_smashat-cli"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The write fails if the program exits without reading its input.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

fn stdout(arguments: &[&str], stdin: &[u8]) -> String {
    let output = run(arguments, stdin);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn text_formats_round_trip_through_pipes() {
    let addresses = "alice@gmail.com\nMario.Rossi+news@example.co.uk\n用户@gmail.com\n";
    // A byte order mark, CRLF endings and blank lines are not part of the addresses.
    let input = format!("\u{feff}{}\r\n", addresses.replace('\n', "\r\n"));
    for format in ["hex", "base58", "base62", "base64url", "base85"] {
        let compressed = stdout(&["compress", "--format", format], input.as_bytes());
        assert_eq!(compressed.lines().count(), 3);
        let restored = stdout(&["decompress", "--format", format], compressed.as_bytes());
        assert_eq!(restored, addresses.to_lowercase());
    }
}

#[test]
fn reports_addresses_in_lowercase() {
    let record = json(&stdout(
        &["compress", "-d", "-o", "json", "Mario.Rossi@Libero.IT"],
        b"",
    ));
    assert_eq!(record["address"], "mario.rossi@libero.it");
}

#[test]
fn text_formats_match_reference_encodings() {
    // Expected values computed with other implementations of each format.
    for (address, format, text) in [
        ("mario.rossi@libero.it", "hex", "92742caa6b9c"),
        ("mario.rossi@libero.it", "base58", "2FvvaBo63"),
        ("mario.rossi@libero.it", "base62", "jiyu0Zu0"),
        ("mario.rossi@libero.it", "base64url", "knQsqmuc"),
        ("mario.rossi@libero.it", "base85", "l5{MpYn%"),
        // The literal encoding of "a" starts with a zero byte.
        ("a", "base58", "12g"),
        ("a", "base62", "01Z"),
    ] {
        let compressed = stdout(&["compress", "-f", format, address], b"");
        assert_eq!(compressed, format!("{text}\n"), "{format}");
        let restored = stdout(&["decompress", "-f", format, text], b"");
        assert_eq!(restored, format!("{address}\n"), "{format}");
    }
}

#[test]
fn values_starting_with_a_hyphen_follow_a_separator() {
    let address = "ogeevej@posterous.com";
    let text = "-d3jT-OWIReIAA";
    assert_eq!(
        stdout(&["compress", "-f", "base64url", address], b""),
        format!("{text}\n")
    );
    assert_eq!(
        stdout(&["decompress", "-f", "base64url", "--", text], b""),
        format!("{address}\n")
    );
    // Options may still come after values.
    assert!(stdout(&["decompress", "84f0c0", "-d"], b"").contains("alice@gmail.com"));
}

#[test]
fn raw_format_writes_and_reads_the_compressed_bytes() {
    let output = run(&["compress", "-f", "raw", "alice@gmail.com"], b"");
    assert!(output.status.success());
    assert_eq!(output.stdout, smashat::compress("alice@gmail.com"));
    assert_eq!(
        stdout(&["decompress", "-f", "raw"], &output.stdout),
        "alice@gmail.com\n"
    );
}

#[test]
fn details_describe_the_encoding_in_every_layout() {
    let address = "mario.rossi@libero.it";
    let text = stdout(&["compress", "--details", address], b"");
    assert!(text.contains("21 -> 6 bytes (28.57% of the original)"));
    assert!(text.contains("encoding:   context Huffman"));

    let record = json(&stdout(&["compress", "-d", "-o", "json", address], b""));
    assert_eq!(record["address"], address);
    assert_eq!(record["original_bytes"], 21);
    assert_eq!(record["compressed_bytes"], 6);
    assert_eq!(record["ratio_percent"], 28.57);
    assert_eq!(record["encoding"], "context Huffman");

    let data = record["compressed"].as_str().unwrap();
    let csv = stdout(&["decompress", "-d", "-o", "csv", data], b"");
    assert_eq!(
        csv,
        format!(
            "address,compressed,original_bytes,compressed_bytes,ratio_percent,encoding\n\
             {address},{data},21,6,28.57,context Huffman\n"
        )
    );
}

#[test]
fn csv_quotes_special_characters() {
    let csv = stdout(&["compress", "-o", "csv", "a,\"b\"@example.com"], b"");
    let row = csv.lines().nth(1).unwrap();
    assert!(row.starts_with("\"a,\"\"b\"\"@example.com\","), "{row}");
}

#[test]
fn stats_totals_match_the_library() {
    let addresses = ["alice@gmail.com", "mario.rossi@libero.it", "A"];
    let original: usize = addresses.iter().map(|address| address.len()).sum();
    let compressed: usize = addresses
        .iter()
        .map(|address| smashat::compress(address).len())
        .sum();
    let input = addresses.join("\n");

    let stats = json(&stdout(&["stats", "-o", "json"], input.as_bytes()));
    assert_eq!(stats["total"]["count"], 3);
    assert_eq!(stats["total"]["original_bytes"], original);
    assert_eq!(stats["total"]["compressed_bytes"], compressed);
    let counted: u64 = stats["encodings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["count"].as_u64().unwrap())
        .sum();
    assert_eq!(counted, 3);

    let empty = json(&stdout(&["stats", "-o", "json"], b""));
    assert_eq!(empty["total"]["ratio_percent"], Value::Null);
}

#[test]
fn reports_invalid_requests() {
    for (arguments, message) in [
        (&["decompress", "zz"][..], "input 1: invalid hexadecimal"),
        (&["decompress", "0061", "02"], "input 2: invalid compressed"),
        (&["decompress", "0041"], "input 1: invalid compressed"),
        (&["decompress", "-f", "base85", "*"], "invalid Base85"),
        (&["decompress", "-f", "base58", "0"], "invalid Base58"),
        (&["decompress", "-f", "raw", "00"], "standard input only"),
        (&["compress", "-f", "raw", "a", "b"], "exactly one address"),
        (&["compress", "-f", "raw", "-d", "a"], "cannot be combined"),
    ] {
        let output = run(arguments, b"");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{arguments:?}");
        assert!(error.contains(message), "{arguments:?}: {error}");
    }
}
