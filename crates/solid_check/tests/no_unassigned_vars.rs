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
    assert_eq!(
        jsx("export let shared;\nexport const read = () => shared;"),
        ["shared"]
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
    // An unrelated comment: still reported, comments between the keyword and the binding too.
    assert_eq!(jsx("/** A note. */\n// more\nlet x; use(x);"), ["x"]);
    assert_eq!(jsx("let /* c */ x; use(x);"), ["x"]);
    assert_eq!(jsx("let a = 1, /* c */ b; use(a, b);"), ["b"]);
}

/// A file with no import or export may be a classic script: another script can assign its
/// top-level `var` and `let`. Only bindings below the top level are reported there.
#[test]
fn classic_scripts() {
    let script = "var config;\nlet shared;\nfunction init() { let local; return [config.x, shared.y, local]; }\ninit();";
    assert_eq!(reported_as(script, SourceType::jsx()), ["local"]);
    assert_eq!(reported_as(script, SourceType::cjs()), ["local"]);
    // A module: every one.
    assert_eq!(jsx(script), ["config", "shared", "local"]);
    assert_eq!(
        reported_as(&format!("import \"./setup\";\n{script}"), SourceType::jsx()),
        ["config", "shared", "local"]
    );
    // A block's `let` is not global, in a script either.
    assert_eq!(
        reported_as("{ let inner; use(inner); }", SourceType::jsx()),
        ["inner"]
    );
}
