use smashat::{compress, decompress};

const SAMPLE: &str = include_str!("data/varied_addresses.tsv");
const ALGORITHMS: [(&str, &str); 9] = [
    ("00", "Literal"),
    ("08-0f", "5-bit"),
    ("10-13", "6-bit"),
    ("14", "Base-39"),
    ("15-18", "Base-39 with TLD suffix"),
    ("20-2f", "Literal with domain"),
    ("30-3f", "Base-39 with domain"),
    ("40-7f", "6-bit with domain"),
    ("80-ff", "5-bit with domain"),
];

#[derive(Default)]
struct Totals {
    count: usize,
    original_bytes: usize,
    compressed_bytes: usize,
}

#[test]
fn committed_varied_sample_round_trips_and_reports_all_algorithms() {
    let mut totals: [Totals; ALGORITHMS.len()] = std::array::from_fn(|_| Totals::default());

    for (line_number, line) in SAMPLE.lines().enumerate() {
        let (expected_algorithm, address) = line
            .split_once('\t')
            .unwrap_or_else(|| panic!("missing tab on sample line {}", line_number + 1));
        let algorithm_index = ALGORITHMS
            .iter()
            .position(|(id, _)| *id == expected_algorithm)
            .unwrap_or_else(|| panic!("unknown algorithm ID on sample line {}", line_number + 1));

        let encoded = compress(address);
        assert_eq!(
            algorithm_id(encoded[0]),
            expected_algorithm,
            "unexpected algorithm for sample line {}: {address:?}",
            line_number + 1
        );
        assert_eq!(decompress(&encoded).unwrap(), address);
        assert!(
            encoded.len() <= address.len() + 1,
            "encoded address exceeded size limit: {address:?}"
        );

        let total = &mut totals[algorithm_index];
        total.count += 1;
        total.original_bytes += address.len();
        total.compressed_bytes += encoded.len();
    }

    println!("| Header ID | Selected encoding | Samples | Compressed size (%) |");
    println!("| --- | --- | ---: | ---: |");
    for ((id, name), total) in ALGORITHMS.iter().zip(&totals) {
        assert!(total.count > 0, "sample does not cover algorithm {id}");
        let percentage = total.compressed_bytes as f64 / total.original_bytes as f64 * 100.0;
        println!("| `{id}` | {name} | {} | {percentage:.2}% |", total.count);
    }
}

fn algorithm_id(header: u8) -> &'static str {
    match header {
        0x00 => "00",
        0x08..=0x0f => "08-0f",
        0x10..=0x13 => "10-13",
        0x14 => "14",
        0x15..=0x18 => "15-18",
        0x20..=0x2f => "20-2f",
        0x30..=0x3f => "30-3f",
        0x40..=0x7f => "40-7f",
        0x80..=0xff => "80-ff",
        _ => panic!("unexpected encoding header: {header:#x}"),
    }
}
