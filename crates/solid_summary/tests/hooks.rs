//! Ruling UC's summary lines (`solid_semantic::hooks`): which exported functions are context
//! hooks, and which provider tags a module renders.

use solid_summary::{Hook, Provider, Summary, summarize};

fn hooks(source: &str) -> Vec<(String, String, Vec<String>)> {
    let summary = summarize(source, "/p/h.tsx").expect("parses");
    let decoded = Summary::decode(&summary.encode()).expect("decodes");
    assert_eq!(decoded, summary, "round trip");
    let mut out = Vec::new();
    for export in summary.exports() {
        for Hook {
            name,
            context,
            exported,
        } in summary.hooks(&export.name)
        {
            out.push((name.clone(), context.clone(), exported.clone()));
        }
    }
    out
}

fn is_hook(source: &str, name: &str) -> bool {
    hooks(source).iter().any(|(hook, ..)| hook == name)
}

const DIALOG: &str = r#"import { createContext, useContext } from "solid-js";
export interface V { a: number }
export const DialogContext = createContext<V>();
export function useDialogContext() {
	const context = useContext(DialogContext);
	if (context === undefined) {
		throw new Error("[kobalte]: `useDialogContext` must be used within a `Dialog` component");
	}
	return context;
}
"#;

const MENU: &str = r#"import { createContext, useContext } from "solid-js";
export const MenuContext = createContext<{ a: number } | null>(null);
export function useOptionalMenuContext() {
	return useContext(MenuContext) ?? undefined;
}
export function useMenuContext() {
	const context = useOptionalMenuContext();
	if (context === undefined) {
		throw new Error("[kobalte]: `useMenuContext` must be used within a `Menu` component");
	}
	return context;
}
"#;

#[test]
fn kobalte_shapes() {
    assert_eq!(
        hooks(DIALOG),
        vec![(
            "useDialogContext".to_owned(),
            "DialogContext".to_owned(),
            vec!["DialogContext".to_owned()]
        )]
    );
    // The null-default chain: the wrapper is a hook too (it never throws under UC).
    assert!(is_hook(MENU, "useMenuContext"));
    assert!(is_hook(MENU, "useOptionalMenuContext"));
}

/// The dialog hook with its body replaced by `body` (the context and imports kept).
fn dialog_with(body: &str) -> String {
    format!(
        "import {{ createContext, useContext }} from \"solid-js\";\nimport {{ invariant, useOther }} from \"./other\";\nexport const DialogContext = createContext();\nexport function useDialogContext() {{\n{body}\n}}\n"
    )
}

#[test]
fn twins_that_are_no_hook() {
    let guarded = "const context = useContext(DialogContext);\nif (context === undefined) { throw new Error(\"x\"); }\nreturn context;";
    assert!(is_hook(&dialog_with(guarded), "useDialogContext"));
    for (why, body) in [
        // `!ctx` throws on a provided `0`, `""`, `false`: more than "no provider".
        (
            "!ctx",
            "const ctx = useContext(DialogContext);\nif (!ctx) { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // A getter of the value runs before the hook returns.
        (
            "getter",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(\"x\"); }\nctx.isOpen;\nreturn ctx;",
        ),
        // Another module's code.
        (
            "foreign call",
            "const ctx = useContext(DialogContext);\ninvariant(ctx);\nreturn ctx;",
        ),
        // Another module's hook (depth across modules is not followed).
        (
            "imported hook",
            "useOther();\nconst ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // `typeof` is no guard here.
        (
            "typeof",
            "const ctx = useContext(DialogContext);\nif (typeof ctx === \"undefined\") { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // `let` is no `const`: it may be written before the test.
        (
            "let",
            "let ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // A `throw` outside the guard.
        (
            "finally",
            "try { return useContext(DialogContext); } finally { throw new Error(\"x\"); }",
        ),
        // A guard over something else than a `const` holding the result.
        (
            "other guard",
            "const ctx = useContext(DialogContext);\nlet other = ctx;\nif (other === undefined) { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // A guard joined to another condition.
        (
            "joined guard",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined || ctx === 0) { throw new Error(\"x\"); }\nreturn ctx;",
        ),
        // A loop.
        (
            "loop",
            "const ctx = useContext(DialogContext);\nwhile (ctx === undefined) {}\nreturn ctx;",
        ),
        // No `useContext` at all: no context hook (whatever it proves, it is no UC claim).
        ("none", "return 1;"),
    ] {
        assert!(
            !is_hook(&dialog_with(body), "useDialogContext"),
            "{why}: no hook"
        );
    }
}

#[test]
fn twins_of_the_context_and_the_binding() {
    let body = "export function useX() {\nconst c = useContext(C);\nif (c === undefined) { throw new Error(\"x\"); }\nreturn c;\n}\n";
    let module = |head: &str| format!("{head}\n{body}");
    let solid = "import { createContext, useContext } from \"solid-js\";";
    assert!(is_hook(
        &module(&format!("{solid}\nexport const C = createContext();")),
        "useX"
    ));
    assert!(is_hook(
        &module(&format!("{solid}\nconst C = createContext(undefined);")),
        "useX"
    ));
    for (why, head) in [
        // A default that is no `undefined` or `null`: Solid returns it (the untagged case, a
        // follow-up).
        (
            "default",
            format!("{solid}\nexport const C = createContext({{ a: 1 }});"),
        ),
        // An Ark-style factory: not Solid's `createContext`.
        (
            "factory",
            "import { useContext } from \"solid-js\";\nimport { createContext } from \"./create-context\";\nexport const C = createContext();".to_owned(),
        ),
        // A `useContext` that is not Solid's.
        (
            "local useContext",
            "import { createContext } from \"solid-js\";\nimport { useContext } from \"./my-solid\";\nexport const C = createContext();".to_owned(),
        ),
        // A context from another module.
        (
            "imported context",
            "import { useContext } from \"solid-js\";\nimport { C } from \"./context\";\nexport const createContext = 1;".to_owned(),
        ),
        // A `let` context.
        (
            "let context",
            format!("{solid}\nexport let C = createContext();"),
        ),
    ] {
        assert!(!is_hook(&module(&head), "useX"), "{why}: no hook");
    }
    // A hook with a parameter; a hook binding written; an arrow `const` is one.
    let base = format!("{solid}\nexport const C = createContext();\n");
    assert!(!is_hook(
        &format!(
            "{base}export function useX(a) {{ const c = useContext(C); if (c === undefined) {{ throw new Error(\"x\"); }} return c; }}"
        ),
        "useX"
    ));
    assert!(!is_hook(
        &format!(
            "{base}export function useX() {{ const c = useContext(C); if (c === undefined) {{ throw new Error(\"x\"); }} return c; }}\nuseX = () => 1;"
        ),
        "useX"
    ));
    assert!(is_hook(
        &format!(
            "{base}export const useX = () => {{ const c = useContext(C); if (c === null) {{ throw new Error(\"x\"); }} return c; }};"
        ),
        "useX"
    ));
    assert!(is_hook(
        &format!(
            "{base}export default function useX() {{ const c = useContext(C); if (undefined === c) throw new Error(\"x\"); return c; }}"
        ),
        "default"
    ));
    // `==` is a step F1 does not prove completes (a conversion, in general): a follow-up
    // could prove `x == null` runs no code.
    assert!(!is_hook(
        &format!(
            "{base}export function useX() {{ const c = useContext(C); if (c == null) {{ throw new Error(\"x\"); }} return c; }}"
        ),
        "useX"
    ));
}

#[test]
fn wrappers_three_deep_at_most() {
    let solid = "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext(null);\n";
    let chain = |depth: usize| {
        let mut out = String::from(solid);
        out.push_str("function w0() { return useContext(C) ?? undefined; }\n");
        for level in 1..depth {
            out.push_str(&format!(
                "function w{level}() {{ return w{}(); }}\n",
                level - 1
            ));
        }
        out.push_str(&format!(
            "export function useX() {{ const c = w{}(); if (c === undefined) {{ throw new Error(\"x\"); }} return c; }}\n",
            depth - 1
        ));
        out
    };
    assert!(is_hook(&chain(1), "useX"));
    assert!(is_hook(&chain(3), "useX"));
    assert!(!is_hook(&chain(4), "useX"));
    // A wrapper that may end without a `return`: it may return `undefined`.
    let falls = format!(
        "{solid}function w(a) {{ if (a) return useContext(C); }}\nexport function useX() {{ const c = w(); if (c === undefined) {{ throw new Error(\"x\"); }} return c; }}\n"
    );
    assert!(!is_hook(&falls, "useX"));
}

fn providers(source: &str) -> Vec<Provider> {
    let summary = summarize(source, "/p/r.tsx").expect("parses");
    assert_eq!(
        Summary::decode(&summary.encode()).expect("decodes"),
        summary
    );
    summary.providers().to_vec()
}

#[test]
fn provider_tags() {
    let import = |name: &str| Provider::Import {
        specifier: "./dialog-context".to_owned(),
        name: name.to_owned(),
    };
    let head =
        "import { DialogContext, Other as O } from \"./dialog-context\";\nconst Local = 1;\n";
    assert_eq!(
        providers(&format!(
            "{head}export function R(p) {{ const v = {{}}; return <><DialogContext value={{v}}>{{p.children}}</DialogContext><O value=\"x\" /><Local value /></>; }}"
        )),
        vec![
            import("Other"),
            import("DialogContext"),
            Provider::Local("Local".to_owned())
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
    );
    for (why, tag) in [
        ("undefined", "<DialogContext value={undefined} />"),
        ("null", "<DialogContext value={null} />"),
        ("void", "<DialogContext value={void 0} />"),
        ("no value", "<DialogContext />"),
        ("spread", "<DialogContext value={1} {...p} />"),
    ] {
        assert!(
            providers(&format!("{head}export function R(p) {{ return {tag}; }}")).is_empty(),
            "{why}: no provider"
        );
    }
}

/// Bodies and modules from the review's attacks: a read of the value (destructuring, `?.`,
/// spread, `in`, a conversion), two reads, a shadowed `undefined`, the throw in `else`; an async
/// or generator hook (not proven, a follow-up), a default parameter, a context a function makes,
/// a namespace import of Solid, an overload, a reassigned wrapper, `eval`. A guard's own branch
/// never runs under UC, whatever it holds.
#[test]
fn review_attacks() {
    let mut got = Vec::new();
    for (why, body, want) in [
        (
            "destructure",
            "const { a } = useContext(DialogContext);\nreturn a;",
            false,
        ),
        (
            "destructure guarded",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(\"x\"); }\nconst { a } = ctx;\nreturn a;",
            false,
        ),
        (
            "optional member",
            "const ctx = useContext(DialogContext);\nreturn ctx?.a;",
            false,
        ),
        (
            "optional call",
            "const ctx = useContext(DialogContext);\nctx?.f?.();\nreturn ctx;",
            false,
        ),
        (
            "spread",
            "const ctx = useContext(DialogContext);\nreturn { ...ctx };",
            false,
        ),
        ("unguarded", "return useContext(DialogContext);", true),
        (
            "two",
            "const a = useContext(DialogContext);\nconst b = useContext(DialogContext);\nif (a === undefined || b === undefined) { throw new Error(\"x\"); }\nreturn a;",
            false,
        ),
        (
            "shadowed undefined",
            "const undefined = 0;\nconst ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(\"x\"); }\nreturn ctx;",
            false,
        ),
        (
            "else throw",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined) { } else { throw new Error(\"x\"); }\nreturn ctx;",
            false,
        ),
        (
            "guard reads ctx member",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(ctx.x); }\nreturn ctx;",
            true,
        ),
        (
            "template throw",
            "const ctx = useContext(DialogContext);\nif (ctx === undefined) { throw new Error(`${useOther()}`); }\nreturn ctx;",
            true,
        ),
        (
            "iterate",
            "const ctx = useContext(DialogContext);\nconst [a] = ctx;\nreturn a;",
            false,
        ),
        (
            "in",
            "const ctx = useContext(DialogContext);\nreturn 'a' in ctx;",
            false,
        ),
        (
            "compare",
            "const ctx = useContext(DialogContext);\nreturn ctx > 1;",
            false,
        ),
        (
            "template of ctx",
            "const ctx = useContext(DialogContext);\nreturn `${ctx}`;",
            false,
        ),
    ] {
        let hook = is_hook(&dialog_with(body), "useDialogContext");
        if hook != want {
            got.push(format!("{why}: hook={hook}"));
        }
    }
    for (why, src, want) in [
        (
            "async (not proven)",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext();\nexport async function useX() { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "generator",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext();\nexport function* useX() { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "default param",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext();\nexport function useX(a = boom()) { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "context in function",
            "import { createContext, useContext } from \"solid-js\";\nexport function make() { return createContext(); }\nexport const C = make();\nexport function useX() { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "context reassigned via export let",
            "import { createContext, useContext } from \"solid-js\";\nexport let C = createContext();\nexport function useX() { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "namespace solid",
            "import * as S from \"solid-js\";\nexport const C = S.createContext();\nexport function useX() { const c = S.useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "overload",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext();\nexport function useX(): number;\nexport function useX(a?: number): number { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }",
            false,
        ),
        (
            "wrapper reassigned",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext(null);\nlet w = () => useContext(C) ?? undefined;\nexport function useX() { const c = w(); if (c === undefined) { throw new Error(\"x\"); } return c; }\nw = () => undefined;",
            false,
        ),
        (
            "wrapper hoisted reassigned",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext(null);\nfunction w() { return useContext(C) ?? undefined; }\nexport function useX() { const c = w(); if (c === undefined) { throw new Error(\"x\"); } return c; }\nw = () => undefined;",
            false,
        ),
        (
            "eval",
            "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext();\nexport function useX() { const c = useContext(C); if (c === undefined) { throw new Error(\"x\"); } return c; }\neval('');",
            false,
        ),
    ] {
        let hook = is_hook(src, "useX");
        if hook != want {
            got.push(format!("{why}: hook={hook}"));
        }
    }
    assert!(got.is_empty(), "{got:#?}");
}
