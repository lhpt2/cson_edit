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

Two places. Note the difference between them: the specification flags
the second itself, and says nothing at all about the first.

- **`verbatim-string` is unreachable in the grammar, and the
  specification does not mention it.** The production is defined, but
  nothing references it: `value` is `false / null / true / object /
  array / number / string`, and `string` covers only the quoted forms.
  Read literally, a verbatim string could never appear anywhere — which
  contradicts the prose introducing them and every example that uses
  one. This is our reading, not a documented caveat.

  Which production to attach it to is a real choice, because the prose
  calls it "an alternative string syntax". Attaching it to `string`
  would also have legalised verbatim *keys*, since `name = string /
  bare-string` — and no example in the specification uses one there.
  This crate therefore treats `verbatim-string` as an additional
  alternative of `value` only, and rejects `|foo = 1`.

- **Consecutive verbatim fragments in an array are ambiguous**, and here
  the specification says so and decides:

  > Please note that this grammar itself is ambiguous about the sequence
  > of nonterminals `verbatim-fragment`, `newline`, `ws` and
  > `verbatim-fragment` in the array context (i.e. `array-items`), which
  > can be interpreted as a single `verbatim-string` or a
  > `verbatim-string` followed by `value-separator` and another
  > `verbatim-string`. The parser should use the former interpretation
  > in this case.

  This crate follows that: one merged string. A comma or a blank line
  between the fragments gives you two values.

See `docs/ARCHITECTURE.md` for how the parser is built around this.
