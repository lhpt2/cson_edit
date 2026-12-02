# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this crate
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-02

First release.

CSON here is [Kang Seonghoon's Cursive Script Object
Notation](https://github.com/lifthrasiir/cson), a strict superset of JSON
— not CoffeeScript Object Notation, which shares the abbreviation and the
`.cson` extension.

### Added

- **Comment-preserving parse/edit/write cycle.** `parse` builds a
  `Document` that keeps `#` comments and blank lines in trivia slots, so
  a configuration file can be changed programmatically and written back
  with its commentary intact. Writing is not byte-identical to the input
  by design; the guarantee is idempotence from the first write onward
  (see the four round-trip invariants in `docs/ARCHITECTURE.md`).
- **Full CSON syntax**: `#` comments, `:` and `=` separators, bare and
  single- or double-quoted keys, optional commas and trailing commas,
  `|`-verbatim multiline strings, and a brace-less top-level object.
- **`Style`**, detected first-match from the source and applied
  uniformly on write: separator, quote character, key style, commas,
  trailing comma, indentation, verbatim strings. Readable via
  `Document::style`, overridable via `set_style`.
- **Tree editing**: `Value::get`/`get_mut`/`insert`/`remove` by key and
  `get_index`/`get_index_mut`/`push`/`remove_index` by position.
  `remove`/`remove_index` migrate the removed node's comments onto
  whatever takes its place rather than dropping them.
- **`Document::set_bare_root`** to write a document with or without its
  outer braces; rejects a non-object root, which CSON does not allow
  brace-less.
- **serde integration**: `Document::deserialize` reads a parsed document
  into a typed value while the document keeps its comments, and
  `Document::from_serialize`/`to_node` build a fresh tree from a typed
  value.
- **`Document::merge_from`** writes a typed value back into an existing
  document, rewriting only what actually changed. Numbers compare
  numerically rather than textually, so a file's `1.50` is not churned
  into `1.5`; unchanged values keep their exact source text and their
  comments.
- **`Document::into_owned`** (and the same on `Node`, `Value`, `Entry`,
  `CsonStr`, `Number`) detaches a document from the text it was parsed
  from, yielding a `Document<'static>` that can be stored and shared —
  what a reload loop needs.
- **Conventional serde-format API**: `from_str`/`to_string`,
  `from_slice`/`to_vec`, and, behind the default `std` feature,
  `from_reader`/`to_writer`. These discard comments by design.
- **Scalar accessors**: `Value::as_str`/`as_bool`/`as_i64`/`as_u64`/
  `as_f64`/`as_array`/`as_object`/`is_null` and `Number::as_i64`/
  `as_u64`/`as_f64`, so reading a value does not require matching the
  variant by hand.
- **`no_std` support** via `default-features = false` plus the `alloc`
  feature. `serde` is the only dependency.
- Nesting is bounded at 128 levels, so deeply nested input is refused
  with an error instead of overflowing the stack.
- **Unique object keys are enforced.** `parse` refuses a document with a
  repeated key, naming it by path, as CSON's inheritance of JSON's
  unique-key requirement demands. **`parse_lenient`** waives the rule
  and returns the duplicates alongside the document, so a broken file
  can still be opened and repaired without the problem being swallowed.
  **`Document::validate`** and **`Document::duplicate_keys`** ask the
  same question of a document already in hand -- one parsed leniently,
  or a tree built up through `Value::insert`, which appends without
  checking. Where a duplicate does exist, every path that produces a
  value takes the **last** entry for that key, as `serde_json` and most JSON
  implementations do -- tree lookups,
  `merge_from`, and deserializing into a map alike -- while
  deserializing into a struct fails with `duplicate field`.
- Eight runnable examples, a task-oriented guide in `docs/USAGE.md`, and
  a design document in `docs/ARCHITECTURE.md`.

### Notes

- Integers are compared exactly rather than through `f64`, so
  `merge_from` does not miss a change to a value beyond a 53-bit
  mantissa.
- The fallible editing methods (`Value::insert`/`push`,
  `Node::set_prefix`, `Document::set_bare_root`) return `ParseError`
  like everything else in the crate, so they compose with `?`.
  `ParseError`'s fields are private, with `message`/`line`/`column`
  accessors.
- Minimum supported Rust version is 1.71, verified against that
  toolchain. Developing the crate needs a newer one: the test suite pulls
  in `notify` as a dev-dependency for the hot-reload example, and that
  chain requires 1.75.
- `src/de.rs` and `src/ser.rs` are derived from `serde_json` and
  modified; see the "Provenance" section in each. This crate carries
  serde_json's MIT OR Apache-2.0 terms accordingly.

[Unreleased]: https://github.com/lhpt2/cson_edit/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/lhpt2/cson_edit/releases/tag/v0.1.0
