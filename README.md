<p align="center">
  <picture>
    <source
      media="(prefers-color-scheme: dark)"
      srcset="https://raw.githubusercontent.com/lhpt2/cson_edit/refs/heads/main/docs/cson_dark.svg"
    >
    <source
      media="(prefers-color-scheme: light)"
      srcset="https://raw.githubusercontent.com/lhpt2/cson_edit/refs/heads/main/docs/cson_light.svg"
    >
    <img
      src="https://raw.githubusercontent.com/lhpt2/cson_edit/refs/heads/main/docs/cson_light.svg"
      width="520"
      alt="cson_edit Cursive Script Object Notation Logo"
    >
  </picture>
</p>

# cson_edit

[![crates.io](https://img.shields.io/crates/v/cson_edit.svg)](https://crates.io/crates/cson_edit)
[![docs.rs](https://img.shields.io/docsrs/cson_edit)](https://docs.rs/cson_edit)
[![license](https://img.shields.io/crates/l/cson_edit.svg)](#license)

A CSON parser and editor that **preserves comments and formatting**
across a parse/edit/write cycle — what [`toml_edit`](https://docs.rs/toml_edit)
is for TOML. Change a value in a configuration file programmatically and
hand it back to the human who wrote it, commentary intact.

## What CSON is

[CSON](https://github.com/lifthrasiir/cson) — Cursive Script Object
Notation, by Kang Seonghoon — is a strict superset of JSON meant to be
written by hand. Every JSON document is already valid CSON; on top of
that it allows comments, unquoted keys, `=` in place of `:`, optional
commas, verbatim strings that need no escaping, and a top level without
the outer braces:

```text
# Comments, and a top level that needs no braces.
name = "grid-controller"     # ':' or '=', whichever reads better

server: {
  host: "localhost"
  port: 8080                 # no commas needed at line ends
}

channels: ["left", "right",] # ...but allowed, trailing ones too

motd = |Welcome. No escaping in here:
       |"quotes", backslashes \, and # hashes.
```

Anything CSON accepts translates to canonical JSON, so it is a format
for the file on disk, not a different data model. The specification is
public domain, and a pinned copy of the exact text this crate implements
is checked in at [`docs/spec/`](docs/spec/) — the author reserves the
right to change it without notice, so the target is recorded rather than
assumed. [`docs/spec/as-implemented.md`](docs/spec/as-implemented.md)
lists the handful of places this crate's grammar differs from it.

**Standard file extension here: `.csn`.** The specification names no
extension at all; `.cson` is what the format is usually given, but this
project standardises on `.csn` for the reason in the next section.
Nothing in the library enforces it — `parse` takes text and never sees a
filename.

## The name

CSON is not **CoffeeScript Object Notation**, which shares both the
abbreviation and the `.cson` extension while being an unrelated format
(CoffeeScript object literals). The collision is known upstream and
permanent — the specification's FAQ says *"I apologize for careless
naming […] No, I don't intend to rename CSON."* In the Rust ecosystem it
barely bites: the [`cson`](https://crates.io/crates/cson) crate is the
spec author's own reference implementation of *this* CSON, and
`cson_edit` stands next to it the way `toml_edit` stands next to `toml`.
Preferring `.csn` keeps the files unambiguous too.

## Example

```rust
use cson_edit::{parse, Value};

let mut doc = parse("\
# The service's public name.
name: \"svc\"

# Ops raised this; see the runbook.
port: 8080
")?;

doc.root_mut().value_mut()
    .get_mut("port").expect("port")
    .set_value(Value::from_serialize(&9090u16)?);

assert_eq!(doc.to_cson_string(), "\
# The service's public name.
name: \"svc\"

# Ops raised this; see the runbook.
port: 9090
");
# Ok::<(), cson_edit::ParseError>(())
```

Prefer to work in your own types? `doc.deserialize()` reads the document
into a struct, and [`merge_from`](#typed-editing) writes the struct back
into *that same document*, rewriting only the fields that actually
changed.

## Installation

```sh
cargo add cson_edit
```

`serde` is the only dependency. For `no_std`:

```toml
[dependencies]
cson_edit = { version = "0.1", default-features = false, features = ["alloc"] }
```

The default `std` feature adds `from_reader`/`to_writer`; everything
else works without it.

## Why a separate parser

`serde::Deserializer` is a pull-based interface: it hands a `Visitor` a
bool, a string, "here's a map, ask for keys/values" — there is no
callback for "there was a `#` comment here." Once a document has been
consumed by *any* `Deserializer`, its comments are gone, whether or not
that Deserializer happens to target `serde_json::Value` or something
else. So a comment-preserving editor can't be a thin layer on top of an
existing `Deserializer`-based parser; it needs its own tree type with a
dedicated place to keep trivia. That's what this crate is.

## Status

Complete and tested for the whole CSON grammar, with both editing paths
working:

- **Parse, edit, write** — comment-preserving tree, first-match style
  detection, and a writer that renders uniformly from that style.
- **serde integration** — read a parsed document into your own types
  (`Document::deserialize`) and build a fresh tree from them
  (`Document::from_serialize`).
- **Typed editing** — `Document::merge_from` diffs a freshly serialized
  tree against the document and rewrites only what changed, so comments
  and untouched formatting stay put. This is a genuinely separate step
  from having both a `Deserializer` and a `Serializer`; `docs/ARCHITECTURE.md`
  explains why, since it is a common misconception that the two add up
  to it.

Nesting is bounded at 128 levels, so untrusted input cannot overflow the
stack. The crate grew out of a CSON-flavored `serde_json` fork;
`src/de.rs` and `src/ser.rs` are derived from it and say so, but there
is no dependency on it.


## Typed read and write

If you just want to read/write typed values and don't need to keep
comments around, use the conventional top-level functions (matching
`serde_json`/`serde_yaml`/`toml`'s own naming):

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Config {
    name: String,
    port: u16,
}

let cfg = Config { name: "svc".to_string(), port: 8080 };

let text = cson_edit::to_string(&cfg)?;
let cfg2: Config = cson_edit::from_str(&text)?;
assert_eq!(cfg, cfg2);
# Ok::<(), cson_edit::ParseError>(())
```

`from_slice`/`to_vec` (bytes) and, behind the default `std` feature,
`from_reader`/`to_writer` (`io::Read`/`Write`) round out that API the
same way they do for other serde data formats. All of these are
convenience wrappers: they parse into a `Document` and immediately
discard it, so `T` must be fully owned (`DeserializeOwned`) -- there's no
intermediate value that can hand out zero-copy `&str` borrows once the
function returns.

## Typed editing

When you *do* want the comments to survive, work with `Document`
directly. Read it into your own type, change that, and merge it back:

```rust
use cson_edit::{parse, Document};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Config {
    name: String,
    port: u16,
}

// Structural access, comments intact:
let mut doc = parse("name = \"svc\"  # prod\nport = 8080\n")?;
println!("{}", doc);

// The document keeps its comments; the struct, like any plain Rust
// struct, has nowhere to put them:
let cfg: Config = doc.deserialize()?;

// Write the struct back into the *same* document: only fields that
// actually changed are rewritten, so comments and the formatting of
// everything else stay exactly as they were.
doc.merge_from(&cfg)?;
assert!(doc.to_cson_string().contains("# prod"));

// By contrast, from_serialize builds a *fresh* tree -- no comments, and
// a default Style, since there is no source layout to take one from.
let fresh = Document::from_serialize(&cfg)?;
# Ok::<(), cson_edit::ParseError>(())
```

## Runnable examples

`examples/` has eight runnable, commented programs, each `cargo run
--example NAME` away, and `docs/USAGE.md` walks through them in the
order you're likely to need them:

* `01_typed_read_write.rs` — the five/seven top-level functions
  (`from_str`/`to_string`/…), for when comments don't matter.
* `02_parse_and_inspect.rs` — parsing into a `Document` and walking its
  tree by hand, read-only.
* `03_edit_preserving_comments.rs` — the crate's actual reason to
  exist: change one value, write the document back out, keep every
  comment. Uses the `Node`/`Entry` mutation API described below.
* `04_custom_style.rs` — reading the `Style` `parse` detected and
  overriding it before writing.
* `05_file_roundtrip.rs` — the same edit-preserving-comments pattern
  as `03`, but against an actual file on disk
  (`examples/sample_with_comments.csn`) instead of an in-memory
  string: `fs::read_to_string` in, `fs::write` out.
* `06_object_editing_api.rs` — `Value::get`/`insert`/`remove` (objects,
  by key) and `get_index`/`push`/`remove_index` (arrays, by position);
  `remove`/`remove_index` visibly relocate the removed node's comment
  rather than dropping it, per the deletion rule described below.
* `07_merge_from_typed.rs` — the typed edit path: `deserialize` into
  your own struct, change a field, `merge_from` it back into the same
  document. Comments survive, and an unchanged `1.50` stays `1.50`.
* `08_hot_reload.rs` — watching a file and re-parsing it when it
  changes, keeping the last known-good config when a save is caught
  mid-write. Uses `Document::into_owned` and `notify` (a
  **dev**-dependency: the watcher belongs in your app, not in here).

## Data model

```rust,ignore
pub struct Document<'a> {
    root: Node<'a>,
    suffix: Cow<'a, str>,   // trivia after the last token, up to EOF
    bare_root: bool,        // source omitted the outer `{` `}`?
    style: Style,
}

pub struct Node<'a> {
    prefix: Cow<'a, str>,   // whitespace + '#' comments before this node
    value: Value<'a>,
}

pub enum Value<'a> {
    Null, Bool(bool), Number(Number<'a>), Str(CsonStr<'a>),
    Array  { items: Vec<Node<'a>>,  trailing: Cow<'a, str> },
    Object { entries: Vec<Entry<'a>>, trailing: Cow<'a, str> },
}

pub struct Entry<'a> { key: Node<'a>, value: Node<'a> }  // key has its own
                                                          // prefix slot too

pub struct Number<'a> { raw: Cow<'a, str> } // literal text, not f64/i64 --
                                             // see Number::numeric_eq
```

`CsonStr` holds only the decoded string value — no per-node quote style.
That's deliberate: layout is a document-wide `Style` choice, applied
uniformly by the writer, never stored per node.

## Editing: `get`/`insert`/`remove`

Changing an existing value is `get_mut` + `Node::set_value` (see
"Schicht 2 and 3" (the serde layers) in `docs/ARCHITECTURE.md` for why it's not
`Node::value_mut()` alone that
matters, but *only* replacing `value` and never the whole `Node`).
Adding or deleting an entry is `Value::insert`/`push` and
`Value::remove`/`remove_index` — small enough to be a few lines of
`Vec` manipulation by hand, except for one rule that's easy to get
wrong by hand: **deleting a node must not delete its comment**, since
the comment usually still describes something (whatever now sits where
the deleted node was), not nothing.

The rule, applied by `remove`/`remove_index`:

* the removed node's comment(s) — its own `prefix`, and for an object
  entry, its key's `prefix` too, in that source order — are not
  discarded;
* they're prepended onto whatever now takes the removed node's place:
  the following entry's key `prefix` (objects) or the following
  element's `prefix` (arrays);
* if the removed node was last, they're prepended onto the container's
  `trailing` slot instead.

This is pure trivia concatenation (`prefix(next) = prefix(removed) +
prefix(next)`) — no separator handling needed, since the writer emits
`,`/`:`/`=` itself and never reads one back from trivia. The node
`remove`/`remove_index` hands back has its own `prefix` cleared, since
that content has already been relocated: reinserting the returned node
elsewhere can't end up duplicating the comment.

`insert`/`push` always append, never overwrite an existing key. The tree
can hold a duplicate even though CSON cannot — `parse` refuses such a
document, and `Document::validate`/`duplicate_keys` tell you whether an
edited tree still conforms — so `insert` can't decide that "overwrite"
is what you meant. Use it for a genuinely new entry, and `get_mut` +
`Node::set_value` on an existing one.

The outer braces are a document-level choice rather than a `Style` one:
`Document::bare_root` reports whether the source omitted them, and
`set_bare_root` chooses what gets written — needed for a document built
by `from_serialize`, which always starts out braced. It returns `Err`
for a non-object root, since CSON has no brace-less array at the top
level.

```rust,ignore
let root = doc.root_mut().value_mut();
root.insert("version", Node::new(Value::from_serialize(&1)?))?;
let removed = root.remove("deprecated_field"); // its comment moves to whatever's next
```

See `examples/06_object_editing_api.rs` / `docs/USAGE.md` for a full
runnable version, including the array side.

## Documentation

- `docs/USAGE.md` — task-oriented guide: "I want to X", with the
  function to reach for and a runnable example for each.
- `docs/ARCHITECTURE.md` — design notes: the pipeline, the trivia
  model, the four round-trip invariants, `Style`'s detection rules, and
  what the serde layers do and don't give you.
- `CHANGELOG.md` — what changed per release.
- API documentation: <https://docs.rs/cson_edit>.

## Contributing

Issues and pull requests are welcome. `cargo test` and
`cargo clippy --all-targets` should pass in both feature configurations
(`--no-default-features --features alloc` for the second); note that the
test suite needs a newer Rust than the crate's own 1.71, because the
hot-reload example pulls in `notify`.

Unless you state otherwise, any contribution you intentionally submit
for inclusion in this crate shall be dual licensed as below, without
any additional terms or conditions.

## License

Licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. These are the terms `serde_json` is distributed under,
which `src/de.rs` and `src/ser.rs` are derived from; see the
"Provenance" section in each.
