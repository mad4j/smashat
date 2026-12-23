use smashat::{compress, decompress};

const MOCK_DATA_FILES: [&str; 2] = [
    include_str!("data/MOCK_DATA_1.csv"),
    include_str!("data/MOCK_DATA_2.csv"),
];

#[test]
fn mock_data_addresses_round_trip_with_bounded_size() {
    let mut original_bytes = 0;
    let mut compressed_bytes = 0;
    let mut encodings = [EncodingTotals::default(); 11];
    let mut address_count = 0;
    let mut tld_5_bit_bytes = 0;
    let mut tld_6_bit_bytes = 0;
    let mut tld_5_bit_wins = 0;
    let mut tld_6_bit_wins = 0;

    for (file_index, mock_data) in MOCK_DATA_FILES.into_iter().enumerate() {
        for (line_index, line) in mock_data.lines().enumerate() {
            if line_index == 0 {
                assert_eq!(line, "id,email");
                continue;
            }

            let (_, address) = line.split_once(',').unwrap_or_else(|| {
                panic!(
                    "missing CSV columns in MOCK_DATA_{}.csv on line {}",
                    file_index + 1,
                    line_index + 1
                )
            });
            assert!(
                !address.is_empty(),
                "empty email in MOCK_DATA_{}.csv on line {}",
                file_index + 1,
                line_index + 1
            );

            let encoded = compress(address);
            assert_eq!(decompress(&encoded).unwrap(), address);
            assert!(
                encoded.len() <= address.len() + 1,
                "encoded address exceeded size limit: {address:?}"
            );
            address_count += 1;
            original_bytes += address.len();
            compressed_bytes += encoded.len();
            let encoding = match encoded[0] {
                0x00 => 0,
                0x01 => 10,
                0x08..=0x0f => 1,
                0x10..=0x13 => 2,
                0x14 => 3,
                0x15..=0x18 => 4,
                0x19 => 9,
                0x20..=0x2f => 5,
                0x30..=0x3f => 6,
                0x40..=0x7f => 7,
                0x80..=0xff => 8,
                header => panic!("unexpected encoding header: {header:#x}"),
            };
            encodings[encoding].count += 1;
            encodings[encoding].original_bytes += address.len();
            encodings[encoding].compressed_bytes += encoded.len();

            if let Some(prefix) = strip_supported_tld(address) {
                if let Some(candidate_len) = packed_tld_len(prefix, FIVE_BIT, 5) {
                    tld_5_bit_bytes += candidate_len;
                    if candidate_len < encoded.len() {
                        tld_5_bit_wins += 1;
                    }
                }
                if let Some(candidate_len) = packed_tld_len(prefix, SIX_BIT, 6) {
                    tld_6_bit_bytes += candidate_len;
                    if candidate_len < encoded.len() {
                        tld_6_bit_wins += 1;
                    }
                }
            }
        }
    }

    assert_eq!(address_count, 2_000);
    println!("original bytes: {original_bytes}, compressed bytes: {compressed_bytes}");
    println!("| Header | Encoding | Count | Original bytes | Compressed bytes | Ratio |");
    println!("| --- | --- | ---: | ---: | ---: | ---: |");
    for (name, header, total) in [
        ("Literal", "`00`", encodings[0]),
        ("Order-1 Huffman", "`01`", encodings[10]),
        ("5-bit", "`08`-`0f`", encodings[1]),
        ("6-bit", "`10`-`13`", encodings[2]),
        ("Base-39", "`14`", encodings[3]),
        ("Base-39 with direct TLD", "`15`-`18`", encodings[4]),
        ("Literal with domain", "`20`-`2f`", encodings[5]),
        ("Base-39 with domain", "`30`-`3f`", encodings[6]),
        ("6-bit with domain", "`40`-`7f`", encodings[7]),
        ("5-bit with domain", "`80`-`ff`", encodings[8]),
        ("Base-39 with extended TLD", "`19`", encodings[9]),
    ] {
        let ratio = if total.original_bytes == 0 {
            0.0
        } else {
            total.compressed_bytes as f64 / total.original_bytes as f64 * 100.0
        };
        println!(
            "| {header} | {name} | {} | {} | {} | {ratio:.2}% |",
            total.count, total.original_bytes, total.compressed_bytes
        );
    }
    println!("5-bit TLD: {tld_5_bit_bytes} hypothetical bytes, {tld_5_bit_wins} smaller encodings");
    println!("6-bit TLD: {tld_6_bit_bytes} hypothetical bytes, {tld_6_bit_wins} smaller encodings");
}

const FIVE_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz@._-+'";
const SIX_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789@._-+!#$%&'*\\/=?^`{|}~";

fn strip_supported_tld(address: &str) -> Option<&str> {
    for suffix in [".com", ".it", ".org", ".net"] {
        if let Some(prefix) = address.strip_suffix(suffix) {
            return Some(prefix);
        }
    }
    None
}

fn packed_tld_len(text: &str, alphabet: &[u8], bits: u8) -> Option<usize> {
    let mut payload_len = 0;
    let mut buffer = 0u16;
    let mut buffered = 0u8;
    for byte in text.bytes() {
        let symbol = alphabet.iter().position(|&item| item == byte)?;
        buffer = (buffer << bits) | symbol as u16;
        buffered += bits;
        if buffered >= 8 {
            buffered -= 8;
            payload_len += 1;
            buffer &= (1 << buffered) - 1;
        }
    }
    if buffered != 0 {
        payload_len += 1;
    }
    Some(2 + payload_len)
}

#[derive(Clone, Copy, Default)]
struct EncodingTotals {
    count: usize,
    original_bytes: usize,
    compressed_bytes: usize,
}
