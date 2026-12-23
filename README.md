# smashat

[![crates.io](https://img.shields.io/crates/v/smashat.svg)](https://crates.io/crates/smashat)
[![docs.rs](https://docs.rs/smashat/badge.svg)](https://docs.rs/smashat)
[![license](https://img.shields.io/crates/l/smashat.svg)](#license)

Lossless compression for individual email addresses, written in Rust: a library
with no dependencies and no `unsafe` code, plus an optional
[command line tool](#command-line-tool).

General-purpose compressors need more data than a single address to pay off.
smashat uses dictionaries and code tables built for addresses, so it shrinks
them one at a time:

| Address | Bytes | Compressed |
| --- | ---: | ---: |
| `alice@gmail.com` | 15 | 4 |
| `mario.rossi@libero.it` | 21 | 9 |
| `jennifer.smith@comcast.net` | 26 | 10 |
| `info@example.com` | 16 | 9 |
| `j.smith+news@company.co.uk` | 26 | 15 |

## Installation

```sh
cargo add smashat
```

Requires Rust 1.85 or later.

## Usage

```rust
fn main() -> Result<(), smashat::DecodeError> {
    let compressed: Vec<u8> = smashat::compress("alice@gmail.com");
    assert_eq!(compressed.len(), 4);

    let address: String = smashat::decompress(&compressed)?;
    assert_eq!(address, "alice@gmail.com");
    Ok(())
}
```

`compress` accepts any string and cannot fail. It chooses the shortest of a
literal encoding, 5-bit, 6-bit and base-39 alphabets (with or without a
dictionary of common domains) and a static order-1 Huffman code. `decompress`
returns an error on malformed or unsupported data.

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
| `-f`, `--format` | `compress`, `decompress` | How compressed data is written: `hex` (default), `base52`, `base64` or `raw` |
| `-o`, `--output` | all | Layout: `text` (default), `json` or `csv` |
| `-d`, `--details` | `compress`, `decompress` | Add sizes, ratio and encoding |

```console
$ smashat-cli compress mario.rossi@libero.it
01215b692de2fd7380

$ smashat-cli decompress 01215b692de2fd7380
mario.rossi@libero.it

$ smashat-cli compress --details mario.rossi@libero.it
address:    mario.rossi@libero.it
compressed: 01215b692de2fd7380
size:       21 -> 9 bytes (42.86% of the original)
encoding:   order-1 Huffman (header 01)
```

`base52` writes letters only, which helps where digits and punctuation are not
allowed. It is specific to this tool: the bytes are read as one big-endian
number with digits `A-Z` then `a-z`, and each leading zero byte becomes `A`.
For the address above it gives `CoMUKvkZBtww`, 12 characters against 18 in
hexadecimal.

```sh
# One address per line in, one result per line out
cat addresses.txt | smashat-cli compress --format base64
# JSON Lines or CSV for other programs
cat addresses.txt | smashat-cli compress --details --output csv
# How well does your own list compress?
cat addresses.txt | smashat-cli stats
```

`--format raw` handles the bytes of a single record: `compress` writes them to
standard output and `decompress` reads them from standard input. Windows
PowerShell 5.1 alters binary data in pipes and redirections, so use `hex` or
`base64` there. The exit status is not zero if an input cannot be processed.

## Things to know

* The output is at most one byte longer than the input. Lowercase addresses at
  common providers compress best; unusual or mixed-case ones may barely shrink.
* Addresses are preserved exactly, including case and non-ASCII characters.
  They are not validated or normalized.
* The output is binary and does not record its own length. If you store several
  addresses together, keep the boundaries yourself.
* There is no checksum: damaged data can decode to a different address.
* This is **not encryption or hashing**. Anyone can recover the address, so
  treat compressed data as personal data.
* Later releases are meant to keep reading data written by earlier ones, but not
  the other way round. The bytes produced for an address may change between
  releases, so do not compare them across versions, for example as lookup keys.
* The design favours size over speed.

## Compression ratio

On 2,000 synthetic test addresses, 43,443 bytes of UTF-8 compress to 25,508
bytes: **58.72%** of the original (a **41.28% reduction**, or **1.70:1**). The
Huffman tables are not trained on these addresses. They mostly use company-like
domains, so results depend on how common the domains in your own data are.

| Header | Encoding | Count | Original bytes | Compressed bytes | Ratio |
| --- | --- | ---: | ---: | ---: | ---: |
| `00` | Literal | 0 | 0 | 0 | — |
| `01` | Order-1 Huffman | 989 | 23,088 | 12,994 | 56.28% |
| `08`–`0f` | 5-bit | 40 | 724 | 504 | 69.61% |
| `10`–`13` | 6-bit | 7 | 108 | 91 | 84.26% |
| `14` | Base-39 | 0 | 0 | 0 | — |
| `15`–`18` | Base-39 with direct TLD | 722 | 15,063 | 9,054 | 60.11% |
| `19` | Base-39 with extended TLD | 225 | 4,144 | 2,732 | 65.93% |
| `20`–`2f` | Literal with domain | 0 | 0 | 0 | — |
| `30`–`3f` | Base-39 with domain | 10 | 188 | 82 | 43.62% |
| `40`–`7f` | 6-bit with domain | 1 | 16 | 7 | 43.75% |
| `80`–`ff` | 5-bit with domain | 6 | 112 | 44 | 39.29% |

## Format

The first byte selects the encoding; remaining bytes contain the payload. This
format is specific to smashat and is not compatible with general-purpose
compression formats.

| Header | Payload |
| --- | --- |
| `00` | Literal UTF-8 |
| `01` | Order-1 Huffman bit stream (see below) |
| `08`–`0f` | 5-bit packed address; low 3 bits are character count modulo 8 |
| `10`–`13` | 6-bit packed address; low 2 bits are character count modulo 4 |
| `14` | Base-39 packed address |
| `15`–`18` | Base-39 packed address prefix; header selects `.com`, `.it`, `.org`, or `.net` |
| `19` | Extended TLD: first payload byte selects a common suffix, followed by a Base-39 packed address prefix |
| `20`–`2f` | Literal UTF-8 local part; low 4 bits select the domain |
| `30`–`3f` | Base-39 packed local part; low 4 bits select the domain |
| `40`–`7f` | 6-bit packed local part; bits 2–5 select the domain, low 2 bits are count modulo 4 |
| `80`–`ff` | 5-bit packed local part; bits 3–6 select the domain, low 3 bits are count modulo 8 |

The 5-bit and 6-bit packed characters are indices into the alphabets below,
most significant bit first; unused low bits of the final byte must be zero.

* 5-bit: `abcdefghijklmnopqrstuvwxyz@._-+'`
* 6-bit: ``abcdefghijklmnopqrstuvwxyz0123456789@._-+!#$%&'*\ /=?^`{|}~``
  (there is no space between `\` and `/`).
* Base-39: `abcdefghijklmnopqrstuvwxyz0123456789._-`; each group of three
  indices is encoded as a big-endian 16-bit base-39 value. A final group of
  two indices uses the same value plus `39^3` to mark its length; a single
  remaining index is stored as one byte.
* Base-39 address prefix (for the TLD headers): `abcdefghijklmnopqrstuvwxyz0123456789.@-`.

The direct TLD headers select `.com`, `.it`, `.org`, and `.net`. Extended TLD
header `19` selects one of these suffixes by payload index:
`.edu`, `.gov`, `.jp`, `.uk`, `.ru`, `.au`, `.cn`, `.de`, `.us`, `.fr`, `.co`,
`.cz`, `.br`, `.pl`, `.cc`, `.me`.
The same list also includes `.io`, `.nl`, `.be`, `.tv`, `.ca`, `.ch`, `.in`,
`.info`, `.biz`, `.club`, `.xyz`, `.cloud`, `.app`, `.ai`, `.pro`, `.online`,
`.dev`, `.shop`, `.site`, `.tech`.

Domain indices, in order: `@gmail.com`, `@yahoo.com`, `@hotmail.com`,
`@outlook.com`, `@icloud.com`, `@aol.com`, `@live.com`, `@msn.com`,
`@protonmail.com`, `@proton.me`, `@me.com`, `@mac.com`, `@googlemail.com`,
`@yahoo.co.uk`, `@hotmail.co.uk`, `@outlook.fr`.

## Order-1 Huffman (header `01`)

The payload is a stream of canonical Huffman codes, most significant bit first.
The code table for each symbol is chosen by the previous character, with 33
contexts: start of the address, each letter (case-insensitive), digits, `.`,
`_`, `-`, `@`, and everything else. The symbols are:

* a printable ASCII character;
* end of address;
* a mail domain, followed by its code in a table of 120 domains such as
  `@gmail.com`, `@libero.it` or `@web.de`;
* a domain ending, followed by its code in a table of 84 suffixes such as
  `.com`, `.co.uk` or `.com.br`.

The last three end the stream; the final byte is padded with zero bits.
Addresses containing other characters use one of the other encodings.

The code tables are in
[`src/tables.rs`](https://github.com/mad4j/smashat/blob/main/src/tables.rs) and
**are part of the wire format:** if they change, previously written `01` data
can no longer be decoded correctly, so a changed model needs a new header.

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
