# cson_edit: design notes

How the crate works inside, and why it is built the way it is. For using
it, see `README.md` and the task-oriented `docs/USAGE.md`; this document
is for changing it.

The format being implemented is pinned in [`spec/`](spec/): the exact
specification text, plus which commit it came from and the two places
where the grammar forced a judgement call.


## Module layout

```
src/
  lib.rs         data model (Document, Node, Value, Entry, Number,
                 CsonStr), ParseError, the public parse() entry point,
                 Display/to_cson_string(), Document::deserialize/
                 from_serialize/merge_from
  lexer.rs      text -> flat token/trivia stream
  trivia.rs     the comment line-anchor reattachment pass
  parser.rs     recursive descent: token/trivia stream -> Document tree,
                latching Style along the way
  style.rs      the Style struct and its first-match setters/getters
  writer.rs     Document + Style -> text
  de.rs         Schicht 2: impl serde::Deserializer for &Node
  ser.rs        Schicht 3: impl serde::Serializer with Ok = Node
  merge.rs      Document::merge_from: diff a fresh Serialize'd tree
                against an existing, comment-carrying one
  tests.rs      Schicht 1 round-trip invariant tests (#[cfg(test)])
  serde_tests.rs Schicht 2/3 tests (#[cfg(test)])
```


## Pipeline

1. **`lexer::lex`** turns the source into a flat, ordered `Vec<Item>` of
   real tokens (braces, brackets, `:`/`=`, `,`, strings, numbers, bare
   words, verbatim fragments) interleaved with two trivia kinds,
   `Comment` and `Newline`. Plain whitespace is consumed and never
   represented at all — the writer regenerates every bit of indentation
   from `Style`, so keeping the original bytes would be pointless. CR, LF
   and CRLF all collapse to one `Newline` item. A verbatim fragment
   (`|...` to end of line) is lexed as a single token specifically so `#`
   inside it is never mistaken for a comment start.

2. **`trivia::resolve`** runs a line-anchor algorithm over that stream
   once, before the parser sees anything: a comment that isn't the first
   thing on its line gets moved into the trivia slot of whatever token
   *is* first on that line; a line that starts with a closing bracket
   inherits the anchor of the line its matching opener was on. The
   output is one `String` per real token (plus one for the file's
   trailing suffix) — by construction, whatever the parser attaches as a
   node's `prefix` is already exactly the trivia that belongs there.

3. **`parser::parse_document`** is recursive descent over the array of
   real tokens, looking up each token's pre-resolved prefix by index
   (byte offsets no longer matter once trivia is resolved). Along the way
   it:
   - handles the bare-root case (`ws object-items`, object only, never
     array) and empty input (treated as an empty bare object, with
     any comments landing in `Document::suffix`),
   - accepts both `:`/`=` and both quoting styles for values, `'`/`"`
     for keys, plus bare keys,
   - accepts a bare newline as a value-separator wherever a comma would
     also be valid, and trailing commas before `]`/`}`,
   - merges consecutive verbatim fragments into one string (joined with
     `\n`), *unless* they're separated by a blank line or an explicit
     comma — this is CSON's documented merge-vs-split ambiguity for
     adjacent verbatim fragments, resolved in the spec's favor (merge by
     default),
   - rejects a bare word as a *value* (only `true`/`false`/`null` are
     valid bare-word values; anything else bare is a syntax error there,
     since `bare-string` is a key-only grammar production),
   - latches `Style` fields the first time each corresponding construct
     is seen (see below).

4. **`writer::write_document`** renders the tree back to text using only
   `Style` for every structural decision (separator, quoting, commas,
   indentation, verbatim-or-not) — never anything read back off a node.
   `Node::prefix` content is re-indented per line (`.lines()`, trim, then
   re-indent) rather than reused verbatim, so `Style`'s indentation always
   wins even where the source was inconsistent.

## `Style`

First-match, `Option`-per-field: `separator`, `value_quote`, `key_style`,
`commas`, `trailing_comma` are all set from the first time the parser
observes the corresponding construct and never touched again. `indent`
and `verbatim_strings` are *not* first-match-settable at all (both are
unreliable to detect reliably from a single occurrence) — they only ever
come from `Style::default()` (2-space indent, no verbatim) unless a
caller sets them explicitly via `Document::set_style`.

A single-fragment verbatim string (`a = |hello`, no continuation, no
literal `\n` in its value) deliberately does **not** latch
`verbatim_strings = true`: writing it back as a plain quoted string is
equally valid, and if it did latch, the invariant-4 style-fixpoint test
below would fail for that input (see the test file's comment on this — it
documents a case that used to fail before this rule was added).

## The four round-trip invariants

`tests.rs`'s `assert_invariants` checks, for each fixture:

1. **Fixpoint from the first run on**: `write(parse(s))` need not equal
   `s`, but `write(parse(write(parse(s))))` must equal `write(parse(s))`.
2. **Comments preserved as a set**: the first run may relocate a comment
   (per the line-anchor rule), but no comment may be gained or lost.
3. **Values unchanged**: parsing the output yields the same value tree
   shape/content as parsing the original.
4. **Style fixpoint**: re-parsing the output must detect the same style
   the writer used to produce it — compared via `Style`'s *effective*
   getters (`separator()`, `value_quote()`, …, which apply the default
   when a field is `None`), not raw `Option` equality. A dimension the
   original source never exercised legitimately becomes an observed
   `Some(default)` the moment the writer has to render *something* for
   it; that's the first observation of that dimension, not drift.

44 tests currently exercise this and the Schicht 2/3 layer: comment
placement (before/after values, at EOF, inside empty containers, blank
lines between comment paragraphs), the line-anchor rule specifically
(trailing comments, closer-line comments, multiple closers on one line),
all the syntax variants (mixed `'`/`"`, mixed `:`/`=`, bare keys, bare
root, comma omission across a newline *and* across a comment, trailing
commas), verbatim strings (single fragment, merged fragments, comment
between fragments, comma/blank-line breaking the merge, `#` inside a
fragment not being a comment), the miscellaneous ones (CRLF/LF mixed,
BOM, numbers beyond 2^53, `A` == `"A"`), and typed access (structs,
nested structs, `Vec`, `Option`, externally-tagged enums, `BTreeMap`, the
full `struct -> Document -> text -> Document -> struct` round trip).

## Independence: no `serde_json` dependency

This crate's string- and number-scanning are entirely self-contained
(`lexer.rs`'s `lex_string`/`unescape` and `lex_number`), not shared with
the sibling `serde_json` fork's internals. That's a deliberate trade-off
from the extraction: while this lived as a module inside that fork, its
double-quoted-string decoding briefly reused that crate's private
`Read`/`StrRead` machinery (its exact escape/surrogate-pair handling) —
but that access disappears the moment this becomes an independently
depended-on crate, the same way `toml_edit` doesn't reach into
`serde_json` for anything. Both quote styles (`"..."` and `'...'`) now
share one hand-written scanner instead. The apostrophe-only escape
decoder and the raw-text-preserving number scanner were *already*
self-contained forks even before the extraction (for reasons specific to
each, worth reading in `lexer.rs`'s doc comments if you're touching
either) — the double-quoted path is the one thing that changed shape here.

## Schicht 2 and 3

`de.rs` and `ser.rs` mirror the shape of `serde_json::value`'s own
`impl<'de> Deserializer<'de> for &'de Value` / `Serializer { type Ok =
Value }` (same method bodies, same helper-struct shapes —
`SeqRefDeserializer`/`MapRefDeserializer`/`EnumRefDeserializer`/
`MapKeyDeserializer`/`MapKeySerializer`), adapted to this crate's
`Node`/`Value`/`Entry` types. `ParseError` implements both
`serde::de::Error` and `serde::ser::Error` (both just `fn custom`) to
serve as both layers' `Error` type. Numbers are formatted via
`ToString`/parsed via `FromStr` rather than a dedicated
performance-oriented formatter (no `itoa`/`zmij` dependency, unlike the
sibling `serde_json` fork) — Rust's own float `Display` is already
shortest-round-trip, so nothing is lost, just a bit of raw throughput on
very large documents.

Two entry points, added on `Document`:

```rust,ignore
// Schicht 2: read a parsed (and possibly hand-edited) document into a
// typed value, without going through any intermediate loosely-typed
// value.
let doc = cson_edit::parse(&text)?;
let cfg: Config = doc.deserialize()?;

// Schicht 3: the reverse -- build a fresh Document straight from a
// typed value (default Style, no comments -- there's no source to take
// either from).
let doc = cson_edit::Document::from_serialize(&cfg)?;
let text = doc.to_cson_string();
```

`cson_edit::to_node::<T>(&value)` is also public, for producing a bare
`Node<'static>` (e.g. to build one field's replacement value by hand
rather than a whole document).

On top of those two, the crate root has the conventional free functions
a serde data-format crate is expected to expose (see "Quick start" in
`README.md`): `from_str`/`to_string` (`alloc` only), `from_slice`/`to_vec`
(bytes), and, behind the default `std` feature, `from_reader`/
`to_writer` (`io::Read`/`Write`). All six are thin wrappers around
`parse`/`Document::deserialize`/`Document::from_serialize`/
`to_cson_string` for callers who don't need the `Document` (or its
comments) to survive past the call, and therefore require `T:
DeserializeOwned` on the read side (no zero-copy `&str` fields) -- the
intermediate `Document` is a local temporary in these wrappers, unlike
when you call `parse` yourself and keep it alive.

### What Schicht 2/3 do and don't give you

They give you: reading a `Document` straight into `T` (Schicht 2), and
building a fresh `Document` straight from a `T` (Schicht 3) — both
without detouring through any intermediate loosely-typed value. What
they do **not** give you, on their own, is the typed *edit* path.
Concretely: if you `doc.deserialize::<Config>()`, mutate one field of
`cfg`, and want to write the change back into `doc` — keeping every
comment and every *other* field's exact source formatting — Schicht 2/3
alone don't get you there. `Document::from_serialize(&cfg)` builds a
**brand new** tree with **no** comments and a **freshly defaulted**
`Style`; substituting it for `doc.root` would silently discard every
comment `doc` had.

That's what `merge_from` is for, and why it's its own module
(`merge.rs`) rather than a byproduct of the other two: it walks the
fresh tree and the document's tree in parallel and edits the latter in
place — objects matched by key, arrays by position, only a *changed*
node's `value` overwritten (never the whole `Node`, or its `prefix`
would go with it), equality checked blind to trivia, and numbers
compared numerically rather than textually so a file's `1.50` isn't
churned into `1.5` on every save. Deletions it decides on go through
`Value::remove`/`remove_index`, so they migrate comments exactly like a
hand-written deletion does.

```rust,ignore
let mut doc = cson_edit::parse(&text)?;
let mut cfg: Config = doc.deserialize()?;
cfg.server.port = 9090;
doc.merge_from(&cfg)?;          // comments and untouched values intact
fs::write(path, doc.to_cson_string())?;
```

Two caveats, both documented on `Document::merge_from` itself:
`#[serde(skip)]`/`skip_serializing_if` fields are indistinguishable
from deleted keys in the fresh tree, so merging removes them from the
document; and where a document has duplicate keys, the first is the one
merged into. Where either matters, edit by hand (`Value::get_mut` +
`Node::set_value`) instead — see "Editing: `get`/`insert`/`remove`" in
`README.md` and `examples/03_edit_preserving_comments.rs`.

## Known, accepted precision losses

Two cases where the round trip visibly *moves* something on the first
write, by design, rather than trying to preserve exact source position
(both still satisfy the four invariants — the moved position is just
where it stabilizes from the second run on):

- `b: 2, c: 3  # zu c` — the comment lands on `b`'s line, not `c`'s.
- A comment between two verbatim fragments (`a = |hello\n  # note\n  |world`)
  has no per-fragment prefix slot to live in, so it's folded into the
  merged string node's own prefix — ends up before the whole `a = |hello`
  line instead of between the two fragments.
