//! Static Huffman coding in two variants. The model code picks its table from
//! the two previous characters and from whether the domain has started. The flat
//! code has a single table, for random-looking addresses. In both, a known mail
//! domain or domain ending is a single symbol followed by its index, and always
//! terminates the address.

use crate::DecodeError;
use crate::tables::{
    CODE_TABLES, CONTEXT_TABLES, DOMAIN_CODES, FLAT_CODES, MAIL_DOMAINS, SUFFIX_CODES, WEB_SUFFIXES,
};

// Leading bits of the first byte of a stream.
const MODEL: u8 = 0x80;
const FLAT: u8 = 0x40;

// Symbols below `END` are printable ASCII, in order, without the uppercase
// letters: addresses are lowercased before they get here.
const END: usize = 69;
const DOMAIN: usize = 70;
const SUFFIX: usize = 71;
// Followed by the UTF-8 bytes of any other character.
const ESCAPE: usize = 72;
// Number of symbols that precede the gap left by `A-Z`.
const BEFORE_GAP: usize = '@' as usize - ' ' as usize + 1;
const CLASSES: usize = 33;
const MAX_LENGTH: u8 = 24;

fn symbol_of(character: char) -> Option<usize> {
    match character {
        ' '..='@' => Some(character as usize - ' ' as usize),
        '['..='~' => Some(character as usize - '[' as usize + BEFORE_GAP),
        _ => None,
    }
}

fn character_of(symbol: usize) -> char {
    match symbol.checked_sub(BEFORE_GAP) {
        None => char::from(b' ' + symbol as u8),
        Some(after_gap) => char::from(b'[' + after_gap as u8),
    }
}

/// Whether `first` can start a Huffman stream.
pub(crate) fn is_stream(first: u8) -> bool {
    first >= FLAT
}

/// What the choice of the next code table depends on. All zero at the start.
#[derive(Clone, Copy, Default)]
struct Context {
    flat: bool,
    previous: usize,
    last: usize,
    in_domain: usize,
}

impl Context {
    fn codes(self) -> &'static [u8] {
        if self.flat {
            return FLAT_CODES;
        }
        let state = (self.previous * CLASSES + self.last) * 2 + self.in_domain;
        CODE_TABLES[usize::from(CONTEXT_TABLES[state])]
    }

    fn advance(&mut self, character: char) {
        let class = match character {
            letter @ 'a'..='z' => 1 + letter as usize - 'a' as usize,
            '0'..='9' => 27,
            '.' => 28,
            '_' => 29,
            '-' => 30,
            '@' => 31,
            _ => 32,
        };
        self.previous = self.last;
        self.last = class;
        self.in_domain |= usize::from(character == '@');
    }
}

/// Replace `best` if a Huffman encoding of `address` is shorter.
pub(crate) fn consider(best: &mut Vec<u8>, address: &str) {
    for flat in [false, true] {
        consider_ending(best, flat, address, None);
        for (marker, endings, codes) in [
            (DOMAIN, &MAIL_DOMAINS[..], &DOMAIN_CODES[..]),
            (SUFFIX, &WEB_SUFFIXES[..], &SUFFIX_CODES[..]),
        ] {
            for (index, ending) in endings.iter().enumerate() {
                if let Some(prefix) = address.strip_suffix(ending) {
                    consider_ending(best, flat, prefix, Some((marker, codes, index)));
                }
            }
        }
    }
}

fn consider_ending(
    best: &mut Vec<u8>,
    flat: bool,
    text: &str,
    ending: Option<(usize, &[u8], usize)>,
) {
    let mut writer = BitWriter {
        bytes: vec![if flat { FLAT } else { MODEL }],
        free: if flat { 6 } else { 7 },
    };
    let mut context = Context {
        flat,
        ..Context::default()
    };
    for character in text.chars() {
        if let Some(symbol) = symbol_of(character) {
            writer.push(context.codes(), symbol);
        } else {
            writer.push(context.codes(), ESCAPE);
            for &byte in character.encode_utf8(&mut [0; 4]).as_bytes() {
                writer.write(u32::from(byte), 8);
            }
        }
        context.advance(character);
    }
    match ending {
        Some((marker, codes, index)) => {
            writer.push(context.codes(), marker);
            writer.push(codes, index);
        }
        None => writer.push(context.codes(), END),
    }
    if writer.bytes.len() < best.len() {
        *best = writer.bytes;
    }
}

/// Decode a whole stream; [`is_stream`] must hold for its first byte.
pub(crate) fn decode(encoded: &[u8]) -> Result<String, DecodeError> {
    let flat = encoded.first().ok_or(DecodeError)? & MODEL == 0;
    let mut reader = BitReader {
        bytes: encoded,
        position: if flat { 2 } else { 1 },
    };
    let mut context = Context {
        flat,
        ..Context::default()
    };
    let mut address = String::new();
    loop {
        let character = match reader.read(context.codes())? {
            END => break,
            DOMAIN => {
                address.push_str(MAIL_DOMAINS[reader.read(DOMAIN_CODES)?]);
                break;
            }
            SUFFIX => {
                address.push_str(WEB_SUFFIXES[reader.read(SUFFIX_CODES)?]);
                break;
            }
            ESCAPE => reader.utf8()?,
            symbol => character_of(symbol),
        };
        address.push(character);
        context.advance(character);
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
        self.write(code, length);
    }

    /// Append the `length` low bits of `value`.
    fn write(&mut self, value: u32, length: u8) {
        for shift in (0..length).rev() {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            self.free -= 1;
            let last = self.bytes.len() - 1;
            self.bytes[last] |= (((value >> shift) & 1) as u8) << self.free;
        }
    }
}

struct BitReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl BitReader<'_> {
    fn bit(&mut self) -> Result<u32, DecodeError> {
        let byte = self.bytes.get(self.position / 8).ok_or(DecodeError)?;
        let bit = (byte >> (7 - self.position % 8)) & 1;
        self.position += 1;
        Ok(u32::from(bit))
    }

    fn read(&mut self, codes: &[u8]) -> Result<usize, DecodeError> {
        let (mut code, mut first) = (0u32, 0u32);
        for length in 1..=MAX_LENGTH {
            code |= self.bit()?;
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

    fn byte(&mut self) -> Result<u8, DecodeError> {
        let mut byte = 0;
        for _ in 0..8 {
            byte = byte << 1 | self.bit()? as u8;
        }
        Ok(byte)
    }

    /// Read one escaped character.
    fn utf8(&mut self) -> Result<char, DecodeError> {
        let mut bytes = [self.byte()?, 0, 0, 0];
        let length = match bytes[0].leading_ones() {
            0 => 1,
            ones @ 2..=4 => ones as usize,
            _ => return Err(DecodeError),
        };
        for byte in &mut bytes[1..length] {
            *byte = self.byte()?;
        }
        let text = std::str::from_utf8(&bytes[..length]).map_err(|_| DecodeError)?;
        text.chars().next().ok_or(DecodeError)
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

    /// Encode as a Huffman stream even where a literal would be shorter.
    fn encode(address: &str) -> Vec<u8> {
        let mut best = vec![0; 8 * address.len() + 8];
        consider(&mut best, address);
        assert!(is_stream(best[0]));
        best
    }

    fn assert_round_trip(address: &str) {
        assert_eq!(decode(&encode(address)).unwrap(), address);
        // Each code must work on its own, whichever one `consider` prefers.
        for flat in [false, true] {
            let mut encoded = vec![0; 8 * address.len() + 8];
            consider_ending(&mut encoded, flat, address, None);
            assert_eq!(decode(&encoded).unwrap(), address);
        }
    }

    #[test]
    fn generated_codes_are_complete_prefix_codes() {
        for codes in CODE_TABLES.iter().map(|codes| &codes[..]).chain([
            &FLAT_CODES[..],
            &DOMAIN_CODES[..],
            &SUFFIX_CODES[..],
        ]) {
            let used: u64 = codes
                .iter()
                .map(|&stored| 1u64 << (MAX_LENGTH - code_length(stored)))
                .sum();
            assert_eq!(used, 1 << MAX_LENGTH);
        }
        assert!(
            CONTEXT_TABLES
                .iter()
                .all(|&table| usize::from(table) < CODE_TABLES.len())
        );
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
    fn escaped_characters_round_trip() {
        // One to four UTF-8 bytes, including the edges of each length.
        for character in [
            '\0',
            '\n',
            '\x7f',
            '\u{80}',
            '\u{7ff}',
            '\u{800}',
            '\u{ffff}',
            '\u{10000}',
            '\u{10ffff}',
        ] {
            assert_round_trip(&format!("a{character}@{character}.com"));
        }
    }

    #[test]
    fn rejects_truncated_and_padded_data() {
        for address in ["", "a", "mario.rossi@libero.it", "é@example.org"] {
            let encoded = encode(address);
            assert!(decode(&encoded[..encoded.len() - 1]).is_err(), "{address}");
            assert!(decode(&[&encoded[..], &[0]].concat()).is_err(), "{address}");
        }
        let reader = |bytes| BitReader { bytes, position: 3 };
        assert!(reader(&[0b1010_0000]).finish().is_ok());
        assert!(reader(&[0b1010_0001]).finish().is_err());
    }

    #[test]
    fn short_inputs_are_safe_to_decode() {
        for first in (u8::MIN..=u8::MAX).filter(|&first| is_stream(first)) {
            for second in u8::MIN..=u8::MAX {
                for encoded in [&[first][..], &[first, second]] {
                    if let Ok(address) = decode(encoded) {
                        assert_round_trip(&address);
                    }
                }
            }
        }
    }
}
