use fake::Fake;
use fake::faker::internet::en::{FreeEmail, SafeEmail};
use rand::{SeedableRng, rngs::StdRng};
use smashat::{compress, decompress};

#[test]
fn generated_email_addresses_round_trip_with_bounded_size() {
    let mut rng = StdRng::seed_from_u64(0x5a45_4d41_5348);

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
        }
    }
}
