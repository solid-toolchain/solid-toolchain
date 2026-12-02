mod support;

use oxc_allocator::Allocator;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;

const RULE: &str = "solid/no-unassigned-vars";

/// The text each diagnostic of the rule points at, `source` parsed as `source_type`.
fn reported_as(source: &str, source_type: SourceType) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| {
        assert_eq!(diagnostic.code, RULE);
        assert!(diagnostic.suggestions.is_empty());
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect()
}

/// `source` lowered by the TSRX frontend (its tree as TSX, [`solid_syntax::Module::is_tsrx`]).
fn reported_as_tsrx(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let parsed = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let module = solid_syntax::Module::from_tsrx_program(parsed.program);
    assert!(module.is_tsrx());
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| {
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect()
}

/// `.js` with JSX enabled (no `.jsx` extension): only the JSX in it makes it a compiled file.
fn js_with_jsx() -> SourceType {
    js().with_jsx(true)
}

/// `.js`: no JSX, and a file with no import or export may be a classic script.
fn js() -> SourceType {
    SourceType::from_path("input.js").expect("a dialect")
}

/// `source` as a module (`export {};` appended: a file with no import or export may be a classic
/// script, `classic_scripts`), in `.jsx`.
fn jsx(source: &str) -> Vec<String> {
    reported_as(&format!("{source}\nexport {{}};"), SourceType::jsx())
}

/// As [`jsx`], in `.tsx`.
fn tsx(source: &str) -> Vec<String> {
    reported_as(&format!("{source}\nexport {{}};"), SourceType::tsx())
}

#[test]
fn read_never_assigned() {
    assert_eq!(
        jsx("let x; use(x);\nvar y; use(typeof y);\nlet a, b; use(a, b); b = 1;\n"),
        ["x", "y", "a"]
    );
    // In a closure, a nested function, a namespace, an export.
    assert_eq!(
        jsx("export function F() { let el; onSettled(() => el.focus()); }"),
        ["el"]
    );
    // Exported with no type, TypeScript reports it (TS7005, `exported_untyped_typescript_reports`).
    assert_eq!(
        tsx("export let shared: string | undefined;\nexport const read = () => shared;"),
        ["shared: string | undefined"]
    );
}

#[test]
fn assigned() {
    for source in [
        "let x; x = 1; use(x);",
        "let x; x += 1; use(x);",
        "let x; x++; use(x);",
        "let x; [x] = list; use(x);",
        "let x; ({ x } = object); use(x);",
        "let x; ({ a: x = 1 } = object); use(x);",
        "let x; for (x of list) use(x);",
        "let x; for (x in object) use(x);",
        "let x; x ??= 1; use(x);",
        "let x = 1; use(x);",
        "for (let x of list) use(x);",
        "for (var k in object) use(k);",
        "let x; function set() { x = 1; } use(x);",
        // Never read: `no-unused-vars`'.
        "let x;",
        // Redeclared: the other declaration may initialize it.
        "var x; use(x); var x = 1;",
        "var f; use(f); function f() {}",
        // A direct `eval` or a `with` may write any name.
        "let x; eval(code); use(x);",
        "var x; function g() { eval(code); } use(x);",
    ] {
        assert!(jsx(source).is_empty(), "{source}");
    }
    assert!(
        reported_as(
            "function f() { var x; with (object) { x = 1; } use(x); }",
            SourceType::cjs()
        )
        .is_empty()
    );
}

/// `ref={el}` is the compiler's assignment (`solid_plan::assigned_ref`).
#[test]
fn refs_the_compiler_assigns() {
    for source in [
        "let el; const a = <div ref={el} />; use(el);",
        "let el; const a = <div ref={(el)} />; use(el);",
        "let api; const a = <Dialog ref={api} />; api.open();",
        "let el; const a = <my-element ref={el} />; use(el);",
        "let el; const a = <For each={rows}>{() => <li ref={el} />}</For>; use(el);",
        "let api; const a = <ui.Dialog ref={api} />; use(api);",
    ] {
        assert!(jsx(source).is_empty(), "{source}");
    }
    for source in [
        "let el: HTMLDivElement | undefined; const a = <div ref={el!} />; el?.focus();",
        "let el: any; const a = <div ref={el as any} />; use(el);",
        "let api: any; const a = <Dialog ref={api satisfies unknown} />; use(api);",
        "let api: any; const a = <Dialog ref={api!} />; use(api);",
    ] {
        assert!(tsx(source).is_empty(), "{source}");
    }
    // What the compiler does not assign: `undefined`, which as a ref is no ref; reported when
    // something else reads it.
    for value in ["[el, f]", "c ? el : f", "[c ? [el] : f]"] {
        let source = format!("let el; const a = <div ref={{{value}}} />;");
        assert!(jsx(&source).is_empty(), "{source}");
        assert_eq!(jsx(&format!("{source} use(el);")), ["el"], "{source}");
    }
    assert!(jsx("let el; const a = <div {...{ ref: el }} />;").is_empty());
    assert_eq!(
        jsx("let el; const a = <div {...{ ref: el }} />; use(el);"),
        ["el"]
    );
    // Not a ref: a prop, a callback's read, a logical operand, the test.
    assert_eq!(jsx("let el; const a = <Comp elRef={el} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div ref={() => el} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div ref={el ?? f} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div ref={el ? f : g} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div {...{ [k]: el }} />;"), ["el"]);
    // A native element's `satisfies` is applied, never assigned; a component's is assigned.
    assert!(tsx("let el: any; const a = <div ref={el satisfies unknown} />;").is_empty());
    assert_eq!(
        tsx("let el: any; const a = <div ref={el satisfies unknown} />; use(el);"),
        ["el: any"]
    );
}

/// TypeScript reports a never-assigned variable whose declared type excludes `undefined`
/// (TS2454): left to it in a file it checks.
#[test]
fn only_what_typescript_accepts() {
    let source = "let a; let b: number; let c: number | undefined; let d: any; let e: unknown;
let f!: number; let g: Maybe<number>; let h: (string | undefined); let i: null; let j: undefined;
let k: string | void;
use(a, b, c, d, e, f, g, h, i, j, k);";
    assert_eq!(
        tsx(source),
        [
            "a",
            "c: number | undefined",
            "d: any",
            "e: unknown",
            "f!: number",
            "h: (string | undefined)",
            "j: undefined"
        ]
    );
    // `// @ts-nocheck`: every one.
    assert_eq!(tsx(&format!("// @ts-nocheck\n{source}")).len(), 11);
    // A block comment is no pragma to TypeScript (`solid_semantic::pragmas`): still checked.
    assert_eq!(tsx(&format!("/* @ts-nocheck */\n{source}")).len(), 7);
    // JavaScript: a JSDoc `@type` may be `checkJs`'s.
    let js = "/** @type {number} */\nlet a;\n/** A note. */\nlet b;\nlet c;\nuse(a, b, c);";
    assert_eq!(jsx(js), ["b", "c"]);
    assert_eq!(jsx(&format!("// @ts-nocheck\n{js}")), ["a", "b", "c"]);
}

#[test]
fn ambient() {
    for source in [
        "declare let x: number; use(x);",
        "declare module \"m\" { let x: any; export function f(): typeof x; }",
        "declare global { var x: any; } use(x);",
        "declare namespace N { let x: any; } use(N);",
    ] {
        assert!(tsx(source).is_empty(), "{source}");
    }
    assert_eq!(
        tsx("namespace N { let x: any; export const f = () => x; }"),
        ["x: any"]
    );
}

#[test]
fn server_only_code() {
    assert_eq!(
        jsx("async function load() { \"use server\"; let x; return x; }\nlet y; use(y);"),
        ["y"]
    );
}

/// eslint-plugin-solid 0.20.1's suite: every valid case silent, every invalid one reported.
#[test]
fn eslint_plugin_solid() {
    for valid in [
        "let el; <div ref={el} onClick={() => el.focus()} />;",
        "let api; <Dialog ref={api} />; api.open();",
        "let x; x = 1; use(x);",
        "let x = 1; use(x);",
        "let x;",
    ] {
        assert!(jsx(valid).is_empty(), "{valid}");
    }
    for valid in [
        "let el!: HTMLDivElement; <div ref={el} onClick={() => el.focus()} />;",
        "let el: HTMLDivElement | undefined; <div ref={el!} />; el?.focus();",
        "declare let x: number; use(x);",
    ] {
        assert!(tsx(valid).is_empty(), "{valid}");
    }
    for invalid in [
        "let x; use(x);",
        "let el; <div ref={() => el} />;",
        "let el; <Comp elRef={el} />;",
    ] {
        assert_eq!(jsx(invalid).len(), 1, "{invalid}");
        assert_eq!(tsx(invalid).len(), 1, "{invalid}");
    }
}

// Review fixes (#27).

/// The pragmas as TypeScript reads them (`solid_semantic::pragmas`): where it still checks the
/// file, an annotation it reports (TS2454) is left to it.
#[test]
fn pragmas_as_typescript_reads_them() {
    let body = "let a: number; use(a);";
    for checked in [
        format!("\"use client\";\n// @ts-nocheck\n{body}"),
        format!("/* @ts-nocheck */\n{body}"),
        format!("// @ts-nocheck\n// @ts-check\n{body}"),
        format!("// @ts-nocheckfoo\n{body}"),
    ] {
        assert!(tsx(&checked).is_empty(), "{checked}");
    }
    for unchecked in [
        format!("/// @ts-nocheck\n{body}"),
        format!("// @TS-NOCHECK\n{body}"),
    ] {
        assert_eq!(tsx(&unchecked), ["a: number"], "{unchecked}");
    }
}

/// A JSDoc `@type` that `checkJs` may type the declaration from: anywhere in the comments
/// before the statement, or before the binding.
#[test]
fn jsdoc_types_with_comments_between() {
    for typed in [
        "export function f() {\n  /** @type {number} */\n  // note\n  let x;\n  return x + 1;\n}",
        "/** @type {number} */ /* note */ let x; use(x);",
        "let /** @type {number} */ x; use(x);",
        "let a = 1, /** @type {number} */ b; use(a, b);",
    ] {
        assert!(jsx(typed).is_empty(), "{typed}");
    }
    // `@typedef`, `@typeParam`: other tags, which type nothing here.
    assert_eq!(jsx("/** @typedef {number} T */\nlet x; use(x);"), ["x"]);
    assert_eq!(jsx("/** @typeParam T */ let x; use(x);"), ["x"]);
    assert_eq!(jsx("let /** @typedef {number} T */ x; use(x);"), ["x"]);
    for typed in [
        "/** @type{number} */ let x; use(x);",
        "/**\n * @type\n * {number}\n */\nlet x; use(x);",
        "/** @type {number} @typedef {string} T */ let x; use(x);",
    ] {
        assert!(jsx(typed).is_empty(), "{typed}");
    }
    // An unrelated comment: still reported, comments between the keyword and the binding too.
    assert_eq!(jsx("/** A note. */\n// more\nlet x; use(x);"), ["x"]);
    assert_eq!(jsx("let /* c */ x; use(x);"), ["x"]);
    assert_eq!(jsx("let a = 1, /* c */ b; use(a, b);"), ["b"]);
}

/// A file with no import or export may be a classic script: another script can assign its
/// top-level `var` and `let`. Only bindings below the top level are reported there. A file the
/// compiler transforms (JSX, `.jsx`/`.tsx`, `.tsrx`) is always an ES module, and CommonJS
/// (`.cjs`) wraps its top level in a function: every binding is reported in those.
#[test]
fn classic_scripts() {
    let script = "var config;\nlet shared;\nfunction init() { let local; return [config.x, shared.y, local]; }\ninit();";
    assert_eq!(reported_as(script, js()), ["local"]);
    assert_eq!(
        reported_as(
            script,
            SourceType::from_path("input.ts").expect("a dialect")
        ),
        ["local"]
    );
    // A module: every one.
    assert_eq!(jsx(script), ["config", "shared", "local"]);
    assert_eq!(
        reported_as(&format!("import \"./setup\";\n{script}"), js()),
        ["config", "shared", "local"]
    );
    // A block's `let` is not global, in a script either.
    assert_eq!(reported_as("{ let inner; use(inner); }", js()), ["inner"]);
}

#[test]
fn compiled_and_commonjs_files_are_modules() {
    // Read at the top level (no TS7034: `script_globals_typescript_reports`).
    let script = "var config;\nlet shared;\nconsole.log(config.x, shared.y);\nfunction init() { let local; return local; }\ninit();";
    let all = ["config", "shared", "local"];
    // `.jsx`/`.tsx`, JSX or not: the compiler emits an ES module the bundler loads as one.
    assert_eq!(reported_as(script, SourceType::jsx()), all);
    assert_eq!(reported_as(script, SourceType::tsx()), all);
    assert_eq!(reported_as(script, js()), ["local"]);
    // A `.js` source with JSX: a compiled file.
    let with_jsx = "let api;\nconsole.log(api);\nconst App = () => <div />;\nApp();";
    assert_eq!(reported_as(with_jsx, js_with_jsx()), ["api"]);
    // `.tsrx`.
    assert_eq!(
        reported_as_tsrx("let top: string | undefined;\nfunction f() { return top; }\nf();"),
        ["top: string | undefined"]
    );
    // CommonJS: the top level is the module function's (a module to TypeScript too).
    let captured = "var config;\nlet shared;\nfunction init() { let local; return [config.x, shared.y, local]; }\ninit();";
    assert_eq!(reported_as(captured, SourceType::cjs()), all);
}

/// The JSDoc lookup is linear: each statement's comment run is walked once, and the comments
/// between a keyword (or declarator) and its binding are found by binary search. Quadratic, the
/// first input took 25 s and the second 2.4 s in a debug build.
#[test]
fn jsdoc_lookup_scales() {
    let declarators: Vec<String> = (0..8_000).map(|i| format!("/* c{i} */ a{i}")).collect();
    let reads: Vec<String> = (0..8_000).map(|i| format!("a{i}")).collect();
    let run: String = (0..8_000).map(|i| format!("  // r{i}\n")).collect();
    let one_statement = format!(
        "export function f() {{\n{run}  let {};\n  return [{}];\n}}",
        declarators.join(", "),
        reads.join(", ")
    );
    let statements: String = (0..20_000)
        .map(|i| format!("  /* c{i} */ /** n{i} */ let a{i}; use(a{i});\n"))
        .collect();
    let many_statements = format!("export function f() {{\n{statements}}}");
    for (source, count) in [(one_statement, 8_000), (many_statements, 20_000)] {
        let start = std::time::Instant::now();
        assert_eq!(reported_as(&source, SourceType::jsx()).len(), count);
        let elapsed = start.elapsed();
        // Linear: 0.05 s and 0.18 s on a laptop; quadratic, 25 s and 2.4 s.
        assert!(
            elapsed.as_secs_f64() < 1.5,
            "{count} declarators: {elapsed:?}"
        );
    }
}

/// Review fix round 3 (#27): TypeScript attaches a JSDoc before `export` to the whole statement
/// (`/** @type {number} */ export let x;`: TS2454 at the read), so the rule leaves it, and one
/// between `export` and `let` too.
#[test]
fn jsdoc_types_before_export() {
    for typed in [
        "/** @type {number} */\nexport let x;\nconsole.log(x + 1);",
        "/** @type {number} */ // note\nexport var x;\nconsole.log(x + 1);",
        "export /** @type {number} */ let x;\nconsole.log(x + 1);",
    ] {
        assert!(reported_as(typed, SourceType::jsx()).is_empty(), "{typed}");
    }
    // A JSDoc with no `@type` types nothing. (Exported, the untyped `x` is TypeScript's TS7005,
    // `exported_untyped_typescript_reports`.)
    assert_eq!(
        reported_as(
            "/** A note. */\nlet x;\nconsole.log(x + 1);\nexport {};",
            SourceType::jsx()
        ),
        ["x"]
    );
}

/// Review fix round 3 (#27): a `.tsx`/`.jsx` file with no import or export is a global script
/// to TypeScript, which reports a top-level variable with no type that a function reads
/// (TS7034, "implicitly has type 'any' in some locations"): the rule leaves those where
/// TypeScript checks the file. Read at the top level only, or annotated, TypeScript is silent
/// and the rule reports; under `// @ts-nocheck` too.
#[test]
fn script_globals_typescript_reports() {
    let captured = "let api;\nfunction App() { return <div>{api.name}</div>; }\nApp();";
    assert!(reported_as(captured, SourceType::tsx()).is_empty());
    assert!(reported_as(captured, SourceType::jsx()).is_empty());
    assert!(
        reported_as(
            "var config;\nfunction init() { return config.x; }\ninit();",
            SourceType::tsx()
        )
        .is_empty()
    );
    assert_eq!(
        reported_as("let api;\nconsole.log(api);", SourceType::tsx()),
        ["api"]
    );
    assert_eq!(
        reported_as(
            "let api: { name: string } | undefined;\nfunction f() { return api; }\nf();",
            SourceType::tsx()
        ),
        ["api: { name: string } | undefined"]
    );
    assert_eq!(
        reported_as(&format!("// @ts-nocheck\n{captured}"), SourceType::tsx()),
        ["api"]
    );
    // A module to TypeScript too: reported.
    assert_eq!(
        reported_as(&format!("{captured}\nexport {{}};"), SourceType::tsx()),
        ["api"]
    );
}

/// Review fix round 4 (#27): TypeScript does not narrow an exported `let`/`var` with no type
/// (the `export` modifier opts out of control-flow `any`) and, under `noImplicitAny`, reports
/// it (TS7005 "implicitly has an 'any' type") at the binding the rule would report. Where it
/// may check the file, the rule leaves it: `.ts`/`.tsx`, and JavaScript not under
/// `// @ts-nocheck` (whose `checkJs` the rule does not see). In a namespace too.
#[test]
fn exported_untyped_typescript_reports() {
    let ts = SourceType::from_path("input.ts").expect("a dialect");
    for (source, source_type) in [
        ("export let x;\nconsole.log(x);", ts),
        ("export let x;\nconsole.log(x);", SourceType::tsx()),
        ("export var x; console.log(typeof x);", SourceType::tsx()),
        (
            "export let x = undefined, y; console.log(x, y);",
            SourceType::tsx(),
        ),
        (
            "// @ts-check\nexport let x; console.log(x);",
            SourceType::jsx(),
        ),
        ("export let x; console.log(x);", SourceType::jsx()),
        ("/** hello */\nexport let x;\nconsole.log(x);", js()),
        // `x` typed (TS2454), `y` not (TS7005).
        (
            "export let /** @type {number} */ x, y;\nconsole.log(x, y);",
            js(),
        ),
        (
            "namespace N { export let x; console.log(x); }\nexport {};",
            SourceType::tsx(),
        ),
    ] {
        assert!(
            reported_as(source, source_type).is_empty(),
            "{source}: {:?}",
            reported_as(source, source_type)
        );
    }
    // TypeScript is silent: no `export` modifier (narrowed), a type that admits `undefined`,
    // `// @ts-nocheck`.
    for (source, reported) in [
        ("let x; export { x }; console.log(x);", "x"),
        ("namespace N { let x; console.log(x); }\nexport {};", "x"),
        (
            "export let x: string | undefined;\nconsole.log(x);",
            "x: string | undefined",
        ),
        ("export let x: any;\nconsole.log(x);", "x: any"),
        ("// @ts-nocheck\nexport let x; console.log(x);", "x"),
    ] {
        assert_eq!(
            reported_as(source, SourceType::tsx()),
            [reported],
            "{source}"
        );
    }
    assert_eq!(
        reported_as(
            "// @ts-nocheck\nexport let x; console.log(x);",
            SourceType::jsx()
        ),
        ["x"]
    );
}

/// Review fix round 4 (#27): TypeScript's flow containers, where a script global with no type
/// is read and TypeScript reports it (TS7034), are a function (but an IIFE), a class property
/// (its initializer and its computed key, `accessor` and `static` too), a method's or
/// accessor's computed key (class or object literal), and a namespace body. A static block, an
/// object property's computed key and `extends` are not: TypeScript is silent there.
#[test]
fn script_globals_read_in_class_fields() {
    for (source, source_type) in [
        (
            "let api;\nclass A { p = String(api); }\nnew A();\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nclass A { static p = String(api); }\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nconst C = class { p = api; };\n<div/>;",
            SourceType::jsx(),
        ),
        (
            "let api;\nclass A { accessor p = api; }\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nclass A { [String(api)] = 1; }\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nclass A { [String(api)]() {} }\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nclass A { get [String(api)]() { return 1; } }\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nconst o = { [String(api)]() {} };\n<div/>;",
            SourceType::tsx(),
        ),
        (
            "let api;\nnamespace N { console.log(api); }\n<div/>;",
            SourceType::tsx(),
        ),
    ] {
        assert!(
            reported_as(source, source_type).is_empty(),
            "{source}: {:?}",
            reported_as(source, source_type)
        );
    }
    for source in [
        "let api;\nclass A { static { console.log(api); } }\n<div/>;",
        "let api;\nconst o = { [String(api)]: 1 };\n<div/>;",
        "let api;\nclass A extends (api as any) {}\n<div/>;",
    ] {
        assert_eq!(reported_as(source, SourceType::tsx()), ["api"], "{source}");
    }
}

/// Review fix round 4 (#27): in sloppy code (a classic script not under `"use strict"`), a
/// block-level function declaration assigns its function's `var` of the same name (Annex B.3.3),
/// and `var arguments` in a non-arrow function is the arguments object: neither is reported.
/// Strict code (a `"use strict"` directive, a class, a module) is.
#[test]
fn sloppy_scripts() {
    for source in [
        "function f() { var x; { function x() {} } return x; }\nconsole.log(typeof f());",
        "function f() { var x; if (true) { { function x() {} } } return x; }\nconsole.log(typeof f());",
        "function f() { var arguments; return arguments; }\nconsole.log(typeof f(1));",
    ] {
        assert!(reported_as(source, js()).is_empty(), "{source}");
    }
    for source in [
        "\"use strict\";\nfunction f() { var x; { function x() {} } return x; }\nconsole.log(typeof f());",
        "function f() { \"use strict\"; var x; { function x() {} } return x; }\nconsole.log(typeof f());",
        "class A { m() { var x; { function x() {} } return x; } }\nconsole.log(typeof new A().m());",
        "function g() { const f = () => { var arguments; return arguments; }; return f(); }\nconsole.log(typeof g(1));",
        "export function f() { var x; { function x() {} } return x; }",
    ] {
        let reported = reported_as(source, js());
        assert_eq!(reported.len(), 1, "{source}: {reported:?}");
    }
}
