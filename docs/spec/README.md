# The CSON specification, vendored

`cson.md` here is a byte-for-byte copy of the CSON specification by
Kang Seonghoon (lifthrasiir), the document this crate implements.

| | |
|---|---|
| Source | <https://github.com/lifthrasiir/cson> (its `README.md`) |
| Pinned commit | `83163ad2e24aec94a8978acad1f34b71c932b75a` (2021-07-01) |
| SHA-256 of `cson.md` | `aca594048d6b26f2edea1bdc8b98592700967ba9a205b9a1cc7b457dd70cbf4a` |
| Retrieved | 2026-12-01 |

It is unmodified, so that hash can be checked against upstream; the
provenance lives in this file rather than as a header inside it for
exactly that reason.

## Why a copy at all

The author reserves the right to change the specification without
notice, so this crate is written and tested against *this* text rather
than against whatever is live. A vendored copy makes the target
explicit: if upstream moves, the difference is a visible diff against
this file instead of a silent change in what "correct" means.

The specification is dedicated to the public domain — "The
specification of CSON is dedicated to the public domain." — so copying
it here carries no conditions.

## Where the implementation deviates

Two places, both forced by the text itself and both covered by tests:

- **`verbatim-string` is unreachable in the grammar.** The specification
  defines the production but never references it from `value` or
  `string`. Taken literally, verbatim strings could not appear anywhere,
  which contradicts the introduction and the examples that use them.
  This crate treats `verbatim-string` as an additional alternative of
  `value`.
- **The grammar is ambiguous for consecutive verbatim fragments in an
  array**, which the specification says itself. Two fragments on
  adjacent lines read either as one multi-line string or as two values
  separated by a newline. This crate takes the first reading, as the
  specification prescribes; a comma or a blank line gives you two.

See `docs/ARCHITECTURE.md` for how the parser is built around this.
