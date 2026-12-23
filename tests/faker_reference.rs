use fake::Fake;
use fake::faker::internet::en::{FreeEmail, SafeEmail};
use rand::{SeedableRng, rngs::StdRng};
use smashat::{compress, decompress};

#[test]
fn generated_email_addresses_round_trip_with_bounded_size() {
    let mut rng = StdRng::seed_from_u64(0x5a45_4d41_5348);
    let mut original_bytes = 0;
    let mut compressed_bytes = 0;
    let mut encodings = [0; 9];

    for _ in 0..1_000 {
        for address in [
            SafeEmail().fake_with_rng::<String, _>(&mut rng),
            FreeEmail().fake_with_rng::<String, _>(&mut rng),
        ] {
            let encoded = compress(&address);
            assert_eq!(decompress(&encoded).unwrap(), address);
            assert!(
                encoded.len() <= address.len() + 1,
                "encoded address exceeded size limit: {address:?}"
            );
            original_bytes += address.len();
            compressed_bytes += encoded.len();
            let encoding = match encoded[0] {
                0x00 => 0,
                0x08..=0x0f => 1,
                0x10..=0x13 => 2,
                0x14 => 3,
                0x15..=0x18 => 4,
                0x20..=0x2f => 5,
                0x30..=0x3f => 6,
                0x40..=0x7f => 7,
                0x80..=0xff => 8,
                header => panic!("unexpected encoding header: {header:#x}"),
            };
            encodings[encoding] += 1;
        }
    }

    println!("original bytes: {original_bytes}, compressed bytes: {compressed_bytes}");
    for (name, count) in [
        "literal",
        "5-bit",
        "6-bit",
        "base-39",
        "base-39 with TLD",
        "literal with domain",
        "base-39 with domain",
        "6-bit with domain",
        "5-bit with domain",
    ]
    .into_iter()
    .zip(encodings)
    {
        println!("{name}: {count}");
    }
}
