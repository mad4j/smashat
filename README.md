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

Run the complete test suite with `cargo test --locked`. The Faker reference
test generates 2,000 email addresses using a fixed seed, checks exact
compression/decompression round trips, and verifies that the encoded result
is at most one byte longer than the original. Faker and its random number
generator are development-only dependencies. `tests/data/varied_addresses.tsv`
is a committed, deterministic corpus of 36 varied strings for manual review and
coverage of every encoding; run it with
`cargo test --locked --test varied_sample -- --nocapture`.

### Faker reference results

With the versions in `Cargo.lock` and seed `0x5a45_4d41_5348`, the test
generates 1,000 `SafeEmail` and 1,000 `FreeEmail` addresses. Their combined
UTF-8 size is 41,146 bytes; the compressed size, including one header byte per
address, is 19,916 bytes. The aggregate compressed/original ratio is **48.40%**
(a **51.60% reduction**, or **2.07:1** original/compressed).

The Faker totals above are a separate synthetic reference. The following
percentages are measured on the committed varied corpus: compressed UTF-8 bytes
divided by original UTF-8 bytes for rows selecting each encoding. Lower values
mean smaller output; values above 100% indicate that the header costs more than
the space saved. Header IDs correspond to the ranges in the format table.

| Header ID | Selected encoding | Sample strings | Compressed size (%) |
| --- | --- | ---: | ---: |
| `00` | Literal | 4 | 105.33% |
| `08`–`0f` | 5-bit | 4 | 70.37% |
| `10`–`13` | 6-bit | 4 | 79.57% |
| `14` | Base-39 | 4 | 70.27% |
| `15`–`18` | Base-39 with TLD suffix | 4 | 60.53% |
| `20`–`2f` | Literal with domain | 4 | 45.71% |
| `30`–`3f` | Base-39 with domain | 4 | 35.00% |
| `40`–`7f` | 6-bit with domain | 4 | 48.51% |
| `80`–`ff` | 5-bit with domain | 4 | 40.86% |

These results describe the committed sample only, not compression ratios for
all email addresses. Counts are based on the selected header, not all
applicable encodings; equal-length candidates retain the first encoding
considered.
Reproduce the Faker reference byte totals and selected-encoding counts with:

```sh
cargo test --locked --test faker_reference -- --nocapture
```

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
| `15`–`18` | Base-39 packed address prefix; header selects `.com`, `.it`, `.org`, or `.net` |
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

Domain indices, in order: `@gmail.com`, `@yahoo.com`, `@hotmail.com`,
`@outlook.com`, `@icloud.com`, `@aol.com`, `@live.com`, `@msn.com`,
`@protonmail.com`, `@proton.me`, `@me.com`, `@mac.com`, `@googlemail.com`,
`@yahoo.co.uk`, `@hotmail.co.uk`, `@outlook.fr`.
