mod support;
use oxc_allocator::Allocator;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, TypeScope};
use support::*;

#[path = "support/eslint_no_unused_signal.rs"]
mod eslint;

const RULE: &str = "solid/no-unused-signal";

/// The rule on a JavaScript file with no pragma, as a host runs it that knows whether a
/// checking program holds the file (the coverage fact; `unreported`: none does, TypeScript
/// does not check it).
fn hosted(source: &str, unreported: bool) -> Vec<Diagnostic> {
    hosted_in(source, SourceType::jsx(), unreported)
}

/// [`hosted`] in another dialect.
fn hosted_in(source: &str, source_type: SourceType, unreported: bool) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type).unwrap();
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            programs: TypeScope::from_option(Some(!unreported)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    // The rule asks the type layer nothing.
    assert!(checked.pending.is_empty());
    checked.diagnostics
}

/// The rule on `source` in another dialect, as the compile runs it without `checkJs`.
fn check_in(source: &str, source_type: SourceType) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type).unwrap();
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

fn solid(body: &str) -> String {
    format!(
        "import {{ createSignal, createStore, createOptimistic, createEffect }} from \"solid-js\";\n{body}"
    )
}

#[test]
fn never_written_without_a_setter() {
    let source = solid("const [count] = createSignal(0);\nconsole.log(count());");
    let found = check(RULE, &source);
    assert_eq!(spans(&source, &found), ["[count]"]);
    assert!(found[0].message.contains("never written"));
    // Report only: no fix.
    assert!(found[0].suggestions.is_empty());
    // Every primitive literal: a string, a negative number, `null`, a template with no
    // expression, a boolean, a bigint, through parentheses.
    for value in ["\"dark\"", "-1", "null", "`x`", "true", "10n", "(0)"] {
        let source = solid(&format!(
            "const [mode] = createSignal({value});\nlog(mode());"
        ));
        let found = check(RULE, &source);
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn a_binding_typescript_reports_unused_is_left_to_it_where_it_checks() {
    let source = solid("const [count, setCount] = createSignal(0);\nconsole.log(count());");
    // A host that cannot tell (no coverage answer): may be checked, so left to TypeScript.
    assert!(check_in(&source, SourceType::jsx()).is_empty());
    // A TypeScript dialect: TypeScript's (TS6133 under `noUnusedLocals`, its unused-binding
    // hint otherwise), whatever the host says.
    for unreported in [false, true] {
        assert!(hosted_in(&source, SourceType::tsx(), unreported).is_empty());
        assert!(hosted_in(&source, SourceType::ts(), unreported).is_empty());
    }
    assert!(check(RULE, &source).is_empty());
    // JavaScript under `checkJs`: TypeScript's.
    assert!(hosted(&source, false).is_empty());
    // JavaScript TypeScript does not check: reported.
    let found = hosted(&source, true);
    assert_eq!(spans(&source, &found), ["setCount"]);
    // A name TypeScript leaves alone (`_`): reported directly.
    let source = solid("const [count, _setCount] = createSignal(0);\nconsole.log(count());");
    assert_eq!(spans(&source, &check(RULE, &source)), ["_setCount"]);
}

#[test]
fn never_written_has_no_fix() {
    for body in [
        // Type arguments; the getter passed on or exported; no initial value.
        "const [count] = createSignal<number>(0);\nlog(count());",
        "const [count] = createSignal(0);\nlog(count());\nrefresh(count);",
        "const [count] = createSignal(0);\nexport { count };",
        "const [value] = createSignal();\nlog(value());",
    ] {
        let source = solid(body);
        let found = check(RULE, &source);
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        assert!(found[0].suggestions.is_empty(), "{source}");
    }
    // The gate's blocker 1: in JavaScript, an absent value is reported with no fix (the
    // plugin's `() => undefined` would capture a local `undefined`).
    let source = solid(
        "function text(undefined) {\n  const [value] = createSignal();\n  return String(value());\n}",
    );
    let found = check_in(&source, SourceType::jsx());
    assert_eq!(found.len(), 1);
    assert!(found[0].suggestions.is_empty());
}

#[test]
fn never_read() {
    // No getter destructured.
    let source = solid("const [, setCount] = createSignal(0);\nsetCount(5);");
    let found = check(RULE, &source);
    assert_eq!(spans(&source, &found), ["[, setCount]"]);
    assert!(found[0].message.contains("never read"));
    assert!(found[0].suggestions.is_empty());
    // A getter nothing references: TypeScript's TS6133 wherever it checks the file.
    let source = solid("const [count, setCount] = createSignal(0);\nsetCount(5);");
    assert!(check(RULE, &source).is_empty());
    assert!(hosted(&source, false).is_empty());
    assert_eq!(spans(&source, &hosted(&source, true)), ["count"]);
    // A getter read by its own writes is a read (final check): in an event handler (merge
    // gate 3) and in the module body alike, the code may run in a computation's tracking scope.
    for body in [
        "const [count, setCount] = createSignal(0);\nsetCount(count() + 1);",
        "function C() {\n  const [count, setCount] = createSignal(0);\n  return <button onClick={() => setCount(count() + 1)}>+</button>;\n}",
        "function C() {\n  const [count, setCount] = createSignal(0);\n  return <button onClick={() => { setCount(count() + 1); log(\"x\"); }}>+</button>;\n}",
        "function C() {\n  const [on, setOn] = createSignal(false);\n  return <button onClick={() => setOn(!on())}>+</button>;\n}",
    ] {
        let source = solid(body);
        assert!(check(RULE, &source).is_empty(), "{source}");
    }
    // Writes whose result is dropped, with values or updaters that keep the state in.
    for body in [
        "const [_n, setN] = createSignal(0);\nsetN((n) => n + 1);",
        "const [_n, setN] = createSignal(0);\nvoid setN(1), setN(2);",
        "const [_n, setN] = createSignal(0);\ncond ? setN(1) : setN(2);",
        "const [_n, setN] = createSignal(0);\ncond && setN(1);",
        "const [_o, setO] = createSignal(false);\nfunction C() { return <div onClick={() => setO(true)} />; }",
        "const [_n, setN] = createSignal(0);\nsetN(function (n) { return n + 1; });",
        // A value that is not a primitive, when nothing reads the value.
        "const [_n, setN] = createSignal(0);\nsetN({ a: 1 });",
        "const [_n, setN] = createSignal(1n);\nsetN(2n);",
        "const [_n, setN] = createSignal(0);\nsetN();",
    ] {
        let source = solid(body);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

#[test]
fn not_reported() {
    for body in [
        // Read and written.
        "const [count, setCount] = createSignal(0);\nlog(count());\nsetCount(1);",
        // Either half passed, stored, returned or exported.
        "function C() { const [c, setC] = createSignal(0); return <Child value={c} onChange={setC} />; }",
        "const [c, setC] = createSignal(0);\nlog(c());\nregister(setC);",
        "const [c, setC] = createSignal(0);\nexport { setC };\nlog(c());",
        "const [c, setC] = createSignal(0);\nexport default setC;\nlog(c());",
        "const [c, setC] = createSignal(0);\nconst api = { setC };\nlog(c(), api);",
        "export const [theme, setTheme] = createSignal(\"light\");",
        "export const [, setTheme] = createSignal(\"light\");\nsetTheme(\"dark\");",
        // A setter's result used (it is the new value).
        "const [, setN] = createSignal(0);\nlog(setN(1));",
        "const [, setN] = createSignal(0);\nconst next = () => setN((n) => n + 1);\nnext();",
        "const [, setN] = createSignal(0);\nfunction C() { return <Button onClick={() => setN(1)} />; }",
        // A value that may be a function is an updater, called with the state.
        "const [, setN] = createSignal(0);\nsetN(props.value);",
        "const [, setN] = createSignal(0);\nsetN(next);",
        // An updater that lets the state out.
        "const [, setN] = createSignal(0);\nsetN((n) => { log(n); return n + 1; });",
        "const [, setN] = createSignal(0);\nsetN((n) => compute(n));",
        // An own read in code that tracks, or flowing out.
        "const [n, setN] = createSignal(0);\ncreateEffect(() => { setN(n() + 1); });",
        "function C() { const [n, setN] = createSignal(0); setN(n() + 1); return null; }",
        "const [n, setN] = createSignal(0);\nsetN(log(n()));",
        "const [n, setN] = createSignal(0);\nsetN(n);",
        // A store's setter throws on a value: an effect of the write.
        "const [, setS] = createStore({ n: 0 });\nsetS({ n: 1 });",
        // A derived value, or one that may be: its function runs.
        "const [d] = createSignal(() => props.a);\nlog(d());",
        "const [d] = createSignal(compute);\nlog(d());",
        "const [d] = createSignal(props.initial);\nlog(d());",
        "const [d] = createStore(() => load(), { items: [] });",
        // A store over an object another store may write.
        "const base = { n: 0 };\nconst [a] = createStore(base);\nlog(a.n);",
        // State the dev tools may read: a named signal, a module reading the dev registry.
        "const [, setN] = createSignal(0, { name: \"n\" });\nsetN(1);",
        "const [, setN] = createSignal(0);\nconst signal = getOwner().sourceMap[0];\nsetN(1);",
        // Options Solid calls.
        "const [n] = createSignal(0, { equals: (a, b) => a === b });\nlog(n());",
        "const [n] = createSignal(0, { unobserved() {} });\nlog(n());",
        "const [n] = createSignal(0, options);\nlog(n());",
        // Reads of a value that may not be an inert primitive.
        "const [n, setN] = createSignal(0);\nsetN({ v: 1 });\nsetN(n() + 1);",
        "const [, setN] = createSignal(0);\nsetN(obj);\nsetN((p) => p + 1);",
        "const [n, setN] = createSignal(0n);\nsetN(n() + 1n);",
        "const [n, setN] = createSignal(0);\nsetN(n().length);",
        "const [n, setN] = createSignal(0);\nsetN(\"k\" in n());",
        "const [, setN] = createSignal(0);\nsetN((p) => p.value);",
        // Out of scope: optimistic values, initial values that are not primitive literals.
        "const [likes] = createOptimistic(0);\nlog(likes());",
        "const [items] = createSignal([]);\nlog(items());",
        "const [user] = createSignal({ name: \"a\" });\nlog(user());",
        "const [u] = createSignal(undefined);\nlog(u());",
        "const [n] = createSignal(1 + 1);\nlog(n());",
        "const [n] = createSignal(0, { name: \"n\" });\nlog(n());",
        "const [_n, setN] = createSignal(0, { equals: false, ownedWrite: true });\nsetN(1);",
        // The dev tools: `DEV` or `getOwner` imported.
        "import { DEV } from \"solid-js\";\nconst [n] = createSignal(0);\nlog(n());",
        "import { getOwner } from \"solid-js\";\nconst [, setN] = createSignal(0);\nsetN(1);\nkeep(getOwner());",
        // Not a plain tuple.
        "const tuple = createSignal(0);\nuse(tuple);",
        "const [n = 1] = createSignal(0);\nlog(n());",
        "const [n, setN, extra] = createSignal(0);\nlog(n());",
        "let [n] = createSignal(0);\nlog(n());",
        // In server-only code.
        "async function save() {\n  \"use server\";\n  const [n] = createSignal(0);\n  return n();\n}",
    ] {
        let source = solid(body);
        let found = hosted(&source, true);
        assert!(found.is_empty(), "{source}\n{found:#?}");
    }
    // Not Solid's primitive.
    let source =
        "const createSignal = (v) => [() => v, () => {}];\nconst [n] = createSignal(0);\nlog(n());";
    assert!(hosted(source, true).is_empty());
    let source = "import { createSignal } from \"other\";\nconst [n] = createSignal(0);\nlog(n());";
    assert!(hosted(source, true).is_empty());
    // The scopes miss references.
    let source = solid("const [n] = createSignal(0);\nlog(n());\neval(\"setN\");");
    assert!(hosted(&source, true).is_empty());
}

#[test]
fn an_alias_is_solids_primitive() {
    let source = "import { createSignal as signal } from \"solid-js\";\nconst [, setN] = signal(0);\nsetN(5);";
    assert_eq!(spans(source, &check(RULE, source)), ["[, setN]"]);
}

#[test]
fn javascript_pragmas() {
    let body = "const [count, setCount] = createSignal(0);\nconsole.log(count());";
    // Plain JavaScript: TypeScript's where a checking program holds it (the coverage fact).
    let source = solid(body);
    assert!(hosted(&source, false).is_empty());
    assert_eq!(spans(&source, &hosted(&source, true)), ["setCount"]);
    // `@ts-nocheck`: TypeScript never checks it.
    let source = format!("// @ts-nocheck\n{}", solid(body));
    assert_eq!(
        spans(&source, &check_in(&source, SourceType::jsx())),
        ["setCount"]
    );
    // `@ts-check`: TypeScript's, `checkJs` or not.
    let source = format!("// @ts-check\n{}", solid(body));
    assert!(check_in(&source, SourceType::jsx()).is_empty());
    assert!(hosted(&source, true).is_empty());
    // What TypeScript cannot see is reported in every dialect.
    let source = solid("const [count] = createSignal(0);\nconsole.log(count());");
    for source_type in [SourceType::jsx(), SourceType::mjs(), SourceType::ts()] {
        assert_eq!(check_in(&source, source_type).len(), 1);
    }
}

/// eslint-plugin-solid's own suite: every valid case is silent; every invalid case is reported
/// (with the plugin's suggestion where it offers one) or listed here as an intentional
/// non-report.
#[test]
fn eslint_plugin_solid_cases() {
    for source in eslint::VALID {
        assert!(hosted(source, true).is_empty(), "{source}");
    }
    for &(source, _plugin_suggestion, needs_setting) in eslint::INVALID {
        let found = hosted(source, true);
        if needs_setting
            || [
                "createSignal(someValue)",
                "createSignal([])",
                "createStore",
                "createOptimistic",
            ]
            .iter()
            .any(|out_of_scope| source.contains(out_of_scope))
        {
            // Intentional non-reports: the plugin's `moduleSources` setting (not supported), and
            // what this rule leaves out: an initial value that is not a primitive literal,
            // stores, optimistic values.
            assert!(found.is_empty(), "{source}\n{found:#?}");
            continue;
        }
        // Reported, with no fix (the plugin's constant accessor is not offered).
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        assert!(found[0].suggestions.is_empty(), "{source}");
    }
}

/// Review finding 1 and the gate's blockers 2 and 6: a store's proxy can be written through
/// another `createStore` over it (or over one of its members), and its draft shares objects
/// with the program, so stores are not checked at all.
#[test]
fn a_store_is_never_reported_never_written() {
    for body in [
        "const [config] = createStore({ theme: \"dark\" });\nlog(config.theme);",
        "const [state] = createStore({ n: 1 });\nconst [, setOther] = createStore(state);\nfunction C() { return <button onClick={() => setOther((d) => { d.n++; })}>{state.n}</button>; }",
        "function P() { const [state] = createStore({ n: 1 }); return <><p>{state.n}</p><Counter state={state} /></>; }",
        "const [state] = createStore({ child: { n: 1 } });\nconst [, setChild] = createStore(state.child);\nsetChild((d) => { d.n = 2; });\nlog(state.child.n);",
        "const [state, setState] = createStore({ n: 1 });\nlog(state.n);",
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
    // Nor never read.
    let source = solid("const [, setS] = createStore({ n: 0 });\nsetS((d) => { d.n++; });");
    assert!(check(RULE, &source).is_empty());
}

/// Review finding 2: "never read" only when the setter is referenced: a setter nothing
/// references is TypeScript's TS6133 wherever it checks the file, and a write nobody makes is
/// no dead state worth a report.
#[test]
fn never_read_needs_a_referenced_setter() {
    for body in [
        "const [, setOpen] = createSignal(false);",
        "const [_n, setN] = createSignal(0);",
        "const [_s, setS] = createStore({ n: 0 });",
        "const [count] = createSignal(0);",
        "const [, _setN] = createSignal(0);",
    ] {
        let source = solid(body);
        let nocheck = format!("// @ts-nocheck\n{source}");
        for found in [
            hosted(&source, true),
            check(RULE, &source),
            check_in(&nocheck, SourceType::jsx()),
        ] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
    // Referenced: reported, `_` or not.
    let source = solid("const [_n, setN] = createSignal(0);\nsetN(1);");
    assert_eq!(spans(&source, &check(RULE, &source)), ["_n"]);
}

/// Review finding 3: a logical assignment's value may be either operand (`f ??= () => x` is a
/// function), so it is not known to be no function: the tuple, or the write, is skipped.
#[test]
fn a_logical_assignment_may_be_a_function() {
    for body in [
        "let f;\nconst [v] = createSignal((f ??= () => props.x));\nlog(v());",
        "let f;\nconst [v] = createSignal((f ||= () => props.x));\nlog(v());",
        "let f = 1;\nconst [v] = createSignal((f &&= () => props.x));\nlog(v());",
        "let g;\nconst [, setN] = createSignal(0);\nsetN((g ??= next));",
        "let g;\nconst [, setN] = createSignal(0);\nsetN((g ||= next));",
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
    // A compound arithmetic assignment is a number or a string: a value, no updater.
    let source = solid("let i = 0;\nconst [, setN] = createSignal(0);\nsetN((i += 1));");
    assert_eq!(spans(&source, &check(RULE, &source)), ["[, setN]"]);
}

/// Review finding 4: code at the module's top level is not all untracked: a JSX expression
/// container compiles into an effect, and a class field initializer runs wherever `new` does.
/// A getter read there is a read, not an own read.
#[test]
fn top_level_jsx_and_class_fields_track() {
    for body in [
        "const [n, setN] = createSignal(0);\nexport const el = <p>{(setN(n() + 1), \"x\")}</p>;",
        "const [n, setN] = createSignal(0);\nexport const el = <p title={(setN(n() + 1), \"x\")} />;",
        "const [n, setN] = createSignal(0);\nexport class A { x = (setN(n() + 1), 1); }",
        "const [n, setN] = createSignal(0);\nexport class A { static x = (setN(n() + 1), 1); }",
        // A native handler's body too (merge gate 3), at the top level as well.
        "const [n, setN] = createSignal(0);\nexport const el = <button onClick={() => setN(n() + 1)} />;",
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
}

/// Rebuilt on the call-graph facts (`solid_semantic::calls`): what they settle, and what the
/// rule adds.
#[test]
fn decided_from_call_graph_facts() {
    for body in [
        // Any JSX at the module level compiles into effects: a spread too.
        "const [n, setN] = createSignal(0);\nexport const el = <p {...(setN(n() + 1), {})} />;",
        "const [n, setN] = createSignal(0);\nexport const el = <>{(setN(n() + 1), \"x\")}</>;",
        // A Solid module bound as a whole reaches `DEV` and `getOwner`.
        "import * as S from \"solid-js\";\nconst [n] = S.createSignal(0);\nlog(n());",
        "import * as S from \"solid-js\";\nconst [n] = createSignal(0);\nlog(n(), S);",
        "import S from \"solid-js\";\nconst [n] = createSignal(0);\nlog(n(), S);",
        "const [n] = createSignal(0);\nlog(n());\nimport(\"solid-js\").then(keep);",
        "const [n] = createSignal(0);\nlog(n());\nimport(name).then(keep);",
        "const [n] = createSignal(0);\nlog(n());\nkeep(require(\"solid-js\"));",
        // Not proven Solid's: through a local binding.
        "const signal = createSignal;\nconst [n] = signal(0);\nlog(n());",
        // A setter that is a tag, constructed, aliased or tagged: not a contained call.
        "const [, setN] = createSignal(0);\nnew setN(1);",
        "const [, setN] = createSignal(0);\nconst set = setN;\nset(1);",
        "const [, setN] = createSignal(0);\nsetN`x`;",
        "const [, setN] = createSignal(0);\nsetN?.(1);",
        // Its use before the declaration, passed on.
        "function f() { keep(setN); }\nconst [n, setN] = createSignal(0);\nf();\nlog(n());",
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
    // Reported: the facts prove them.
    for (body, span) in [
        // A dynamic import of a module that is not Solid's.
        (
            "const [n] = createSignal(0);\nlog(n());\nimport(\"./page\").then(keep);",
            "[n]",
        ),
        // Through a type assertion.
        ("const [n] = createSignal(0) as any;\nlog(n());", "[n]"),
        // A contained write in a function declared above the tuple.
        (
            "function f() { setN(1); }\nconst [, setN] = createSignal(0);\nf();",
            "[, setN]",
        ),
    ] {
        let source = solid(body);
        assert_eq!(spans(&source, &check(RULE, &source)), [span], "{source}");
    }
    // A type-only reference reads nothing and writes nothing (and TypeScript does not report
    // the binding, which it counts as referenced).
    let source = solid("const [n, setN] = createSignal(0);\ntype S = typeof setN;\nlog(n());");
    assert_eq!(
        spans(&source, &check_in(&source, SourceType::ts())),
        ["setN"]
    );
    let source = solid(
        "const [n, setN] = createSignal(0);\ntype N = typeof n;\ndocument.onclick = () => setN(1);",
    );
    assert!(
        check_in(&source, SourceType::ts()).is_empty(),
        "the handler is not native JSX"
    );
    let source = solid(
        "const [n, setN] = createSignal(0);\ntype N = typeof n;\nexport const el = <button onClick={() => setN(1)} />;",
    );
    assert_eq!(spans(&source, &check_in(&source, SourceType::tsx())), ["n"]);
}

/// PR #18's merge gate: each blocker's reproducer (and close variants) is silent.
#[test]
fn merge_gate_blockers_are_silent() {
    for (name, source) in [
        // 2: stores are not reported.
        (
            "store over a shared object",
            "import { createStore, flush } from \"solid-js\";\nconst shared = { n: 1 };\nconst [alias] = createStore(shared);\nfunction write(undefined) {\n  const [, setState] = createStore({ child: undefined });\n  setState(draft => { draft.child.n++; });\n}\nexport function run() { const before = alias.n; write(shared); flush(); return [before, alias.n]; }",
        ),
        // 3: an object initial value is not a literal.
        (
            "getter in the initial value",
            "import { createSignal } from \"solid-js\";\nconst seen = [];\nconst [n, setN] = createSignal({\n  get value() { seen.push(\"read\"); return 7; }\n});\nsetN(+n().value);\nexport const run = () => seen;",
        ),
        // 3, variant: the object written by the setter before an own read.
        (
            "getter written then read",
            "import { createSignal } from \"solid-js\";\nconst seen = [];\nconst [n, setN] = createSignal(0);\nsetN({ get value() { seen.push(\"read\"); return 7; } });\nsetN(+n().value);\nexport const run = () => seen;",
        ),
        (
            "valueOf written then coerced",
            "import { createSignal } from \"solid-js\";\nconst seen = [];\nconst box = { valueOf() { seen.push(1); return 1; } };\nconst [n, setN] = createSignal(0);\nsetN(box);\nsetN(n() + 1);\nexport const run = () => seen;",
        ),
        (
            "updater over a written object",
            "import { createSignal } from \"solid-js\";\nconst seen = [];\nconst [, setN] = createSignal(0);\nsetN({ get value() { seen.push(1); return 1; } });\nsetN(p => p.value);\nexport const run = () => seen;",
        ),
        (
            "bigint mixing throws",
            "import { createSignal } from \"solid-js\";\nconst [n, setN] = createSignal(1n);\nsetN(n() + 1);",
        ),
        // 4: options are not reported, a prototype comparator included.
        (
            "inherited comparator",
            "import { createSignal, flush } from \"solid-js\";\nconst seen = [];\nconst [, setN] = createSignal(7, { __proto__: { equals(previous, next) { seen.push([previous, next]); return false; } } });\nsetN(8);\nflush();\nexport const run = () => seen;",
        ),
        // 5: the dev tools in the module, never written as well as never read.
        (
            "DEV writes a never-written signal",
            "import { DEV, createSignal, flush, getOwner, untrack } from \"solid-js\";\nexport function App() {\n  const [n] = createSignal(7);\n  const owner = getOwner();\n  untrack(() => { const [signal] = DEV.getSignals(owner); if (signal) DEV.setSignal(signal, 42); flush(); });\n  return <p>{n()}</p>;\n}",
        ),
        // 5: an owner handed to a helper in another module.
        (
            "owner passed to a helper",
            "import { createSignal, getOwner } from \"solid-js\";\nimport { poke } from \"./devtools\";\nexport function App() {\n  const [n] = createSignal(7);\n  poke(getOwner());\n  return <p>{n()}</p>;\n}",
        ),
        (
            "owned write read through a helper",
            "import { createRoot, createSignal, flush, getOwner } from \"solid-js\";\nimport { peek } from \"./devtools\";\nexport const run = () => createRoot(() => {\n  const [, setN] = createSignal(7);\n  setN(8);\n  flush();\n  return peek(getOwner());\n});",
        ),
        (
            "named signal",
            "import { createSignal } from \"solid-js\";\nconst [, setN] = createSignal(7, { name: \"n\" });\nsetN(8);",
        ),
        // 6: computed draft keys (stores) are not analysed at all.
        (
            "nested computed draft keys",
            "import { createStore } from \"solid-js\";\nconst keys = {};\nconst [, set] = createStore({});\nset(draft => { draft[keys[keys[keys[keys[0]]]]] = 1; });",
        ),
    ] {
        let found = hosted(source, true);
        assert!(found.is_empty(), "{name}: {found:#?}");
    }
}

/// The shapes every real-code report has: still reported, with no fix.
#[test]
fn real_code_shapes_are_reported() {
    for (value, source) in [
        ("0", "const [count] = createSignal(0);\nlog(count());"),
        (
            "'general'",
            "function SettingsDialog() {\n  const [page] = createSignal('general');\n  return <p>{page()}</p>;\n}",
        ),
        (
            "false",
            "function MainPage() {\n  const [loading] = createSignal(false);\n  return <p>{loading() ? 1 : 2}</p>;\n}",
        ),
        ("absent", "const [value] = createSignal();\nlog(value());"),
        ("null", "const [el] = createSignal(null);\nlog(el());"),
        ("template", "const [s] = createSignal(`x`);\nlog(s());"),
        ("bigint", "const [b] = createSignal(1n);\nlog(b());"),
        // The gate's blocker 1: true, and no fix to capture a local `undefined`.
        (
            "shadowed undefined",
            "function text(undefined) {\n  const [value] = createSignal();\n  return String(value());\n}\nexport function App() { return <p>{text(7)}</p>; }",
        ),
    ] {
        let source = solid(source);
        let found = hosted(&source, true);
        assert_eq!(found.len(), 1, "{value}: {found:#?}");
        assert!(found[0].message.contains("never written"), "{value}");
        assert!(found[0].suggestions.is_empty(), "{value}: no fix");
    }
    // Never read, with a setter only called in a handler and no getter.
    let source = solid(
        "function App() {\n  const [, setOpen] = createSignal(false);\n  return <button onClick={() => setOpen(true)} />;\n}",
    );
    let found = hosted(&source, true);
    assert_eq!(spans(&source, &found), ["[, setOpen]"]);
    assert!(found[0].message.contains("never read"));
}

/// PR #18's merge gate 3, blockers 1 and 2: an own read in an event handler is a read. JSX
/// written in a handler compiles into an effect (B1), and Solid 2 calls a handler with no
/// `untrack`, so a handler dispatched synchronously from a computation (`el.click()` in a memo,
/// a JSX expression or a render effect) runs inside its tracking scope (B2). Each was observed
/// in production DOM: the write re-runs the computation that read the signal.
#[test]
fn merge_gate_3_handler_own_reads_are_reads() {
    for (name, body) in [
        // B1, N13: JSX in a handler, a child expression.
        (
            "N13",
            "let host;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  return <div ref={host}><button onClick={() => {\n    host.append(<p>{(setN(n() + 1), \"x\")}</p>);\n  }} /></div>;\n}",
        ),
        // B1, N13b: an attribute.
        (
            "N13b",
            "let host;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  return <div ref={host}><button onClick={() => {\n    host.append(<p title={(setN(n() + 1), \"x\")} />);\n  }} /></div>;\n}",
        ),
        // B1, P10: a component prop read in the component's JSX.
        (
            "P10",
            "function Show2(props) { return <p>{props.x}</p>; }\nlet host;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  return <div ref={host}><button onClick={() => {\n    host.append(<Show2 x={(setN(n() + 1), \"x\")} />);\n  }} /></div>;\n}",
        ),
        // B2, N01: a memo clicks the button.
        (
            "N01",
            "import { createMemo } from \"solid-js\";\nlet btn;\nlet runs = 0;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  const [t, setT] = createSignal(0);\n  const m = createMemo(() => { t(); runs++; if (btn && runs < 6) btn.click(); return runs; });\n  globalThis.bump = () => setT(1);\n  return <div><button ref={btn} onClick={() => setN(n() + 1)} />{m()}</div>;\n}",
        ),
        // B2, N29: a click from a JSX child expression.
        (
            "N29",
            "let btn;\nlet runs = 0;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  return <div><button ref={btn} onClick={() => setN(n() + 1)} />{(runs++, btn && runs < 6 && btn.click(), runs)}</div>;\n}",
        ),
        // B2, P18: the button created as a value, clicked by a memo.
        (
            "P18",
            "import { createMemo } from \"solid-js\";\nlet runs = 0;\nexport function App() {\n  const [n, setN] = createSignal(0);\n  const el = <button onClick={() => setN(n() + 1)} />;\n  const m = createMemo(() => { runs++; if (runs < 6) el.click(); return runs; });\n  return <div>{el}{m()}</div>;\n}",
        ),
        // At the module level too, and through a function expression and a block body.
        (
            "module level",
            "const [n, setN] = createSignal(0);\nexport const el = <button onClick={() => setN(n() + 1)} />;",
        ),
        (
            "function expression",
            "export function C() {\n  const [n, setN] = createSignal(0);\n  return <button onClick={function () { setN(n() + 1); }} />;\n}",
        ),
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{name}\n{source}\n{found:#?}");
        }
    }
    // The controls stay reported: no getter, so nothing a computation could subscribe to.
    for body in [
        "export function App() {\n  const [, setN] = createSignal(0);\n  return <button onClick={() => setN(5)} />;\n}",
        "export function App() {\n  const [_n, setN] = createSignal(0);\n  return <button onClick={() => { document.body.append(<p>{(setN(5), \"x\")}</p>); }} />;\n}",
    ] {
        let source = solid(body);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// PR #18's merge gate 3, blocker 3: one tuple with 64,000 writes. Matching each getter call to
/// an enclosing write was quadratic (605 ms in release against 17 ms with the rule off); the
/// pre-check now only checks that each write is a call, and the walk stays linear.
#[test]
fn merge_gate_3_many_writes_are_linear() {
    let source = solid(&"setN(1);\n".repeat(64_000)).replacen(
        "\nsetN",
        "\nconst [, setN] = createSignal(0);\nsetN",
        1,
    );
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let options = AnalysisOptions::default();
    let started = std::time::Instant::now();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let off = solid_check::run(&module, &facts, None, &options, &[]);
    let analysis = started.elapsed();
    assert!(off.is_empty());
    let check = solid_check::rule(RULE).unwrap();
    let started = std::time::Instant::now();
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    let rule = started.elapsed();
    assert_eq!(spans(&source, &found), ["[, setN]"]);
    // Linear: the rule costs about what the analysis does; quadratic took seconds.
    assert!(
        rule < analysis * 3 + std::time::Duration::from_millis(50),
        "rule {rule:?}, analysis {analysis:?}"
    );
}

/// PR #18's final check, blocker 4: no module-local analysis proves code untracked. A module
/// first evaluated synchronously inside a computation (`require` of an ES module from a memo,
/// an effect or a JSX expression: Node's `require(esm)`, a bundler's CommonJS interop, a test
/// runner's registry) runs its body in that computation's tracking scope: a top-level
/// `setN(n() + 1)` subscribes it and the write re-runs it (production DOM: `runs = 2` against 1
/// without the read). Every use of the getter is a read; "never read" needs no getter.
#[test]
fn final_check_getter_uses_are_reads() {
    for (name, body) in [
        // B4: the reproducer's module.
        ("B4", "const [n, setN] = createSignal(0);\nsetN(n() + 1);"),
        // The own-read shapes the rule used to report (gate 4's Q01, Q02, Q13, Q18, Q26, Q29).
        (
            "template",
            "const [s, setS] = createSignal(\"a\");\nsetS(`${s()}b`);",
        ),
        (
            "Q02",
            "const [n, setN] = createSignal(0);\nif (go) { for (const _ of [1]) { try { setN(n() + 1); } finally { void setN(`${n()}`); } } }\nswitch (k) { case 1: setN(n() * 2); }",
        ),
        (
            "Q13",
            "const [n, setN] = createSignal(0);\nawait ready;\nsetN(n() + 1);",
        ),
        (
            "Q18",
            "const [n, setN] = createSignal(\"k\");\nexport const o = { [(setN(n() + \"\"), \"k\")]: 1 };",
        ),
        (
            "Q26",
            "const [n, setN] = createSignal(0);\nblock: { void setN(n() ? n() : -n()); (0, setN(n() + 1)); }",
        ),
        (
            "an updater and an own read",
            "const [n, setN] = createSignal(0);\nsetN((p) => p + 1);\nsetN(n() + 1);",
        ),
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{name}\n{source}\n{found:#?}");
        }
    }
    // Q29: a namespace body and an enum initializer (TypeScript).
    let source = solid(
        "const [n, setN] = createSignal(0);\nnamespace NS { setN(n() + 1); }\nenum E { A = (setN(n() + 1), 1) }",
    );
    assert!(check_in(&source, SourceType::tsx()).is_empty());
    // Still reported: no getter destructured.
    let source = solid("const [, setN] = createSignal(0);\nsetN((p) => p + 1);");
    assert_eq!(spans(&source, &check(RULE, &source)), ["[, setN]"]);
}
