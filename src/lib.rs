//! Lossless compression for individual email address strings.
//!
//! [`compress`] tries several encodings and keeps the shortest one, so the
//! output is never more than one byte longer than the input. [`decompress`]
//! restores the original string exactly.
//!
//! ```
//! let compressed = smashat::compress("mario.rossi@libero.it");
//! assert_eq!(compressed.len(), 9); // from 21 bytes
//! assert_eq!(smashat::decompress(&compressed)?, "mario.rossi@libero.it");
//! # Ok::<(), smashat::DecodeError>(())
//! ```
//!
//! This is compression, not encryption or hashing, and addresses are neither
//! validated nor normalized. The
//! [README](https://github.com/mad4j/smashat#readme) describes the limitations
//! and the wire format.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt;

mod huffman;
mod tables;

/// Compiles and runs the README examples with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

const FIVE_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz@._-+'";
const SIX_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789@._-+!#$%&'*\\/=?^`{|}~";
const BASE39: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789._-";
const BASE39_ADDRESS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789.@-";
const DOMAINS: [&str; 16] = [
    "@gmail.com",
    "@yahoo.com",
    "@hotmail.com",
    "@outlook.com",
    "@icloud.com",
    "@aol.com",
    "@live.com",
    "@msn.com",
    "@protonmail.com",
    "@proton.me",
    "@me.com",
    "@mac.com",
    "@googlemail.com",
    "@yahoo.co.uk",
    "@hotmail.co.uk",
    "@outlook.fr",
];
const TLD_SUFFIXES: [&str; 4] = [".com", ".it", ".org", ".net"];
const EXTENDED_TLD_SUFFIXES: [&str; 36] = [
    ".edu", ".gov", ".jp", ".uk", ".ru", ".au", ".cn", ".de", ".us", ".fr", ".co", ".cz", ".br",
    ".pl", ".cc", ".me", ".io", ".nl", ".be", ".tv", ".ca", ".ch", ".in", ".info", ".biz", ".club",
    ".xyz", ".cloud", ".app", ".ai", ".pro", ".online", ".dev", ".shop", ".site", ".tech",
];

/// An invalid or unsupported compressed representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError;

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid compressed email address")
    }
}

impl std::error::Error for DecodeError {}

/// Compress an address without validating or normalizing it.
///
/// Any UTF-8 string can be encoded and is restored exactly by [`decompress`].
/// The shortest available representation is selected, including literal,
/// 5-bit, 6-bit, base-39, and order-1 Huffman encodings, so the result is at
/// most one byte longer than the input.
///
/// The result does not record its own length: keep the boundaries if you store
/// several of them together.
///
/// # Examples
///
/// ```
/// let compressed = smashat::compress("alice@gmail.com");
/// assert_eq!(compressed.len(), 4);
/// ```
pub fn compress(address: &str) -> Vec<u8> {
    let mut best = Vec::with_capacity(address.len() + 1);
    best.push(0);
    best.extend_from_slice(address.as_bytes());

    consider_packed(&mut best, address, FIVE_BIT, 5, 0x08);
    consider_packed(&mut best, address, SIX_BIT, 6, 0x10);
    consider_base39(&mut best, address, BASE39, 0x14);

    for (index, suffix) in TLD_SUFFIXES.iter().enumerate() {
        if let Some(prefix) = address.strip_suffix(suffix) {
            consider_base39(&mut best, prefix, BASE39_ADDRESS, 0x15 + index as u8);
        }
    }
    for (index, suffix) in EXTENDED_TLD_SUFFIXES.iter().enumerate() {
        if let Some(prefix) = address.strip_suffix(suffix) {
            consider_extended_tld(&mut best, prefix, index as u8);
        }
    }

    for (index, domain) in DOMAINS.iter().enumerate() {
        if let Some(local) = address.strip_suffix(domain) {
            let mut literal = Vec::with_capacity(local.len() + 1);
            literal.push(0x20 | index as u8);
            literal.extend_from_slice(local.as_bytes());
            if literal.len() < best.len() {
                best = literal;
            }
            consider_packed(&mut best, local, SIX_BIT, 6, 0x40 | (index as u8) << 2);
            consider_packed(&mut best, local, FIVE_BIT, 5, 0x80 | (index as u8) << 3);
            consider_base39(&mut best, local, BASE39, 0x30 | index as u8);
        }
    }
    // Considered last so that ties keep the simpler encodings.
    huffman::consider(&mut best, address);
    best
}

fn consider_packed(best: &mut Vec<u8>, text: &str, alphabet: &[u8], bits: u8, header: u8) {
    let mut packed = Vec::new();
    let block_symbols = if bits == 5 { 8 } else { 4 };
    packed.push(header | (text.len() % block_symbols) as u8);
    let mut buffer = 0u16;
    let mut buffered = 0u8;
    for byte in text.bytes() {
        let Some(symbol) = alphabet.iter().position(|&item| item == byte) else {
            return;
        };
        buffer = (buffer << bits) | symbol as u16;
        buffered += bits;
        if buffered >= 8 {
            buffered -= 8;
            packed.push((buffer >> buffered) as u8);
            buffer &= (1 << buffered) - 1;
        }
    }
    if buffered != 0 {
        packed.push((buffer << (8 - buffered)) as u8);
    }
    if packed.len() < best.len() {
        *best = packed;
    }
}

fn consider_base39(best: &mut Vec<u8>, text: &str, alphabet: &[u8], header: u8) {
    if let Some(mut packed) = encode_base39(text, alphabet) {
        packed.insert(0, header);
        if packed.len() < best.len() {
            *best = packed;
        }
    }
}

fn consider_extended_tld(best: &mut Vec<u8>, prefix: &str, suffix_index: u8) {
    if let Some(mut packed) = encode_base39(prefix, BASE39_ADDRESS) {
        packed.insert(0, suffix_index);
        packed.insert(0, 0x19);
        if packed.len() < best.len() {
            *best = packed;
        }
    }
}

fn encode_base39(text: &str, alphabet: &[u8]) -> Option<Vec<u8>> {
    let mut packed = Vec::with_capacity(text.len() * 2 / 3);
    for chunk in text.as_bytes().chunks(3) {
        let mut value = 0u32;
        for &byte in chunk {
            let symbol = alphabet.iter().position(|&item| item == byte)?;
            value = value * 39 + symbol as u32;
        }
        match chunk.len() {
            1 => packed.push(value as u8),
            2 => packed.extend_from_slice(&(value + 39u32.pow(3)).to_be_bytes()[2..]),
            3 => packed.extend_from_slice(&(value as u16).to_be_bytes()),
            _ => unreachable!("byte chunks have at most three elements"),
        }
    }
    Some(packed)
}

/// Decode a representation produced by [`compress`].
///
/// # Errors
///
/// Returns [`DecodeError`] for malformed, unsupported or non-UTF-8 data. There
/// is no checksum, so damaged data can also decode to a different string.
///
/// # Examples
///
/// ```
/// let compressed = smashat::compress("alice@gmail.com");
/// assert_eq!(smashat::decompress(&compressed)?, "alice@gmail.com");
/// assert_eq!(smashat::decompress(&[]), Err(smashat::DecodeError));
/// # Ok::<(), smashat::DecodeError>(())
/// ```
pub fn decompress(encoded: &[u8]) -> Result<String, DecodeError> {
    let (&header, payload) = encoded.split_first().ok_or(DecodeError)?;
    let (bytes, domain) = match header {
        0 => (payload.to_vec(), None),
        huffman::HEADER => return huffman::decode(payload),
        0x08..=0x0f => (unpack(payload, FIVE_BIT, 5, header & 7)?, None),
        0x10..=0x13 => (unpack(payload, SIX_BIT, 6, header & 3)?, None),
        0x14 => (unpack_base39(payload, BASE39)?, None),
        0x15..=0x18 => (
            unpack_base39(payload, BASE39_ADDRESS)?,
            Some(TLD_SUFFIXES[(header - 0x15) as usize]),
        ),
        0x19 => {
            let (&suffix_index, payload) = payload.split_first().ok_or(DecodeError)?;
            let suffix = EXTENDED_TLD_SUFFIXES
                .get(suffix_index as usize)
                .ok_or(DecodeError)?;
            (unpack_base39(payload, BASE39_ADDRESS)?, Some(*suffix))
        }
        0x20..=0x2f => (payload.to_vec(), Some(DOMAINS[(header & 15) as usize])),
        0x30..=0x3f => (
            unpack_base39(payload, BASE39)?,
            Some(DOMAINS[(header & 15) as usize]),
        ),
        0x40..=0x7f => (
            unpack(payload, SIX_BIT, 6, header & 3)?,
            Some(DOMAINS[((header - 0x40) >> 2) as usize]),
        ),
        0x80..=0xff => (
            unpack(payload, FIVE_BIT, 5, header & 7)?,
            Some(DOMAINS[((header - 0x80) >> 3) as usize]),
        ),
        _ => return Err(DecodeError),
    };
    let mut result = String::from_utf8(bytes).map_err(|_| DecodeError)?;
    if let Some(domain) = domain {
        result.push_str(domain);
    }
    Ok(result)
}

fn unpack_base39(payload: &[u8], alphabet: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let mut output = Vec::new();
    let mut input = payload;
    while !input.is_empty() {
        if input.len() == 1 {
            let symbol = input[0] as usize;
            output.push(*alphabet.get(symbol).ok_or(DecodeError)?);
            break;
        }

        let value = u16::from_be_bytes([input[0], input[1]]) as u32;
        input = &input[2..];
        let (value, count) = if value < 39u32.pow(3) {
            (value, 3)
        } else if value < 39u32.pow(3) + 39u32.pow(2) {
            if !input.is_empty() {
                return Err(DecodeError);
            }
            (value - 39u32.pow(3), 2)
        } else {
            return Err(DecodeError);
        };
        let mut digits = [0; 3];
        let mut remainder = value;
        for digit in digits[..count].iter_mut().rev() {
            *digit = (remainder % 39) as usize;
            remainder /= 39;
        }
        if remainder != 0 {
            return Err(DecodeError);
        }
        for digit in &digits[..count] {
            output.push(*alphabet.get(*digit).ok_or(DecodeError)?);
        }
    }
    Ok(output)
}

fn unpack(
    payload: &[u8],
    alphabet: &[u8],
    bits: u8,
    remainder: u8,
) -> Result<Vec<u8>, DecodeError> {
    let block_symbols = if bits == 5 { 8 } else { 4 };
    let block_bytes = block_symbols * bits as usize / 8;
    let tail_bytes = (remainder as usize * bits as usize).div_ceil(8);
    let full_bytes = payload.len().checked_sub(tail_bytes).ok_or(DecodeError)?;
    if full_bytes % block_bytes != 0 {
        return Err(DecodeError);
    }
    let symbols = (full_bytes / block_bytes)
        .checked_mul(block_symbols)
        .and_then(|n| n.checked_add(remainder as usize))
        .ok_or(DecodeError)?;
    let mut output = Vec::new();
    let mut input = payload.iter();
    let mut buffer = 0u16;
    let mut buffered = 0u8;
    for _ in 0..symbols {
        while buffered < bits {
            buffer = (buffer << 8) | *input.next().ok_or(DecodeError)? as u16;
            buffered += 8;
        }
        buffered -= bits;
        let symbol = (buffer >> buffered) as usize;
        output.push(*alphabet.get(symbol).ok_or(DecodeError)?);
        buffer &= (1 << buffered) - 1;
    }
    if buffer != 0 || input.next().is_some() {
        return Err(DecodeError);
    }
    Ok(output)
}
