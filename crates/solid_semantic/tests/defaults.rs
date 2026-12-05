//! Solid 2.0.4's defaults table and the literal forms a default is restated with
//! (`solid_semantic::defaults`). What each entry means at run time is held to Solid 2.0.4 by
//! `solid_equiv/tests/no_restated_default_options.rs`.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Statement};
use oxc_span::GetSpan;
use solid_kernel::SourceType;
use solid_semantic::calls::{SolidComponent, SolidPrimitive};
use solid_semantic::defaults::{self, Restates};

/// `defaults::literal` of the expression `text`.
fn literal(text: &str) -> Option<bool> {
    let allocator = Allocator::default();
    let source = format!("({text});");
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let Some(Statement::ExpressionStatement(statement)) = module.program.body.first() else {
        panic!("{text}");
    };
    let expression: &Expression<'_> = &statement.expression;
    defaults::literal(expression)
}

#[test]
fn literal_forms() {
    for (text, value) in [
        ("true", true),
        ("false", false),
        ("(true)", true),
        ("((false))", false),
        ("true as const", true),
        ("(false as const)", false),
        ("(true) as const", true),
        ("!0", true),
        ("!1", false),
        ("!(0)", true),
        ("(!1)", false),
    ] {
        assert_eq!(literal(text), Some(value), "{text}");
    }
    for text in [
        "true as boolean",
        "true as unknown",
        "true satisfies boolean",
        "true!",
        "!true",
        "!!1",
        "!0x0",
        "!0.0",
        "!2",
        "!\"\"",
        "!null",
        "1 > 0",
        "true || false",
        "true && true",
        "null ?? true",
        "1 ? true : false",
        "`a` === \"a\"",
        "undefined",
        "0",
        "K",
        "f()",
        "(f(), true)",
    ] {
        assert_eq!(literal(text), None, "{text}");
    }
}

#[test]
fn the_table() {
    use SolidPrimitive::*;
    let option = |primitive: SolidPrimitive, name: &str| {
        primitive
            .defaults()
            .and_then(|options| options.of(name))
            .map(|default| (default.value, default.restates))
    };
    for primitive in [CreateSignal, CreateOptimistic] {
        assert_eq!(primitive.defaults().unwrap().argument, 1);
        assert_eq!(
            option(primitive, "ownedWrite"),
            Some((false, Restates::Always))
        );
        assert_eq!(
            option(primitive, "lazy"),
            None,
            "not an option of the value form"
        );
    }
    assert_eq!(CreateMemo.defaults().unwrap().argument, 1);
    for name in ["lazy", "sync", "transparent"] {
        assert_eq!(
            option(CreateMemo, name),
            Some((false, Restates::Always)),
            "{name}"
        );
    }
    for name in ["loadingValue", "equals", "ownedWrite", "name"] {
        assert_eq!(option(CreateMemo, name), None, "{name}");
    }
    for primitive in [CreateEffect, CreateRenderEffect] {
        assert_eq!(primitive.defaults().unwrap().argument, 2);
        for name in ["defer", "schedule", "sync", "transparent"] {
            assert_eq!(
                option(primitive, name),
                Some((false, Restates::Always)),
                "{name}"
            );
        }
    }
    assert_eq!(MapArray.defaults().unwrap().argument, 2);
    assert_eq!(option(MapArray, "keyed"), Some((true, Restates::Always)));
    for primitive in [
        CreateStore,
        CreateProjection,
        CreateTrackedEffect,
        CreateDeferred,
        Untrack,
    ] {
        assert_eq!(primitive.defaults(), None, "{primitive:?}");
    }
    let prop = |component: SolidComponent, name: &str| {
        component
            .default_of(name)
            .map(|default| (default.value, default.restates))
    };
    assert_eq!(
        prop(SolidComponent::For, "keyed"),
        Some((true, Restates::Always))
    );
    assert_eq!(
        prop(SolidComponent::Show, "keyed"),
        Some((false, Restates::UnlessLowered))
    );
    // `Match` hands its props out: presence is observable.
    assert_eq!(prop(SolidComponent::Match, "keyed"), None);
    assert_eq!(prop(SolidComponent::For, "each"), None);
    // Every name the table lists is in the trigger's list.
    for options in [CreateSignal, CreateMemo, CreateEffect, MapArray]
        .iter()
        .filter_map(|primitive| primitive.defaults())
    {
        for default in options.defaults {
            assert!(defaults::NAMES.contains(&default.name), "{}", default.name);
        }
    }
}

/// `defaults::restated` over the options object `text`, with `folds` answering for the values
/// that are not literal forms: each restated option's index and how it is written, or the
/// reason it refuses.
fn restated(
    text: &str,
    folds: impl Fn(&str) -> bool,
) -> Result<Vec<(usize, defaults::Written)>, defaults::Observes> {
    let allocator = Allocator::default();
    let source = format!("({text});");
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let Some(Statement::ExpressionStatement(statement)) = module.program.body.first() else {
        panic!("{text}");
    };
    let Expression::ObjectExpression(object) = statement.expression.without_parentheses() else {
        panic!("{text}");
    };
    let keys = solid_semantic::values::keys(object, |_| solid_semantic::Value::Unknown);
    let options = SolidPrimitive::CreateMemo.defaults().unwrap();
    defaults::restated(object, options, &keys, |value, default| {
        assert!(!default, "{text}: createMemo's defaults are false");
        folds(&source[value.span().start as usize..value.span().end as usize])
    })
    .map(|list| {
        list.into_iter()
            .map(|restated| (restated.property, restated.written))
            .collect()
    })
}

/// A value not a literal form restates the default only on the caller's proof (`folds`, asked
/// of a listed option's value alone); one it does not prove is a sibling like any other.
#[test]
fn restated_asks_the_caller_of_other_forms() {
    use defaults::{Observes, Written};
    assert_eq!(
        restated("{ lazy: false, sync: !!0 }", |_| true),
        Ok(vec![(0, Written::Literal), (1, Written::Folded)])
    );
    assert_eq!(
        restated("{ lazy: false, sync: !!0 }", |_| false),
        Ok(vec![(0, Written::Literal)])
    );
    // A name the caller does not prove may be a function Solid calls on the object.
    assert_eq!(
        restated("{ lazy: false, sync: K }", |_| false),
        Err(Observes::Receiver)
    );
    assert_eq!(
        restated("{ lazy: K }", |_| true),
        Ok(vec![(0, Written::Folded)])
    );
    // Never asked of a literal, an unlisted name, a computed key, or a second definition's
    // twin; and a second definition refuses both.
    assert_eq!(
        restated("{ name: K, lazy: false }", |value| panic!(
            "asked of {value}"
        )),
        Err(Observes::Receiver)
    );
    assert_eq!(
        restated("{ [\"lazy\"]: !!0 }", |value| panic!("asked of {value}")),
        Err(Observes::Unkeyed(solid_semantic::values::Unkeyed::Computed))
    );
    assert_eq!(restated("{ lazy: !!0, lazy: false }", |_| true), Ok(vec![]));
    // An accessor refuses before anything is asked.
    assert_eq!(
        restated("{ get name() { return 1; }, lazy: !!0 }", |value| panic!(
            "asked of {value}"
        )),
        Err(Observes::Accessor)
    );
}
