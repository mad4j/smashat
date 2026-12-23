# Changelog

This project follows [Semantic Versioning](https://semver.org/).

## 0.1.0

First release.

* `compress` and `decompress` for individual email address strings, which are
  treated as case-insensitive and stored in lowercase.
* Literal encoding and two static Huffman codes (context and flat), with
  dictionaries of common mail domains and domain endings.
* `smashat-cli`, an optional command line tool enabled by the `cli` feature.
