use smashat::{compress, decompress};

const MOCK_DATA_FILES: [&str; 2] = [
    include_str!("data/MOCK_DATA_1.csv"),
    include_str!("data/MOCK_DATA_2.csv"),
];

#[test]
fn mock_data_addresses_round_trip_with_bounded_size() {
    let mut original_bytes = 0;
    let mut compressed_bytes = 0;
    let mut encodings = [EncodingTotals::default(); 3];
    let mut address_count = 0;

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
                0x80..=0xff => 0,
                0x40..=0x7f => 1,
                0x00 => 2,
                first => panic!("unexpected first byte: {first:#x}"),
            };
            encodings[encoding].count += 1;
            encodings[encoding].original_bytes += address.len();
            encodings[encoding].compressed_bytes += encoded.len();
        }
    }

    assert_eq!(address_count, 2_000);
    println!("original bytes: {original_bytes}, compressed bytes: {compressed_bytes}");
    println!("| Encoding | Count | Original bytes | Compressed bytes | Ratio |");
    println!("| --- | ---: | ---: | ---: | ---: |");
    for (name, total) in ["Context Huffman", "Flat Huffman", "Literal"]
        .into_iter()
        .zip(encodings)
    {
        let ratio = if total.original_bytes == 0 {
            0.0
        } else {
            total.compressed_bytes as f64 / total.original_bytes as f64 * 100.0
        };
        println!(
            "| {name} | {} | {} | {} | {ratio:.2}% |",
            total.count, total.original_bytes, total.compressed_bytes
        );
    }
}

#[derive(Clone, Copy, Default)]
struct EncodingTotals {
    count: usize,
    original_bytes: usize,
    compressed_bytes: usize,
}
