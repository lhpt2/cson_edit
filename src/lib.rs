//! `cson_edit` — a CSON parser and editor that preserves comments and
//! formatting, analogous to [`toml_edit`](https://docs.rs/toml_edit).
//!
//! CSON here is [Kang Seonghoon's Cursive Script Object
//! Notation](https://github.com/lifthrasiir/cson), a strict superset of
//! JSON — **not** CoffeeScript Object Notation, which shares both the
//! abbreviation and the `.cson` extension but is unrelated. The
//! specification names no file extension; `.csn` is this crate's
//! standard one, chosen over the more usual `.cson` to dodge that
//! ambiguity. Nothing here enforces it: [`parse`] takes text and never
//! sees a filename.
//!
//! This crate is the `Document -> Node` tree originally designed as part
//! of a CSON-flavored `serde_json` fork: a parse tree that keeps comments
//! and blank lines around so a configuration file can be edited and
//! written back without losing them. It was extracted to its own crate
//! (see the extraction notes in the repository's `docs/` directory) so
//! it can be depended on independently, the way `toml_edit` is
//! independent of `serde_json`.
//!
//! It is intentionally independent from `serde`: `Deserializer`/
//! `Serializer` (layers 2/3, in `de.rs`/`ser.rs`) are built on top of
//! this tree, not the other way around, because comments have nowhere to
//! live inside a `serde::Deserializer`'s pull-based interface. `de.rs`'s
//! doc comment goes into this in more detail.
//!
//! [`Document::merge_from`] closes the loop on top of those two:
//! it diffs a freshly `Serialize`d tree against this document and
//! rewrites only the values that actually changed, so a typed edit
//! (`deserialize` → mutate → `merge_from`) keeps every comment. See
//! `merge.rs`, and `ser.rs`'s doc comment for why layers 2 + 3 don't
//! add up to that on their own.
//!
//! # Example
//!
//! For plain typed read/write with no need to keep comments around, use
//! the conventional top-level functions (matching `serde_json`'s /
//! `serde_yaml`'s own naming):
//!
//! ```
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Debug, PartialEq, Serialize, Deserialize)]
//! struct Config {
//!     name: String,
//!     port: u16,
//! }
//!
//! # fn main() -> Result<(), cson_edit::ParseError> {
//! let cfg = Config { name: "svc".to_string(), port: 8080 };
//! let text = cson_edit::to_string(&cfg)?;
//! let cfg2: Config = cson_edit::from_str(&text)?;
//! assert_eq!(cfg, cfg2);
//! # Ok(())
//! # }
//! ```
//!
//! To keep comments alive across an edit, work with [`Document`]
//! directly instead:
//!
//! ```
//! use cson_edit::{parse, Document};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Debug, Serialize, Deserialize)]
//! struct Config {
//!     name: String,
//!     port: u16,
//! }
//!
//! # fn main() -> Result<(), cson_edit::ParseError> {
//! // Read-only structural access, comments intact:
//! let doc = parse("name = \"svc\"  # prod\nport = 8080\n")?;
//! println!("{}", doc);
//!
//! // Typed read (layer 2) -- the Document you read from still has its
//! // comments; the struct itself, like any plain Rust struct, does not:
//! let cfg: Config = doc.deserialize()?;
//!
//! // Typed write (layer 3) -- builds a *fresh* tree, no comments,
//! // default Style, since there's no source layout to take one from:
//! let fresh = Document::from_serialize(&cfg)?;
//! println!("{}", fresh.to_cson_string());
//! # Ok(())
//! # }
//! ```

#![no_std]
#![deny(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

// We only use our own error type; no need for From conversions provided by
// the standard library's try! macro. This reduces lines of LLVM IR.
macro_rules! tri {
    ($e:expr $(,)?) => {
        match $e {
            core::result::Result::Ok(val) => val,
            core::result::Result::Err(err) => return core::result::Result::Err(err),
        }
    };
}

mod de;
mod lexer;
mod merge;
mod parser;
mod ser;
mod style;
mod trivia;
mod writer;

pub use ser::{to_node, Serializer};
pub use style::{Indent, IndentChar, KeyStyle, Quote, Separator, Style};

use alloc::borrow::Cow;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use serde::de::DeserializeOwned;
use serde::ser::Serialize;

/// A parsed CSON document: a value tree plus the trivia needed to write it
/// back out with comments intact.
#[derive(Debug, Clone, PartialEq)]
pub struct Document<'a> {
    pub(crate) root: Node<'a>,
    /// Trivia after the last token, up to end of file.
    pub(crate) suffix: Cow<'a, str>,
    /// Whether the source omitted the outer `{` `}` (bare object root).
    pub(crate) bare_root: bool,
    pub(crate) style: Style,
}

/// A single value together with the trivia (whitespace + `#` comments) that
/// preceded it in the source.
#[derive(Debug, Clone, PartialEq)]
pub struct Node<'a> {
    /// Raw whitespace/comment text before this node. Never contains `,`,
    /// `:` or `=` -- those are emitted by the writer.
    pub(crate) prefix: Cow<'a, str>,
    pub(crate) value: Value<'a>,
}

/// A CSON value: what [`Node::value`] holds, once its trivia (comments,
/// whitespace) has been set aside.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// Any numeric literal, kept as raw text -- see [`Number`].
    Number(Number<'a>),
    /// Any string, regardless of how it was quoted in the source (or
    /// will be quoted on write) -- see [`CsonStr`].
    Str(CsonStr<'a>),
    /// `[ ... ]`.
    Array {
        /// The array's elements, in source (or insertion) order.
        items: Vec<Node<'a>>,
        /// Trivia before the closing `]`.
        trailing: Cow<'a, str>,
    },
    /// `{ ... }`, or a bare (brace-less) top-level document.
    Object {
        /// The object's key/value pairs, in source (or insertion) order.
        /// The tree can hold duplicate keys as separate entries, though
        /// CSON cannot: [`parse`] refuses such a document, while
        /// [`parse_lenient`] and [`Value::insert`] allow one.
        /// [`Document::validate`] checks. Where a key is repeated, every
        /// lookup ([`Value::get`], [`Value::get_mut`], [`Value::remove`],
        /// [`Document::merge_from`], deserializing into a map) takes the
        /// *last* entry, as `serde_json` does.
        entries: Vec<Entry<'a>>,
        /// Trivia before the closing `}`.
        trailing: Cow<'a, str>,
    },
}

/// One `key: value` (or `key = value`) pair inside an [`Value::Object`].
///
/// The key is a full [`Node`], not a bare string, so a comment
/// immediately before the key (rather than before the whole entry) has
/// somewhere to live.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<'a> {
    pub(crate) key: Node<'a>,
    pub(crate) value: Node<'a>,
}

/// A decoded CSON string. Quoting style is not stored here: the writer
/// always re-renders according to `Style`, never per-node layout.
#[derive(Debug, Clone, PartialEq)]
pub struct CsonStr<'a> {
    pub(crate) value: Cow<'a, str>,
}

impl<'a> CsonStr<'a> {
    /// Builds a string value from `s`. Always valid -- any content is
    /// fine, since the writer quotes and escapes it as needed -- so
    /// this is the recommended way to build a [`Value::Str`] by hand
    /// (`Value::Str(CsonStr::new("hello"))`).
    pub fn new<S: Into<Cow<'a, str>>>(s: S) -> Self {
        CsonStr { value: s.into() }
    }

    /// The decoded string content (escapes already resolved).
    pub fn as_str(&self) -> &str {
        &self.value
    }

    /// Takes ownership of the string content, detaching it from the
    /// source text it may have been borrowing. See
    /// [`Document::into_owned`].
    pub fn into_owned(self) -> CsonStr<'static> {
        CsonStr {
            value: own(self.value),
        }
    }
}

/// A raw number literal. Kept as text (not `f64`) so integers beyond 2^53
/// survive a round trip.
#[derive(Debug, Clone, PartialEq)]
pub struct Number<'a> {
    pub(crate) raw: Cow<'a, str>,
}

impl<'a> Number<'a> {
    /// The number's literal text, exactly as it appeared in the source
    /// (or was formatted on write) -- e.g. `"1.50"`, not `"1.5"`.
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Numeric equality, ignoring the raw literal's formatting (`1.50` ==
    /// `1.5`, `1e3` == `1000`).
    ///
    /// Integers are compared exactly, as integers -- never by way of
    /// `f64`. That matters because this is what [`Document::merge_from`]
    /// uses to decide whether a value changed, and every `f64` has a
    /// 53-bit mantissa: `9007199254740993` and `9007199254740992` are
    /// indistinguishable once converted, so comparing that way would
    /// report a genuinely changed integer as unchanged and silently
    /// drop the edit. Keeping the literal as text (see [`Number`]) is
    /// pointless if the comparison throws the precision away again.
    pub fn numeric_eq(&self, other: &Number<'_>) -> bool {
        if self.raw == other.raw {
            return true;
        }
        // Both integral: exact, full-width comparison. i128 covers all of
        // i64 and u64, which is the range a CSON document can carry
        // through serde.
        if let (Ok(a), Ok(b)) = (self.raw.parse::<i128>(), other.raw.parse::<i128>()) {
            return a == b;
        }
        // Otherwise at least one side has a fraction or an exponent, where
        // f64 is the right comparison: `1.50` == `1.5`, and `1e3` == `1000`
        // across the integral/fractional boundary.
        match (self.raw.parse::<f64>(), other.raw.parse::<f64>()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    /// The value as an `i64`, or `None` if the literal does not fit --
    /// because it is fractional, or out of range.
    ///
    /// The literal is parsed on each call rather than stored decoded:
    /// [`Number`] keeps the source text so nothing is lost on a round
    /// trip (see the type's documentation), so this is where the actual
    /// number comes from.
    pub fn as_i64(&self) -> Option<i64> {
        self.raw.parse().ok()
    }

    /// The value as a `u64`, or `None` if the literal does not fit --
    /// because it is negative, fractional, or out of range.
    pub fn as_u64(&self) -> Option<u64> {
        self.raw.parse().ok()
    }

    /// The value as an `f64`, or `None` if the literal does not parse.
    ///
    /// Lossy beyond 53 bits of mantissa, like any `f64`: prefer
    /// [`as_i64`](Self::as_i64)/[`as_u64`](Self::as_u64) for integers.
    pub fn as_f64(&self) -> Option<f64> {
        self.raw.parse().ok()
    }

    /// Takes ownership of the raw literal, detaching it from the source
    /// text it may have been borrowing. See [`Document::into_owned`].
    pub fn into_owned(self) -> Number<'static> {
        Number { raw: own(self.raw) }
    }
}

/// Error produced while parsing, editing, or (de)serializing a CSON
/// document.
///
/// One type for all three, because the alternative -- a second error
/// type for edits, plus conversions between them -- buys little when
/// most of these are caller mistakes that get propagated rather than
/// matched on. [`Document::merge_from`], [`parse`] and
/// [`Value::insert`] can therefore all appear in the same `?` chain.
///
/// [`line`](Self::line) and [`column`](Self::column) are 1-indexed and
/// point at the offending byte for a syntax error. They are `0` where
/// there is no position to point at: `serde` errors raised through
/// `serde::de::Error::custom`/`serde::ser::Error::custom`, and errors
/// from the editing methods, which are about the shape of a value
/// rather than a place in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub(crate) message: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl ParseError {
    /// Human-readable description of what went wrong, without the
    /// position that [`Display`](fmt::Display) appends.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// 1-indexed source line, or `0` where there is no position -- see
    /// the type's documentation.
    pub fn line(&self) -> usize {
        self.line
    }

    /// 1-indexed source column, or `0` where there is no position --
    /// see the type's documentation.
    pub fn column(&self) -> usize {
        self.column
    }

    /// An error with no position, for the editing methods.
    fn edit(message: &str) -> Self {
        ParseError {
            message: message.to_string(),
            line: 0,
            column: 0,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 && self.column == 0 {
            return f.write_str(&self.message);
        }
        write!(
            f,
            "{} at line {} column {}",
            self.message, self.line, self.column
        )
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ParseError {}

/// Shorthand for `Result<T, ParseError>`, used throughout this crate's
/// public API.
pub type ParseResult<T> = Result<T, ParseError>;

/// Detaches a trivia/text slice from whatever it may be borrowing.
/// A `Cow::Owned` is moved through untouched; only a `Cow::Borrowed`
/// actually allocates.
fn own(text: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(text.into_owned())
}

impl<'a> Node<'a> {
    /// Builds a new node with an empty prefix (no comment) around
    /// `value`.
    pub fn new(value: Value<'a>) -> Self {
        Node {
            prefix: Cow::Borrowed(""),
            value,
        }
    }

    /// This node's value.
    pub fn value(&self) -> &Value<'a> {
        &self.value
    }

    /// Mutable access to this node's value -- e.g. `match
    /// node.value_mut() { Value::Object { entries, .. } => ..., ... }`
    /// to reach into a nested structure. The node's `prefix` (and thus
    /// any comment attached to it) is untouched by mutating through
    /// this reference, which is exactly what makes it possible to
    /// change a value without losing the comment above it -- see the
    /// crate documentation's editing example.
    pub fn value_mut(&mut self) -> &mut Value<'a> {
        &mut self.value
    }

    /// Replaces this node's value, keeping its existing `prefix` (and
    /// thus any comment attached to it) untouched.
    pub fn set_value(&mut self, value: Value<'a>) {
        self.value = value;
    }

    /// Discards this node's prefix and returns its value.
    pub fn into_value(self) -> Value<'a> {
        self.value
    }

    /// The raw whitespace/comment text preceding this node in the
    /// source (or set via [`Node::set_prefix`]).
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Set the raw prefix (whitespace + `#` comments) for this node.
    ///
    /// Returns an error if `text` contains anything other than whitespace
    /// and `#`-comments, since that would silently produce invalid CSON.
    pub fn set_prefix<S: Into<Cow<'a, str>>>(&mut self, text: S) -> ParseResult<()> {
        let text = text.into();
        if !trivia::is_valid_prefix(&text) {
            return Err(ParseError::edit(
                "a prefix may only contain whitespace and '#' comments",
            ));
        }
        self.prefix = text;
        Ok(())
    }

    /// Takes ownership of this node and everything under it, detaching
    /// it from the source text. See [`Document::into_owned`].
    pub fn into_owned(self) -> Node<'static> {
        Node {
            prefix: own(self.prefix),
            value: self.value.into_owned(),
        }
    }
}

impl<'a> Entry<'a> {
    /// This entry's key, as a full node (so a comment before the key
    /// has a prefix slot to live in).
    pub fn key(&self) -> &Node<'a> {
        &self.key
    }

    /// Mutable access to this entry's key node -- e.g. to rename a key
    /// in place (`entry.key_mut().set_value(...)`) while keeping any
    /// comment attached to it.
    pub fn key_mut(&mut self) -> &mut Node<'a> {
        &mut self.key
    }

    /// This entry's value.
    pub fn value(&self) -> &Node<'a> {
        &self.value
    }

    /// Mutable access to this entry's value node -- the way to change
    /// one field's value while leaving its comment, and every other
    /// entry, untouched. See the crate documentation's editing example.
    pub fn value_mut(&mut self) -> &mut Node<'a> {
        &mut self.value
    }

    /// The key's text, if it's a string (which, for a well-formed
    /// [`Document`], it always is -- object keys are never anything
    /// else).
    pub fn key_str(&self) -> Option<&str> {
        match &self.key.value {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Takes ownership of this entry and everything under it, detaching
    /// it from the source text. See [`Document::into_owned`].
    pub fn into_owned(self) -> Entry<'static> {
        Entry {
            key: self.key.into_owned(),
            value: self.value.into_owned(),
        }
    }
}

/// Concatenates two trivia strings in source order, borrowing whichever
/// side is non-empty rather than allocating when only one side has
/// content -- the common case for [`Value::remove`]/[`Value::remove_index`],
/// where a removed node usually has no comment at all.
fn concat_prefix<'a>(a: Cow<'a, str>, b: Cow<'a, str>) -> Cow<'a, str> {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let mut s = a.into_owned();
    s.push_str(&b);
    Cow::Owned(s)
}

impl<'a> Value<'a> {
    /// The string content, if this is a [`Value::Str`].
    ///
    /// These `as_*` accessors are the short way to read a scalar:
    /// `node.value().as_i64()` instead of matching the variant, pulling
    /// out the [`Number`] and asking it. Each returns `None` for a
    /// different variant rather than panicking, so they chain with `?`
    /// and `and_then`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// The boolean, if this is a [`Value::Bool`].
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The value as an `i64`, if this is a [`Value::Number`] whose
    /// literal fits one -- see [`Number::as_i64`].
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Number(n) => n.as_i64(),
            _ => None,
        }
    }

    /// The value as a `u64`, if this is a [`Value::Number`] whose
    /// literal fits one -- see [`Number::as_u64`].
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Number(n) => n.as_u64(),
            _ => None,
        }
    }

    /// The value as an `f64`, if this is a [`Value::Number`] -- see
    /// [`Number::as_f64`].
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    }

    /// The elements, if this is a [`Value::Array`].
    pub fn as_array(&self) -> Option<&[Node<'a>]> {
        match self {
            Value::Array { items, .. } => Some(items),
            _ => None,
        }
    }

    /// The entries, if this is a [`Value::Object`].
    pub fn as_object(&self) -> Option<&[Entry<'a>]> {
        match self {
            Value::Object { entries, .. } => Some(entries),
            _ => None,
        }
    }

    /// Whether this is [`Value::Null`].
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Looks up `key` among this object's entries, returning its value
    /// node. `None` if `self` isn't [`Value::Object`], or has no entry
    /// with that key. Entries are searched in source order, so a
    /// duplicate key (CSON allows them; see [`Value::Object`]'s doc
    /// comment) resolves to the *last* match, as in `serde_json` and
    /// most JSON implementations.
    pub fn get(&self, key: &str) -> Option<&Node<'a>> {
        match self {
            Value::Object { entries, .. } => entries
                .iter()
                .rev()
                .find(|e| e.key_str() == Some(key))
                .map(Entry::value),
            _ => None,
        }
    }

    /// Mutable version of [`Value::get`].
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Node<'a>> {
        match self {
            Value::Object { entries, .. } => entries
                .iter_mut()
                .rev()
                .find(|e| e.key_str() == Some(key))
                .map(Entry::value_mut),
            _ => None,
        }
    }

    /// Appends a new `key: value` entry to this object, after every
    /// existing one -- including any existing entry with the same key;
    /// this never deduplicates (see [`Value::Object`]'s doc comment on
    /// why duplicate keys are preserved). The new entry's key node has
    /// an empty prefix (no comment); use [`Node::set_prefix`] on
    /// [`Entry::key_mut`] afterward to add one.
    ///
    /// Returns `Err` if `self` isn't [`Value::Object`] -- this never
    /// silently changes `self`'s variant.
    pub fn insert<K>(&mut self, key: K, value: Node<'a>) -> ParseResult<()>
    where
        K: Into<Cow<'a, str>>,
    {
        match self {
            Value::Object { entries, .. } => {
                entries.push(Entry {
                    key: Node::new(Value::Str(CsonStr::new(key))),
                    value,
                });
                Ok(())
            }
            _ => Err(ParseError::edit("Value::insert needs an object")),
        }
    }

    /// Removes and returns the entry for `key`, if `self` is
    /// [`Value::Object`] and has one (the last match, if the key is
    /// duplicated).
    ///
    /// Implements the deletion rule from the crate's design notes: the
    /// removed entry's comments (its key's prefix, then its value's, in
    /// that source order) are not discarded -- they move onto whatever
    /// now takes its place, the following entry's key prefix, or the
    /// object's `trailing` slot if the removed entry was last. The
    /// returned node's own prefix is cleared, since its content has
    /// already been relocated: reinserting the returned node elsewhere
    /// therefore can't duplicate the comment.
    pub fn remove(&mut self, key: &str) -> Option<Node<'a>> {
        match self {
            Value::Object { entries, trailing } => {
                let idx = entries.iter().rposition(|e| e.key_str() == Some(key))?;
                let mut removed = entries.remove(idx);
                let key_prefix = core::mem::replace(&mut removed.key.prefix, Cow::Borrowed(""));
                let value_prefix = core::mem::replace(&mut removed.value.prefix, Cow::Borrowed(""));
                let moved = concat_prefix(key_prefix, value_prefix);
                if idx < entries.len() {
                    let next_prefix =
                        core::mem::replace(&mut entries[idx].key.prefix, Cow::Borrowed(""));
                    entries[idx].key.prefix = concat_prefix(moved, next_prefix);
                } else {
                    let old_trailing = core::mem::replace(trailing, Cow::Borrowed(""));
                    *trailing = concat_prefix(moved, old_trailing);
                }
                Some(removed.value)
            }
            _ => None,
        }
    }

    /// Element at `index`, if `self` is [`Value::Array`] and `index` is
    /// in bounds. A thin wrapper (`items.get(index)` works just as well
    /// once you've matched into [`Value::Array`]) kept for symmetry with
    /// [`Value::get`].
    pub fn get_index(&self, index: usize) -> Option<&Node<'a>> {
        match self {
            Value::Array { items, .. } => items.get(index),
            _ => None,
        }
    }

    /// Mutable version of [`Value::get_index`].
    pub fn get_index_mut(&mut self, index: usize) -> Option<&mut Node<'a>> {
        match self {
            Value::Array { items, .. } => items.get_mut(index),
            _ => None,
        }
    }

    /// Appends `value` to this array, after every existing element.
    ///
    /// Returns `Err` if `self` isn't [`Value::Array`] -- this never
    /// silently changes `self`'s variant.
    pub fn push(&mut self, value: Node<'a>) -> ParseResult<()> {
        match self {
            Value::Array { items, .. } => {
                items.push(value);
                Ok(())
            }
            _ => Err(ParseError::edit("Value::push needs an array")),
        }
    }

    /// Removes and returns the element at `index`, if `self` is
    /// [`Value::Array`] and `index` is in bounds.
    ///
    /// Same comment-migration rule as [`Value::remove`]: the removed
    /// element's prefix moves onto the next element's prefix, or the
    /// array's `trailing` slot if the removed element was last; the
    /// returned node's own prefix is cleared.
    pub fn remove_index(&mut self, index: usize) -> Option<Node<'a>> {
        match self {
            Value::Array { items, trailing } => {
                if index >= items.len() {
                    return None;
                }
                let mut removed = items.remove(index);
                let moved = core::mem::replace(&mut removed.prefix, Cow::Borrowed(""));
                if index < items.len() {
                    let next_prefix =
                        core::mem::replace(&mut items[index].prefix, Cow::Borrowed(""));
                    items[index].prefix = concat_prefix(moved, next_prefix);
                } else {
                    let old_trailing = core::mem::replace(trailing, Cow::Borrowed(""));
                    *trailing = concat_prefix(moved, old_trailing);
                }
                Some(removed)
            }
            _ => None,
        }
    }

    /// Takes ownership of this value and everything under it, detaching
    /// it from the source text. See [`Document::into_owned`].
    pub fn into_owned(self) -> Value<'static> {
        match self {
            Value::Null => Value::Null,
            Value::Bool(b) => Value::Bool(b),
            Value::Number(n) => Value::Number(n.into_owned()),
            Value::Str(s) => Value::Str(s.into_owned()),
            Value::Array { items, trailing } => Value::Array {
                items: items.into_iter().map(Node::into_owned).collect(),
                trailing: own(trailing),
            },
            Value::Object { entries, trailing } => Value::Object {
                entries: entries.into_iter().map(Entry::into_owned).collect(),
                trailing: own(trailing),
            },
        }
    }
}

impl Value<'static> {
    /// Builds a value from any `Serialize` type, via the same layer 3
    /// machinery [`crate::to_node`]/[`Document::from_serialize`] use.
    ///
    /// This is the recommended way to build a replacement
    /// [`Value::Number`] by hand (there's no public raw-literal
    /// constructor for `Number`, since a hand-written literal could be
    /// syntactically invalid CSON and there would be nothing to catch
    /// that until write time): `Value::from_serialize(&42i64)?` always
    /// produces a valid one. It works equally well for whole nested
    /// structures, e.g. `Value::from_serialize(&my_struct)?`.
    pub fn from_serialize<T>(value: &T) -> ParseResult<Self>
    where
        T: ?Sized + Serialize,
    {
        Ok(ser::to_node(value)?.into_value())
    }
}

impl<'a> Document<'a> {
    /// The document's root node (an object, or an array for a
    /// braced/bracketed top level -- see [`Document::bare_root`]).
    pub fn root(&self) -> &Node<'a> {
        &self.root
    }

    /// Mutable access to the root node, for hand-editing a value while
    /// keeping every other node's `prefix` (and thus every comment)
    /// intact. See the crate documentation's editing example.
    pub fn root_mut(&mut self) -> &mut Node<'a> {
        &mut self.root
    }

    /// Trivia (whitespace/comments) after the last token, up to end of
    /// file -- e.g. a trailing `# note` with nothing after it.
    pub fn suffix(&self) -> &str {
        &self.suffix
    }

    /// Whether the source omitted the outer `{` `}` (a bare object
    /// root, `ws object-items` in the grammar). Never `true` for an
    /// array: CSON only allows a bare root for objects.
    pub fn bare_root(&self) -> bool {
        self.bare_root
    }

    /// Choose whether to write this document with or without its outer
    /// `{` `}`.
    ///
    /// [`parse`] sets this from the source, so a document read from a
    /// brace-less file writes back brace-less without being told. This
    /// setter is for the other direction: a document built by
    /// [`Document::from_serialize`] is always braced, and config files
    /// are conventionally written without the outer pair.
    ///
    /// ```
    /// # fn main() -> Result<(), cson_edit::ParseError> {
    /// #[derive(serde::Serialize)]
    /// struct Config { name: &'static str, port: u16 }
    ///
    /// let mut doc = cson_edit::Document::from_serialize(&Config { name: "svc", port: 8080 })?;
    /// assert!(doc.to_cson_string().starts_with('{'));
    ///
    /// doc.set_bare_root(true).unwrap();
    /// assert_eq!(doc.to_cson_string(), "name: \"svc\",\nport: 8080\n");
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// Returns `Err` when asked to drop the braces around anything but
    /// an object, since CSON has no brace-less array at the top level
    /// (`JSON-text = object / array / ws object-items`) -- writing one
    /// would produce a file that cannot be parsed back. Setting `false`
    /// always succeeds.
    pub fn set_bare_root(&mut self, bare_root: bool) -> ParseResult<()> {
        if bare_root && !matches!(self.root.value, Value::Object { .. }) {
            return Err(ParseError::edit(
                "only an object can be written without its outer braces",
            ));
        }
        self.bare_root = bare_root;
        Ok(())
    }

    /// Every object key that appears more than once, as a path from the
    /// root (`"server.port"`, `"hosts[2].name"`), in document order.
    /// Empty for a conforming document.
    ///
    /// CSON inherits JSON's unique-key requirement, and [`parse`]
    /// enforces it, so a document that got through `parse` has none of
    /// these. This is for the documents that did not: the ones opened
    /// with [`parse_lenient`], or trees built up by hand through
    /// [`Value::insert`], which appends without checking.
    ///
    /// ```
    /// # fn main() -> Result<(), cson_edit::ParseError> {
    /// let (doc, _) = cson_edit::parse_lenient("a: 1\nb: 2\na: 3\n")?;
    /// assert_eq!(doc.duplicate_keys(), ["a"]);
    ///
    /// let clean = cson_edit::parse("a: 1\nb: 2\n")?;
    /// assert!(clean.duplicate_keys().is_empty());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// Deserializing into a struct would also catch a duplicate, since
    /// `serde`'s derived implementations fail with `duplicate field`.
    /// Deserializing into a *map* would not: it takes the last entry
    /// for each key, agreeing with [`Value::get`] but telling you
    /// nothing, since `serde` gives a deserializer no way to warn.
    /// Asking here is how you find out.
    pub fn duplicate_keys(&self) -> Vec<String> {
        fn walk(node: &Node<'_>, path: &str, out: &mut Vec<String>) {
            match &node.value {
                Value::Object { entries, .. } => {
                    let mut seen: Vec<&str> = Vec::with_capacity(entries.len());
                    let mut reported: Vec<&str> = Vec::new();
                    for entry in entries {
                        let Some(key) = entry.key_str() else { continue };
                        if seen.contains(&key) && !reported.contains(&key) {
                            out.push(if path.is_empty() {
                                key.to_string()
                            } else {
                                alloc::format!("{path}.{key}")
                            });
                            reported.push(key);
                        }
                        seen.push(key);
                    }
                    for entry in entries {
                        let Some(key) = entry.key_str() else { continue };
                        let child = if path.is_empty() {
                            key.to_string()
                        } else {
                            alloc::format!("{path}.{key}")
                        };
                        walk(entry.value(), &child, out);
                    }
                }
                Value::Array { items, .. } => {
                    for (i, item) in items.iter().enumerate() {
                        walk(item, &alloc::format!("{path}[{i}]"), out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(&self.root, "", &mut out);
        out
    }

    /// Checks that object keys are unique -- the constraint [`parse`]
    /// applies on the way in and [`parse_lenient`] waives.
    ///
    /// `Ok(())` for a conforming document; otherwise an error naming
    /// the first duplicated key and how many there are in total. Use
    /// [`duplicate_keys`](Self::duplicate_keys) to list them all.
    ///
    /// ```
    /// # fn main() -> Result<(), cson_edit::ParseError> {
    /// let (doc, _) = cson_edit::parse_lenient("server: { host: \"a\", host: \"b\" }")?;
    /// assert!(doc.validate().is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn validate(&self) -> ParseResult<()> {
        let dups = self.duplicate_keys();
        match dups.len() {
            0 => Ok(()),
            1 => Err(ParseError::edit(&alloc::format!(
                "duplicate key `{}`",
                dups[0]
            ))),
            n => Err(ParseError::edit(&alloc::format!(
                "duplicate key `{}`, and {} more",
                dups[0],
                n - 1
            ))),
        }
    }

    /// The layout choices [`Document::to_cson_string`] renders with.
    /// Detected first-match from the source by [`parse`], or
    /// [`Style::default`] for a document built via
    /// [`Document::from_serialize`].
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// Override this document's [`Style`] -- e.g. to force a particular
    /// separator or quote character regardless of what the source used.
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    /// Detaches this document from the text it was parsed from,
    /// producing a `Document<'static>` that can outlive that `String`.
    ///
    /// [`parse`] borrows: a `Document<'a>` keeps `&'a str` slices of the
    /// source wherever it can, which is what makes parsing cheap but
    /// also means the document can't outlive the buffer, be stored in a
    /// struct alongside it, or be moved to another thread that doesn't
    /// also own the source. `into_owned` copies every borrowed slice
    /// (comments included) into the document itself; anything already
    /// owned is moved through untouched, so re-owning an already-owned
    /// document costs nothing but the walk.
    ///
    /// This is what makes a reload loop possible -- parse the new text,
    /// `into_owned()` it, and swap it into shared state while the
    /// `String` it came from goes out of scope:
    ///
    /// ```
    /// # fn main() -> Result<(), cson_edit::ParseError> {
    /// let doc = {
    ///     let text = std::fs::read_to_string("examples/sample_with_comments.csn")
    ///         .unwrap_or_else(|_| "name: \"svc\"  # comment\n".to_string());
    ///     cson_edit::parse(&text)?.into_owned()
    /// }; // `text` is gone, `doc` is not
    ///
    /// assert!(doc.to_cson_string().contains('#'));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// The result is an ordinary document: editing, [`Document::merge_from`]
    /// and writing all work on it exactly as before.
    pub fn into_owned(self) -> Document<'static> {
        Document {
            root: self.root.into_owned(),
            suffix: own(self.suffix),
            bare_root: self.bare_root,
            style: self.style,
        }
    }

    /// Layer 2: deserialize the root node into a typed Rust value,
    /// without going through `T`'s usual text round trip. The document
    /// is left untouched (and keeps its comments), so the typed value
    /// can be edited and written back with [`Document::merge_from`].
    /// See `de.rs`.
    pub fn deserialize<'de, T>(&'de self) -> ParseResult<T>
    where
        T: serde::de::Deserialize<'de>,
    {
        T::deserialize(self.root())
    }

    /// Writes a typed value back into this document, changing only what
    /// actually differs and leaving every comment (and every unchanged
    /// value's exact source text) in place.
    ///
    /// This is the other half of [`Document::deserialize`], and the
    /// reason the two together are more than
    /// [`Document::from_serialize`]: `from_serialize` builds a **brand
    /// new** tree, with no comments and a default [`Style`], so using it
    /// to write an edit back would discard everything this crate exists
    /// to preserve. `merge_from` instead serializes `value` to a fresh
    /// tree and *diffs* it against this document:
    ///
    /// ```
    /// use serde::{Deserialize, Serialize};
    ///
    /// #[derive(Serialize, Deserialize)]
    /// struct Config { name: String, port: u16 }
    ///
    /// # fn main() -> Result<(), cson_edit::ParseError> {
    /// let mut doc = cson_edit::parse("name: \"svc\"\nport: 8080  # ops override\n")?;
    /// let mut cfg: Config = doc.deserialize()?;
    ///
    /// cfg.port = 9090;
    /// doc.merge_from(&cfg)?;
    ///
    /// let text = doc.to_cson_string();
    /// assert!(text.contains("9090"));
    /// assert!(text.contains("# ops override")); // comment survived
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// The rules, in full:
    ///
    /// * **Unchanged scalars are not touched at all.** Numbers are
    ///   compared numerically rather than textually, so a document's
    ///   `1.50` isn't rewritten to `1.5` just because that's how the
    ///   typed value formats; the raw literal is kept whenever the value
    ///   is unchanged.
    /// * **Changed scalars** have only their value replaced. The
    ///   surrounding [`Node`] -- and therefore its `prefix`, where its
    ///   comment lives -- is never replaced.
    /// * **Objects**: keys in both are merged recursively, in the
    ///   document's existing order; keys only in `value` are appended
    ///   after the existing ones; keys only in the document are removed
    ///   via [`Value::remove`], so their comments migrate rather than
    ///   disappear.
    /// * **Arrays**: elements are merged position by position; extra
    ///   elements in `value` are appended, extra elements in the
    ///   document are removed via [`Value::remove_index`] (same comment
    ///   migration).
    /// * **A shape change** (a field that was a number is now an
    ///   object, say) has no meaningful field-by-field diff, so that
    ///   node's value is replaced wholesale.
    ///
    /// Two caveats worth knowing before you rely on it:
    ///
    /// * **`#[serde(skip)]` and `skip_serializing_if` interact badly
    ///   with the "only in the document → remove" rule.** A field that
    ///   `T` deliberately doesn't serialize is indistinguishable, in the
    ///   fresh tree, from a key the caller wants gone -- so it will be
    ///   removed from the document. If `T` skips fields that the file is
    ///   meant to keep, edit those keys by hand
    ///   ([`Value::get_mut`]/[`Node::set_value`]) instead of merging.
    /// * **Duplicate keys**: a serialized `T` never has any, and
    ///   [`parse`] refuses a document that does -- but one opened with
    ///   [`parse_lenient`], or built through [`Value::insert`], can.
    ///   The last entry with a given key is the one merged into; earlier
    ///   duplicates of that key are left untouched, matching
    ///   [`Value::get`]/[`Value::remove`]'s last-match convention.
    ///
    /// # Examples
    ///
    /// ```
    /// use serde::Serialize;
    ///
    /// #[derive(Serialize)]
    /// struct Config { port: u16 }
    ///
    /// let mut doc = cson_edit::parse("# where to listen\nport: 80\n")?;
    /// doc.merge_from(&Config { port: 8080 })?;
    /// assert_eq!(doc.to_cson_string(), "# where to listen\nport: 8080\n");
    /// # Ok::<(), cson_edit::ParseError>(())
    /// ```
    pub fn merge_from<T>(&mut self, value: &T) -> ParseResult<()>
    where
        T: ?Sized + Serialize,
    {
        let fresh = tri!(ser::to_node(value));
        merge::merge_value(self.root.value_mut(), fresh.into_value());
        Ok(())
    }
}

impl Document<'static> {
    /// Layer 3: serialize a typed Rust value into a fresh `Document`
    /// (default `Style`, no comments -- there is no source layout to
    /// take one from). See `ser.rs`.
    pub fn from_serialize<T>(value: &T) -> ParseResult<Self>
    where
        T: ?Sized + serde::ser::Serialize,
    {
        let root = tri!(ser::to_node(value));
        Ok(Document {
            root,
            suffix: Cow::Borrowed(""),
            bare_root: false,
            style: Style::default(),
        })
    }
}

/// Parse a CSON document from text, preserving comments for a later
/// write.
///
/// Conforming documents only: CSON inherits JSON's requirement that
/// object keys be unique, and this refuses a document that breaks it,
/// naming the offending key by path (`duplicate key `server.host``).
/// The error has no line or column, because the check runs on the
/// finished tree rather than during the scan -- the path is what
/// identifies it.
///
/// Use [`parse_lenient`] when you need to open such a file anyway, for
/// instance to find and fix the duplication.
pub fn parse(input: &str) -> ParseResult<Document<'_>> {
    let doc = tri!(parser::parse_document(input));
    tri!(doc.validate());
    Ok(doc)
}

/// Parse a CSON document without enforcing that object keys are
/// unique, returning the duplicates alongside it.
///
/// The only constraint this relaxes is the unique-key requirement;
/// everything else is parsed exactly as [`parse`] does. It exists
/// because [`parse`] cannot open a file that breaks that rule, which
/// would make such a file impossible to *fix* with this crate --
/// refusing to load a broken configuration is unhelpful in an editor,
/// whose job is to repair it.
///
/// The duplicates are returned rather than left to be discovered, so
/// that relaxing the rule cannot quietly swallow the problem. They come
/// back as paths from the root, the same ones
/// [`Document::duplicate_keys`] reports, and an empty `Vec` means the
/// document was conforming after all:
///
/// ```
/// # fn main() -> Result<(), cson_edit::ParseError> {
/// let text = "host: \"a\"\n# the second one wins in most other parsers\nhost: \"b\"\n";
///
/// assert!(cson_edit::parse(text).is_err());
///
/// let (doc, duplicates) = cson_edit::parse_lenient(text)?;
/// assert_eq!(duplicates, ["host"]);
///
/// // Both entries are in the tree, comment included, so the file can be
/// // repaired and written back rather than being a dead end.
/// assert_eq!(doc.root().value().as_object().map(|o| o.len()), Some(2));
/// # Ok(())
/// # }
/// ```
pub fn parse_lenient(input: &str) -> ParseResult<(Document<'_>, Vec<String>)> {
    let doc = tri!(parser::parse_document(input));
    let duplicates = doc.duplicate_keys();
    Ok((doc, duplicates))
}

impl<'a> fmt::Display for Document<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&writer::write_document(self))
    }
}

impl<'a> Document<'a> {
    /// Serialize the document back to CSON text.
    ///
    /// # Examples
    ///
    /// ```
    /// let doc = cson_edit::parse("# the answer\na: 42\n")?;
    /// assert_eq!(doc.to_cson_string(), "# the answer\na: 42\n");
    /// # Ok::<(), cson_edit::ParseError>(())
    /// ```
    pub fn to_cson_string(&self) -> String {
        writer::write_document(self)
    }
}

// ---------------------------------------------------------------------
// The conventional top-level API a serde data-format crate is expected
// to have (`from_str`/`to_string`/`from_reader`/`to_writer`, matching
// serde_json/serde_yaml/toml naming), layered on top of layers 1 + 2/3
// above. `T` here must be fully owned (`DeserializeOwned`, i.e. `for<'de>
// Deserialize<'de>`): the `Document` these functions parse into is a
// local temporary that doesn't outlive the call, so a `T` borrowing
// straight from the input (`&str` fields and the like) can't be
// expressed through this convenience layer. Call [`parse`] yourself and
// keep the `Document` alive if you need that.

/// Deserialize an instance of `T` from a string of CSON text.
///
/// A thin wrapper around [`parse`] + [`Document::deserialize`] for when
/// you don't need to keep the parsed [`Document`] (and its comments)
/// around afterward.
///
/// # Examples
///
/// ```
/// use serde::Deserialize;
///
/// #[derive(Deserialize)]
/// struct Config { name: String, port: u16 }
///
/// let config: Config = cson_edit::from_str("name: \"demo\"\nport: 8080\n")?;
/// assert_eq!(config.name, "demo");
/// assert_eq!(config.port, 8080);
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
pub fn from_str<T>(s: &str) -> ParseResult<T>
where
    T: DeserializeOwned,
{
    parse(s)?.deserialize()
}

/// Deserialize an instance of `T` from CSON text read from a UTF-8 byte
/// slice.
///
/// # Examples
///
/// ```
/// let numbers: Vec<u8> = cson_edit::from_slice(b"[1, 2, 3]")?;
/// assert_eq!(numbers, [1, 2, 3]);
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
pub fn from_slice<T>(v: &[u8]) -> ParseResult<T>
where
    T: DeserializeOwned,
{
    let s = match core::str::from_utf8(v) {
        Ok(s) => s,
        Err(e) => {
            return Err(ParseError {
                message: e.to_string(),
                line: 0,
                column: 0,
            })
        }
    };
    from_str(s)
}

/// Serialize `value` as a `String` of CSON text.
///
/// A thin wrapper around [`Document::from_serialize`] +
/// [`Document::to_cson_string`]: default `Style`, no comments, since
/// there's no source document to take either from. See
/// [`Document::from_serialize`] for that trade-off in more detail.
///
/// # Examples
///
/// ```
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Config { name: &'static str, port: u16 }
///
/// let text = cson_edit::to_string(&Config { name: "demo", port: 8080 })?;
/// assert!(text.contains("demo") && text.contains("8080"));
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
pub fn to_string<T>(value: &T) -> ParseResult<String>
where
    T: ?Sized + Serialize,
{
    Ok(Document::from_serialize(value)?.to_cson_string())
}

/// Serialize `value` as a CSON byte vector (UTF-8).
///
/// # Examples
///
/// ```
/// let bytes = cson_edit::to_vec(&[1, 2, 3])?;
/// assert_eq!(cson_edit::from_slice::<Vec<u8>>(&bytes)?, [1, 2, 3]);
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
pub fn to_vec<T>(value: &T) -> ParseResult<Vec<u8>>
where
    T: ?Sized + Serialize,
{
    Ok(to_string(value)?.into_bytes())
}

#[cfg(feature = "std")]
fn io_error(e: std::io::Error) -> ParseError {
    ParseError {
        message: e.to_string(),
        line: 0,
        column: 0,
    }
}

/// Deserialize an instance of `T` from CSON text read from an
/// `io::Read` stream.
///
/// Reads the whole stream into memory first (this crate parses a
/// complete document in one pass, not incrementally), so this offers no
/// advantage over [`from_str`] beyond convenience with an existing
/// reader; there is no streaming/multi-document support.
///
/// # Examples
///
/// ```
/// let port: std::collections::BTreeMap<String, u16> =
///     cson_edit::from_reader(&b"port: 8080"[..])?;
/// assert_eq!(port["port"], 8080);
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub fn from_reader<R, T>(mut reader: R) -> ParseResult<T>
where
    R: std::io::Read,
    T: DeserializeOwned,
{
    let mut buf = String::new();
    match std::io::Read::read_to_string(&mut reader, &mut buf) {
        Ok(_) => from_str(&buf),
        Err(e) => Err(io_error(e)),
    }
}

/// Serialize `value` as CSON text to an `io::Write` stream.
///
/// # Examples
///
/// ```
/// let mut out = Vec::new();
/// cson_edit::to_writer(&mut out, &[1, 2, 3])?;
/// assert_eq!(cson_edit::from_slice::<Vec<u8>>(&out)?, [1, 2, 3]);
/// # Ok::<(), cson_edit::ParseError>(())
/// ```
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub fn to_writer<W, T>(mut writer: W, value: &T) -> ParseResult<()>
where
    W: std::io::Write,
    T: ?Sized + Serialize,
{
    let s = to_string(value)?;
    match std::io::Write::write_all(&mut writer, s.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) => Err(io_error(e)),
    }
}

#[cfg(test)]
mod serde_tests;
#[cfg(test)]
mod tests;
