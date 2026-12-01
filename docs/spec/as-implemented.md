# CSON as implemented by `cson_edit`

`cson.md` is itself written as a changeset against JSON's ABNF
(RFC 4627), marking additions with `+` and replaced lines with `-`. This
file continues in the same notation, one level further: it is the
changeset from `cson.md` to what this crate actually accepts.

`cson.md` is left byte-for-byte as published, so its SHA-256 can be
checked against upstream (see `README.md` here). Nothing in this file
edits it — the point is to be able to tell the specification's words
from ours.

## Grammar

### `verbatim-string` is reachable

```abnf
  value = false / null / true / object / array / number / string
+       / verbatim-string
```

The specification defines `verbatim-string`, but no production
references it: `value` lists the seven alternatives above, and `string`
covers only the quoted forms. Read literally, a verbatim string could
therefore never appear anywhere — which contradicts the prose that
introduces them and every example that uses one. The specification does
not flag this; the addition above is our reading of what was intended.

It is added to `value` **only**, not to `string`, although the prose
calls verbatim strings "an alternative string syntax". `string` is
reachable from `name = string / bare-string`, so adding it there would
also legalise verbatim object *keys*. No example in the specification
uses one in that position, so this crate rejects it:

```
|foo = 1        # error: expected an object key
```

## Constraints

### Duplicate keys are preserved rather than refused

The specification is explicit that they are not allowed:

> Other constraints of JSON, like an unique key requirement, equally
> apply to CSON.

This crate parses `{a: 1, a: 2}` into an object with **two** entries
instead of rejecting the document.

This is deliberate, and it follows from what the crate is for. An editor
that preserves comments must not quietly throw away half of a file it
was handed: refusing the document would make it uneditable, and merging
the keys would delete one of the user's lines and its comment without
saying so. Keeping both entries leaves the choice to the caller — a
validator can report the duplication, which it could not do if the
parser had already resolved it.

The requirement is still enforced, just not by the parser:

- `Document::validate()` fails for a document with duplicates, and
  `Document::duplicate_keys()` lists them by path (`server.host`,
  `hosts[1].n`). Call either if your program needs the constraint to
  hold.
- Deserializing into a **struct** rejects duplicates already, because
  that is what `serde`'s derived implementations do: `doc.deserialize()`
  and `from_str` both fail with `duplicate field`.
- Deserializing into a **map** does **not**: a later entry overwrites an
  earlier one silently. Validate first when a map is the target.

The consequence to know for the tree API: lookups resolve the **first**
match. `Value::get`, `get_mut` and `remove` all act on it, and
`Document::merge_from` merges into it and leaves later duplicates
untouched. Writing such a document back out reproduces both entries.

## Leniency and limits

Neither of these contradicts the specification; it is silent on both.

- **A leading byte-order mark (U+FEFF) is skipped.** The specification
  says nothing about encoding or a BOM. Files saved by Windows editors
  routinely carry one, and refusing them would be unhelpful.
- **Containers may nest at most 128 levels deep.** Parsing is recursive,
  so without a bound deep input would abort the process with a stack
  overflow instead of returning an error. 128 matches `serde_json`'s
  default and is far beyond what configuration files do.

## Not a deviation

Consecutive verbatim fragments in an array are ambiguous in the grammar.
This is the one place the specification flags a problem itself — and it
also decides it:

> The parser should use the former interpretation in this case.

This crate follows that: the fragments become one merged string. A comma
or a blank line between them gives two values instead. See
`docs/USAGE.md` for what that looks like in practice.
