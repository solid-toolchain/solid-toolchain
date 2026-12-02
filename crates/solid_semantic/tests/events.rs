//! `solid_semantic::events`: how Solid 2 binds a handler-like name, what a value is known to be,
//! and the declared handler names.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttributeItem, JSXAttributeName, Statement};
use solid_kernel::SourceType;
use solid_semantic::events::{
    AttributePath, Binding, HANDLERS, ReactSpelling, Value, attribute_path, binding,
    declared_handler, handler_name, is_lowercase_handler_name, react_spelling,
};
use solid_semantic::imports::Imports;
use solid_semantic::origins::Origins;

#[test]
fn the_compilers_event_rule() {
    let listener = |event: &str| Binding::Listener {
        event: event.to_owned(),
    };
    assert_eq!(binding("onClick"), listener("click"));
    assert_eq!(binding("onDblClick"), listener("dblclick"));
    assert_eq!(binding("onClIcK"), listener("click"));
    assert_eq!(binding("onFooBar"), listener("foobar"));
    assert_eq!(binding("onclick"), Binding::Attribute);
    assert_eq!(binding("on"), Binding::Attribute);
    assert_eq!(binding("on-click"), Binding::Attribute);
    assert!(is_lowercase_handler_name("onclick"));
    assert!(is_lowercase_handler_name("only"));
    assert!(!is_lowercase_handler_name("onClick"));
    assert!(!is_lowercase_handler_name("on-click"));
    assert!(!is_lowercase_handler_name("on"));
}

#[test]
fn declared_names() {
    let lower: Vec<String> = HANDLERS
        .iter()
        .map(|name| name[2..].to_ascii_lowercase())
        .collect();
    assert!(
        lower.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted, unique"
    );
    for name in HANDLERS {
        assert_eq!(
            declared_handler(&name[2..].to_ascii_lowercase()),
            Some(name)
        );
    }
    assert_eq!(declared_handler("doubleclick"), None);
    assert_eq!(handler_name("mousedown"), "onMouseDown");
    assert_eq!(handler_name("gotpointercapture"), "onGotPointerCapture");
    assert_eq!(handler_name("foobar"), "onFoobar");
}

#[test]
fn react_spellings() {
    assert_eq!(
        react_spelling("doubleclick"),
        Some(ReactSpelling::DoubleClick)
    );
    assert_eq!(
        react_spelling("clickcapture"),
        Some(ReactSpelling::Capture {
            event: "click".to_owned()
        })
    );
    assert_eq!(react_spelling("gotpointercapture"), None);
    assert_eq!(react_spelling("foocapture"), None);
    assert_eq!(react_spelling("dblclick"), None);
    assert_eq!(react_spelling("foobar"), None);
}

/// The value of each attribute of the last statement's JSX element, with the element's path.
fn values(source: &str) -> (AttributePath, Vec<Value>) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let scoping = solid_semantic::build_scoping(&module);
    let imports = Imports::find(&module.program);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let Some(Statement::ExpressionStatement(statement)) = module.program.body.last() else {
        panic!("an expression last");
    };
    let Expression::JSXElement(element) = &statement.expression else {
        panic!("a JSX element");
    };
    let opening = &element.opening_element;
    let values = opening
        .attributes
        .iter()
        .filter_map(|item| match item {
            JSXAttributeItem::Attribute(attribute)
                if matches!(attribute.name, JSXAttributeName::Identifier(_)) =>
            {
                Some(Value::of_attribute(
                    attribute.value.as_ref(),
                    &scoping,
                    &origins,
                ))
            }
            _ => None,
        })
        .collect();
    (attribute_path(opening), values)
}

#[test]
fn values_known() {
    let (path, found) = values(
        "const go = () => {};\nfunction run() {}\nlet later = () => {};\nlater = 1;\n\
         const code = \"x\";\n\
         <div a={() => {}} b={function () {}} c={go} d={run} e={[go, 1]} f={later} g={code} \
         h=\"x\" i={\"x\"} j={`x`} k={5} l={true} m n=\"\" o={0} p={false} q={props.f} r={[1]} \
         s={go as any} />;",
    );
    use Value::*;
    assert_eq!(path, AttributePath::Planned);
    assert_eq!(
        found,
        [
            Function, Function, Function, Function, Bound, Unknown, Unknown, Truthy, Truthy,
            Truthy, Truthy, Truthy, Truthy, Unknown, Unknown, Unknown, Unknown, Unknown, Function
        ]
    );
    let (path, _) = values("<div {...rest} a={1} />;");
    assert_eq!(path, AttributePath::Spread);
}
