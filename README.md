<p align="center">
  <img src="smashat.png" alt="smashat logo: an envelope squeezed in a press" width="200">
</p>

# smashat

[![crates.io](https://img.shields.io/crates/v/smashat.svg)](https://crates.io/crates/smashat)
[![docs.rs](https://docs.rs/smashat/badge.svg)](https://docs.rs/smashat)
[![license](https://img.shields.io/crates/l/smashat.svg)](#license)

Compression for individual email addresses, written in Rust: a library with no
dependencies and no `unsafe` code, plus an optional
[command line tool](#command-line-tool).

Addresses are treated as case-insensitive: they are converted to lowercase
before being compressed, and decompression returns the lowercase form.

General-purpose compressors need more data than a single address to pay off.
smashat uses dictionaries and code tables built for addresses, so it shrinks
them one at a time:

| Address | Bytes | Compressed |
| --- | ---: | ---: |
| `alice@gmail.com` | 15 | 3 |
| `mario.rossi@libero.it` | 21 | 6 |
| `jennifer.smith@comcast.net` | 26 | 7 |
| `info@example.com` | 16 | 6 |
| `j.smith+news@company.co.uk` | 26 | 12 |

## Installation

```sh
cargo add smashat
```

Requires Rust 1.85 or later.

## Usage

```rust
fn main() -> Result<(), smashat::DecodeError> {
    let compressed: Vec<u8> = smashat::compress("Alice@Gmail.COM");
    assert_eq!(compressed.len(), 3);

    let address: String = smashat::decompress(&compressed)?;
    assert_eq!(address, "alice@gmail.com");
    Ok(())
}
```

`compress` accepts any string and cannot fail. It encodes the lowercased address
with static Huffman code tables, or stores it as it is when that is not longer.
`decompress` returns an error on malformed or unsupported data.

## Command line tool

`smashat-cli` is built only when the `cli` feature is selected, so the library
does not pull in its dependencies:

```sh
cargo install smashat --features cli
```

| Command | Purpose |
| --- | --- |
| `compress [ADDRESS]...` | Compress addresses |
| `decompress [DATA]...` | Restore addresses from compressed data |
| `stats [ADDRESS]...` | Summarize a list of addresses by encoding |

Without arguments, each command reads one value per line from standard input,
skipping empty lines.

| Option | Commands | Values |
| --- | --- | --- |
| `-f`, `--format` | `compress`, `decompress` | How compressed data is written: `hex` (default), `base58`, `base62`, `base64url`, `base85` or `raw` |
| `-o`, `--output` | all | Layout: `text` (default), `json` or `csv` |
| `-d`, `--details` | `compress`, `decompress` | Add sizes, ratio and encoding |

```console
$ smashat-cli compress Mario.Rossi@libero.it
92742caa6b9c

$ smashat-cli decompress 92742caa6b9c
mario.rossi@libero.it

$ smashat-cli compress --details mario.rossi@libero.it
address:    mario.rossi@libero.it
compressed: 92742caa6b9c
size:       21 -> 6 bytes (28.57% of the original)
encoding:   context Huffman
```

### Data formats

The same `--format` is used to write data with `compress` and to read it with
`decompress`. For `mario.rossi@libero.it`, 6 compressed bytes:

| Format | Alphabet | Example | Characters |
| --- | --- | --- | ---: |
| `hex` | `0-9 a-f` | `92742caa6b9c` | 12 |
| `base58` | Bitcoin: digits and letters without `0 O I l` | `2FvvaBo63` | 9 |
| `base62` | `0-9 A-Z a-z` | `jiyu0Zu0` | 8 |
| `base64url` | `A-Z a-z 0-9 - _`, no padding | `knQsqmuc` | 8 |
| `base85` | RFC 1924: digits, letters and punctuation | <code>l5{MpYn%</code> | 8 |
| `raw` | The bytes themselves | | 6 |

* `base58` and `base62` treat the data as one big-endian number; each leading
  zero byte is written as the first character of the alphabet.
* `base64url` follows RFC 4648 and can be used in URLs and file names. Padding
  is accepted when reading.
* `base85` is the shortest text for longer values and matches Git and Python's
  `base64.b85encode`. Quote it in shells.
* `base64url` and `base85` text can start with `-`. Put `--` before such a value,
  as in `smashat-cli decompress -f base85 -- <DATA>`, or pass it on standard
  input.
* `raw` handles a single record: `compress` writes the bytes to standard output
  and `decompress` reads them from standard input. Windows PowerShell 5.1 alters
  binary data in pipes and redirections, so use a text format there.

```sh
# One address per line in, one result per line out
cat addresses.txt | smashat-cli compress --format base64url
# JSON Lines or CSV for other programs
cat addresses.txt | smashat-cli compress --details --output csv
# How well does your own list compress?
cat addresses.txt | smashat-cli stats
```

The exit status is not zero if an input cannot be processed.

## Things to know

* Case is not preserved. Domain names are case-insensitive, but the standard
  allows a server to distinguish case in the part before the `@`; almost none
  do. If yours does, do not use this library.
* Apart from lowercasing, addresses are not validated or normalized.
  Non-ASCII characters are kept.
* The output is at most one byte longer than the lowercased address. Addresses
  at common providers compress best.
* The output is binary and does not record its own length. If you store several
  addresses together, keep the boundaries yourself.
* There is no checksum: damaged data can decode to a different address.
* This is **not encryption or hashing**. Anyone can recover the address, so
  treat compressed data as personal data.
* Later releases are meant to keep reading data written by earlier ones, but not
  the other way round. The bytes produced for an address may change between
  releases, so do not compare them across versions, for example as lookup keys.
* The design favours size over speed, and the code tables add about 100 KB to a
  program.

## Compression ratio

On 2,000 synthetic test addresses, 43,443 bytes of UTF-8 compress to 22,803
bytes: **52.49%** of the original (a **47.51% reduction**, or **1.91:1**). The
Huffman tables are not trained on these addresses. They mostly use company-like
domains, so results depend on how common the domains in your own data are.

| Encoding | Count | Original bytes | Compressed bytes | Ratio |
| --- | ---: | ---: | ---: | ---: |
| Context Huffman | 1,936 | 42,264 | 22,118 | 52.33% |
| Flat Huffman | 64 | 1,179 | 685 | 58.10% |
| Literal | 0 | 0 | 0 | — |

## Format

This format is specific to smashat and is not compatible with general-purpose
compression formats. The first bits of the first byte select the encoding:

| First byte | Encoding |
| --- | --- |
| `00` | Literal: the following bytes are the lowercase address in UTF-8 |
| `01`–`3f` | Reserved for future formats |
| `40`–`7f` | Flat Huffman stream, starting after the two bits `01` |
| `80`–`ff` | Context Huffman stream, starting after the bit `1` |

`compress` uses a Huffman stream only if it is shorter than the literal.

### Huffman streams

A stream is a sequence of canonical Huffman codes, most significant bit first.
The symbols are:

* a printable ASCII character other than an uppercase letter;
* any other character, as an escape code followed by its UTF-8 bytes;
* end of address;
* a mail domain, followed by its code in a table of 120 domains such as
  `@gmail.com`, `@libero.it` or `@web.de`;
* a domain ending, followed by its code in a table of 84 suffixes such as
  `.com`, `.co.uk` or `.com.br`.

The last three end the stream; the final byte is padded with zero bits.

The two variants differ in the code table used for characters and for the three
ending symbols:

* **context**: the table depends on the two previous characters (each letter,
  digits, `.`, `_`, `-`, `@` and everything else) and on whether an `@` has
  already appeared;
* **flat**: a single table where all letters and digits cost about the same, for
  random-looking addresses.

The code tables are in
[`src/tables.rs`](https://github.com/mad4j/smashat/blob/main/src/tables.rs) and
**are part of the wire format:** if they change, previously written data can no
longer be decoded correctly, so a changed model needs a new first byte.

## Development

```sh
# Library and command line tool
cargo test --locked --all-features
# Print the compression ratio table above
cargo test --locked --test mock_data_reference -- --nocapture
# Run the command line tool from the source tree
cargo run --features cli -- --help
# Rebuild src/tables.rs (needs Python 3 and network access)
python tools/generate_huffman_tables.py
```

## License

Licensed under either of

* [Apache License, Version 2.0](https://github.com/mad4j/smashat/blob/main/LICENSE-APACHE)
* [MIT license](https://github.com/mad4j/smashat/blob/main/LICENSE-MIT)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
