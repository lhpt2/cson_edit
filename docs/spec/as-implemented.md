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

This concerns only the *key* position. The same characters are perfectly
valid as string *content*: `a: |foo = 1` is the key `a` with the value
`"foo = 1"`, and a line starting with `|` right after a verbatim value
continues that value instead of starting a new entry.

## Constraints

### Duplicate keys: enforced, with a door

The specification is explicit that they are not allowed:

> Other constraints of JSON, like an unique key requirement, equally
> apply to CSON.

`parse` applies it: a document with a repeated object key is refused,
with the key named by path. So the default behaviour conforms, and this
is **not** a deviation.

What is worth recording is the door next to it. `parse_lenient` waives
the rule and returns the duplicates it found alongside the document.
That exists because an editor that cannot *open* a broken file cannot
help fix it either, and refusing to load is a poor answer when the
caller's intent is repair. Waiving the rule silently would be the real
problem, so the duplicates come back as a value rather than being left
to be discovered.

`Value::insert` likewise appends without checking, since a tree being
built up mid-edit is allowed to be temporarily invalid;
`Document::validate` and `Document::duplicate_keys` are how you ask
whether it still is.

For such a document, one rule covers every path that produces a value:
**the last entry for a key wins** (as in `serde_json` and most JSON
implementations). `Value::get`, `get_mut` and `remove`
act on it, `Document::merge_from` merges into it and leaves earlier
duplicates untouched, and deserializing into a *map* takes it too.
Writing the document back out still reproduces both entries, comment
included -- nothing is dropped from the tree itself.

The one exception is deliberate: deserializing into a **struct** fails
with `duplicate field` rather than picking. A struct names its fields,
so a repeated one is unambiguously a mistake and worth an error; a map
is a bag of whatever the document holds. Note that no path can *warn* --
`serde` lets a deserializer yield a value or fail, nothing in between --
which is why `parse_lenient` hands the duplicates back at the door.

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
