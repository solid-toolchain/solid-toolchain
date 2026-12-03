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
