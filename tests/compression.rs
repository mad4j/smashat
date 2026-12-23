use smashat::{compress, decompress};

#[test]
fn round_trips_exactly() {
    for address in [
        "",
        "a",
        "alice@example.com",
        "john.smith+news@gmail.com",
        "user123@example.org",
        "First.Last@GMAIL.COM",
        "δοκιμή@παράδειγμα.δοκιμή",
        "用户@gmail.com",
        "a\0b@example.com",
        "@gmail.com",
        "not an email",
    ] {
        let encoded = compress(address);
        assert_eq!(decompress(&encoded).unwrap(), address);
        assert!(encoded.len() <= address.len() + 1);
    }
}

/// Outputs written before header 01 existed must stay readable.
#[test]
fn decodes_previously_written_encodings() {
    for (encoded, address) in [
        (&[0x00, 0x41][..], "A"),
        (
            &[
                0x0c, 0x95, 0x1e, 0xf7, 0x46, 0x7e, 0x69, 0x2d, 0x2d, 0x09, 0xcc, 0x78, 0x1b, 0x80,
            ],
            "support+news@company",
        ),
        (
            &[
                0x12, 0xa6, 0x9a, 0x69, 0xa6, 0x9a, 0x69, 0xcf, 0x3c, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf,
                0x30,
            ],
            "!!!!!!!!??????????",
        ),
        (
            &[0x14, 0x00, 0x29, 0xa4, 0xcc, 0x00, 0x29, 0xa4, 0xcc],
            "abc123abc123",
        ),
        (
            &[
                0x15, 0x6e, 0x0d, 0x5b, 0x52, 0x75, 0x45, 0xdc, 0x88, 0x01, 0xe3, 0xe9, 0x68,
            ],
            "support24@example.com",
        ),
        (
            &[0x16, 0x31, 0x88, 0x58, 0xd1, 0x95, 0xc5, 0x4d, 0xb2],
            "info@azienda.it",
        ),
        (
            &[
                0x17, 0x2a, 0x3e, 0x43, 0xa2, 0x4b, 0x1a, 0x0e, 0x10, 0x59, 0x2c, 0x18,
            ],
            "hello@my-company.org",
        ),
        (
            &[
                0x18, 0x71, 0x7f, 0x4b, 0xaa, 0xab, 0x61, 0x6b, 0x9f, 0x7d, 0xff, 0x04,
            ],
            "team2026@service.net",
        ),
        (
            &[0x19, 0x01, 0x31, 0x88, 0x58, 0xd1, 0x95, 0xc5, 0x4d, 0xb2],
            "info@azienda.gov",
        ),
        (&[0x20, 0x41, 0x4c, 0x49, 0x43, 0x45], "ALICE@gmail.com"),
        (
            &[0x33, 0x4b, 0xef, 0x0e, 0x20, 0x9e, 0xde],
            "m4rco2026@outlook.com",
        ),
        (
            &[
                0x43, 0x51, 0x21, 0x11, 0xa5, 0x44, 0x84, 0x46, 0x95, 0x12, 0x11, 0x1a, 0x40,
            ],
            "user!user!user!@gmail.com",
        ),
        (&[0x86, 0x02, 0xd0, 0x22, 0x00], "alicea@gmail.com"),
    ] {
        assert_eq!(decompress(encoded).unwrap(), address);
    }
}

#[test]
fn compresses_common_domains_and_alphabets() {
    for (address, max_len) in [
        ("alicea@gmail.com", 5),
        ("alice123@example.com", 13),
        ("m4rco2026@outlook.com", 7),
        ("用户@gmail.com", 7),
    ] {
        let encoded = compress(address);
        assert!(encoded.len() <= max_len, "{address}: {}", encoded.len());
        assert_eq!(decompress(&encoded).unwrap(), address);
    }
    assert_eq!(compress("A"), b"\0A");
}

#[test]
fn huffman_shortens_typical_addresses() {
    // The second value is the length produced without header 01.
    for (address, previous_len) in [
        ("mario.rossi@libero.it", 13),
        ("jennifer.smith@comcast.net", 18),
        ("giulia.bianchi@virgilio.it", 18),
    ] {
        let encoded = compress(address);
        assert_eq!(encoded[0], 0x01, "{address}");
        assert!(encoded.len() < previous_len, "{address}: {}", encoded.len());
        assert_eq!(decompress(&encoded).unwrap(), address);
    }
}

#[test]
fn compresses_common_tld_suffixes() {
    for (address, max_len) in [
        ("support24@example.com", 13),
        ("info@azienda.it", 9),
        ("hello@my-company.org", 12),
        ("team2026@service.net", 12),
    ] {
        let encoded = compress(address);
        assert!(encoded.len() <= max_len, "{address}: {}", encoded.len());
        assert_eq!(decompress(&encoded).unwrap(), address);
    }
}

#[test]
fn compresses_extended_common_tld_suffixes() {
    for address in [
        "support24@example.edu",
        "info@azienda.gov",
        "hello@my-company.co.uk",
        "team2026@service.jp",
        "hello@example.io",
        "team@example.tech",
    ] {
        let encoded = compress(address);
        assert_eq!(decompress(&encoded).unwrap(), address);
    }
}

#[test]
fn packed_lengths_and_padding_round_trip() {
    let generic_radix = compress(&"abc123".repeat(10));
    assert!(generic_radix.len() <= 41);

    for length in 0..100 {
        for alphabet in [
            "abcdefghi",
            "abc123",
            "abcdefghijklmnopqrstuvwxyz0123456789._-",
        ] {
            let local: String = alphabet.chars().cycle().take(length).collect();
            for suffix in ["", "@gmail.com", "@example.org"] {
                let address = format!("{local}{suffix}");
                assert_eq!(decompress(&compress(&address)).unwrap(), address);
            }
        }
    }
}

#[test]
fn all_dictionary_entries_round_trip() {
    let domains = [
        "gmail.com",
        "yahoo.com",
        "hotmail.com",
        "outlook.com",
        "icloud.com",
        "aol.com",
        "live.com",
        "msn.com",
        "protonmail.com",
        "proton.me",
        "me.com",
        "mac.com",
        "googlemail.com",
        "yahoo.co.uk",
        "hotmail.co.uk",
        "outlook.fr",
    ];
    for (index, domain) in domains.iter().enumerate() {
        let index = index as u8;
        // One 'a' in each of the four domain-dictionary formats.
        for encoded in [
            [0x20 | index, b'a'],
            [0x30 | index, 0],
            [0x40 | index << 2 | 1, 0],
            [0x80 | index << 3 | 1, 0],
        ] {
            assert_eq!(decompress(&encoded).unwrap(), format!("a@{domain}"));
        }
        for local in ["alicea", "a1b2c3", "用户", "m4rco2026"] {
            let address = format!("{local}@{domain}");
            assert_eq!(decompress(&compress(&address)).unwrap(), address);
        }
    }
}

#[test]
fn all_two_byte_inputs_are_safe_to_decode() {
    for header in u8::MIN..=u8::MAX {
        for byte in u8::MIN..=u8::MAX {
            if let Ok(address) = decompress(&[header, byte]) {
                assert_eq!(decompress(&compress(&address)).unwrap(), address);
            }
        }
    }
}

#[test]
fn rejects_malformed_input() {
    for data in [
        &[][..],
        &[0x01],
        &[0x00, 0xff],
        &[0x20, 0xff],
        &[0x09],
        &[0x09, 0x01],
        &[0x08, 0],
        &[0x11, 0xfc],
        &[0x13],
        &[0x13, 0, 0, 1],
        &[0x81],
        &[0x14, 0x27],
        &[0x14, 0xf0, 0x00],
        &[0x14, 0xe7, 0xb7, 0x00],
        &[0x15, 0x27],
        &[0x19, 36],
    ] {
        assert!(decompress(data).is_err(), "accepted {data:?}");
    }
}
