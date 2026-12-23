# smashat

A dependency-free Rust library for lossless compression of individual email
address strings.

```rust
let compressed = smashat::compress("alice@gmail.com");
assert_eq!(smashat::decompress(&compressed).unwrap(), "alice@gmail.com");
```

`compress` chooses the shortest of a literal encoding and compact encodings
using 5-bit, 6-bit, or base-39 alphabets, with or without a dictionary of common
email domains. It adds at most one byte to the input. This is optimized for
individual addresses; it does not claim optimal compression for every possible
input.
Addresses are not validated, normalized, or made deliverable: arbitrary UTF-8,
including case and internationalized addresses, is preserved exactly.
`decompress` returns an error on malformed or unsupported data.

## Tests

Run the complete test suite with `cargo test --locked`. The reference test
uses the 2,000 committed email addresses in `tests/data/MOCK_DATA_1.csv` and
`tests/data/MOCK_DATA_2.csv`, checks exact compression/decompression round
trips, and verifies that each encoded result is at most one byte longer than
the original. The test case datasets were generated with
[Mockaroo](https://www.mockaroo.com/).

### MOCK_DATA results

The results below are generated from `tests/data/MOCK_DATA_1.csv` and
`tests/data/MOCK_DATA_2.csv`. Reproduce the byte totals and selected-encoding
counts with:

```sh
cargo test --locked --test mock_data_reference -- --nocapture
```

The 2,000 UTF-8 addresses occupy 43,443 bytes; their compressed
representations occupy 27,234 bytes. The aggregate compressed/original ratio is
**62.69%** (a **37.31% reduction**, or **1.59:1** original/compressed).

| Header | Encoding | Count | Original bytes | Compressed bytes | Ratio |
| --- | --- | ---: | ---: | ---: | ---: |
| `00` | Literal | 0 | 0 | 0 | 0.00% |
| `08`-`0f` | 5-bit | 170 | 3,595 | 2,474 | 68.82% |
| `10`-`13` | 6-bit | 24 | 445 | 369 | 82.92% |
| `14` | Base-39 | 0 | 0 | 0 | 0.00% |
| `15`-`18` | Base-39 with direct TLD | 1,347 | 30,314 | 18,417 | 60.75% |
| `19` | Base-39 with extended TLD | 442 | 8,773 | 5,841 | 66.58% |
| `20`-`2f` | Literal with domain | 0 | 0 | 0 | 0.00% |
| `30`-`3f` | Base-39 with domain | 10 | 188 | 82 | 43.62% |
| `40`-`7f` | 6-bit with domain | 1 | 16 | 7 | 43.75% |
| `80`-`ff` | 5-bit with domain | 6 | 112 | 44 | 39.29% |

## Format

The first byte selects the encoding; remaining bytes contain the payload. This
format is specific to smashat and is not compatible with general-purpose
compression formats.

| Header | Payload |
| --- | --- |
| `00` | Literal UTF-8 |
| `08`–`0f` | 5-bit packed address; low 3 bits are character count modulo 8 |
| `10`–`13` | 6-bit packed address; low 2 bits are character count modulo 4 |
| `14` | Base-39 packed address |
| `15`-`18` | Base-39 packed address prefix; header selects `.com`, `.it`, `.org`, or `.net` |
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
