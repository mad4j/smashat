//! Static order-1 Huffman coding: the code table for each symbol depends on the
//! previous character. A known mail domain or domain ending is a single symbol
//! followed by its index, and always terminates the address.

use crate::DecodeError;
use crate::tables::{CONTEXT_CODES, DOMAIN_CODES, MAIL_DOMAINS, SUFFIX_CODES, WEB_SUFFIXES};

pub(crate) const HEADER: u8 = 0x01;

// Symbols below `END` are printable ASCII, starting from the space.
const END: usize = 95;
const DOMAIN: usize = 96;
const SUFFIX: usize = 97;
const START: usize = 0;
const MAX_LENGTH: u8 = 24;

fn context_after(byte: u8) -> usize {
    match byte.to_ascii_lowercase() {
        letter @ b'a'..=b'z' => 1 + usize::from(letter - b'a'),
        b'0'..=b'9' => 27,
        b'.' => 28,
        b'_' => 29,
        b'-' => 30,
        b'@' => 31,
        _ => 32,
    }
}

/// Replace `best` if a Huffman encoding of `address` is shorter.
pub(crate) fn consider(best: &mut Vec<u8>, address: &str) {
    consider_ending(best, address, None);
    for (marker, endings, codes) in [
        (DOMAIN, &MAIL_DOMAINS[..], &DOMAIN_CODES[..]),
        (SUFFIX, &WEB_SUFFIXES[..], &SUFFIX_CODES[..]),
    ] {
        for (index, ending) in endings.iter().enumerate() {
            if let Some(prefix) = address.strip_suffix(ending) {
                consider_ending(best, prefix, Some((marker, codes, index)));
            }
        }
    }
}

fn consider_ending(best: &mut Vec<u8>, text: &str, ending: Option<(usize, &[u8], usize)>) {
    let mut writer = BitWriter {
        bytes: vec![HEADER],
        free: 0,
    };
    let mut context = START;
    for byte in text.bytes() {
        if !(b' '..=b'~').contains(&byte) {
            return;
        }
        writer.push(CONTEXT_CODES[context], usize::from(byte - b' '));
        context = context_after(byte);
    }
    match ending {
        Some((marker, codes, index)) => {
            writer.push(CONTEXT_CODES[context], marker);
            writer.push(codes, index);
        }
        None => writer.push(CONTEXT_CODES[context], END),
    }
    if writer.bytes.len() < best.len() {
        *best = writer.bytes;
    }
}

pub(crate) fn decode(payload: &[u8]) -> Result<String, DecodeError> {
    let mut reader = BitReader {
        bytes: payload,
        position: 0,
    };
    let mut context = START;
    let mut address = String::new();
    loop {
        match reader.read(CONTEXT_CODES[context])? {
            END => break,
            DOMAIN => {
                address.push_str(MAIL_DOMAINS[reader.read(DOMAIN_CODES)?]);
                break;
            }
            SUFFIX => {
                address.push_str(WEB_SUFFIXES[reader.read(SUFFIX_CODES)?]);
                break;
            }
            symbol => {
                let byte = b' ' + symbol as u8;
                address.push(char::from(byte));
                context = context_after(byte);
            }
        }
    }
    reader.finish()?;
    Ok(address)
}

fn code_length(stored: u8) -> u8 {
    stored - b'0'
}

struct BitWriter {
    bytes: Vec<u8>,
    free: u8,
}

impl BitWriter {
    /// Append the canonical code of `symbol`, most significant bit first.
    fn push(&mut self, codes: &[u8], symbol: usize) {
        let length = code_length(codes[symbol]);
        let mut code = 0u32;
        for (other, &stored) in codes.iter().enumerate() {
            let other_length = code_length(stored);
            if other_length < length {
                code += 1 << (length - other_length);
            } else if other_length == length && other < symbol {
                code += 1;
            }
        }
        for shift in (0..length).rev() {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            self.free -= 1;
            let last = self.bytes.len() - 1;
            self.bytes[last] |= (((code >> shift) & 1) as u8) << self.free;
        }
    }
}

struct BitReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl BitReader<'_> {
    fn read(&mut self, codes: &[u8]) -> Result<usize, DecodeError> {
        let (mut code, mut first) = (0u32, 0u32);
        for length in 1..=MAX_LENGTH {
            let byte = self.bytes.get(self.position / 8).ok_or(DecodeError)?;
            code |= u32::from((byte >> (7 - self.position % 8)) & 1);
            self.position += 1;
            let mut count = 0;
            for (symbol, &stored) in codes.iter().enumerate() {
                if code_length(stored) == length {
                    if code - first == count {
                        return Ok(symbol);
                    }
                    count += 1;
                }
            }
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(DecodeError)
    }

    /// Only zero padding may follow the last symbol.
    fn finish(&self) -> Result<(), DecodeError> {
        let used = self.position % 8;
        if self.position.div_ceil(8) != self.bytes.len()
            || (used != 0 && self.bytes[self.position / 8] << used != 0)
        {
            return Err(DecodeError);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encode with header 01 even where another encoding would be shorter.
    fn encode(address: &str) -> Vec<u8> {
        let mut best = vec![0; 4 * address.len() + 8];
        consider(&mut best, address);
        assert_eq!(best[0], HEADER);
        best
    }

    fn assert_round_trip(address: &str) {
        assert_eq!(decode(&encode(address)[1..]).unwrap(), address);
    }

    #[test]
    fn generated_codes_are_complete_prefix_codes() {
        for codes in CONTEXT_CODES
            .iter()
            .map(|codes| &codes[..])
            .chain([&DOMAIN_CODES[..], &SUFFIX_CODES[..]])
        {
            let used: u64 = codes
                .iter()
                .map(|&stored| 1u64 << (MAX_LENGTH - code_length(stored)))
                .sum();
            assert_eq!(used, 1 << MAX_LENGTH);
        }
    }

    #[test]
    fn every_symbol_and_ending_round_trips() {
        for first in ' '..='~' {
            for second in ' '..='~' {
                assert_round_trip(&format!("{first}{second}"));
            }
        }
        for ending in MAIL_DOMAINS.iter().chain(&WEB_SUFFIXES) {
            assert_round_trip(ending);
            assert_round_trip(&format!("name{ending}"));
        }
        assert_round_trip("");
    }

    #[test]
    fn rejects_truncated_and_padded_data() {
        for address in ["", "a", "mario.rossi@libero.it", "x_y-z@example.org"] {
            let encoded = encode(address);
            assert!(decode(&encoded[1..encoded.len() - 1]).is_err());
            assert!(decode(&[&encoded[1..], &[0]].concat()).is_err());
        }
        let reader = |bytes| BitReader { bytes, position: 3 };
        assert!(reader(&[0b1010_0000]).finish().is_ok());
        assert!(reader(&[0b1010_0001]).finish().is_err());
    }

    #[test]
    fn short_inputs_are_safe_to_decode() {
        for first in u8::MIN..=u8::MAX {
            for second in u8::MIN..=u8::MAX {
                if let Ok(address) = decode(&[first, second]) {
                    assert_round_trip(&address);
                }
            }
        }
    }
}
