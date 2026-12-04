//! `solid/components-return-once` asks the context constancy fact
//! (`CheckCx::context_read`, facts-gaps F5, L3): a condition reading a context's value at a key
//! that every provider and the default hold as a constant, the context this module's own and
//! the value never written, never changes, so the early return is silent. One provider not
//! seen, one value not proven, one write or escape: the report stays. The runtime's agreement
//! (a dropped case never changes; a kept one does) is `solid_equiv/tests/context_constancy.rs`.

mod support;
use support::*;

const RETURN_ONCE: &str = "solid/components-return-once";

const IMPORTS: &str = "import { createContext, useContext } from \"solid-js\";\n";

/// A module with the context `Router` (declared by `context`), the component `Page` (whose
/// body before the early return is `body`, reading `test`), and `App` rendering `providers`.
fn module(context: &str, body: &str, test: &str, providers: &str) -> String {
    format!(
        "{IMPORTS}{context}\nfunction Page() {{\n{body}\n  if ({test}) return null;\n  return <p>page</p>;\n}}\nexport function App(props: any) {{\n  return <>{providers}</>;\n}}\n"
    )
}

const CONTEXT: &str = "const Router = createContext({ isServer: false });";
const HOLDER: &str = "  const router = useContext(Router);";
const TEST: &str = "router.isServer";
const PROVIDER: &str = "<Router value={{ isServer: true }}><Page /></Router>";

#[track_caller]
fn reported(source: &str) -> usize {
    check(RETURN_ONCE, source).len()
}

#[test]
fn a_constant_context_read_is_silent() {
    // facts-gaps L3's reproducer: one provider and the default, both constant at the key.
    assert_none(RETURN_ONCE, &module(CONTEXT, HOLDER, TEST, PROVIDER));
    // Two providers, two constants: each render reads one of them, never another.
    assert_none(
        RETURN_ONCE,
        &module(
            CONTEXT,
            HOLDER,
            TEST,
            "<Router value={{ isServer: true }}><Page /></Router><Router value={{ isServer: false, extra: props.x }}><Page /></Router>",
        ),
    );
    for (why, body, test) in [
        ("negated", HOLDER, "!router.isServer"),
        ("an optional read", HOLDER, "router?.isServer"),
        ("the call itself", "", "useContext(Router).isServer"),
        (
            "a destructured key",
            "  const { isServer } = useContext(Router);",
            "isServer",
        ),
        (
            "a renamed key",
            "  const { isServer: server } = useContext(Router);",
            "!server",
        ),
        (
            "an alias",
            "  const router = useContext(Router);\n  const r2 = router;",
            "r2.isServer",
        ),
        (
            "a key destructured from a holder",
            "  const router = useContext(Router);\n  const { isServer } = router;",
            "isServer",
        ),
        (
            "a test of the holder first",
            "  const router = useContext(Router);\n  if (!router) throw new Error(\"no router\");",
            TEST,
        ),
        (
            "TypeScript wrappers",
            "  const router = useContext(Router)!;",
            "(router as any).isServer",
        ),
    ] {
        assert_eq!(reported(&module(CONTEXT, body, test, PROVIDER)), 0, "{why}");
    }
    // A key every literal holds as an imported constant, or a `const` the constants fold.
    let source = format!(
        "import {{ isServer }} from \"@solidjs/web\";\nconst SSR = true;\n{}",
        module(
            "const Router = createContext({ isServer, ssr: SSR });",
            HOLDER,
            "isServer ?? router.isServer",
            "<Router value={{ isServer: isServer, ssr: SSR }}><Page /></Router>",
        )
    );
    assert_none(RETURN_ONCE, &source);
    // A namespace import of `solid-js`.
    let source = module(
        "const Router = S.createContext({ isServer: false });",
        "  const router = S.useContext(Router);",
        TEST,
        PROVIDER,
    )
    .replace(IMPORTS, "import * as S from \"solid-js\";\n");
    assert_none(RETURN_ONCE, &source);
    // A provider passing nothing, `undefined` or `null`: the default, or a `null` read.
    assert_none(
        RETURN_ONCE,
        &module(
            CONTEXT,
            HOLDER,
            TEST,
            "<Router><Page /></Router><Router value={undefined}><Page /></Router><Router value={null}><Page /></Router>",
        ),
    );
}

#[test]
fn a_default_only_context_is_silent() {
    // No provider: every render reads the default.
    assert_none(RETURN_ONCE, &module(CONTEXT, HOLDER, TEST, "<Page />"));
    // No default and one constant provider: a render under no provider throws.
    assert_none(
        RETURN_ONCE,
        &module("const Router = createContext();", HOLDER, TEST, PROVIDER),
    );
    // The default lacks the key (it reads the prototype chain: not attempted).
    assert_eq!(
        reported(&module(
            "const Router = createContext({});",
            HOLDER,
            TEST,
            "<Page />"
        )),
        1
    );
    // The default is no literal.
    assert_eq!(
        reported(&module(
            "const defaults = { isServer: false };\nconst Router = createContext(defaults);",
            HOLDER,
            TEST,
            "<Page />"
        )),
        1
    );
    // Nothing anywhere: not attempted.
    assert_eq!(
        reported(&module(
            "const Router = createContext();",
            HOLDER,
            TEST,
            "<Page />"
        )),
        1
    );
}

#[test]
fn an_exported_or_escaping_context_is_kept() {
    for (why, context, providers) in [
        (
            "exported",
            "export const Router = createContext({ isServer: false });",
            PROVIDER,
        ),
        (
            "exported by name",
            "const Router = createContext({ isServer: false });\nexport { Router };",
            PROVIDER,
        ),
        (
            "exported as the default",
            "const Router = createContext({ isServer: false });\nexport default Router;",
            PROVIDER,
        ),
        (
            "passed on",
            "const Router = createContext({ isServer: false });\nglobalThis.r = Router;",
            PROVIDER,
        ),
        (
            "its default read",
            "const Router = createContext({ isServer: false });\nRouter.defaultValue.isServer = true;",
            PROVIDER,
        ),
        (
            "a Solid 1 `Provider` member",
            CONTEXT,
            "<Router.Provider value={{ isServer: true }}><Page /></Router.Provider>",
        ),
        (
            "an exported hook returning the value",
            "const Router = createContext({ isServer: false });\nexport const useRouter = () => useContext(Router);",
            PROVIDER,
        ),
    ] {
        assert_eq!(
            reported(&module(context, HOLDER, TEST, providers)),
            1,
            "{why}"
        );
    }
    // `createContext`/`useContext` not Solid's.
    let source = module(CONTEXT, HOLDER, TEST, PROVIDER).replace(
        IMPORTS,
        "import { createContext, useContext } from \"./my-context\";\n",
    );
    assert_eq!(reported(&source), 1);
}

#[test]
fn dynamic_and_create_component_providers_are_kept() {
    for (why, providers) in [
        (
            "Dynamic",
            "<Dynamic component={Router} value={{ isServer: true }}><Page /></Dynamic>",
        ),
        (
            "createComponent",
            "{createComponent(Router, { value: { isServer: true }, get children() { return <Page />; } })}",
        ),
        (
            "an alias tag",
            "{(() => { const R = Router; return <R value={{ isServer: props.x }}><Page /></R>; })()}",
        ),
    ] {
        let source = module(CONTEXT, HOLDER, TEST, providers).replace(
            IMPORTS,
            "import { createContext, useContext, createComponent } from \"solid-js\";\nimport { Dynamic } from \"@solidjs/web\";\n",
        );
        assert_eq!(reported(&source), 1, "{why}");
    }
}

#[test]
fn a_provider_with_an_expression_is_kept() {
    for (why, providers) in [
        (
            "a prop at the key",
            "<Router value={{ isServer: props.ssr }}><Page /></Router>",
        ),
        (
            "a binding as the value",
            "<Router value={props.router}><Page /></Router>",
        ),
        ("a spread", "<Router {...props}><Page /></Router>"),
        (
            "the key absent at one provider",
            "<Router value={{ isServer: true }}><Page /></Router><Router value={{}}><Page /></Router>",
        ),
        (
            "a spread in the literal",
            "<Router value={{ ...props.o, isServer: true }}><Page /></Router>",
        ),
        (
            "a getter in the literal",
            "<Router value={{ isServer: true, get other() { return 1; } }}><Page /></Router>",
        ),
        (
            "a computed key",
            "<Router value={{ isServer: true, [props.k]: 1 }}><Page /></Router>",
        ),
        (
            "the key twice",
            "<Router value={{ isServer: true, isServer: props.x }}><Page /></Router>",
        ),
        ("a string value", "<Router value=\"x\"><Page /></Router>"),
        (
            "a namespaced attribute",
            "<Router value={{ isServer: true }} prop:value={props.x}><Page /></Router>",
        ),
    ] {
        assert_eq!(
            reported(&module(CONTEXT, HOLDER, TEST, providers)),
            1,
            "{why}"
        );
    }
    // A provider literal held in a binding is not followed.
    assert_eq!(
        reported(&module(
            "const Router = createContext({ isServer: false });\nconst value = { isServer: true };",
            HOLDER,
            TEST,
            "<Router value={value}><Page /></Router>"
        )),
        1
    );
}

#[test]
fn a_written_or_escaping_value_is_kept() {
    for (why, body) in [
        (
            "a write",
            "  const router = useContext(Router);\n  router.isServer = !router.isServer;",
        ),
        (
            "an update",
            "  const router = useContext(Router);\n  (router as any).isServer++;",
        ),
        (
            "a delete",
            "  const router = useContext(Router);\n  delete router.isServer;",
        ),
        (
            "a destructuring write",
            "  const router = useContext(Router);\n  [router.isServer] = [true];",
        ),
        (
            "a method call",
            "  const router = useContext(Router);\n  router.toggle();",
        ),
        (
            "passed to a call",
            "  const router = useContext(Router);\n  Object.assign(router, { isServer: true });",
        ),
        (
            "a computed member",
            "  const router = useContext(Router);\n  router[\"isServer\"];",
        ),
        ("a `let` holder", "  let router = useContext(Router);"),
        (
            "`||` hands the object on",
            "  const router = useContext(Router);\n  const r = router || {};",
        ),
        (
            "an alias written",
            "  const router = useContext(Router);\n  const r2 = router;\n  r2.isServer = true;",
        ),
    ] {
        assert_eq!(reported(&module(CONTEXT, body, TEST, PROVIDER)), 1, "{why}");
    }
    // A value handed to other modules by an exported declaration (opus-pr127 S1): the export
    // creates no reference here, so it is no holder and the value escapes.
    for (why, extra) in [
        (
            "an exported holder",
            "export const ctx0 = useContext(Router);\n",
        ),
        (
            "an exported alias of a holder",
            "const h = useContext(Router);\nexport const ctx0 = h;\n",
        ),
        (
            "an exported holder in a namespace",
            "export namespace N {\n  export const ctx0 = useContext(Router);\n}\n",
        ),
        (
            "an exported destructured key",
            "export const { isServer: ctx0 } = useContext(Router);\n",
        ),
    ] {
        let source = format!("{}{extra}", module(CONTEXT, HOLDER, TEST, PROVIDER));
        assert_eq!(reported(&source), 1, "{why}");
        // The same declaration, not exported, keeps the proof.
        let local = source.replacen("export const", "const", 1);
        if !why.contains("namespace") {
            assert_eq!(reported(&local), 0, "{why}, not exported");
        }
    }
    // A write anywhere in the module, through any value `useContext` returns.
    let source = format!(
        "{}function flip() {{ useContext(Router).isServer = true; }}\nflip;\n",
        module(CONTEXT, HOLDER, TEST, PROVIDER)
    );
    assert_eq!(reported(&source), 1);
    let source = format!(
        "{}function leak() {{ return useContext(Router); }}\nleak;\n",
        module(CONTEXT, HOLDER, TEST, PROVIDER)
    );
    assert_eq!(reported(&source), 1);
}

#[test]
fn only_the_key_read_is_asked() {
    // Another key that changes at a provider leaves this one proven.
    assert_none(
        RETURN_ONCE,
        &module(
            "const Router = createContext({ isServer: false, base: \"/\" });",
            HOLDER,
            TEST,
            "<Router value={{ isServer: true, base: props.base }}><Page /></Router>",
        ),
    );
    // The key that changes is kept.
    assert_eq!(
        reported(&module(
            "const Router = createContext({ isServer: false, base: \"/\" });",
            HOLDER,
            "router.base",
            "<Router value={{ isServer: true, base: props.base }}><Page /></Router>",
        )),
        1
    );
    // A call of a member is no read of a key.
    assert_eq!(
        reported(&module(CONTEXT, HOLDER, "router.isServer()", PROVIDER)),
        1
    );
}

/// n providers × n readers, one provider literal with n keys read one by one, and n contexts:
/// the fact is one walk of the module and each read's answer a lookup (no pass over the
/// providers, the literal's keys or the contexts per read), so the rule's work is linear.
#[test]
fn providers_readers_keys_and_contexts_cost_linear_work() {
    let providers_readers = |n: usize| {
        let readers: String = (0..n)
            .map(|i| format!("function R{i}() {{ const c = useContext(C); if (c.k) return null; return <b>{i}</b>; }}\n"))
            .collect();
        let providers: String = (0..n)
            .map(|i| format!("<C value={{{{ k: true, i: {i} }}}}><R{i} /></C>"))
            .collect();
        format!(
            "{IMPORTS}const C = createContext({{ k: false }});\n{readers}export const App = () => <div>{providers}</div>;\n"
        )
    };
    let wide = |n: usize| {
        let keys: Vec<String> = (0..n).map(|i| format!("k{i}: {i}")).collect();
        let reads: String = (0..n)
            .map(|i| format!("if (c.k{i}) return null; "))
            .collect();
        format!(
            "{IMPORTS}const C = createContext({{ {keys} }});\nfunction R() {{ const c = useContext(C); {reads}return <b />; }}\nexport const App = () => <C value={{{{ {keys} }}}}><R /></C>;\n",
            keys = keys.join(", ")
        )
    };
    let contexts = |n: usize| {
        let declared: String = (0..n)
            .map(|i| format!("const C{i} = createContext({{ k: false }});\n"))
            .collect();
        let readers: String = (0..n)
            .map(|i| format!("function R{i}() {{ const c = useContext(C{i}); if (c.k) return null; return <b>{i}</b>; }}\n"))
            .collect();
        let providers: String = (0..n)
            .map(|i| format!("<C{i} value={{{{ k: true }}}}><R{i} /></C{i}>"))
            .collect();
        format!("{IMPORTS}{declared}{readers}export const App = () => <div>{providers}</div>;\n")
    };
    let measure = |source: &String| assert_eq!(check(RETURN_ONCE, source).len(), 0);
    support::scaling::assert_linear(
        "context constancy: n providers × n readers",
        64,
        providers_readers,
        measure,
    );
    support::scaling::assert_linear("context constancy: n keys read", 64, wide, measure);
    support::scaling::assert_linear("context constancy: n contexts", 64, contexts, measure);
}
