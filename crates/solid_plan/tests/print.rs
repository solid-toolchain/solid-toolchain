//! The sink coercion table and the class tokens (`solid_plan::effective::print`, FACTS2 P):
//! the table's rows, the client and server class forms apart, and `tokens`' flags. Runtime
//! agreement (every answer rendered under Solid 2.0.4) is `solid_equiv/tests/printed.rs`.

use std::sync::Arc;

use solid_plan::effective::print::{Printed, Unprinted, print, tokens};
use solid_plan::effective::{Mode, Sink};
use solid_semantic::values::{Const, Value};

fn text(text: &str) -> Printed {
    Printed::Text(Arc::from(text))
}

fn string(text: &str) -> Const {
    Const::String(Arc::from(text))
}

fn array(items: Vec<Const>) -> Value {
    Value::Known(Const::Array(items.into()))
}

#[test]
fn class_rows() {
    let known = |value: Const| Value::Known(value);
    let class = |mode: Mode, value: Value| print(&Sink::Class, mode, &value);
    assert_eq!(class(Mode::Dom, known(Const::Null)), Printed::Absent);
    assert_eq!(class(Mode::Ssr, known(Const::Undefined)), Printed::Absent);
    assert_eq!(class(Mode::Dom, known(Const::Bool(false))), Printed::Absent);
    assert_eq!(class(Mode::Ssr, known(Const::Bool(false))), text(""));
    assert_eq!(class(Mode::Dom, known(Const::Number(0.0))), text("0"));
    assert_eq!(class(Mode::Dom, known(string(" a  b "))), text(" a  b "));
    // The client and the server differ on `false`: a hydrating client keeps the server's.
    assert_eq!(
        class(Mode::DomHydratable, known(Const::Bool(false))),
        Printed::Unknown(Unprinted::Mode)
    );
    // Arrays: falsy items but `0` dropped, keys once, integer keys first, `__proto__` and
    // `undefined` gone.
    let items = array(vec![
        string("b"),
        Const::Bool(true),
        string("a"),
        Const::Number(0.0),
        string(""),
        string("2"),
        string("b"),
        string("__proto__"),
        string("undefined"),
        Const::Null,
    ]);
    assert_eq!(class(Mode::Dom, items.clone()), text("0 2 b a"));
    assert_eq!(class(Mode::Ssr, items), text("0 2 b a"));
    // The client splits a key on JavaScript's `\s` after a `trim`; the server keeps it whole.
    let spaced = array(vec![string("a\u{a0}b"), string(" c ")]);
    assert_eq!(class(Mode::Dom, spaced.clone()), text("a b c"));
    assert_eq!(class(Mode::Ssr, spaced.clone()), text("a\u{a0}b  c "));
    assert_eq!(
        class(Mode::DomHydratable, spaced),
        Printed::Unknown(Unprinted::Mode)
    );
    // No class at all: absent on the client, empty on the server.
    assert_eq!(class(Mode::Dom, array(vec![])), Printed::Absent);
    assert_eq!(class(Mode::Ssr, array(vec![Const::Bool(true)])), text(""));
    // A choice prints each outcome once.
    let choice = Value::OneOf(vec![string("a"), Const::Null, string("a ")].into());
    assert_eq!(
        class(Mode::Dom, choice),
        Printed::OneOf(vec![Some(Arc::from("a")), None, Some(Arc::from("a "))].into())
    );
    assert_eq!(
        class(Mode::Dom, Value::Dynamic(solid_semantic::Source::Call)),
        Printed::Unknown(Unprinted::Value)
    );
    assert_eq!(
        class(Mode::Universal, known(string("a"))),
        Printed::Unknown(Unprinted::Mode)
    );
}

#[test]
fn attribute_and_style_rows() {
    let title = Sink::Attribute("title".into());
    let known = |value: Const| Value::Known(value);
    assert_eq!(
        print(&title, Mode::Dom, &known(Const::Bool(true))),
        text("")
    );
    assert_eq!(
        print(&title, Mode::Ssr, &known(Const::Bool(false))),
        Printed::Absent
    );
    assert_eq!(
        print(&title, Mode::DomHydratable, &known(Const::Number(-0.0))),
        text("0")
    );
    assert_eq!(
        print(
            &title,
            Mode::Dom,
            &array(vec![string("a"), Const::Null, string("b")])
        ),
        text("a,,b")
    );
    assert_eq!(
        print(&Sink::Style, Mode::Dom, &known(string("color: red"))),
        Printed::Unknown(Unprinted::Normalized)
    );
    assert_eq!(
        print(&Sink::Style, Mode::Ssr, &known(string("color: red"))),
        text("color: red")
    );
    assert_eq!(
        print(&Sink::Content, Mode::Dom, &known(string("x"))),
        Printed::Unknown(Unprinted::Sink)
    );
}

#[test]
fn tokens_split_as_html_and_flag_what_javascript_splits_apart() {
    let plain = tokens(" btn\tbtn-primary\n active ");
    assert_eq!(plain.list, ["btn", "btn-primary", "active"]);
    assert!(plain.clean && !plain.quirky);
    // An NBSP, a vertical tab, U+3000, U+FEFF, a control character: HTML keeps them inside a
    // token, JavaScript's `\s` (the array and object forms) splits there.
    for text in ["a\u{a0}b", "a\u{b}b", "a\u{3000}b", "\u{feff}a", "a\u{1}b"] {
        let found = tokens(text);
        assert!(!found.clean, "{text:?}");
        assert_eq!(found.list.len(), 1, "{text:?}");
    }
    // U+0085 is neither (rev5-facts-pr33 G6b).
    assert!(tokens("a\u{85}b").list.len() == 1);
    for text in ["a undefined", "__proto__", "x constructor"] {
        assert!(tokens(text).quirky, "{text:?}");
    }
    assert_eq!(tokens("").list, Vec::<String>::new());
}

/// PR #68 review, finding 4: the server's text reaches the attribute through the HTML parser,
/// which turns a carriage return into a line feed and a NUL into U+FFFD.
#[test]
fn what_the_parser_changes_is_not_the_servers_text() {
    for value in ["a\rb", "a\r\nb", "a\0b"] {
        let known = Value::Known(string(value));
        for sink in [Sink::Class, Sink::Attribute("title".into()), Sink::Style] {
            for mode in [Mode::Ssr, Mode::SsrHydratable] {
                assert_eq!(
                    print(&sink, mode, &known),
                    Printed::Unknown(Unprinted::Parsed),
                    "{value:?} {sink:?} {mode:?}"
                );
            }
            // A hydrating client keeps the server's attribute (a style has its own reason).
            assert!(
                matches!(
                    print(&sink, Mode::DomHydratable, &known),
                    Printed::Unknown(_)
                ),
                "{value:?} {sink:?}"
            );
        }
        // The fresh client's `setAttribute` keeps both.
        assert_eq!(print(&Sink::Class, Mode::Dom, &known), text(value));
    }
    assert_eq!(
        print(
            &Sink::Class,
            Mode::Ssr,
            &array(vec![string("a\rb"), string("c")])
        ),
        Printed::Unknown(Unprinted::Parsed)
    );
    // A line feed and a form feed come back as written.
    assert_eq!(
        print(&Sink::Class, Mode::Ssr, &Value::Known(string("a\nb\u{c}c"))),
        text("a\nb\u{c}c")
    );
}

/// PR #68 review, finding 4: the client applies an array as a difference against the previous
/// write, so a choice between arrays (or an array and `true`) depends on the order of writes.
#[test]
fn a_choice_of_class_lists_depends_on_the_previous_write() {
    let list = |names: &[&str]| Const::Array(names.iter().map(|name| string(name)).collect());
    let choice = |values: Vec<Const>| Value::OneOf(values.into());
    for mode in [Mode::Dom, Mode::DomHydratable] {
        for value in [
            choice(vec![list(&["a", "b"]), list(&["b"])]),
            choice(vec![list(&["b"]), list(&[])]),
            choice(vec![list(&["a"]), Const::Bool(true)]),
            choice(vec![string("x"), list(&["a"]), list(&["b"])]),
        ] {
            assert_eq!(
                print(&Sink::Class, mode, &value),
                Printed::Unknown(Unprinted::Previous),
                "{value:?} {mode:?}"
            );
        }
    }
    // One array beside a string, `null` or `false`: each step starts from a removed or
    // replaced attribute.
    assert_eq!(
        print(
            &Sink::Class,
            Mode::Dom,
            &choice(vec![list(&["a", "b"]), string("c")])
        ),
        Printed::OneOf([Some(Arc::from("a b")), Some(Arc::from("c"))].into())
    );
    assert_eq!(
        print(
            &Sink::Class,
            Mode::Dom,
            &choice(vec![Const::Null, list(&["b"])])
        ),
        Printed::OneOf([None, Some(Arc::from("b"))].into())
    );
    // The server renders once: no previous write.
    assert_eq!(
        print(
            &Sink::Class,
            Mode::Ssr,
            &choice(vec![list(&["a", "b"]), list(&["b"])])
        ),
        Printed::OneOf([Some(Arc::from("a b")), Some(Arc::from("b"))].into())
    );
    // Another sink has no class list.
    assert!(matches!(
        print(
            &Sink::Attribute("title".into()),
            Mode::Dom,
            &choice(vec![list(&["a", "b"]), list(&["b"])])
        ),
        Printed::OneOf(_)
    ));
}

/// PR #68 review, finding 7: one item holding many names is split once, each name looked up
/// once (a set, not a scan of the names so far), in order, repeats dropped.
#[test]
fn many_names_in_one_item_are_kept_once_in_order() {
    let count = 4096;
    let mut item = String::new();
    for index in 0..count {
        item.push_str(&format!("n{index} n{} ", index / 2));
    }
    let expected: Vec<String> = (0..count).map(|index| format!("n{index}")).collect();
    assert_eq!(
        print(&Sink::Class, Mode::Dom, &array(vec![string(&item)])),
        text(&expected.join(" "))
    );
}

mod style_declarations {
    use solid_plan::effective::print::{Declaration, StyleText, Undeclared, style_declarations};

    fn declarations(pairs: &[(&str, &str)]) -> StyleText {
        StyleText::Declarations(
            pairs
                .iter()
                .map(|(name, value)| Declaration {
                    name: (*name).to_owned(),
                    value: (*value).to_owned(),
                })
                .collect(),
        )
    }

    fn unknown(why: Undeclared) -> StyleText {
        StyleText::Unknown(why)
    }

    #[test]
    fn plain_declarations() {
        assert_eq!(
            style_declarations("color: red; width: 1px"),
            declarations(&[("color", "red"), ("width", "1px")])
        );
        // A custom property's case kept; runs of white space one space, as the markup's
        // normalization leaves them.
        assert_eq!(
            style_declarations("color:Red;\n  --My-X: a b;\tmargin: 1px\n\t2px"),
            declarations(&[("color", "Red"), ("--My-X", "a b"), ("margin", "1px 2px")])
        );
        assert_eq!(style_declarations(""), declarations(&[]));
        // The first `:` splits; parentheses and brackets hold no `;`.
        assert_eq!(
            style_declarations(
                "background: url(x:y) calc(1px + 2px); grid-template-columns: [a] 1fr"
            ),
            declarations(&[
                ("background", "url(x:y) calc(1px + 2px)"),
                ("grid-template-columns", "[a] 1fr")
            ])
        );
        assert_eq!(
            style_declarations("_x: 1; -webkit-line-clamp: 2"),
            declarations(&[("_x", "1"), ("-webkit-line-clamp", "2")])
        );
    }

    #[test]
    fn what_has_no_plain_object() {
        assert_eq!(
            style_declarations("--x:; color: red"),
            unknown(Undeclared::EmptyCustom)
        );
        assert_eq!(
            style_declarations("--x: ;"),
            unknown(Undeclared::EmptyCustom)
        );
        assert_eq!(
            style_declarations("color: red !important"),
            unknown(Undeclared::Priority)
        );
        for text in [
            "content: 'a'",
            "content: \"a\"",
            "color: r\\65 d",
            "color: red /* c */",
        ] {
            assert_eq!(
                style_declarations(text),
                unknown(Undeclared::Token),
                "{text}"
            );
        }
        for text in [
            "a: url(a;b)",
            "a: [b;c]",
            "a: (b",
            "a: b)",
            "a: [b)",
            "a: (b]",
            "a { b }",
        ] {
            assert_eq!(
                style_declarations(text),
                unknown(Undeclared::Structure),
                "{text}"
            );
        }
        for text in [
            "color",
            "1x: 2",
            "-1x: 2",
            "--: 1",
            "-: 1",
            "a b: 1",
            "@media: x",
            "c\u{e9}: 1",
        ] {
            assert_eq!(
                style_declarations(text),
                unknown(Undeclared::Name),
                "{text}"
            );
        }
        for text in [
            "color: red\r",
            "font-family: a\u{a0}b",
            "color: r\u{b}ed",
            "color: r\u{0}ed",
            "background: url(a: b)",
            "--x: a  b",
            "--x: a\tb",
            "--x: a\nb",
            "--x: a: b",
        ] {
            assert_eq!(
                style_declarations(text),
                unknown(Undeclared::Rewritten),
                "{text:?}"
            );
        }
        assert_eq!(
            style_declarations("color: red; COLOR: blue"),
            unknown(Undeclared::Repeated)
        );
        assert_eq!(
            style_declarations("--x: 1; --x: 2"),
            unknown(Undeclared::Repeated)
        );
        // A custom property's case is its own: two names.
        assert_eq!(
            style_declarations("--x: 1; --X: 2"),
            declarations(&[("--x", "1"), ("--X", "2")])
        );
    }

    /// Up to its bound, one pass and one lookup per declaration; past it, nothing is read.
    #[test]
    fn the_object_prints_the_strings_text() {
        // sol-pr25 3: the declarations are plain, but the object literal of them prints
        // another text than the string does (`name:value` joined by `;`, against the string
        // normalized): a selector on `style`, `getAttribute` and the hydrated DOM read the text.
        for text in [
            // A trailing `;`: the server keeps it (`[style="color:red;"]` matches it).
            "color:red;",
            "color: red; width : 1px;",
            // A doubled or leading `;`, an empty part, a standard property's empty declaration.
            "color:red;;width:3px",
            ";color:red",
            " ; ",
            ";",
            "color:; width: 1px",
            // White space before a name, a `:` or a `;`, or at the end.
            " color:red",
            "color :red",
            "color:red ;width:3px",
            "color:red ",
            "color: red;\n  width: 1px;",
            // An uppercase letter in a standard name (the object's key is lower-cased).
            "COLOR:red",
            "Color:red;--x:1",
        ] {
            assert_eq!(
                style_declarations(text),
                unknown(Undeclared::Respelled),
                "{text:?}"
            );
        }
        // What the normalization itself drops is the same text: the white space after a `:`
        // or a `;`, a run of it inside a value.
        for (text, list) in [
            ("color: red", &[("color", "red")][..]),
            (
                "color:red;  width:\t3px",
                &[("color", "red"), ("width", "3px")],
            ),
            ("margin:1px   2px", &[("margin", "1px 2px")]),
            ("--X:1;color:Red", &[("--X", "1"), ("color", "Red")]),
        ] {
            assert_eq!(style_declarations(text), declarations(list), "{text:?}");
            // The object's text is the normalized string, byte for byte.
            let object: Vec<String> = list.iter().map(|(n, v)| format!("{n}:{v}")).collect();
            assert_eq!(
                object.join(";"),
                solid_html::normalize_attribute_value("style", text),
                "{text:?}"
            );
        }
    }

    #[test]
    fn style_names_and_values() {
        use solid_plan::effective::print::{StyleName, Unnamed, plain_style_value, style_name};
        // A plain identifier: the name `setProperty` and the CSS parser both look up.
        for (key, name) in [
            ("color", "color"),
            ("COLOR", "color"),
            ("fontSize", "fontsize"),
            ("font-size", "font-size"),
            ("-webkit-transform", "-webkit-transform"),
            ("WebkitTransform", "webkittransform"),
            ("_x", "_x"),
        ] {
            assert_eq!(
                style_name(key),
                StyleName::Property(name.to_owned()),
                "{key:?}"
            );
        }
        for key in ["--x", "--My-Var", "--1", "---"] {
            assert_eq!(style_name(key), StyleName::Custom, "{key:?}");
        }
        // sol-pr25 1: the CSS parser trims, unescapes and skips comments; `setProperty` does not.
        for key in [
            " coLor ",
            "font-size ",
            "\tcolor",
            "\\63olor",
            "font\\2d size",
            "font-/**/size",
            "col\u{f6}r",
            "color\u{a0}",
            "color:red;width",
            "color!",
            "1color",
            "-1x",
            "--",
            "-",
            "",
            "--a b",
        ] {
            assert_eq!(
                style_name(key),
                StyleName::Unknown(Unnamed::Spelling),
                "{key:?}"
            );
        }
        // A value that stays inside its declaration, whatever follows it in the markup.
        for value in [
            "", "10px", "1px 2px", "red", "#fff", "1.5", "50%", "a, b", "-1px", "+1", "a_b",
        ] {
            assert!(plain_style_value(value), "{value:?}");
        }
        for value in [
            "1;font-size:30px",
            "a(",
            "calc(1px)",
            "/*",
            "a/b",
            "\"a\"",
            "'a",
            "a\\3b b",
            "red !important",
            "a{",
            "a}",
            "[a]",
            "a:b",
            "a\nb",
            "a\tb",
            "caf\u{e9}",
            "a<b",
            "a&b",
        ] {
            assert!(!plain_style_value(value), "{value:?}");
        }
    }

    #[test]
    fn long_texts() {
        use solid_plan::effective::print::MAX_STYLE_TEXT;
        let text: String = (0..300).map(|i| format!("--v{i:03}: 1; ")).collect();
        let text = text.trim_end_matches("; ");
        assert!(text.len() <= MAX_STYLE_TEXT);
        let StyleText::Declarations(list) = style_declarations(text) else {
            panic!("plain");
        };
        assert_eq!(list.len(), 300);
        let long = "a".repeat(MAX_STYLE_TEXT + 1);
        assert_eq!(style_declarations(&long), unknown(Undeclared::Long));
    }
}
