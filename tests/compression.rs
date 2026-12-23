use smashat::{compress, decompress};

#[test]
fn restores_addresses_in_lowercase() {
    for address in [
        "",
        "a",
        "alice@example.com",
        "john.smith+news@gmail.com",
        "user123@example.org",
        "First.Last@GMAIL.COM",
        "ΔΟΚΙΜΉ@ΠΑΡΆΔΕΙΓΜΑ.ΔΟΚΙΜΉ",
        "用户@gmail.com",
        "a\0b@example.com",
        "@gmail.com",
        "not an email",
    ] {
        let lowercase = address.to_lowercase();
        let encoded = compress(address);
        assert_eq!(encoded, compress(&lowercase), "{address}");
        assert_eq!(decompress(&encoded).unwrap(), lowercase);
        assert!(encoded.len() <= lowercase.len() + 1);
    }
}

#[test]
fn every_case_mapping_round_trips() {
    for character in (char::MIN..=char::MAX).filter(|c| !c.to_lowercase().eq([*c])) {
        let address = format!("a{character}");
        assert_eq!(
            decompress(&compress(&address)).unwrap(),
            address.to_lowercase(),
            "{character:?}"
        );
    }
}

/// Pins the wire format: changing these bytes makes stored data unreadable.
#[test]
fn wire_format_is_stable() {
    for (address, encoded) in [
        // Literal.
        ("a", &[0x00, 0x61][..]),
        // Context Huffman, with a mail domain, a domain ending and an escape.
        ("alice@gmail.com", &[0x84, 0xf0, 0xc0]),
        (
            "mario.rossi@libero.it",
            &[0x92, 0x74, 0x2c, 0xaa, 0x6b, 0xb6],
        ),
        ("info@example.com", &[0xf6, 0x5d, 0x52, 0x34, 0xf6, 0xc0]),
        (
            "café@yahoo.com",
            &[0xa1, 0xed, 0xff, 0x98, 0x75, 0x31, 0x00],
        ),
        // Flat Huffman.
        (
            "x7k9q2z@qzx.xyz",
            &[0x67, 0xb9, 0xb9, 0x66, 0x55, 0xf8, 0xca, 0xce, 0xff, 0xf8],
        ),
    ] {
        assert_eq!(compress(address), encoded, "{address}");
        assert_eq!(decompress(encoded).unwrap(), address);
    }
}

#[test]
fn compresses_typical_addresses() {
    for (address, max_len) in [
        ("daniel.smith@outlook.com", 8),
        ("jennifer.smith@comcast.net", 7),
        ("giulia.bianchi@virgilio.it", 9),
        ("support@github.com", 6),
        ("support24@example.edu", 9),
        ("hello@my-company.co.uk", 9),
        ("team2026@service.net", 10),
        // Random-looking local parts must stay well below one byte per letter.
        ("k3j9xq2mvb7@gmail.com", 9),
    ] {
        let encoded = compress(address);
        assert!(encoded.len() <= max_len, "{address}: {}", encoded.len());
        assert_eq!(decompress(&encoded).unwrap(), address);
    }
}

#[test]
fn any_length_round_trips_within_the_size_bound() {
    for length in 0..100 {
        for alphabet in [
            "abcdefghi",
            "abc123",
            "abcdefghijklmnopqrstuvwxyz0123456789._-",
            "AbC!#$%é用",
        ] {
            let local: String = alphabet.chars().cycle().take(length).collect();
            for suffix in ["", "@gmail.com", "@example.org"] {
                let address = format!("{local}{suffix}");
                let lowercase = address.to_lowercase();
                let encoded = compress(&address);
                assert!(encoded.len() <= lowercase.len() + 1, "{address}");
                assert_eq!(decompress(&encoded).unwrap(), lowercase);
            }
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
        // Invalid UTF-8 literal.
        &[0x00, 0xff],
        // Uppercase text is never produced by `compress`.
        &[0x00, b'A'],
        // Reserved first bytes.
        &[0x01],
        &[0x3f, 0x00],
        // Truncated streams.
        &[0x40],
        &[0x80],
        &[0xff, 0xff],
    ] {
        assert!(decompress(data).is_err(), "accepted {data:?}");
    }
}
