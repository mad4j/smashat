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

#[test]
fn compresses_common_domains_and_alphabets() {
    let gmail = compress("alicea@gmail.com");
    assert_eq!(gmail.len(), 5);
    assert_eq!(gmail[0] & 0x80, 0x80);
    let numeric = compress("alice123@example.com");
    assert_eq!(numeric[0] & 0xfc, 0x10);
    assert!(numeric.len() < "alice123@example.com".len());
    let unicode_local = compress("用户@gmail.com");
    assert_eq!(unicode_local[0], 0x20);
    assert!(unicode_local.len() < "用户@gmail.com".len());
    assert_eq!(compress("A"), b"\0A");
}

#[test]
fn packed_lengths_and_padding_round_trip() {
    for length in 0..100 {
        for alphabet in ["abcdefghi", "abc123"] {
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
        for (local, expected_header) in [
            ("alicea", 0x80 | (index as u8) << 3 | 6),
            ("a1b2c3", 0x40 | (index as u8) << 2 | 2),
            ("用户", 0x20 | index as u8),
        ] {
            let address = format!("{local}@{domain}");
            let encoded = compress(&address);
            assert_eq!(encoded[0], expected_header);
            assert_eq!(decompress(&encoded).unwrap(), address);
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
    ] {
        assert!(decompress(data).is_err(), "accepted {data:?}");
    }
}
