//! `solid/reactivity` in code that never runs (#259, ruling M): one table of probes, read by
//! `solid_check/tests/reactivity.rs` (`code_that_never_runs_is_not_reported`: what the rule
//! reports) and `solid_equiv/tests/reactivity_dead.rs` (`dead_forms_never_run`: what Solid
//! 2.0.4 runs), so the two cannot drift.
//!
//! Each probe is a module whose component `C` holds one site of one of the rule's four kinds:
//!
//! - `W`, the writes kind: `props.label = "b"` (`C` rendered with a literal prop, so the write
//!   lands where it runs);
//! - `S`, a stale use: `const label = props.label`, shown in `<p title={label}>`;
//! - `A`, the after-`await` kind: an async effect reading the body's own signal after `await`
//!   (in no form since #246: the kind reports only a memo whose staleness a mounted component
//!   shows, which none of these forms is; `reactivity.rs`'s `reads_after_await_*` hold its
//!   dead writers);
//! - `E`, the expected-function kind: `untrack(1)`.
//!
//! A form places the site where it never runs (and its twin, a token away, where it runs in
//! every build and run): `C` rendered where it never is (`app`, `module`, `post`), after code
//! that never completes in its body (`pre`), in a function never called (`wrap`), or in a part
//! of its own JSX never read (`inner`). The marked probe adds the bank's reach marker
//! (`__reach_site = 1`) at the site itself: a statement before the site's statement, or a
//! sequence inside the use's own expression (already behind the getter the plain use is).

/// A form: the kinds it applies to, then where the site sits.
#[derive(Clone, Copy)]
pub struct Form {
    pub kinds: &'static str,
    /// Module code before `C`.
    pub module: &'static str,
    /// `C`'s body before the site.
    pub pre: &'static str,
    /// The site statement's frame in `C`'s body (`SITE` the statement).
    pub wrap: &'static str,
    /// `C`'s JSX around the use (`USE`); empty: the site in the body, or the use shown as is.
    pub inner: &'static str,
    /// `App`'s JSX (`TAG` renders `C`), or a whole `App` (`APP_*`).
    pub app: &'static str,
    /// Module code after `App`.
    pub post: &'static str,
    /// Checked under a host that attests Vite (`RenderConfig::vite_env`): a module that throws
    /// at load is sealed there (D2).
    pub vite: bool,
}

pub const FORM: Form = Form {
    kinds: "WSE",
    module: "",
    pre: "",
    wrap: "SITE",
    inner: "",
    app: "TAG",
    post: "",
    vite: false,
};

/// The dead forms, each beside its twin: (dead, twin).
pub const DEAD_FORMS: &[(Form, Form)] = &[
    // `C` never rendered: Solid's control flow with a literal condition (D1), a path the build
    // folds away, a parent that never completes, a module that throws at load (D2), by no one,
    // under a wrapper that drops its children or the prop holding it (D3), in an empty `<For>`
    // (D1), in a function never called (D0).
    (
        Form {
            app: "<Show when={false}>TAG</Show>",
            ..FORM
        },
        Form {
            app: "<Show when={true}>TAG</Show>",
            ..FORM
        },
    ),
    (
        Form {
            app: "{false && TAG}",
            ..FORM
        },
        Form {
            app: "{true && TAG}",
            ..FORM
        },
    ),
    (
        Form {
            app: "{false ? TAG : null}",
            ..FORM
        },
        Form {
            app: "{true ? TAG : null}",
            ..FORM
        },
    ),
    (
        Form {
            app: "<Switch><Match when={false}>TAG</Match></Switch>",
            ..FORM
        },
        Form {
            app: "<Switch><Match when={true}>TAG</Match></Switch>",
            ..FORM
        },
    ),
    (
        Form {
            app: "APP_NULL",
            ..FORM
        },
        Form {
            app: "APP_VOID",
            ..FORM
        },
    ),
    (
        Form {
            post: "null.x;",
            vite: true,
            ..FORM
        },
        Form {
            post: "void null;",
            vite: true,
            ..FORM
        },
    ),
    (Form { app: "", ..FORM }, FORM),
    (
        Form {
            module: "const Wrap = (p) => <div />;",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
        Form {
            module: "const Wrap = (p) => <div>{p.children}</div>;",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
    ),
    (
        Form {
            module: "const Wrap = (p) => <div />;",
            app: "<Wrap x={TAG} />",
            ..FORM
        },
        Form {
            module: "const Wrap = (p) => <div>{p.x}</div>;",
            app: "<Wrap x={TAG} />",
            ..FORM
        },
    ),
    (
        Form {
            app: "<For each={[]}>{() => TAG}</For>",
            ..FORM
        },
        Form {
            app: "<For each={[1]}>{() => TAG}</For>",
            ..FORM
        },
    ),
    (
        Form {
            module: "const make = () => TAG;",
            app: "",
            ..FORM
        },
        Form {
            module: "const make = () => TAG;",
            app: "{make()}",
            ..FORM
        },
    ),
    // `C`'s body never reaches the site: after `return`, after a certain throw (in the body, in
    // a helper it calls, in an IIFE: the issue's S2).
    (
        Form {
            pre: "return;",
            ..FORM
        },
        Form {
            pre: "if (false) return;",
            ..FORM
        },
    ),
    (
        Form {
            pre: "if (true) return null;",
            ..FORM
        },
        Form {
            pre: "if (false) return null;",
            ..FORM
        },
    ),
    (
        Form {
            pre: "null.x;",
            ..FORM
        },
        Form {
            pre: "void null;",
            ..FORM
        },
    ),
    (
        Form {
            pre: "throw new Error(\"x\");",
            ..FORM
        },
        Form {
            pre: "if (false) throw new Error(\"x\");",
            ..FORM
        },
    ),
    (
        Form {
            module: "const boom = () => { throw new Error(\"x\"); };",
            pre: "boom();",
            ..FORM
        },
        Form {
            module: "const boom = () => { if (false) throw new Error(\"x\"); };",
            pre: "boom();",
            ..FORM
        },
    ),
    (
        Form {
            pre: "(() => { throw 0; })();",
            ..FORM
        },
        Form {
            pre: "(() => {})();",
            ..FORM
        },
    ),
    // The site in a function never called (the issue's S3), or after a throw in a `try`.
    (
        Form {
            kinds: "WE",
            wrap: "try { (() => { throw 0; })(); SITE } catch {}",
            ..FORM
        },
        Form {
            kinds: "WE",
            wrap: "try { (() => {})(); SITE } catch {}",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WE",
            wrap: "const never = () => { SITE };",
            ..FORM
        },
        Form {
            kinds: "WE",
            wrap: "const never = () => { SITE }; never();",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WE",
            wrap: "[].forEach(() => { SITE });",
            ..FORM
        },
        Form {
            kinds: "WE",
            wrap: "[0].forEach(() => { SITE });",
            ..FORM
        },
    ),
    // The use in a part of `C`'s own JSX never read (D1, D3).
    (
        Form {
            kinds: "WSE",
            inner: "<Show when={false}>USE</Show>",
            ..FORM
        },
        Form {
            kinds: "WSE",
            inner: "<Show when={true}>USE</Show>",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WSE",
            inner: "<Switch><Match when={false}>USE</Match></Switch>",
            ..FORM
        },
        Form {
            kinds: "WSE",
            inner: "<Switch><Match when={true}>USE</Match></Switch>",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WSE",
            inner: "<For each={[]}>{() => USE}</For>",
            ..FORM
        },
        Form {
            kinds: "WSE",
            inner: "<For each={[1]}>{() => USE}</For>",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WSE",
            module: "const Box = (p) => <i />;",
            inner: "<Box>USE</Box>",
            ..FORM
        },
        Form {
            kinds: "WSE",
            module: "const Box = (p) => <i>{p.children}</i>;",
            inner: "<Box>USE</Box>",
            ..FORM
        },
    ),
    // #355: in a native element's `children` attribute it does not render (beside JSX
    // children, or shadowed by a later one), which every build drops unevaluated: `C` rendered
    // only there, or the use there. The twin is the attribute the element renders.
    (
        Form {
            app: "<div children={TAG}>real</div>",
            ..FORM
        },
        Form {
            app: "<div children={TAG} />",
            ..FORM
        },
    ),
    (
        Form {
            app: "<div children={TAG} children=\"s\" />",
            ..FORM
        },
        Form {
            app: "<div children=\"s\" children={TAG} />",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "WSE",
            inner: "<b children={USE}>real</b>",
            ..FORM
        },
        Form {
            kinds: "WSE",
            inner: "<b children={USE} />",
            ..FORM
        },
    ),
];

/// The site in a handler whose event is never delivered (fact M2, #259 S4), each beside its
/// twin, which only the client builds run (a server render attaches no handler): (dead, twin).
/// The handlers are Solid's delegated `onClick`, which the harness's dispatched click reaches
/// only on an enabled control (Solid's `eventHandler` skips a disabled node; a user's click on
/// one is never dispatched, HTML's "disabled" rule, and `click()` returns at once).
pub const UNDELIVERED_FORMS: &[(Form, Form)] = &[
    (
        Form {
            kinds: "W",
            inner: "<button disabled onClick={() => USE}>x</button>",
            ..FORM
        },
        Form {
            kinds: "W",
            inner: "<button onClick={() => USE}>x</button>",
            ..FORM
        },
    ),
    (
        Form {
            kinds: "W",
            inner: "<input type=\"button\" disabled onClick={(function () { return USE; })} />",
            ..FORM
        },
        Form {
            kinds: "W",
            inner: "<input type=\"button\" onClick={(function () { return USE; })} />",
            ..FORM
        },
    ),
];

/// Where the site of a form still reported runs, per scenario (client DOM, SSR, hydratable SSR,
/// hydration).
pub type Runs = [bool; 4];
pub const ALWAYS: Runs = [true; 4];
pub const NEVER: Runs = [false; 4];
pub const SERVER: Runs = [false, true, true, false];
pub const CLIENT: Runs = [true, false, false, true];

/// Still reported where no fact proves the site never runs (the known attacks on this
/// pattern), with where it runs: a dead `<Show>`'s fallback; `C` exported (another module may
/// render it; the writes kind reports only a component a tag renders); a module that throws at
/// load where no host attests Vite (a bundler may hand its exports on); a sibling that throws (solid-refresh may catch it in development); a build
/// alone (a server render the client throws on, `isServer` branches: the after-`await` kind
/// reports only what the client build runs); a value bound before it
/// is handed to a wrapper that drops it (evaluated where bound, D3's getter condition); a
/// wrapper reading its children by a spread, `children()`, `omit` or `merge`.
pub const STILL_REPORTED: &[(Form, Runs)] = &[
    // A throw a `catch` that completes stands between: the site runs.
    (
        Form {
            pre: "try { (() => { throw 0; })(); } catch {}",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            app: "<Show when={false} fallback={TAG}>x</Show>",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            kinds: "WSE",
            inner: "<Show when={false} fallback={USE}>x</Show>",
            ..FORM
        },
        ALWAYS,
    ),
    // The harness renders every export, as another module may.
    (
        Form {
            kinds: "SE",
            app: "EXPORT_C",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            app: "EXPORT_C <Show when={false}>TAG</Show>",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            post: "null.x;",
            ..FORM
        },
        NEVER,
    ),
    (
        Form {
            module: "const Boom = () => { throw new Error(\"x\"); };",
            app: "<Boom />TAG",
            ..FORM
        },
        NEVER,
    ),
    (
        Form {
            kinds: "WSE",
            app: "{isServer ? TAG : null}",
            ..FORM
        },
        SERVER,
    ),
    (
        Form {
            app: "{!isServer ? TAG : null}",
            ..FORM
        },
        CLIENT,
    ),
    (
        Form {
            kinds: "WSE",
            pre: "if (!isServer) throw new Error(\"x\");",
            ..FORM
        },
        SERVER,
    ),
    (
        Form {
            module: "const Wrap = (p) => <div />;",
            app: "APP_BOUND",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            module: "const Wrap = (p) => <div {...p} />;",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            module: "const Wrap = (p) => { const c = children(() => p.children); return <div>{c()}</div>; };",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            module: "const Wrap = (p) => <div {...omit(p, \"x\")} />;",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
        ALWAYS,
    ),
    (
        Form {
            module: "const Wrap = (p) => { const m = merge({}, p); return <div>{m.children}</div>; };",
            app: "<Wrap>TAG</Wrap>",
            ..FORM
        },
        ALWAYS,
    ),
];

/// What the rule reports at a kind's site.
pub fn reported(kind: char) -> &'static str {
    match kind {
        'W' => "props.label",
        'S' => "label",
        'A' => "s()",
        _ => "1",
    }
}

/// The probe of `form` for `kind`; `marked`: with the bank's site marker.
pub fn probe(kind: char, form: Form, marked: bool) -> String {
    let mark = |text: &str| {
        if marked {
            format!("__reach_site = 1; {text}")
        } else {
            text.to_owned()
        }
    };
    // (the body's setup, its site statement, the use in JSX, `C`'s JSX with `#` for the use).
    let (setup, statement, use_, frame) = match kind {
        'W' => (
            "",
            Some("props.label = \"b\";"),
            if marked {
                "<i>{void (__reach_site = 1, props.label = \"b\")}</i>"
            } else {
                "<i>{void (props.label = \"b\")}</i>"
            },
            "<div>{props.label}#</div>",
        ),
        'S' => (
            "const label = props.label;",
            None,
            if marked {
                "<p title={(__reach_site = 1, label)}>x</p>"
            } else {
                "<p title={label}>x</p>"
            },
            "<div>#</div>",
        ),
        'A' => (
            "const [s, setS] = createSignal(\"a\");",
            Some("createEffect(async () => { await null; return s(); }, () => {});"),
            "",
            "<div onClick={() => setS(\"b\")}>#</div>",
        ),
        _ => (
            "",
            Some("untrack(1);"),
            if marked {
                "<i>{(__reach_site = 1, untrack(1))}</i>"
            } else {
                "<i>{untrack(1)}</i>"
            },
            "<div>#</div>",
        ),
    };
    let (body, jsx) = if form.inner.contains("USE") {
        (String::new(), form.inner.replace("USE", use_))
    } else {
        match statement {
            Some(statement) => (form.wrap.replace("SITE", &mark(statement)), String::new()),
            None => (String::new(), use_.to_owned()),
        }
    };
    let component = format!(
        "const C = (props) => {{\n  {}\n  {setup}\n  {body}\n  return {};\n}};",
        form.pre,
        frame.replace('#', &jsx)
    );
    let tag = if kind == 'W' {
        "<C label=\"a\" />"
    } else {
        "<C label={n()} />"
    };
    let (component, app) = match form.app.strip_prefix("EXPORT_C") {
        Some(app) => (format!("export {component}"), app.trim_start()),
        None => (component, form.app),
    };
    let writer = "<button onClick={() => setN(\"c\")}>w</button>";
    let app = match app {
        "APP_NULL" => {
            "export const App = () => {\n  null.x;\n  return <main>TAG</main>;\n};".to_owned()
        }
        "APP_VOID" => {
            "export const App = () => {\n  void null;\n  return <main>TAG</main>;\n};".to_owned()
        }
        "APP_BOUND" => format!(
            "export const App = () => {{\n  const el = TAG;\n  return <main><Wrap x={{el}} />{writer}</main>;\n}};"
        ),
        app => format!("export const App = () => <main>{app}{writer}</main>;"),
    };
    // `children` only where a form calls it: the name is one by which code may reach an
    // element (fact M2's `REACH`), which would withhold the handler forms' basis.
    let used = [form.module, form.inner, form.app, form.post, &app]
        .iter()
        .any(|text| text.contains("children("));
    let children = if used { "children, " } else { "" };
    format!(
        "// @ts-nocheck\nimport {{ {children}createEffect, createSignal, For, Match, merge, omit, Show, Switch, untrack }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst [n, setN] = createSignal(\"a\");\n{}\n{component}\n{app}\n{}\n",
        form.module, form.post
    )
    .replace("TAG", tag)
}
