# smashat

A dependency-free Rust library for lossless compression of individual email
address strings.

```rust
let compressed = smashat::compress("alice@gmail.com");
assert_eq!(smashat::decompress(&compressed).unwrap(), "alice@gmail.com");
```

`compress` chooses the shortest of a literal encoding, compact encodings using
5-bit, 6-bit, or base-39 alphabets, with or without a dictionary of common email
domains, and a static order-1 Huffman encoding. It adds at most one byte to the
input. This is optimized for individual addresses; it does not claim optimal
compression for every possible input.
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
representations occupy 25,508 bytes. The aggregate compressed/original ratio is
**58.72%** (a **41.28% reduction**, or **1.70:1** original/compressed). The
Huffman tables are not trained on these files.

| Header | Encoding | Count | Original bytes | Compressed bytes | Ratio |
| --- | --- | ---: | ---: | ---: | ---: |
| `00` | Literal | 0 | 0 | 0 | 0.00% |
| `01` | Order-1 Huffman | 989 | 23,088 | 12,994 | 56.28% |
| `08`-`0f` | 5-bit | 40 | 724 | 504 | 69.61% |
| `10`-`13` | 6-bit | 7 | 108 | 91 | 84.26% |
| `14` | Base-39 | 0 | 0 | 0 | 0.00% |
| `15`-`18` | Base-39 with direct TLD | 722 | 15,063 | 9,054 | 60.11% |
| `19` | Base-39 with extended TLD | 225 | 4,144 | 2,732 | 65.93% |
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
| `01` | Order-1 Huffman bit stream (see below) |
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

### Tables and sources

[`src/tables.rs`](src/tables.rs) is generated by
`python tools/generate_huffman_tables.py`, which needs network access on its
first run. **The tables are part of the wire format:** after they change,
previously written `01` data can no longer be decoded correctly. A changed
model therefore needs a new header.

* Mail domains and their weights are in
  [`tools/email_domains.csv`](tools/email_domains.csv): the public mailbox
  providers of the [GMass top 100](https://assets.gmass.co/domains) (sending
  volume) and the
  [My-Addr top 100](https://email-verify.my-addr.com/list-of-most-popular-email-domains.php)
  (share of live addresses, June 2016), both read in December 2026, plus the 16
  domains listed above. Company, school and government domains are left out.
* Character statistics come from 400,000 synthetic addresses built from US
  surname and first-name frequencies published by
  [FiveThirtyEight](https://github.com/fivethirtyeight/data/tree/master/most-common-name)
  and [hadley/data-baby-names](https://github.com/hadley/data-baby-names),
  [international names](https://github.com/sigpwned/popular-names-by-country-dataset),
  and website domains from the [Tranco list `WNLP9`](https://tranco-list.eu/list/WNLP9).
  The mix of address patterns and the 75% share of mailbox providers are
  assumptions, not measurements.
