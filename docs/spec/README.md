# The CSON specification, vendored

`cson.md` here is a byte-for-byte copy of the CSON specification by
Kang Seonghoon (lifthrasiir), the document this crate implements.
`as-implemented.md` beside it records, as a changeset, the few places
where this crate's grammar differs — so the specification itself can
stay unmodified and verifiable.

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

The author says so himself, in the specification's own introduction:

> While the core principle of CSON is set in stone, please note that
> this is not the final specification and details may change without a
> notice.

So this crate is written and tested against *this* text rather than
against whatever is live. A vendored copy makes the target explicit: if
upstream moves, the difference is a visible diff against this file
instead of a silent change in what "correct" means.

The specification is dedicated to the public domain — "The
specification of CSON is dedicated to the public domain." — so copying
it here carries no conditions.

## Where the implementation deviates

[`as-implemented.md`](as-implemented.md) spells this out as a changeset
against `cson.md`, in the same `+`/`-` notation the specification uses
against RFC 4627. In short: one grammar addition (`verbatim-string`
becomes reachable from `value`) and two points the specification is
silent on (a leading BOM is skipped, nesting is bounded at 128). It also
records two things that are *not* deviations but are easy to mistake for
them: the unique-key requirement, which `parse` enforces and
`parse_lenient` explicitly waives, and the one ambiguity the
specification flags and resolves itself.

See `docs/ARCHITECTURE.md` for how the parser is built around this.
