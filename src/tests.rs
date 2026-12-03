use super::style;
use super::*;
use alloc::string::ToString;

fn value_shape(node: &Node<'_>) -> alloc::string::String {
    fn go(node: &Node<'_>, out: &mut alloc::string::String) {
        match &node.value {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => out.push_str(n.as_str()),
            Value::Str(s) => {
                out.push('"');
                out.push_str(s.as_str());
                out.push('"');
            }
            Value::Array { items, .. } => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    go(item, out);
                }
                out.push(']');
            }
            Value::Object { entries, .. } => {
                out.push('{');
                for (i, e) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    go(&e.key, out);
                    out.push(':');
                    go(&e.value, out);
                }
                out.push('}');
            }
        }
    }
    let mut s = alloc::string::String::new();
    go(node, &mut s);
    s
}

fn all_comments<'a>(doc: &Document<'a>) -> Vec<alloc::string::String> {
    fn collect_from_prefix(prefix: &str, out: &mut Vec<alloc::string::String>) {
        for line in prefix.lines() {
            let t = line.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
    }
    fn go(node: &Node<'_>, out: &mut Vec<alloc::string::String>) {
        collect_from_prefix(&node.prefix, out);
        match &node.value {
            Value::Array { items, trailing } => {
                for item in items {
                    go(item, out);
                }
                collect_from_prefix(trailing, out);
            }
            Value::Object { entries, trailing } => {
                for e in entries {
                    go(&e.key, out);
                    go(&e.value, out);
                }
                collect_from_prefix(trailing, out);
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(&doc.root, &mut out);
    collect_from_prefix(&doc.suffix, &mut out);
    out.sort();
    out
}

type EffectiveStyle = (
    style::Separator,
    style::Quote,
    style::KeyStyle,
    bool,
    bool,
    style::Indent,
    bool,
);

fn effective(style: &Style) -> EffectiveStyle {
    (
        style.separator(),
        style.value_quote(),
        style.key_style(),
        style.commas(),
        style.trailing_comma(),
        style.indent(),
        style.verbatim_strings(),
    )
}

fn assert_invariants(src: &str) {
    let doc1 = parse(src).expect("parse 1");
    let a = doc1.to_cson_string();
    let doc2 = parse(&a).expect("parse a");
    let b = doc2.to_cson_string();

    // 1. Fixpoint from the first run on.
    assert_eq!(
        a, b,
        "not a fixpoint for input:\n{}\n---a---\n{}\n---b---\n{}",
        src, a, b
    );

    // 2. Comments preserved (as a set -- the first run may relocate them).
    let doc0 = parse(src).expect("parse 0");
    assert_eq!(
        all_comments(&doc2),
        all_comments(&doc0),
        "comments lost for input:\n{}",
        src
    );

    // 3. Values unchanged.
    assert_eq!(
        value_shape(doc2.root()),
        value_shape(doc0.root()),
        "value changed for input:\n{}",
        src
    );

    // 4. Style fixpoint: re-parsing the output must detect the same style
    // the writer used to produce it. Compared via the effective getters
    // (defaults applied), not raw `Option` equality: a dimension the
    // original source never exercised (`None`) legitimately becomes
    // `Some(default)` once the writer has to commit to *something* to
    // render it -- that's not drift, it's the first observation.
    assert_eq!(
        effective(doc2.style()),
        effective(doc1.style()),
        "style drifted for input:\n{}",
        src
    );
}

#[test]
fn empty_document() {
    assert_invariants("");
    assert_invariants("   \n\n  ");
}

#[test]
fn only_comments() {
    assert_invariants("# just a comment\n");
    assert_invariants("# one\n\n# two\n");
}

#[test]
fn braced_object_basic() {
    assert_invariants(r#"{"a": 1, "b": 2}"#);
}

#[test]
fn bare_root_object() {
    assert_invariants("a: 1\nb: 2\n");
}

#[test]
fn bare_root_never_for_arrays() {
    assert!(parse("1, 2, 3").is_err());
}

#[test]
fn nested_structures() {
    assert_invariants(r#"{"a": [1, 2, {"c": true}], "b": null}"#);
}

#[test]
fn comment_before_value() {
    assert_invariants("{\n  # leading comment\n  \"a\": 1\n}\n");
}

#[test]
fn comment_after_last_value_before_close() {
    assert_invariants("{\n  \"a\": 1\n  # trailing\n}\n");
}

#[test]
fn trailing_comment_moves_to_line_start() {
    let src = "{\n  \"a\": 1, # inline note\n  \"b\": 2\n}\n";
    let doc = parse(src).unwrap();
    let comments = all_comments(&doc);
    assert_eq!(comments, alloc::vec!["# inline note".to_string()]);
    assert_invariants(src);
}

#[test]
fn closer_line_comment_anchors_to_opener_line() {
    let src = "things: [\n  1,\n  2\n]  # the list\n";
    assert_invariants(src);
    let doc = parse(src).unwrap();
    // the comment must end up as the prefix of the `things` key, not
    // inside the array.
    if let Value::Object { entries, .. } = &doc.root().value {
        assert!(entries[0].key().prefix().contains("the list"));
    } else {
        panic!("expected object root");
    }
}

#[test]
fn multiple_closers_same_line_anchor_to_outer_opener() {
    let src = "a: {\n  b: [\n    1\n  ]\n}  # x\n";
    assert_invariants(src);
    let doc = parse(src).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        assert!(entries[0].key().prefix().contains("# x"));
    } else {
        panic!("expected object root");
    }
}

#[test]
fn blank_lines_between_comments_preserved() {
    let src = "{\n  # first\n\n  # second\n  \"a\": 1\n}\n";
    assert_invariants(src);
}

#[test]
fn empty_array_with_comment() {
    assert_invariants("{\"a\": [\n  # empty but noted\n]}\n");
}

#[test]
fn empty_object_with_comment() {
    assert_invariants("{\n  # nothing here yet\n}\n");
}

#[test]
fn mixed_separators_and_quotes() {
    assert_invariants("'a' = 1, \"b\": 2\n");
}

#[test]
fn bare_keys() {
    assert_invariants("$type = 1\n-foo = 2\n");
}

#[test]
fn bare_string_rejected_as_value() {
    assert!(parse("a: foo").is_err());
}

#[test]
fn trailing_comma_object_and_array() {
    assert_invariants("{\"a\": 1, \"b\": 2,}\n");
    assert_invariants("[1, 2, 3,]\n");
}

#[test]
fn comma_omitted_across_newline() {
    assert_invariants("[\n  1\n  2\n  3\n]\n");
}

#[test]
fn comma_omitted_over_comment() {
    let src = "[\n  1\n  # between\n  2\n]\n";
    assert_invariants(src);
}

#[test]
fn verbatim_string_single_fragment() {
    assert_invariants("a = |hello world\n");
}

#[test]
fn verbatim_string_merges_consecutive_fragments() {
    let src = "a = |hello\n    |world\n";
    let doc = parse(src).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        match &entries[0].value().value {
            Value::Str(s) => assert_eq!(s.as_str(), "hello\nworld"),
            _ => panic!("expected string"),
        }
    } else {
        panic!("expected object root");
    }
    assert_invariants(src);
}

#[test]
fn verbatim_fragments_separated_by_comma_stay_two_values() {
    let src = "[|a\n,|b\n]\n";
    let doc = parse(src).unwrap();
    if let Value::Array { items, .. } = &doc.root().value {
        assert_eq!(items.len(), 2);
    } else {
        panic!("expected array root");
    }
    assert_invariants(src);
}

#[test]
fn verbatim_fragments_separated_by_blank_line_stay_two_values() {
    let src = "[\n  |a\n\n  |b\n]\n";
    let doc = parse(src).unwrap();
    if let Value::Array { items, .. } = &doc.root().value {
        assert_eq!(items.len(), 2);
    } else {
        panic!("expected array root");
    }
    assert_invariants(src);
}

#[test]
fn comment_between_verbatim_fragments_is_not_lost() {
    let src = "a = |hello\n  # note\n  |world\n";
    let doc = parse(src).unwrap();
    assert!(all_comments(&doc).iter().any(|c| c == "# note"));
    assert_invariants(src);
}

#[test]
fn hash_inside_verbatim_fragment_is_not_a_comment() {
    let src = "a = |not # a comment\n";
    let doc = parse(src).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        match &entries[0].value().value {
            Value::Str(s) => assert_eq!(s.as_str(), "not # a comment"),
            _ => panic!("expected string"),
        }
    } else {
        panic!("expected object root");
    }
    assert!(all_comments(&doc).is_empty());
}

#[test]
fn hash_inside_string_literal_is_not_a_comment() {
    let doc = parse("{\"a\": \"x # not a comment\"}").unwrap();
    assert!(all_comments(&doc).is_empty());
}

#[test]
fn crlf_and_lf_treated_as_one_newline() {
    assert_invariants("{\r\n  \"a\": 1,\r\n  \"b\": 2\r\n}\r\n");
    assert_invariants("{\n  \"a\": 1,\r\n  \"b\": 2\n}\n");
}

#[test]
fn big_integers_survive() {
    let src = "{\"a\": 9007199254740993}\n";
    let doc = parse(src).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        match &entries[0].value().value {
            Value::Number(n) => assert_eq!(n.as_str(), "9007199254740993"),
            _ => panic!("expected number"),
        }
    } else {
        panic!("expected object root");
    }
    assert_invariants(src);
}

#[test]
fn numeric_forms() {
    assert_invariants("{\"a\": 1.50, \"b\": 1e3, \"c\": -0}\n");
}

#[test]
fn unicode_escape_equals_literal_char() {
    let doc = parse("{\"a\": \"\\u0041\"}").unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        match &entries[0].value().value {
            Value::Str(s) => assert_eq!(s.as_str(), "A"),
            _ => panic!("expected string"),
        }
    } else {
        panic!("expected object root");
    }
}

#[test]
fn bom_is_stripped() {
    assert_invariants("\u{FEFF}{\"a\": 1}\n");
}

#[test]
fn number_equality_ignores_literal_formatting() {
    let a = Number { raw: "1.50".into() };
    let b = Number { raw: "1.5".into() };
    assert!(a.numeric_eq(&b));
}

#[test]
fn leading_zero_followed_by_digit_is_rejected() {
    assert!(parse("{\"a\": 01}").is_err());
}

#[test]
fn apostrophe_escape_works_in_both_quote_styles() {
    let doc = parse(r#"{"a": "it\'s", "b": 'it\'s'}"#).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        for e in entries {
            match &e.value().value {
                Value::Str(s) => assert_eq!(s.as_str(), "it's"),
                _ => panic!("expected string"),
            }
        }
    } else {
        panic!("expected object root");
    }
}

#[test]
fn double_quoted_strings_handle_surrogate_pairs() {
    // \u escape + surrogate pair, decoded via this crate's own unescape()
    // (see lexer.rs's doc comment on why it's self-contained rather than
    // borrowing serde_json's Read/StrRead, now that this is a standalone
    // crate rather than a module inside that fork).
    let doc = parse(r#"{"a": "😀"}"#).unwrap();
    if let Value::Object { entries, .. } = &doc.root().value {
        match &entries[0].value().value {
            Value::Str(s) => assert_eq!(s.as_str(), "\u{1f600}"),
            _ => panic!("expected string"),
        }
    } else {
        panic!("expected object root");
    }
}

#[test]
fn object_get_finds_last_of_duplicate_keys() {
    // parse() refuses duplicates now, so this needs the lenient door.
    let (doc, _) = parse_lenient(r#"{a: 1, b: 2, a: 3}"#).unwrap();
    let root = doc.root().value();
    match root.get("a").unwrap().value() {
        Value::Number(n) => assert_eq!(n.as_str(), "3"),
        _ => panic!("expected number"),
    }
    assert!(root.get("nope").is_none());
    assert!(root.get_index(0).is_none()); // not an array
}

#[test]
fn object_insert_appends_without_deduping() {
    let mut doc = parse(r#"{a: 1}"#).unwrap();
    doc.root_mut()
        .value_mut()
        .insert("b", Node::new(Value::from_serialize(&2i64).unwrap()))
        .unwrap();
    doc.root_mut()
        .value_mut()
        .insert("a", Node::new(Value::from_serialize(&99i64).unwrap()))
        .unwrap();
    if let Value::Object { entries, .. } = doc.root().value() {
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].key_str(), Some("a"));
        assert_eq!(entries[1].key_str(), Some("b"));
        assert_eq!(entries[2].key_str(), Some("a"));
    } else {
        panic!("expected object");
    }
    assert_eq!(doc.to_cson_string(), "{\n  a: 1,\n  b: 2,\n  a: 99\n}\n");
}

#[test]
fn insert_and_push_reject_the_wrong_variant() {
    let mut arr = Value::Array {
        items: alloc::vec::Vec::new(),
        trailing: Cow::Borrowed(""),
    };
    assert!(arr.insert("x", Node::new(Value::Null)).is_err());
    let mut obj = Value::Object {
        entries: alloc::vec::Vec::new(),
        trailing: Cow::Borrowed(""),
    };
    assert!(obj.push(Node::new(Value::Null)).is_err());
}

#[test]
fn object_remove_middle_entry_moves_its_comments_onto_the_next_key() {
    let mut doc = parse("a: 1\n# about b\nb: 2\nc: 3\n").unwrap();
    let removed = doc.root_mut().value_mut().remove("b").unwrap();
    assert_eq!(removed.prefix(), ""); // relocated, not duplicated
    let text = doc.to_cson_string();
    assert!(text.contains("# about b"));
    assert!(!text.contains("b: 2"));
    // moved onto c's prefix, ahead of c itself
    let reparsed = parse(&text).unwrap();
    if let Value::Object { entries, .. } = reparsed.root().value() {
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].key_str(), Some("c"));
        assert!(entries[1].key().prefix().contains("# about b"));
    } else {
        panic!("expected object");
    }
}

#[test]
fn object_remove_last_entry_moves_its_comments_into_trailing() {
    let mut doc = parse("{\n  a: 1\n  # about b\n  b: 2\n}\n").unwrap();
    doc.root_mut().value_mut().remove("b").unwrap();
    let text = doc.to_cson_string();
    let reparsed = parse(&text).unwrap();
    assert!(text.contains("# about b"));
    if let Value::Object { entries, trailing } = reparsed.root().value() {
        assert_eq!(entries.len(), 1);
        assert!(trailing.contains("# about b"));
    } else {
        panic!("expected object");
    }
}

#[test]
fn object_remove_missing_key_is_a_no_op() {
    let mut doc = parse(r#"{a: 1}"#).unwrap();
    assert!(doc.root_mut().value_mut().remove("nope").is_none());
}

#[test]
fn array_remove_index_moves_its_comment_onto_the_next_element() {
    let mut doc = parse("[\n  1\n  # about two\n  2\n  3\n]\n").unwrap();
    let removed = doc.root_mut().value_mut().remove_index(1).unwrap();
    assert_eq!(removed.prefix(), "");
    let text = doc.to_cson_string();
    let reparsed = parse(&text).unwrap();
    if let Value::Array { items, .. } = reparsed.root().value() {
        assert_eq!(items.len(), 2);
        assert!(items[1].prefix().contains("# about two"));
    } else {
        panic!("expected array");
    }
}

#[test]
fn array_remove_last_index_moves_its_comment_into_trailing() {
    let mut doc = parse("[\n  1\n  # about two\n  2\n]\n").unwrap();
    doc.root_mut().value_mut().remove_index(1).unwrap();
    let text = doc.to_cson_string();
    let reparsed = parse(&text).unwrap();
    if let Value::Array { items, trailing } = reparsed.root().value() {
        assert_eq!(items.len(), 1);
        assert!(trailing.contains("# about two"));
    } else {
        panic!("expected array");
    }
}

#[test]
fn array_push_and_get_index() {
    let mut doc = parse(r#"[1, 2]"#).unwrap();
    doc.root_mut()
        .value_mut()
        .push(Node::new(Value::from_serialize(&3i64).unwrap()))
        .unwrap();
    let root = doc.root().value();
    assert_eq!(
        root.get_index(2).unwrap().value(),
        &Value::from_serialize(&3i64).unwrap()
    );
    assert!(root.get_index(3).is_none());
}

#[test]
fn into_owned_document_outlives_the_string_it_was_parsed_from() {
    let src = "# header\nname: \"svc\"  # trailing\nnested: {\n  # about n\n  n: 1.50\n}\nlist: [1, 2]\n# suffix\n";
    let expected = parse(src).unwrap().to_cson_string();

    let owned: Document<'static> = {
        let text = alloc::string::String::from(src);
        parse(&text).unwrap().into_owned()
        // `text` is dropped here; `owned` must not be borrowing it
    };

    assert_eq!(owned.to_cson_string(), expected);
    assert!(owned.to_cson_string().contains("# header"));
    assert!(owned.to_cson_string().contains("# about n"));
    assert!(owned.to_cson_string().contains("# suffix"));
    assert!(owned.to_cson_string().contains("1.50"));
}

#[test]
fn into_owned_keeps_style_and_stays_editable() {
    let owned = {
        let text = alloc::string::String::from("a = 1\n# about b\nb = 2\n");
        parse(&text).unwrap().into_owned()
    };
    assert_eq!(owned.style().separator(), style::Separator::Equals);

    let mut owned = owned;
    owned
        .root_mut()
        .value_mut()
        .get_mut("a")
        .unwrap()
        .set_value(Value::from_serialize(&9i64).unwrap());
    owned.root_mut().value_mut().remove("b").unwrap();

    let text = owned.to_cson_string();
    assert!(text.contains("a = 9"));
    assert!(text.contains("# about b")); // migrated on delete, as always
    parse(&text).unwrap();
}

#[test]
fn into_owned_is_idempotent_and_cheap_on_an_already_owned_document() {
    let once = {
        let text = alloc::string::String::from("# c\nx: 1\n");
        parse(&text).unwrap().into_owned()
    };
    let twice = once.clone().into_owned();
    assert_eq!(once.to_cson_string(), twice.to_cson_string());
    assert_eq!(once, twice);
}

#[test]
fn removing_the_last_entry_of_a_bare_root_keeps_its_comment() {
    // Regression: the writer used to pass "" instead of the bare root
    // object's `trailing` slot, so a comment migrated there by
    // Value::remove (or merge_from) vanished on write. The parser never
    // fills that slot itself -- end-of-file trivia goes to
    // Document::suffix -- so only a deletion can reach it.
    let mut doc = parse("a: 1\n# about b\nb: 2\n").unwrap();
    assert!(doc.bare_root());
    doc.root_mut().value_mut().remove("b").unwrap();

    let text = doc.to_cson_string();
    assert!(
        text.contains("# about b"),
        "comment lost on write: {text:?}"
    );
    assert_eq!(all_comments(&parse(&text).unwrap()), all_comments(&doc));
    // still a fixpoint
    assert_eq!(parse(&text).unwrap().to_cson_string(), text);
}

#[test]
fn bare_root_entries_start_at_the_left_margin() {
    // Regression: a bare root's entries were written one level deep, as
    // if inside braces that aren't there.
    let doc = parse("a: 1\nb: {c: 2}\n").unwrap();
    assert_eq!(doc.to_cson_string(), "a: 1\nb: {\n  c: 2\n}\n");
    assert_invariants("a: 1\nb: {c: 2}\n");
}

#[test]
fn set_bare_root_drops_and_restores_the_outer_braces() {
    let mut doc = parse("{\n  a: 1\n  b: 2\n}\n").unwrap();
    assert!(!doc.bare_root());

    doc.set_bare_root(true).unwrap();
    let bare = doc.to_cson_string();
    // No commas: this source omitted them, so Style latched commas = false.
    // (from_serialize starts from Style::default(), which writes them.)
    assert_eq!(bare, "a: 1\nb: 2\n");
    // and the result is a document that parses back as a bare root
    assert!(parse(&bare).unwrap().bare_root());

    doc.set_bare_root(false).unwrap();
    assert!(doc.to_cson_string().starts_with('{'));
}

#[test]
fn set_bare_root_refuses_a_non_object_root() {
    // Writing a brace-less array would emit a file that cannot be parsed
    // back -- CSON allows a bare root only for objects.
    let mut doc = parse("[1, 2]").unwrap();
    assert!(doc.set_bare_root(true).is_err());
    assert!(!doc.bare_root(), "the flag must stay untouched on error");
    assert_eq!(doc.to_cson_string(), "[\n  1,\n  2\n]\n");

    let mut scalar = parse("{\"a\": 1}").unwrap();
    scalar
        .root_mut()
        .set_value(Value::from_serialize(&7i64).unwrap());
    assert!(scalar.set_bare_root(true).is_err());
}

#[test]
fn set_bare_root_keeps_comments_and_stays_a_fixpoint() {
    let mut doc = parse("{\n  # about a\n  a: 1\n  b: 2  # inline\n}\n").unwrap();
    doc.set_bare_root(true).unwrap();

    let a = doc.to_cson_string();
    assert!(a.contains("# about a"));
    assert!(a.contains("# inline"));
    assert_eq!(
        parse(&a).unwrap().to_cson_string(),
        a,
        "invariant 1: fixpoint"
    );
    assert_eq!(all_comments(&parse(&a).unwrap()), all_comments(&doc));
}

#[test]
fn numeric_eq_compares_integers_exactly_not_through_f64() {
    // Every f64 has a 53-bit mantissa, so these two differ by one but are
    // the same f64. merge_from asks numeric_eq whether a value changed,
    // so comparing through f64 silently dropped edits to big integers --
    // in the one crate whose Number keeps raw text to avoid exactly that.
    let a = Number {
        raw: "9007199254740993".into(),
    };
    let b = Number {
        raw: "9007199254740992".into(),
    };
    assert_eq!(a.raw.parse::<f64>().unwrap(), b.raw.parse::<f64>().unwrap());
    assert!(!a.numeric_eq(&b));

    assert!(Number {
        raw: "-9007199254740993".into()
    }
    .numeric_eq(&Number {
        raw: "-9007199254740993".into()
    }));
    // u64 beyond i64 still compares exactly (i128 covers both ranges)
    assert!(!Number {
        raw: "18446744073709551615".into()
    }
    .numeric_eq(&Number {
        raw: "18446744073709551614".into()
    }));

    // and the formatting-insensitive cases still hold
    assert!(Number { raw: "1.50".into() }.numeric_eq(&Number { raw: "1.5".into() }));
    assert!(Number { raw: "1e3".into() }.numeric_eq(&Number { raw: "1000".into() }));
    assert!(Number { raw: "-0".into() }.numeric_eq(&Number { raw: "0".into() }));
}

#[test]
fn nesting_beyond_the_depth_limit_is_an_error_not_a_stack_overflow() {
    // Unbounded recursive descent aborted the process on deep input --
    // uncatchable, and a denial of service for anyone parsing input they
    // did not write.
    let ok = alloc::format!("{}{}", "[".repeat(128), "]".repeat(128));
    assert!(parse(&ok).is_ok(), "128 levels must still parse");

    for depth in [129usize, 10_000] {
        let deep = alloc::format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let err = parse(&deep).expect_err("must be refused");
        assert!(err.message().contains("nesting too deep"), "got {err}");

        let deep_obj = alloc::format!("{}1{}", "{a:".repeat(depth), "}".repeat(depth));
        assert!(parse(&deep_obj).is_err(), "objects are bounded too");
    }
}

#[test]
fn scalar_accessors_read_values_without_matching_variants() {
    let doc = parse("s: \"txt\"\nb: true\ni: -42\nu: 18446744073709551615\nf: 1.50\nn: null\na: [1]\no: {k: 1}\n").unwrap();
    let root = doc.root().value();
    let v = |k: &str| root.get(k).unwrap().value();

    assert_eq!(v("s").as_str(), Some("txt"));
    assert_eq!(v("b").as_bool(), Some(true));
    assert_eq!(v("i").as_i64(), Some(-42));
    assert_eq!(v("u").as_u64(), Some(u64::MAX)); // beyond i64, kept exactly
    assert_eq!(v("f").as_f64(), Some(1.5));
    assert!(v("n").is_null());
    assert_eq!(v("a").as_array().map(|a| a.len()), Some(1));
    assert_eq!(v("o").as_object().map(|o| o.len()), Some(1));

    // wrong variant -> None, never a panic
    assert_eq!(v("s").as_i64(), None);
    assert_eq!(v("i").as_str(), None);
    assert_eq!(v("i").as_u64(), None); // negative does not fit u64
    assert_eq!(v("f").as_i64(), None); // fractional does not fit i64
    assert_eq!(v("o").as_array(), None);
    assert!(!v("s").is_null());

    // and they chain, which is the point
    assert_eq!(
        root.get("o")
            .unwrap()
            .value()
            .get("k")
            .unwrap()
            .value()
            .as_i64(),
        Some(1)
    );
}

#[test]
fn edit_errors_carry_no_position_and_say_so() {
    let mut doc = parse("a: 1").unwrap();
    let err = doc
        .root_mut()
        .value_mut()
        .push(Node::new(Value::Null))
        .unwrap_err();
    assert_eq!(err.line(), 0, "an edit error has no place in a file");
    assert_eq!(err.column(), 0);
    assert!(err.message().contains("array"));
    // Display omits the meaningless "at line 0 column 0"
    assert_eq!(alloc::format!("{err}"), err.message());

    // a syntax error still carries its position
    let syntax = parse("{\"a\" 1}").unwrap_err();
    assert!(syntax.line() > 0 && syntax.column() > 0);
    assert!(alloc::format!("{syntax}").contains("line"));
}

#[test]
fn duplicate_keys_are_reported_with_their_paths() {
    let (doc, reported) = parse_lenient(
        "a: 1\nb: 2\na: 3\nserver: {\n  host: \"x\"\n  host: \"y\"\n}\nhosts: [{n: 1}, {n: 1, n: 2}]\n",
    )
    .unwrap();
    assert_eq!(doc.duplicate_keys(), ["a", "server.host", "hosts[1].n"]);
    // parse_lenient hands back the same list, so waiving the rule cannot
    // quietly swallow the problem.
    assert_eq!(reported, doc.duplicate_keys());

    let err = doc.validate().unwrap_err();
    assert!(err.message().contains("duplicate key `a`"), "got {err}");
    assert!(err.message().contains("2 more"), "got {err}");
}

#[test]
fn a_conforming_document_validates() {
    let doc = parse("a: 1\nserver: { host: \"x\" }\nlist: [1, 2, {k: 3}]\n").unwrap();
    assert!(doc.duplicate_keys().is_empty());
    assert!(doc.validate().is_ok());
}

#[test]
fn a_key_repeated_three_times_is_reported_once() {
    let (doc, _) = parse_lenient("a: 1\na: 2\na: 3\n").unwrap();
    assert_eq!(doc.duplicate_keys(), ["a"]);
    assert!(doc
        .validate()
        .unwrap_err()
        .message()
        .contains("duplicate key `a`"));
}

#[test]
fn the_same_key_in_sibling_objects_is_not_a_duplicate() {
    let doc = parse("one: { k: 1 }\ntwo: { k: 2 }\n").unwrap();
    assert!(
        doc.duplicate_keys().is_empty(),
        "got {:?}",
        doc.duplicate_keys()
    );
}

#[test]
fn parse_refuses_a_duplicate_key_and_names_its_path() {
    // CSON inherits JSON's unique-key requirement; parse() applies it.
    let err = parse("a: 1\nb: 2\na: 3\n").unwrap_err();
    assert!(err.message().contains("duplicate key `a`"), "got {err}");

    let nested = parse("server: {\n  host: \"x\"\n  host: \"y\"\n}\n").unwrap_err();
    assert!(nested.message().contains("server.host"), "got {nested}");

    // The check runs on the finished tree, so there is no position to
    // report -- the path stands in for it, and Display says only that.
    assert_eq!(err.line(), 0);
    assert_eq!(alloc::format!("{err}"), err.message());

    // A conforming document is unaffected.
    assert!(parse("one: { k: 1 }\ntwo: { k: 2 }\n").is_ok());
}

#[test]
fn the_typed_entry_points_inherit_the_strictness() {
    // from_str goes through parse, so a map target no longer silently
    // keeps the last of two duplicate keys.
    type Map = alloc::collections::BTreeMap<alloc::string::String, i64>;
    assert!(crate::from_str::<Map>("{a: 1, a: 2}").is_err());
    assert!(crate::from_str::<Map>("{a: 1, b: 2}").is_ok());
}

#[test]
fn parse_lenient_accepts_a_conforming_document_with_an_empty_report() {
    let (doc, reported) = parse_lenient("a: 1\nb: 2\n").unwrap();
    assert!(reported.is_empty());
    assert!(doc.validate().is_ok());
    // and it is an ordinary document otherwise
    assert_eq!(doc.to_cson_string(), "a: 1\nb: 2\n");
}

#[test]
fn a_map_target_takes_the_last_duplicate_like_the_tree_does() {
    // Last wins, as in serde_json and most JSON implementations. Only
    // parse_lenient can produce such a document, and it hands the
    // duplicates back -- and the tree and map paths must agree.
    let (doc, reported) = parse_lenient("host: \"a\"\nhost: \"b\"\n").unwrap();
    assert_eq!(reported, ["host"]);

    let from_tree = doc.root().value().get("host").unwrap().value().as_str();
    let as_map: alloc::collections::BTreeMap<alloc::string::String, alloc::string::String> =
        doc.deserialize().unwrap();

    assert_eq!(from_tree, Some("b"));
    assert_eq!(
        as_map.get("host").map(|s| s.as_str()),
        Some("b"),
        "map must agree with the tree"
    );
}

#[test]
fn a_struct_target_still_refuses_a_duplicate() {
    // Deliberately not last-wins: a struct names its fields, so a
    // repeated one is a mistake worth an error rather than a silent pick.
    #[derive(Debug, serde::Deserialize)]
    struct H {
        #[allow(dead_code)]
        host: alloc::string::String,
    }
    let (doc, _) = parse_lenient("host: \"a\"\nhost: \"b\"\n").unwrap();
    let err = doc.deserialize::<H>().unwrap_err();
    assert!(err.message().contains("duplicate field"), "got {err}");
}

#[test]
fn deduplicating_a_map_target_does_not_disturb_ordinary_documents() {
    let doc = parse("b: 2\na: 1\nc: 3\n").unwrap();
    let map: alloc::collections::BTreeMap<alloc::string::String, i64> = doc.deserialize().unwrap();
    assert_eq!(map.len(), 3);
    assert_eq!(map.get("a"), Some(&1));
    // and a map with a non-string key cannot occur, but an empty object must still work
    let empty = parse("{}").unwrap();
    let m: alloc::collections::BTreeMap<alloc::string::String, i64> = empty.deserialize().unwrap();
    assert!(m.is_empty());
}

#[test]
fn a_key_starting_with_a_bom_is_quoted_so_it_survives_a_rewrite() {
    // Found by fuzzing: U+FEFF is a valid id-start, so `\u{FEFF}a = 1` is
    // a legal bare key -- but written back at the start of a bare-root
    // document it was re-read as a BOM and the key changed.
    let doc = parse("{\u{FEFF}a: 1}").unwrap();
    let mut doc = doc;
    doc.set_bare_root(true).unwrap();
    let first = doc.to_cson_string();
    let again = parse(&first).unwrap();
    assert_eq!(again.to_cson_string(), first);
    assert!(again.root().value().get("\u{FEFF}a").is_some());
}

#[test]
fn every_path_agrees_that_the_last_duplicate_wins() {
    use serde::Serialize;
    let src = "host: \"a\"\nport: 1\nhost: \"b\"\n";

    // get / get_mut
    let (mut doc, _) = parse_lenient(src).unwrap();
    assert_eq!(
        doc.root().value().get("host").unwrap().value().as_str(),
        Some("b")
    );
    doc.root_mut()
        .value_mut()
        .get_mut("host")
        .unwrap()
        .set_value(Value::Bool(true));
    assert_eq!(doc.to_cson_string(), "host: \"a\"\nport: 1\nhost: true\n");

    // remove takes the last one and leaves the first
    let (mut doc, _) = parse_lenient(src).unwrap();
    let removed = doc.root_mut().value_mut().remove("host").unwrap();
    assert_eq!(removed.value().as_str(), Some("b"));
    assert_eq!(
        doc.root().value().get("host").unwrap().value().as_str(),
        Some("a")
    );

    // merge_from merges into the last and leaves the earlier one alone
    #[derive(Serialize)]
    struct C {
        host: &'static str,
        port: u16,
    }
    let (mut doc, _) = parse_lenient(src).unwrap();
    doc.merge_from(&C { host: "c", port: 1 }).unwrap();
    assert_eq!(doc.to_cson_string(), "host: \"a\"\nport: 1\nhost: \"c\"\n");
}
