//! Lossless, compact encoding for individual email address strings.
//!
//! See the crate README for the wire format and usage examples.

use std::fmt;

const FIVE_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz@._-+'";
const SIX_BIT: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789@._-+!#$%&'*\\/=?^`{|}~";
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
/// The shortest available representation is selected, including a literal
/// fallback, so the result is at most one byte longer than the input.
pub fn compress(address: &str) -> Vec<u8> {
    let mut best = Vec::with_capacity(address.len() + 1);
    best.push(0);
    best.extend_from_slice(address.as_bytes());

    consider_packed(&mut best, address, FIVE_BIT, 5, 0x08);
    consider_packed(&mut best, address, SIX_BIT, 6, 0x10);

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
        }
    }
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

/// Decode a representation produced by [`compress`].
///
/// Returns [`DecodeError`] for malformed, unsupported or non-UTF-8 data.
pub fn decompress(encoded: &[u8]) -> Result<String, DecodeError> {
    let (&header, payload) = encoded.split_first().ok_or(DecodeError)?;
    let (bytes, domain) = match header {
        0 => (payload.to_vec(), None),
        0x08..=0x0f => (unpack(payload, FIVE_BIT, 5, header & 7)?, None),
        0x10..=0x13 => (unpack(payload, SIX_BIT, 6, header & 3)?, None),
        0x20..=0x2f => (payload.to_vec(), Some(DOMAINS[(header & 15) as usize])),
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
