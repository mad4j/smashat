//! Compression for individual email address strings.
//!
//! Addresses are treated as case-insensitive: [`compress`] converts them to
//! lowercase, and [`decompress`] restores that lowercase form exactly. An
//! address is encoded with static Huffman code tables, or stored as it is when
//! that is not longer, so the output is never more than one byte longer than the
//! lowercased address.
//!
//! ```
//! let compressed = smashat::compress("Mario.Rossi@libero.it");
//! assert_eq!(compressed.len(), 6); // from 21 bytes
//! assert_eq!(smashat::decompress(&compressed)?, "mario.rossi@libero.it");
//! # Ok::<(), smashat::DecodeError>(())
//! ```
//!
//! This is compression, not encryption or hashing, and addresses are not
//! validated. The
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

/// First byte of an address stored as plain UTF-8. Other values that do not
/// start a Huffman stream are reserved for future formats.
const LITERAL: u8 = 0;

/// An invalid or unsupported compressed representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError;

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid compressed email address")
    }
}

impl std::error::Error for DecodeError {}

/// Compress an address, converting it to lowercase first.
///
/// Addresses are not validated or otherwise normalized: any UTF-8 string can be
/// encoded, and [`decompress`] returns it in lowercase. The shorter of a
/// Huffman and a literal encoding is selected, so the result is at most one byte
/// longer than the lowercased address.
///
/// The result does not record its own length: keep the boundaries if you store
/// several of them together.
///
/// # Examples
///
/// ```
/// let compressed = smashat::compress("Alice@Gmail.COM");
/// assert_eq!(compressed, smashat::compress("alice@gmail.com"));
/// assert_eq!(compressed.len(), 3);
/// ```
pub fn compress(address: &str) -> Vec<u8> {
    let address = address.to_lowercase();
    let mut best = Vec::with_capacity(address.len() + 1);
    best.push(LITERAL);
    best.extend_from_slice(address.as_bytes());
    huffman::consider(&mut best, &address);
    best
}

/// Decode a representation produced by [`compress`].
///
/// # Errors
///
/// Returns [`DecodeError`] for data that is malformed or unsupported, or that
/// holds text which is not lowercase UTF-8. There is no checksum, so damaged
/// data can also decode to a different string.
///
/// # Examples
///
/// ```
/// let compressed = smashat::compress("Alice@Gmail.COM");
/// assert_eq!(smashat::decompress(&compressed)?, "alice@gmail.com");
/// assert_eq!(smashat::decompress(&[]), Err(smashat::DecodeError));
/// # Ok::<(), smashat::DecodeError>(())
/// ```
pub fn decompress(encoded: &[u8]) -> Result<String, DecodeError> {
    let address = match encoded {
        [LITERAL, text @ ..] => String::from_utf8(text.to_vec()).map_err(|_| DecodeError),
        [first, ..] if huffman::is_stream(*first) => huffman::decode(encoded),
        _ => Err(DecodeError),
    }?;
    // `compress` never stores anything else.
    let lowercase = address
        .chars()
        .all(|character| character.to_lowercase().eq([character]));
    lowercase.then_some(address).ok_or(DecodeError)
}
