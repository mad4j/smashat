# smashat

A dependency-free Rust library for lossless compression of individual email
address strings.

```rust
let compressed = smashat::compress("alice@gmail.com");
assert_eq!(smashat::decompress(&compressed).unwrap(), "alice@gmail.com");
```

`compress` chooses the shortest of a literal encoding and compact encodings
using 5-bit or 6-bit alphabets, with or without a dictionary of common email
domains. It adds at most one byte to the input. This is optimized for individual
addresses; it does not claim optimal compression for every possible input.
Addresses are not validated, normalized, or made deliverable: arbitrary UTF-8,
including case and internationalized addresses, is preserved exactly.
`decompress` returns an error on malformed or unsupported data.

## Format

The first byte selects the encoding; remaining bytes contain the payload. This
format is specific to smashat and is not compatible with general-purpose
compression formats.

| Header | Payload |
| --- | --- |
| `00` | Literal UTF-8 |
| `08`–`0f` | 5-bit packed address; low 3 bits are character count modulo 8 |
| `10`–`13` | 6-bit packed address; low 2 bits are character count modulo 4 |
| `20`–`2f` | Literal UTF-8 local part; low 4 bits select the domain |
| `40`–`7f` | 6-bit packed local part; bits 2–5 select the domain, low 2 bits are count modulo 4 |
| `80`–`ff` | 5-bit packed local part; bits 3–6 select the domain, low 3 bits are count modulo 8 |

Packed characters are indices into the alphabets below, most significant bit
first; unused low bits of the final byte must be zero.

* 5-bit: `abcdefghijklmnopqrstuvwxyz@._-+'`
* 6-bit: ``abcdefghijklmnopqrstuvwxyz0123456789@._-+!#$%&'*\ /=?^`{|}~``
  (there is no space between `\` and `/`).

Domain indices, in order: `@gmail.com`, `@yahoo.com`, `@hotmail.com`,
`@outlook.com`, `@icloud.com`, `@aol.com`, `@live.com`, `@msn.com`,
`@protonmail.com`, `@proton.me`, `@me.com`, `@mac.com`, `@googlemail.com`,
`@yahoo.co.uk`, `@hotmail.co.uk`, `@outlook.fr`.
