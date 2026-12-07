mod support;

use oxc_allocator::Allocator;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::TypeScope;
use support::Analyzed;
use support::scaling::assert_linear;

const RULE: &str = "solid/no-unassigned-vars";

/// The text each diagnostic of the rule points at, `source` parsed as `source_type`.
fn reported_as(source: &str, source_type: SourceType) -> Vec<String> {
    reported_under(source, source_type, TypeScope::Unchecked)
}

/// The rule on `source` where the host knows `programs` of the programs that hold it (a
/// JavaScript file with no pragma reads it; [`reported_as`]: no checking program does).
/// The same when the host gives `programs` only when asked (`Host::ask_programs`, round 4).
fn reported_under(source: &str, source_type: SourceType, programs: TypeScope) -> Vec<String> {
    let given = run_under(source, source_type, programs, None);
    let ask = || programs;
    let asked = run_under(
        source,
        source_type,
        TypeScope::Unknown,
        Some(solid_semantic::host::AskPrograms(&ask)),
    );
    assert_eq!(given, asked, "{source}");
    given
}

fn run_under(
    source: &str,
    source_type: SourceType,
    programs: TypeScope,
    ask_programs: Option<solid_semantic::host::AskPrograms<'_>>,
) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = support::attesting(Default::default(), &AnalysisOptions::default());
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            programs,
            ask_programs,
            render: &render,
            ..Default::default()
        },
        ..AnalysisOptions::default()
    };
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

/// As [`jsx`], in `.tsx`: a file TypeScript checks, where the rule reports only what TypeScript
/// does not (no TS2454, TS7005, TS7034).
fn tsx(source: &str) -> Vec<String> {
    reported_as(&format!("{source}\nexport {{}};"), SourceType::tsx())
}

/// As [`tsx`], under `// @ts-nocheck`: TypeScript checks nothing, the rule reports.
fn tsx_nocheck(source: &str) -> Vec<String> {
    tsx(&format!("// @ts-nocheck\n{source}"))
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
    // Exported with no type, TypeScript may report it (TS7005,
    // `exported_untyped_typescript_reports`); where it checks nothing, reported.
    assert_eq!(
        tsx_nocheck("export let shared: string | undefined;\nexport const read = () => shared;"),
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
        assert!(tsx_nocheck(source).is_empty(), "{source}");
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
    // Not a ref: a prop, a callback's read, the test of a conditional that does not apply it.
    // (A logical operand is a fallback: `ref_fallbacks`.)
    assert_eq!(jsx("let el; const a = <Comp elRef={el} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div ref={() => el} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div ref={el ? f : g} />;"), ["el"]);
    assert_eq!(jsx("let el; const a = <div {...{ [k]: el }} />;"), ["el"]);
    // A native element's `satisfies` is applied, never assigned; a component's is assigned.
    assert!(tsx_nocheck("let el: any; const a = <div ref={el satisfies unknown} />;").is_empty());
    assert_eq!(
        tsx_nocheck("let el: any; const a = <div ref={el satisfies unknown} />; use(el);"),
        ["el: any"]
    );
}

/// A TypeScript dialect is checked: TypeScript reports a never-assigned variable whose type
/// excludes `undefined` (TS2454), and one read where `undefined` goes wrong (TS2722, TS18048);
/// the rule leaves every one to it, those TypeScript accepts too (a documented false negative).
/// Where TypeScript checks the file, what it does not report (no TS2454): a type that
/// takes `undefined` (`any`, `unknown`, a union with `undefined`), `!`, or no type read where it
/// is declared. A type it reports (`number`, `null`, `T | void`), `void`, or one the rule cannot
/// read (an alias) waits for the type layer. Under `// @ts-nocheck`, every one is
/// reported, annotated or not.
#[test]
fn typescript_dialects_report_what_typescript_does_not() {
    let source = "let a; let b: number; let c: number | undefined; let d: any; let e: unknown;
let f!: number; let g: Maybe<number>; let h: (string | undefined); let i: null; let j: undefined;
let k: string | void; let l: void; let m: HTMLElement | null;
use(a, b, c, d, e, f, g, h, i, j, k, l, m);";
    let silent_to_typescript = [
        "a",
        "c: number | undefined",
        "d: any",
        "e: unknown",
        "f!: number",
        "h: (string | undefined)",
        "j: undefined",
    ];
    assert_eq!(tsx(source), silent_to_typescript);
    assert_eq!(tsx_nocheck(source).len(), 13);
    // A block comment is no pragma to TypeScript (`solid_semantic::pragmas`): still checked.
    assert_eq!(
        tsx(&format!("/* @ts-nocheck */\n{source}")),
        silent_to_typescript
    );
    // JavaScript: a JSDoc `@type` may be `checkJs`'s (TS2454 for a type that excludes
    // `undefined`), which waits for the type layer.
    let js = "/** @type {number} */\nlet a;\n/** A note. */\nlet b;\nlet c;\nuse(a, b, c);";
    assert_eq!(jsx(js), ["b", "c"]);
    assert_eq!(jsx(&format!("// @ts-nocheck\n{js}")), ["a", "b", "c"]);
    assert_eq!(jsx(&format!("// @ts-check\n{js}")), ["b", "c"]);
    // #170 round 2 review: prose after a canonical `// @ts-nocheck` changes nothing (round 2
    // read it as an unknowable coverage and dropped the report); a malformed directive line
    // makes it unknowable: silent.
    let component = "export function View() { let value; return <b>{value}</b>; }";
    assert_eq!(
        tsx(&format!(
            "// @ts-nocheck\n// Documentation mentions ts-check here.\n{component}"
        )),
        ["value"]
    );
    assert!(tsx(&format!("// @ts-nocheck2\n{component}")).is_empty());
    // Checked, TypeScript says nothing of `value` (no type, read where declared).
    assert_eq!(tsx(component), ["value"]);
    // Read from a function of its own, TypeScript may report it (TS7034): left to the layer.
    assert!(tsx("let value; export const f = () => value;").is_empty());
}

#[test]
fn ambient() {
    for source in [
        "declare let x: number; use(x);",
        "declare module \"m\" { let x: any; export function f(): typeof x; }",
        "declare global { var x: any; } use(x);",
        "declare namespace N { let x: any; } use(N);",
    ] {
        assert!(tsx_nocheck(source).is_empty(), "{source}");
    }
    assert_eq!(
        tsx_nocheck("namespace N { let x: any; export const f = () => x; }"),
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
        assert!(tsx_nocheck(valid).is_empty(), "{valid}");
    }
    // In `.tsx` where TypeScript reports nothing (no type, read where declared); a read from
    // a function of its own may be TS7034's.
    for (invalid, typescript_silent) in [
        ("let x; use(x);", true),
        ("let el; <div ref={() => el} />;", false),
        ("let el; <Comp elRef={el} />;", true),
    ] {
        assert_eq!(jsx(invalid).len(), 1, "{invalid}");
        assert_eq!(tsx_nocheck(invalid).len(), 1, "{invalid}");
        assert_eq!(
            tsx(invalid).len(),
            usize::from(typescript_silent),
            "{invalid}"
        );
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
            &format!("// @ts-nocheck\n{script}"),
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
    assert_eq!(
        reported_as(&format!("// @ts-nocheck\n{script}"), SourceType::tsx()),
        all
    );
    assert_eq!(reported_as(script, js()), ["local"]);
    // A `.js` source with JSX: a compiled file.
    let with_jsx = "let api;\nconsole.log(api);\nconst App = () => <div />;\nApp();";
    assert_eq!(reported_as(with_jsx, js_with_jsx()), ["api"]);
    // `.tsrx`.
    assert_eq!(
        reported_as_tsrx(
            "// @ts-nocheck\nlet top: string | undefined;\nfunction f() { return top; }\nf();"
        ),
        ["top: string | undefined"]
    );
    // CommonJS: the top level is the module function's (a module to TypeScript too).
    let captured = "var config;\nlet shared;\nfunction init() { let local; return [config.x, shared.y, local]; }\ninit();";
    assert_eq!(reported_as(captured, SourceType::cjs()), all);
}

/// The JSDoc lookup is linear: each statement's comment run is walked once, and the comments
/// between a keyword (or declarator) and its binding are found by binary search. Quadratic, 8,000
/// declarators took 25 s and 20,000 statements 2.4 s in a debug build. Counted work
/// (`solid_kernel::work`: each comment looked at for a JSDoc `@type`), never timed.
#[test]
fn jsdoc_lookup_scales() {
    let one_statement = |n: usize| {
        let declarators: Vec<String> = (0..n).map(|i| format!("/* c{i} */ a{i}")).collect();
        let reads: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
        let run: String = (0..n).map(|i| format!("  // r{i}\n")).collect();
        format!(
            "export function f() {{\n{run}  let {};\n  return [{}];\n}}",
            declarators.join(", "),
            reads.join(", ")
        )
    };
    let many_statements = |n: usize| {
        let statements: String = (0..n)
            .map(|i| format!("  /* c{i} */ /** n{i} */ let a{i}; use(a{i});\n"))
            .collect();
        format!("export function f() {{\n{statements}}}")
    };
    for (shape, make) in [
        (
            "declarators of one statement",
            &one_statement as &dyn Fn(usize) -> String,
        ),
        ("statements", &many_statements),
    ] {
        assert_linear(
            &format!("JSDoc lookup, {shape}"),
            1_000,
            |n| (unchecked(make(n), SourceType::jsx()), n),
            |(analyzed, n)| assert_eq!(analyzed.run(RULE).len(), *n),
        );
    }
}

/// [`Analyzed`] under a host that knows no checking program holds the file.
fn unchecked(source: String, source_type: SourceType) -> Analyzed {
    Analyzed::new(
        source,
        source_type,
        AnalysisOptions {
            host: solid_semantic::host::Host {
                programs: TypeScope::Unchecked,
                render: Box::leak(Box::new(support::attesting(
                    Default::default(),
                    &AnalysisOptions::default(),
                ))),
                ..Default::default()
            },
            ..AnalysisOptions::default()
        },
    )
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
        reported_as("let api;\nconsole.log(api);", SourceType::jsx()),
        ["api"]
    );
    assert_eq!(
        reported_as(&format!("// @ts-nocheck\n{captured}"), SourceType::tsx()),
        ["api"]
    );
    // A module to TypeScript too: reported.
    assert_eq!(
        reported_as(&format!("{captured}\nexport {{}};"), SourceType::jsx()),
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
        ("// @ts-nocheck\nexport let x; console.log(x);", "x"),
    ] {
        assert_eq!(
            reported_as(source, SourceType::jsx()),
            [reported],
            "{source}"
        );
    }
    for (source, reported) in [
        ("namespace N { let x; console.log(x); }\nexport {};", "x"),
        (
            "export let x: string | undefined;\nconsole.log(x);",
            "x: string | undefined",
        ),
        ("export let x: any;\nconsole.log(x);", "x: any"),
        ("export let x; console.log(x);", "x"),
    ] {
        assert_eq!(
            reported_as(&format!("// @ts-nocheck\n{source}"), SourceType::tsx()),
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
            SourceType::jsx(),
        ),
        (
            "let api;\nclass A { static p = String(api); }\n<div/>;",
            SourceType::jsx(),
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
            SourceType::jsx(),
        ),
        (
            "let api;\nclass A { [String(api)]() {} }\n<div/>;",
            SourceType::jsx(),
        ),
        (
            "let api;\nclass A { get [String(api)]() { return 1; } }\n<div/>;",
            SourceType::jsx(),
        ),
        (
            "let api;\nconst o = { [String(api)]() {} };\n<div/>;",
            SourceType::jsx(),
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
        "let api;\nclass A extends api {}\n<div/>;",
    ] {
        assert_eq!(reported_as(source, SourceType::jsx()), ["api"], "{source}");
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

// Review fixes round 5 (#27).

/// Round 5, then the recall round: in a file TypeScript checks (a TypeScript dialect, `.tsrx`
/// included, or JavaScript under `// @ts-check`), only what TypeScript does not report (no
/// TS2454, TS7005, TS7034). It reports a type that excludes `undefined` (TS2454, a nested
/// function's read too since TypeScript 5.7: the variable is never initialized), and a variable
/// with no type that is exported (TS7005) or read from a function of its own (TS7034), under
/// `noImplicitAny`: those wait for the type layer. Under `// @ts-nocheck`, every case, in any
/// dialect.
#[test]
fn only_where_typescript_does_not_check() {
    let ts = SourceType::from_path("input.ts").expect("a dialect");
    for (source, source_type, reported) in [
        ("let x; console.log(x);\nexport {};", ts, "x"),
        ("let x; console.log(x);\nexport {};", SourceType::tsx(), "x"),
        (
            "let x: number | undefined; x?.toFixed();\nexport {};",
            SourceType::tsx(),
            "x: number | undefined",
        ),
        (
            "// @ts-check\nlet x; console.log(x);\nexport {};",
            SourceType::jsx(),
            "x",
        ),
        (
            "// @ts-check\nlet x; console.log(x);\nexport {};",
            js(),
            "x",
        ),
        (
            "/* @ts-nocheck */\nlet x; console.log(x);\nexport {};",
            SourceType::tsx(),
            "x",
        ),
    ] {
        assert_eq!(reported_as(source, source_type), [reported], "{source}");
    }
    for (source, source_type) in [
        ("let x: number; console.log(x);\nexport {};", ts),
        ("let x: number; export const f = () => x;", ts),
        ("let x: HTMLElement | null; console.log(x);\nexport {};", ts),
        (
            "let x: Props; console.log(x);\nexport {};",
            SourceType::tsx(),
        ),
        ("let x; export const f = () => x;", ts),
        ("export let x; console.log(x);", ts),
        (
            "// @ts-check\n/** @type {number} */\nlet x; console.log(x);\nexport {};",
            js(),
        ),
        // `ref={el}` assigns it, typed or not.
        (
            "let el: HTMLDivElement | undefined; <div ref={el} />; el?.focus();\nexport {};",
            SourceType::tsx(),
        ),
        (
            "let el!: HTMLDivElement; <div ref={el} />; el.focus();\nexport {};",
            SourceType::tsx(),
        ),
    ] {
        assert!(
            reported_as(source, source_type).is_empty(),
            "{source}: {:?}",
            reported_as(source, source_type)
        );
    }
    assert!(reported_as_tsrx("let top;\nfunction f() { return top; }\nf();").is_empty());
    assert_eq!(
        reported_as_tsrx("export function f() { let x: string | undefined; return x; }"),
        ["x: string | undefined"]
    );
    // `// @ts-nocheck`: every case, whatever TypeScript would have said.
    for (source, source_type, reported) in [
        (
            "// @ts-nocheck\nlet x: number; console.log(x);\nexport {};",
            ts,
            "x: number",
        ),
        (
            "// @ts-nocheck\nlet x!: number; console.log(x);\nexport {};",
            SourceType::tsx(),
            "x!: number",
        ),
        (
            "// @ts-nocheck\nexport let x; console.log(x);",
            SourceType::tsx(),
            "x",
        ),
        (
            "// @ts-nocheck\nlet api;\nfunction App() { return <div>{api}</div>; }\nApp();",
            SourceType::tsx(),
            "api",
        ),
        (
            "// @ts-nocheck\n/** @type {number} */\nlet x; console.log(x);\nexport {};",
            SourceType::jsx(),
            "x",
        ),
        ("// @ts-nocheck\nexport let x; console.log(x);", js(), "x"),
    ] {
        assert_eq!(reported_as(source, source_type), [reported], "{source}");
    }
    // JavaScript with no pragma: TypeScript checks it only under `checkJs`, which the rule does
    // not see; reported, but for what TypeScript would report under `checkJs` (a JSDoc
    // `@type`, an exported binding, a script global read in a function).
    assert_eq!(jsx("let x; console.log(x);"), ["x"]);
    assert!(jsx("/** @type {number} */\nlet x; console.log(x);").is_empty());
}

/// Round 5: CommonJS (`.cjs`) runs inside Node's module function, whose parameters are
/// `exports, require, module, __filename, __dirname`: a top-level `var` of one of those names
/// redeclares the parameter and keeps its value. In a `.js` file with no import or export (which
/// Node runs as CommonJS by default) the top level is already left alone (`classic_scripts`).
#[test]
fn commonjs_wrapper_parameters() {
    let wrapper = "var require, module, exports, __filename, __dirname;\nconsole.log([typeof require, typeof module, typeof exports, typeof __filename, typeof __dirname].join(\" \"));";
    assert!(reported_as(wrapper, SourceType::cjs()).is_empty());
    assert!(reported_as(wrapper, js()).is_empty());
    // Another name, or the same name in a function (a local of its own), is reported.
    assert_eq!(
        reported_as("var config; console.log(config);", SourceType::cjs()),
        ["config"]
    );
    assert_eq!(
        reported_as(
            "function f() { var require; return require; }\nconsole.log(f());",
            SourceType::cjs()
        ),
        ["require"]
    );
}

/// Round 5: CommonJS code is sloppy unless it says `"use strict"`: a block-level function
/// assigns its function's `var` (Annex B.3.3), and `var arguments` is the arguments object (the
/// module function's, at the top level).
#[test]
fn commonjs_sloppy_code() {
    for source in [
        "function run() { var x; { function x() { return 42; } } return x(); }\nconsole.log(run());",
        "function run() { var arguments; return arguments[0]; }\nconsole.log(run(41));",
        "var x; { function x() { return 1; } }\nconsole.log(x());",
        "var arguments;\nconsole.log(arguments.length);",
    ] {
        assert!(
            reported_as(source, SourceType::cjs()).is_empty(),
            "{source}: {:?}",
            reported_as(source, SourceType::cjs())
        );
    }
    for source in [
        "\"use strict\";\nfunction run() { var x; { function x() { return 42; } } return x(); }\nconsole.log(run());",
        "function f() { const g = () => { var arguments; return arguments; }; return g(); }\nconsole.log(f());",
    ] {
        assert_eq!(reported_as(source, SourceType::cjs()).len(), 1, "{source}");
    }
}

/// Round 5: a ref's fallback (`ref={ref ?? capture}`, `||`, `&&`, a conditional testing the
/// variable it applies) only ever applies the value as a ref: `undefined` there falls back, it is
/// not a read that can go wrong. Reported when something else reads it.
#[test]
fn ref_fallbacks() {
    for value in [
        "ref ?? capture",
        "ref || capture",
        "ok && ref",
        "ref ? ref : capture",
        "!ref ? capture : ref",
        "ref != null ? ref : capture",
        "ref === undefined ? capture : ref",
        "(ref as any) ?? capture",
    ] {
        let source = format!(
            "let ref;\nconst capture = (el) => {{ el.dataset.captured = \"yes\"; }};\nexport const View = () => <div id=\"target\" ref={{{value}}} />;"
        );
        let source_type = if value.contains(" as ") {
            SourceType::tsx()
        } else {
            SourceType::jsx()
        };
        let source = if source_type.is_typescript() {
            format!("// @ts-nocheck\n{source}")
        } else {
            source
        };
        assert!(
            reported_as(&source, source_type).is_empty(),
            "{source}: {:?}",
            reported_as(&source, source_type)
        );
        assert_eq!(
            reported_as(&format!("{source}\nconsole.log(ref);"), source_type),
            ["ref"],
            "{source}"
        );
    }
    // A test of another variable is an ordinary read.
    assert_eq!(jsx("let c; const a = <div ref={c ? f : g} />;"), ["c"]);
}

/// Round 5: a line comment with trailing whitespace (`// padded   `) between a JSDoc `@type` and
/// the declaration: its span runs to the line break, past the trimmed offset, and the backward
/// scan stopped there (`solid_syntax::comments::ending_at`). The same comment between `let` and
/// the binding hid the declaration from the prefilter.
#[test]
fn padded_line_comments() {
    assert!(jsx("/** @type {number} */\n// padded   \nlet x;\nconsole.log(x);").is_empty());
    assert!(
        jsx("/** @type {number} */\n// padded\t \n/* b */  \nlet x;\nconsole.log(x);").is_empty()
    );
    assert_eq!(
        jsx("/** A note. */\n// padded   \nlet x;\nconsole.log(x);"),
        ["x"]
    );
    assert_eq!(jsx("let // padded   \n  x;\nconsole.log(x);"), ["x"]);
    assert_eq!(
        jsx("let a = 1, // padded   \n  b;\nconsole.log(a, b);"),
        ["b"]
    );
}

/// Round 5: whether a script global's read is in a function (TS7034's flow containers) is found
/// once per scope, not by walking every read's ancestors: N globals read at the bottom of N
/// nested blocks was N² scope steps. Counted work (`solid_kernel::work`: each scope step), never
/// timed.
#[test]
fn scope_walk_scales() {
    let run = || {
        assert_linear(
            "N globals read under N nested blocks",
            256,
            |n| {
                let names: Vec<String> = (0..n).map(|i| format!("x{i}")).collect();
                let source = format!(
                    "let {};\n{}[{}];\n{}\n<div />;",
                    names.join(", "),
                    "{ let y;\n".repeat(n),
                    names.join(", "),
                    "}".repeat(n)
                );
                (unchecked(source, SourceType::jsx()), n)
            },
            // The rule's work only (the parse and the analysis are the same either way).
            |(analyzed, n)| assert_eq!(analyzed.run(RULE).len(), *n),
        );
    };
    // Deep nesting: a thread with room for the parser's and the visitors' recursion.
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

/// Round 6: a namespace's exported `let`/`var` is a property of the namespace object (every
/// reference in the namespace compiles to `N.x`): `N.x = 5` outside, or `x = v` in another
/// block of the merged namespace, writes it. An unexported one is a plain local.
#[test]
fn namespace_exports() {
    for source in [
        "namespace N { export let x; export function get() { return x; } }\nN.x = 5;",
        "namespace N { export var x; export function get() { return x; } }\nnamespace N { export function set(v) { x = v; } }",
        "namespace A.B { export let x; export const get = () => x; }",
        "export namespace N { export let x, y; console.log(x, y); }",
    ] {
        assert!(tsx_nocheck(source).is_empty(), "{source}");
    }
    assert_eq!(
        tsx_nocheck(
            "namespace N { let x; export function get() { return x; } }\n(N as any).x = 5;"
        ),
        ["x"]
    );
    assert_eq!(
        tsx_nocheck("namespace N { export function get() { let y; return y; } }"),
        ["y"]
    );
}

/// Round 6: a ref's nested conditionals (`el ? el : c ? f : c ? f : … : f`) are walked once:
/// each conditional rescanned the applied reads of every conditional below it (N²). Counted
/// work (`solid_kernel::work`: each step of the ref's walk), never timed.
#[test]
fn nested_ref_conditionals_scale() {
    let run = || {
        assert_linear(
            "a ref's nested conditionals",
            1_024,
            |n| {
                let source = format!(
                    "let el;\nconst f = () => {{}};\nexport const V = (c) => <div ref={{el ? el : {}f}} />;",
                    "c ? f : ".repeat(n)
                );
                unchecked(source, SourceType::jsx())
            },
            |analyzed| assert!(analyzed.run(RULE).is_empty()),
        );
    };
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

/// The coverage fact (`TypeScope`): JavaScript with no pragma is reported only where the host
/// knows no checking program holds it; checked or unknown, TypeScript's (silent).
#[test]
fn coverage_decides_javascript() {
    let source = "export function f() { let x; return x; }";
    assert_eq!(
        reported_under(source, SourceType::mjs(), TypeScope::Unchecked),
        ["x"]
    );
    // Checked or unknown: what TypeScript leaves (no type, read where declared).
    assert_eq!(
        reported_under(source, SourceType::mjs(), TypeScope::Unknown),
        ["x"]
    );
    assert_eq!(
        reported_under(source, SourceType::mjs(), TypeScope::Checked),
        ["x"]
    );
    let typed = "export function f() { /** @type {number} */ let x; return x; }";
    // A JSDoc `@type` waits for the type layer (TS2454 under `checkJs`), whatever the host.
    for programs in [TypeScope::Unchecked, TypeScope::Unknown, TypeScope::Checked] {
        assert!(reported_under(typed, SourceType::mjs(), programs).is_empty());
    }
    // A pragma decides whatever the host knows.
    let nocheck = format!("// @ts-nocheck\n{source}");
    assert_eq!(
        reported_under(&nocheck, SourceType::mjs(), TypeScope::Unknown),
        ["x"]
    );
    let check = format!("// @ts-check\n{typed}");
    assert!(reported_under(&check, SourceType::mjs(), TypeScope::Unchecked).is_empty());
}

/// Round 4: JavaScript with no pragma is read as unchecked until a report; the host's coverage
/// (which may cost a search of the workspace's configs) is asked only then, once.
#[test]
fn coverage_is_asked_only_for_a_report() {
    use solid_semantic::host::AskPrograms;
    let asked = std::cell::Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        TypeScope::Unchecked
    };
    let run = |source: &str, source_type: SourceType| {
        run_under(
            source,
            source_type,
            TypeScope::Unknown,
            Some(AskPrograms(&ask)),
        )
        .len()
    };
    let js = SourceType::mjs();
    assert_eq!(run("export function f() { let x = 1; return x; }", js), 0);
    assert_eq!(asked.get(), 0);
    assert_eq!(
        run("export function f() { let x, y; return x + y; }", js),
        2
    );
    assert_eq!(asked.get(), 1);
    assert_eq!(
        run(
            "// @ts-nocheck\nexport function f() { let x; return x; }",
            js
        ),
        1
    );
    assert_eq!(
        run("export function f() { let x; return x; }", SourceType::ts()),
        1
    );
    assert_eq!(asked.get(), 1);
}

/// The recall round: in a file TypeScript checks, the type layer decides what the rule cannot
/// read (TS2454, TS7005, TS7034 asked over the declarator and its references): a gate for an
/// alias or a type that excludes `undefined` (reported only on no), and a guard for a type the
/// rule reads as silent (dropped only on yes).
#[test]
fn typed_files_ask_the_type_layer() {
    use solid_check::types::{Answer, Ask};
    let rule = RULE;
    let run = |source: &str, rejected: Answer| -> (Vec<String>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let (diagnostics, _) =
            support::check_typed_as(rule, source, SourceType::tsx(), |ask, text| {
                let Ask::Rejected(codes) = ask else {
                    panic!("asked {ask:?}");
                };
                assert_eq!(codes.as_slice(), [2454, 7005, 7034]);
                asked.borrow_mut().push(text.to_owned());
                rejected
            });
        let reported = diagnostics
            .iter()
            .map(|diagnostic| {
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect();
        (reported, asked.into_inner())
    };
    // An alias: reported where TypeScript is silent (it takes `undefined`), not where it
    // reports, nor with no answer.
    let alias = "type Maybe<T> = T | undefined;\nlet x: Maybe<number>;\nexport const y = x;";
    let (reported, asked) = run(alias, Answer::No);
    assert_eq!(reported, ["x: Maybe<number>"]);
    assert_eq!(asked, ["x: Maybe<number>;\nexport const y = x"]);
    assert!(run(alias, Answer::Yes).0.is_empty());
    assert!(run(alias, Answer::Unknown).0.is_empty());
    // A read from a nested function, no type: TS7034 under `noImplicitAny`.
    let nested = "let x;\nexport const f = () => x;";
    assert_eq!(run(nested, Answer::No).0, ["x"]);
    assert!(run(nested, Answer::Yes).0.is_empty());
    // A type that takes `undefined`: reported unless TypeScript reports it after all.
    let admits = "let x: string | undefined;\nexport const y = x;";
    assert_eq!(run(admits, Answer::Unknown).0, ["x: string | undefined"]);
    assert_eq!(run(admits, Answer::No).0, ["x: string | undefined"]);
    assert!(run(admits, Answer::Yes).0.is_empty());
}
