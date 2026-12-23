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
    for format in ["hex", "base52", "base64"] {
        let compressed = stdout(&["compress", "--format", format], input.as_bytes());
        assert_eq!(compressed.lines().count(), 3);
        let restored = stdout(&["decompress", "--format", format], compressed.as_bytes());
        assert_eq!(restored, addresses);
    }
}

#[test]
fn base52_uses_letters_and_keeps_leading_zero_bytes() {
    // The literal encoding of "A" is the bytes 00 41, and "" is just 00.
    for (address, text) in [("A", "ABN"), ("", "A")] {
        let compressed = stdout(&["compress", "-f", "base52", address], b"");
        assert_eq!(compressed, format!("{text}\n"));
        let restored = stdout(&["decompress", "-f", "base52", text], b"");
        assert_eq!(restored, format!("{address}\n"));
    }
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
    assert!(text.contains("21 -> 9 bytes (42.86% of the original)"));
    assert!(text.contains("order-1 Huffman (header 01)"));

    let record = json(&stdout(&["compress", "-d", "-o", "json", address], b""));
    assert_eq!(record["address"], address);
    assert_eq!(record["original_bytes"], 21);
    assert_eq!(record["compressed_bytes"], 9);
    assert_eq!(record["ratio_percent"], 42.86);
    assert_eq!(record["encoding"], "order-1 Huffman");

    let data = record["compressed"].as_str().unwrap();
    let csv = stdout(&["decompress", "-d", "-o", "csv", data], b"");
    assert_eq!(
        csv,
        format!(
            "address,compressed,original_bytes,compressed_bytes,ratio_percent,encoding,header\n\
             {address},{data},21,9,42.86,order-1 Huffman,01\n"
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
        (&["decompress", "0041", "02"], "input 2: invalid compressed"),
        (&["decompress", "-f", "base64", "*"], "invalid Base64"),
        (&["decompress", "-f", "base52", "AB1"], "invalid Base52"),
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
