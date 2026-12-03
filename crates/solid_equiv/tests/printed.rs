//! Printed text (FACTS2 P: `solid_semantic::values`' arrays, `join`, `filter(Boolean)`,
//! `String`, `trim` and result leaves; `solid_plan::effective::print`'s sink table) against
//! Solid 2.0.4: every value of a generated set, written to `class`, `title` and `style`
//! through the runtime's helpers (`class={(t(), EXPR)}`, `t` a signal: the table's premise, a
//! write the render facts leave dynamic), rendered in the fresh client (DOM), the server (SSR)
//! and the hydrating client: wherever `print` answers, the attribute the run leaves is that
//! text (`Printed::Text`), is absent (`Printed::Absent`), or is one of the outcomes
//! (`Printed::OneOf`). (A value the compiler folds, `class={EXPR}` with `EXPR` static, is the
//! render facts' `WriteValue::Folded`, held to the runtime by `tests/render_facts.rs`.)
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttribute, JSXAttributeValue};
use oxc_ast_visit::{Visit, walk};
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::Document;
use solid_plan::effective::Mode;
use solid_plan::effective::Sink;
use solid_plan::effective::print::{Printed, print};
use solid_semantic::{Imports, Value, Values, build_scoping};

const PRELUDE: &str = r#"import { createSignal } from "solid-js";
const [t] = createSignal(0);
const NAME = "n";
const SPACED = " a  b ";
"#;

/// The values (JavaScript expressions the constants know, or a choice of them).
const VALUES: &[&str] = &[
    "true",
    "false",
    "0",
    "1",
    "NaN",
    "-0",
    r#""""#,
    r#""x""#,
    "null",
    "undefined",
    r#""a b""#,
    "\"  a\\tb  \"",
    r#""a b""#,
    r#""undefined""#,
    r#""__proto__ x""#,
    "NAME",
    "`x ${NAME}`",
    r#"["a", "b"]"#,
    r#"["a", false, null, 0, "", "b c", undefined]"#,
    r#"["b", "a", "b"]"#,
    r#"["2", "a", "1", "10"]"#,
    r#"["__proto__", "x"]"#,
    r#"["undefined", "y"]"#,
    r#"["a b", " c "]"#,
    "[]",
    "[true]",
    "[, \"h\"]",
    r#"["a", "", "b"].filter(Boolean).join(" ")"#,
    r#"["a", null, "b"].join(" ")"#,
    r#"["a", "b"].join()"#,
    r#"String(["a", "b"])"#,
    "String(NAME)",
    "String()",
    r#"" a ".trim()"#,
    "SPACED.trim()",
    r#"`x ${["a", "b"]}`"#,
    r#"[1, 2] + "!""#,
    r#"NAME && "on""#,
    r#""" || "off""#,
    r#"null ?? "dflt""#,
    r#"(t() ? "a" : null)"#,
    r#"(t() ? ["a", "b"] : "c")"#,
    r#"(t() ? false : "z")"#,
];

/// An attribute and the sink it is.
type Attribute = (&'static str, fn() -> Sink);

const ATTRIBUTES: &[Attribute] = &[
    ("class", || Sink::Class),
    ("title", || Sink::Attribute("title".into())),
    ("style", || Sink::Style),
];

/// A probe: its source, its attribute and sink.
struct Probe {
    source: String,
    attribute: &'static str,
    sink: Sink,
}

fn probes() -> Vec<Probe> {
    let mut probes = Vec::new();
    for (attribute, sink) in ATTRIBUTES {
        for value in VALUES {
            probes.push(Probe {
                source: format!(
                    "{PRELUDE}export const App = () => <div {attribute}={{(t(), {value})}} />;\n"
                ),
                attribute,
                sink: sink(),
            });
        }
    }
    probes
}

/// The constants' answer for the probe's value (the last operand of a sequence).
fn value(source: &str) -> Value {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None);
    struct Find<'v> {
        values: &'v Values,
        scoping: &'v solid_semantic::Scoping,
        found: Option<Value>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
            if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
            {
                let expression = match expression.get_inner_expression() {
                    Expression::SequenceExpression(sequence) => {
                        sequence.expressions.last().expect("an operand")
                    }
                    _ => expression,
                };
                self.found = Some(self.values.of(self.scoping, expression));
            }
            walk::walk_jsx_attribute(self, attribute);
        }
    }
    let mut find = Find {
        values: &values,
        scoping: &scoping,
        found: None,
    };
    find.visit_program(&module.program);
    find.found.expect("the probe's attribute")
}

/// The first element's attributes in a serialized tree (`<div a="v" .prop=v>`).
fn attributes(tree: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Some(start) = tree.find('<') else {
        return found;
    };
    let bytes = tree.as_bytes();
    let mut at = start + 1;
    while at < bytes.len() && bytes[at] != b' ' && bytes[at] != b'>' {
        at += 1;
    }
    while at < bytes.len() && bytes[at] == b' ' {
        at += 1;
        let eq = tree[at..].find('=').expect("a value") + at;
        let name = tree[at..eq].to_owned();
        at = eq + 1;
        let value = if bytes[at] == b'"' {
            let begin = at;
            at += 1;
            while bytes[at] != b'"' {
                if bytes[at] == b'\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            serde_json::from_str::<String>(&tree[begin..at]).expect("a JSON string")
        } else {
            let mut depth = 0usize;
            let begin = at;
            while at < bytes.len() {
                match bytes[at] {
                    b'<' => depth += 1,
                    b'>' if depth > 0 => depth -= 1,
                    b' ' | b'>' => break,
                    _ => {}
                }
                at += 1;
            }
            tree[begin..at].to_owned()
        };
        if !name.starts_with('.') {
            found.push((name, value));
        }
    }
    found
}

/// What a scenario left of `attribute` on the probe's `<div>`; `None` when there was no run.
fn observed(logs: &serde_json::Value, mode: Mode, attribute: &str) -> Option<Option<String>> {
    let (run, entry) = match mode {
        Mode::Dom => ("client a:dom", "dom settled: "),
        Mode::DomHydratable => ("hydrate a:domH", "dom hydrated: "),
        Mode::Ssr => ("server a:ssr #", "html "),
        _ => return None,
    };
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run))?;
    let tree = lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .find_map(|line| line.strip_prefix(entry))?;
    Some(
        attributes(tree)
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(attribute))
            .map(|(_, value)| value),
    )
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn printed_text_agrees_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    let probes = probes();
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(index, probe)| {
            CaseInput::single(Input {
                path: format!("printed/{index}.tsx").into(),
                filename: format!("printed-{index}.tsx"),
                source: probe.source.clone(),
                kind: InputKind::Jsx,
            })
        })
        .collect();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let (mut checked, mut unknown) = (0usize, 0usize);
    let mut failures = Vec::new();
    for (probe, result) in probes.iter().zip(&results) {
        assert!(!result.crashed(), "{}: {:?}", probe.source, result.crash);
        let value = value(&probe.source);
        let logs = result.logs.as_ref().expect("the logs");
        let jsx = probe.source.lines().last().unwrap_or_default();
        for mode in [Mode::Dom, Mode::DomHydratable, Mode::Ssr] {
            let printed = print(&probe.sink, mode, &value);
            let Some(left) = observed(logs, mode, probe.attribute) else {
                failures.push(format!("{jsx} {mode:?}: no tree"));
                continue;
            };
            let held = match &printed {
                Printed::Text(text) => left.as_deref() == Some(&**text),
                Printed::Absent => left.is_none(),
                Printed::OneOf(outcomes) => outcomes
                    .iter()
                    .any(|outcome| outcome.as_deref() == left.as_deref()),
                Printed::Unknown(_) => {
                    unknown += 1;
                    continue;
                }
            };
            checked += 1;
            if !held {
                failures.push(format!(
                    "{jsx} {mode:?}: printed {printed:?} ({value:?}), the run left {left:?}"
                ));
            }
        }
    }
    eprintln!("printed: {checked} answers held to the runtime, {unknown} unknown");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(checked > 250, "{checked} answers checked");
}
