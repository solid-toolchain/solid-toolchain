use oxc_allocator::Allocator;
use oxc_ast::ast::IdentifierReference;
use oxc_ast_visit::Visit;
use solid_kernel::Document;
use solid_semantic::{AnalysisOptions, Needs, StaticValue, Visible, analyze};

/// What every recorded identifier sees, by name, in visit order.
fn visible(source: &str) -> Vec<(String, Visible)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let facts = analyze(&module, Needs::STATIC_VALUES, &AnalysisOptions::default());
    struct Walk<'f>(&'f solid_semantic::StaticValues, Vec<(String, Visible)>);
    impl<'a> Visit<'a> for Walk<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
            if let Some(visible) = self.0.get(it.node_id()) {
                self.1.push((it.name.to_string(), visible.clone()));
            }
        }
    }
    let mut walk = Walk(facts.static_values(), Vec::new());
    walk.visit_program(&module.program);
    walk.1
}

fn value(source: &str) -> Vec<Option<StaticValue>> {
    visible(source)
        .into_iter()
        .map(|(_, visible)| visible.value().cloned())
        .collect()
}

fn text(value: &str) -> Option<StaticValue> {
    Some(StaticValue::String(value.to_owned()))
}

#[test]
fn a_declarator_is_seen_once_it_completes() {
    // A later declarator of the same declaration sees it; its own initializer does not.
    let source = r#"function f() { const a = "x", b = [<p>{a}</p>]; return <i>{a}</i>; }"#;
    assert_eq!(value(source), [text("x"), text("x")]);
    let source = r#"function f() { const a = [<p>{a}</p>]; }"#;
    assert_eq!(value(source), [None]);
    // A never-reassigned `let` is read like a `const`.
    let source = r#"let p = 1, b = <b>{p}</b>;"#;
    assert_eq!(value(source), [Some(StaticValue::Number(1.0))]);
}

#[test]
fn the_same_function_before_the_declaration_is_its_temporal_dead_zone() {
    let source = r#"function f() { const r = <p>{b}</p>; const b = "y"; return r; }"#;
    assert_eq!(value(source), [None]);
    let source = r#"function f() { const c = b + "!"; const b = "y"; return <p>{c}</p>; }"#;
    assert_eq!(value(source), [None]);
    let source = r#"const early = <p>{later}</p>; const later = "module";"#;
    assert_eq!(value(source), [None]);
}

#[test]
fn a_nested_function_reads_the_declaration_wherever_it_is() {
    // A function runs when it is called: the read throws or yields the initializer.
    let source = r#"const early = () => <p>{later}</p>; const later = "module";"#;
    assert_eq!(value(source), [text("module")]);
    let source = r#"function f() { const g = () => <p>{b}</p>; const b = "y"; return g; }"#;
    assert_eq!(value(source), [text("y")]);
    // Through an initializer in the function: the walk is repeated until it holds.
    let source = r#"function C() { const c = P + "-x"; return <p class={c} />; }
        const P = "a";"#;
    assert_eq!(value(source), [text("a-x")]);
    let source = r#"function C() { const c = Q + "-x"; return <p class={c} />; }
        function D() { const d = P + "q"; return d; }
        const Q = P + "q"; const P = "a";"#;
    assert_eq!(value(source), [None]);
    let source = r#"function C() { const c = Q + "-x"; return <p class={c} />; }
        const P = "a"; const Q = P + "q";"#;
    assert_eq!(value(source), [text("aq-x")]);
}

#[test]
fn a_nested_root_may_be_rendered_later() {
    // Solid renders `<i>` when the condition is evaluated, which may be after the declarator.
    let source = r#"function f() { const r = <p>{x && <i>{b}</i>}</p>; const b = "y"; return r; }"#;
    assert_eq!(value(source), [None, text("y")]);
    // A `let` reassigned, or a `var`: not folded.
    let source = r#"function f() { const r = <p>{x && <i>{b}</i>}</p>; let b = "y"; b = ""; }"#;
    assert_eq!(value(source), [None, None]);
    let source = r#"function f() { const r = <p>{x && <i>{b}</i>}</p>; var b = "y"; }"#;
    assert_eq!(value(source), [None, None]);
}

#[test]
fn scoping_decides_the_declaration() {
    // A parameter, a loop head's `const` and a `catch` parameter shadow the module constant.
    let source = r#"const item = "module"; function f(item) { return <p>{item}</p>; }
        for (const item of list) { use(<p>{item}</p>); }
        try {} catch (item) { use(<i>{item}</i>); }"#;
    assert_eq!(value(source), [None, None, None]);
    // A block's `const` is out of scope after it.
    let source =
        r#"const gone = "module"; function f() { { const gone = "gone"; } return <p>{gone}</p>; }"#;
    assert_eq!(value(source), [text("module")]);
    // A namespace `var` stays in the namespace.
    let source = r#"namespace N { var v = "x"; } const r = <p>{v}</p>;"#;
    assert_eq!(visible(source)[0].1, Visible::Unbound);
}

#[test]
fn a_var_is_seen_where_it_is_provably_assigned() {
    // After its declarator, which runs whenever the function body does (a plain block).
    let source =
        r#"function f() { { var a = "x"; var h = () => 1; } return <p onClick={h}>{a}</p>; }"#;
    let seen = visible(source);
    assert!(seen[0].1.binding().unwrap().is_function);
    assert_eq!(seen[1].1.value(), text("x").as_ref());
    // The last of several declarations.
    let source = r#"function f() { var a = "1"; var a = "2"; return <p>{a}</p>; }"#;
    assert_eq!(value(source), [text("2")]);
    // A declarator that may not run, a later one, or another declaration of the name.
    let source = r#"function f(c) { if (c) { var a = "x"; } return <p>{a}</p>; }"#;
    assert_eq!(value(source), [None]);
    let source = r#"function f(c) { var a = "x"; if (c) { var a = "y"; } return <p>{a}</p>; }"#;
    assert_eq!(value(source), [None]);
    let source = r#"function f() { const r = <p>{a}</p>; var a = "x"; return r; }"#;
    assert_eq!(value(source), [None]);
    let source = r#"function f(a) { var a = "x"; return <p>{a}</p>; }"#;
    assert_eq!(value(source), [None]);
    // In a nested function, which a hoisted declaration may call before the declarator.
    let source = r#"var a = "x"; function g() { return <p>{a}</p>; }"#;
    assert_eq!(value(source), [None]);
}

#[test]
fn reassigned_names_never_fold() {
    let source = r#"let a = "x"; a = "y"; const b = <p>{a}</p>;"#;
    assert_eq!(value(source), [None]);
}

#[test]
fn switch_cases_share_one_scope() {
    // `case 2` after the declarator: a read there throws unless `case 1` ran, and then yields
    // the initializer.
    let source = r#"function f(k) { switch (k) { case 1: const a = "one"; break; case 2: return <p>{a}</p>; } }"#;
    assert_eq!(value(source), [text("one")]);
}

#[test]
fn facts_follow_the_declaration() {
    let source = r#"const root = <p a={x} c={f} d={g} e={t} h={later} />;
        import x from "m";
        const f = () => 1; function g() {} const t = true;
        export default function later() {}"#;
    let seen = visible(source);
    let binding = |name: &str| {
        seen.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.binding().cloned())
    };
    // Imports and function declarations are initialized before the module body runs.
    assert!(binding("x").unwrap().is_const);
    assert!(binding("g").unwrap().is_function && !binding("g").unwrap().is_const);
    assert!(binding("later").unwrap().is_function);
    // `const`s declared after the root, in the same function: nothing known.
    assert_eq!(binding("f"), None);
    assert_eq!(binding("t"), None);
    let source = r#"const f = () => 1; const t = true; const root = <p c={f} e={t} />;"#;
    let seen = visible(source);
    assert!(seen[0].1.binding().unwrap().is_function && seen[0].1.binding().unwrap().is_const);
    assert_eq!(seen[1].1.flag(), Some(true));
}

#[test]
fn only_what_static_evaluation_reaches_is_recorded() {
    // A nested root's own values are recorded; a function's body and a call's arguments are
    // not evaluated.
    let source = r#"const a = "x"; const r = <A render={() => <p>{a}</p>} b={a} c={f(a)} />;"#;
    let names: Vec<_> = visible(source).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["a", "a"]);
}

#[test]
fn nested_roots_see_the_bindings_of_their_source_position() {
    let source =
        r#"const a = "x"; function f(p) { return <A render={(n) => <p>{a}{n}{p}</p>} />; }"#;
    let found = visible(source);
    assert_eq!(found[0].1.value(), text("x").as_ref());
    assert_eq!(found[1].1, Visible::Unbound);
    assert_eq!(found[2].1, Visible::Unbound);
}
