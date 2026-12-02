mod support;
use oxc_allocator::Allocator;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use support::*;

#[path = "support/eslint_no_unused_signal.rs"]
mod eslint;

const RULE: &str = "solid/no-unused-signal";

/// The rule on a JavaScript file with no pragma, as a host runs it that knows the file's
/// `checkJs` (`AnalysisOptions::checks_js`; `unreported`: off, TypeScript does not check it).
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
        checks_js: !unreported,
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

/// Applies the only diagnostic's only fix (as the host reports it) and checks the result is
/// left alone.
fn fix(source: &str) -> String {
    let found = hosted(source, true);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].suggestions.len(), 1, "{found:#?}");
    let fixed = found[0].suggestions[0].apply(source);
    assert!(hosted(&fixed, true).is_empty(), "{fixed}");
    fixed
}

#[test]
fn never_written_without_a_setter() {
    let source = solid("const [count] = createSignal(0);\nconsole.log(count());");
    let found = check(RULE, &source);
    assert_eq!(spans(&source, &found), ["[count]"]);
    assert!(found[0].message.contains("never written"));
    assert_eq!(
        fix(&source),
        solid("const count = () => 0;\nconsole.log(count());")
    );
    // A string, a negative number, `null`, a template with no expression.
    for (value, written) in [
        ("\"dark\"", "\"dark\""),
        ("-1", "-1"),
        ("null", "null"),
        ("`x`", "`x`"),
    ] {
        let source = solid(&format!(
            "const [mode] = createSignal({value});\nlog(mode());"
        ));
        assert_eq!(
            fix(&source),
            solid(&format!("const mode = () => {written};\nlog(mode());"))
        );
    }
}

#[test]
fn a_binding_typescript_reports_unused_is_left_to_it_where_it_checks() {
    let source = solid("const [count, setCount] = createSignal(0);\nconsole.log(count());");
    // A host that does not pass `checkJs` (`false`): JavaScript with no pragma is unchecked.
    assert_eq!(
        spans(&source, &check_in(&source, SourceType::jsx())),
        ["setCount"]
    );
    // A TypeScript dialect: TypeScript's (TS6133 under `noUnusedLocals`, its unused-binding
    // hint otherwise), whatever the host says.
    for unreported in [false, true] {
        assert!(hosted_in(&source, SourceType::tsx(), unreported).is_empty());
        assert!(hosted_in(&source, SourceType::ts(), unreported).is_empty());
    }
    assert!(check(RULE, &source).is_empty());
    // JavaScript under `checkJs`: TypeScript's.
    assert!(hosted(&source, false).is_empty());
    // JavaScript TypeScript does not check: reported, fixed.
    let found = hosted(&source, true);
    assert_eq!(spans(&source, &found), ["setCount"]);
    assert_eq!(
        fix(&source),
        solid("const count = () => 0;\nconsole.log(count());")
    );
    // A name TypeScript leaves alone (`_`): reported directly.
    let source = solid("const [count, _setCount] = createSignal(0);\nconsole.log(count());");
    assert_eq!(spans(&source, &check(RULE, &source)), ["_setCount"]);
}

#[test]
fn never_written_without_a_fix() {
    for body in [
        // A new array or object at each call would not be the same value.
        "const [items] = createSignal([]);\nlog(items());",
        "const [user] = createSignal({ name: \"a\" });\nlog(user());",
        // Options and type arguments are not kept by a plain function.
        "const [count] = createSignal(0, { name: \"count\" });\nlog(count());",
        "const [count] = createSignal<number>(0);\nlog(count());",
        // The getter is passed on: a signal's accessor is not a plain function everywhere.
        "const [count] = createSignal(0);\nlog(count());\nrefresh(count);",
        "const [count] = createSignal(0);\nexport { count };",
        // Optimistic values have no accessor form.
        "const [likes] = createOptimistic(0);\nlog(likes());",
        // In TypeScript, an absent value's type would change.
        "const [value] = createSignal();\nlog(value());",
    ] {
        let source = solid(body);
        let found = check(RULE, &source);
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        assert!(found[0].suggestions.is_empty(), "{source}");
    }
    // In JavaScript, an absent value is `undefined`.
    let source = solid("const [value] = createSignal();\nlog(value());");
    let found = check_in(&source, SourceType::jsx());
    assert_eq!(
        found[0].suggestions[0].apply(&source),
        solid("const value = () => undefined;\nlog(value());")
    );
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
    // A getter only read by its own writes, in an event handler: TypeScript sees a read.
    for body in [
        "function C() {\n  const [count, setCount] = createSignal(0);\n  return <button onClick={() => setCount(count() + 1)}>+</button>;\n}",
        "function C() {\n  const [count, setCount] = createSignal(0);\n  return <button onClick={() => { setCount(count() + 1); log(\"x\"); }}>+</button>;\n}",
        "function C() {\n  const [list, setList] = createSignal([]);\n  return <button onClick={() => setList([...list(), 1])}>+</button>;\n}",
        "const [count, setCount] = createSignal(0);\nsetCount(count() + 1);",
        "const [state, setState] = createStore({ n: 0 });\nsetState((draft) => { draft.n = state.n + 1; });",
    ] {
        let source = solid(body);
        let found = check(RULE, &source);
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        assert!(found[0].message.contains("never read"), "{source}");
    }
    // Writes whose result is dropped, with values or updaters that keep the state in.
    for body in [
        "const [_n, setN] = createSignal(0);\nsetN((n) => n + 1);",
        "const [_n, setN] = createSignal(0);\nvoid setN(1), setN(2);",
        "const [_n, setN] = createSignal(0);\ncond ? setN(1) : setN(2);",
        "const [_n, setN] = createSignal(0);\ncond && setN(1);",
        "const [_o, setO] = createSignal(false);\nfunction C() { return <div onClick={() => setO(true)} />; }",
        "const [_s, setS] = createStore({ n: 0, items: [] });\nsetS((draft) => { draft.n++; draft.items.push(1); delete draft.k; });",
        "const [_s, setS] = createStore({ n: 0 });\nsetS((draft) => draft.n++);",
        "const [_n, setN] = createSignal(0);\nsetN();",
        "const [_n, setN] = createSignal(0, { equals: false, ownedWrite: true });\nsetN(1);",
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
    // Plain JavaScript: TypeScript's under `checkJs` (the host's `AnalysisOptions::checks_js`).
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
    for &(source, output, needs_setting) in eslint::INVALID {
        let found = hosted(source, true);
        if needs_setting
            || source.contains("createSignal(someValue)")
            || source.contains("createStore(() => api.load()")
            || source.contains("const [config] = createStore(")
        {
            // Intentional non-reports: the plugin's `moduleSources` setting (not supported); an
            // initial value that may be a function (Solid 2's writable memo); a derived store
            // never read (its function runs: removing it may remove an effect); a store never
            // written (another `createStore` over its proxy writes it).
            assert!(found.is_empty(), "{source}\n{found:#?}");
            continue;
        }
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        let fixed = found[0]
            .suggestions
            .first()
            .map(|suggestion| suggestion.apply(source));
        assert_eq!(fixed.as_deref(), output, "{source}");
    }
}

/// Review finding 1: a store's proxy can be written through another `createStore` over it (or
/// over one of its members), here or in any module it reaches, so a store is never reported
/// "never written" (only "never read").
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
    // A store still reported never read.
    let source = solid("const [, setS] = createStore({ n: 0 });\nsetS((d) => { d.n++; });");
    assert_eq!(spans(&source, &check(RULE, &source)), ["[, setS]"]);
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
    // A compound arithmetic assignment is a number or a string.
    let source = solid("let i = 0;\nconst [v] = createSignal((i += 1));\nlog(v());");
    assert_eq!(spans(&source, &check(RULE, &source)), ["[v]"]);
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
    ] {
        let source = solid(body);
        for found in [hosted(&source, true), check(RULE, &source)] {
            assert!(found.is_empty(), "{source}\n{found:#?}");
        }
    }
    // A native handler's body still does not track, at the top level too.
    let source = solid(
        "const [n, setN] = createSignal(0);\nexport const el = <button onClick={() => setN(n() + 1)} />;",
    );
    assert_eq!(spans(&source, &check(RULE, &source)), ["n"]);
}
