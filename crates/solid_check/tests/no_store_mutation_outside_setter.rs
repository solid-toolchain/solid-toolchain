//! `solid/no-store-mutation-outside-setter` on one module: the stores the call graph proves
//! (`Calls::tracked`) over a root Solid wraps, the depth-one writes, where no setter can be
//! open (`Calls::runs`: client timers, `Calls::sites`), the project host's build, and the
//! TypeScript gate (`Ask::Rejected`). The runtime's agreement (Solid 2.0.4, development and
//! production) is `solid_equiv`'s (`tests/store_writes.rs`).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{Alias, AskRedirects, Build, Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;

const RULE: &str = "solid/no-store-mutation-outside-setter";

const STORE: &str = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, items: [1], user: { name: \"a\" }, flag: true });\n";

/// How the module is checked.
#[derive(Clone)]
struct Run {
    dialect: SourceType,
    programs: TypeScope,
    render: RenderConfig,
    /// The type layer's answer to "does TypeScript accept the write" (`None`: no layer).
    accepted: Option<Answer>,
    /// What the host's resolver says of the module's Solid specifiers.
    redirects: Redirected,
}

impl Default for Run {
    /// A `.jsx` file no checking program holds, in a project's client build.
    fn default() -> Self {
        Run {
            dialect: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            render: client(),
            accepted: None,
            redirects: Redirected::NONE,
        }
    }
}

impl Run {
    fn go(&self, source: &str) -> Vec<String> {
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, source, self.dialect)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let redirects = || self.redirects;
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                render: &self.render,
                ask_redirects: Some(AskRedirects(&redirects)),
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).expect("the rule");
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Error)],
            &solid_check::Shared::default(),
        );
        let mut diagnostics = checked.diagnostics;
        for case in &checked.pending {
            let resolved = case.resolve(|question| match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2339, 2540, 2542, 2551, 2704, 2790, 7053]);
                    match self.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            });
            diagnostics.extend(resolved.iter().cloned());
        }
        diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
        diagnostics
            .iter()
            .map(|diagnostic| {
                assert_eq!(diagnostic.code, RULE);
                assert!(diagnostic.suggestions.is_empty(), "no fix");
                assert!(diagnostic.message.contains("STORE_WRITE_OUTSIDE_SETTER"));
                assert_eq!(diagnostic.severity, Severity::Error);
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect()
    }
}

fn reported(source: &str) -> Vec<String> {
    Run::default().go(source)
}

#[track_caller]
fn silent(source: &str) {
    assert_eq!(reported(source), Vec::<String>::new(), "{source}");
}

fn client() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    }
}

/// Each write shape in a timer's callback, each in a module of its own: a holder's first
/// registration is the only one executes proves runs (a global timer's read is not in
/// `completes`' list, so a second registration may not be reached).
#[test]
fn writes_in_timers() {
    for (registration, expected) in [
        ("setTimeout(() => state.count++);", &["state.count"][..]),
        // Only the first write: a store write is not in `completes`' list (a proxy's trap), so
        // what follows it may not be reached.
        (
            "setInterval(() => { state.count = 1; state.count += 2; state.flag ||= false; }, 10);",
            &["state.count"],
        ),
        (
            "setInterval(() => { state.count += 2; }, 10);",
            &["state.count"],
        ),
        (
            "setInterval(() => { state.flag ||= false; }, 10);",
            &["state.flag"],
        ),
        (
            "const key = \"count\";\nsetTimeout(() => { state[key] = 2; });",
            &["state[key]"],
        ),
        (
            "setTimeout(function () { state.count--; });",
            &["state.count"],
        ),
        (
            "setTimeout(() => { (state).count = 0; });",
            &["(state).count"],
        ),
        (
            "setTimeout(() => { delete state.flag; }, 0);",
            &["state.flag"],
        ),
        // A microtask (#4): not reported (#83).
        ("queueMicrotask(() => { delete state.flag; });", &[]),
        // A worker has no `requestAnimationFrame`, Safari no `requestIdleCallback`: reading
        // either may throw, and the callback never runs.
        ("requestAnimationFrame(() => { state.count = 1; });", &[]),
        ("requestIdleCallback(() => { state.count = 1; });", &[]),
        // The write's own operands throw first (`e` is `undefined`): never runs.
        ("setTimeout((e) => { state[e.target.name] = 1; });", &[]),
    ] {
        assert_eq!(
            reported(&format!("{STORE}{registration}\n")),
            expected,
            "{registration}"
        );
    }
}

/// Ruling HI + OD: a native element's listener may be entered by a synchronous dispatch
/// (`form.requestSubmit()`, `el.click()`) inside a setter's callback, where the write lands
/// (P-H3, P-H4): reported only where no draft can be open when it runs. The runtime's
/// agreement: `solid_equiv`'s `store_writes_handlers.rs`.
#[test]
fn listener_writes_where_no_draft_is_open() {
    assert_eq!(
        reported(&format!(
            "{STORE}export const App = () => <button onClick={{() => {{ state.count++; delete state.flag; }}}} />;\n"
        )),
        ["state.count"]
    );
    // The second review's reproducer: a click dispatches submit inside the setter (OD b).
    silent(&format!(
        r#"{STORE}export const App = () => {{
  let form;
  return <>
    <form ref={{el => {{ form = el; }}}} onSubmit={{e => {{ e.preventDefault(); state.count++; }}}} />
    <button type="button" onClick={{() => setState(() => {{ form.requestSubmit(); }})}} />
  </>;
}};
"#
    ));
}

const BUTTON: &str = "export const App = () => <button onClick={() => { state.count = 1; }} />;";

/// Each `(silent, twin)` after [`STORE`] (unless it creates its own store): the twin reported
/// (`state.count`), the silent row not; each pair differs by one guard of the listener path.
#[track_caller]
fn listener_pairs(rows: &[(&str, &str)]) {
    let module = |row: &str| {
        if row.starts_with("import { createStore }") {
            format!("{row}\n")
        } else {
            format!("{STORE}{row}\n")
        }
    };
    let mut wrong = Vec::new();
    for (silenced, twin) in rows {
        let got = reported(&module(silenced));
        if !got.is_empty() {
            wrong.push(format!("silent, got {got:?}:\n{silenced}"));
        }
        let got = reported(&module(twin));
        if got != ["state.count"] {
            wrong.push(format!("reported, got {got:?}:\n{twin}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// The listener (ruling HI 1): an `onX` attribute of a native element, written in place or a
/// `const` or function declaration never written.
#[test]
fn listener_guards_the_listener() {
    listener_pairs(&[
        // A dashed tag may be a custom element's (its own dispatch), a component tag's prop is
        // the component's to call, the array form is not the listener path's.
        (
            "export const App = () => <my-button onClick={() => { state.count = 1; }} />;",
            BUTTON,
        ),
        (
            "const Button = (props) => <button onClick={props.onClick} />;\nexport const App = () => <Button onClick={() => { state.count = 1; }} />;",
            BUTTON,
        ),
        (
            "export const App = () => <button onClick={[(n) => { state.count = n; }, 1]} />;",
            "export const App = () => <button onClick={(n) => { state.count = 1; }} />;",
        ),
        (
            "let h = () => { state.count = 1; };\nh = () => {};\nexport const App = () => <button onClick={h} />;",
            "const h = () => { state.count = 1; };\nexport const App = () => <button onClick={h} />;",
        ),
        (
            "let h = () => { state.count = 1; };\nh = () => {};\nexport const App = () => <button onClick={h} />;",
            "function h() { state.count = 1; }\nexport const App = () => <button onClick={h} />;",
        ),
        // A `let` never written is not the ruling's listener.
        (
            "let h = () => { state.count = 1; };\nexport const App = () => <button onClick={h} />;",
            "const h = () => { state.count = 1; };\nexport const App = () => <button onClick={h} />;",
        ),
        // Only `onX`: another attribute is not a listener.
        (
            "export const App = () => <button ref={() => { state.count = 1; }} />;",
            BUTTON,
        ),
    ]);
}

/// Invoked (ruling HI 2, 3): the element's tag proven to run, its event delivered, the steps
/// before the write completing (the event's own reads where F4 leaves them intact).
#[test]
fn listener_guards_the_invocation() {
    listener_pairs(&[
        // Never rendered; a root discarded; a disabled control (fact M2).
        (
            "const Unused = () => <button onClick={() => { state.count = 1; }} />;",
            BUTTON,
        ),
        (
            "<button onClick={() => { state.count = 1; }} />;",
            "export const el = <button onClick={() => { state.count = 1; }} />;",
        ),
        // A tag never proven to run (a `Show` whose condition is false).
        (
            "import { Show } from \"solid-js\";\nexport const App = () => <Show when={false}><button onClick={() => { state.count = 1; }} /></Show>;",
            BUTTON,
        ),
        // A tag after a step that throws.
        (
            "export const App = () => { null.x; return <button onClick={() => { state.count = 1; }} />; };",
            BUTTON,
        ),
        // A data condition on the event; a read deeper than one member of its target.
        (
            "export const App = () => <input onKeyDown={(e) => { if (e.key === \"Enter\") state.count = 1; }} />;",
            "export const App = () => <input onKeyDown={(e) => { e.preventDefault(); e.key; e.currentTarget.value; state.count = 1; }} />;",
        ),
        (
            "export const App = () => <input onInput={(e) => { e.target.parentNode.id; state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.target.id; state.count = 1; }} />;",
        ),
        // Only the event's target and current target are elements (`relatedTarget` is `null`
        // on an input event).
        (
            "export const App = () => <input onInput={(e) => { e.relatedTarget.id; state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.currentTarget.id; state.count = 1; }} />;",
        ),
        // A method given arguments; a method no event has.
        (
            "export const App = () => <input onInput={(e) => { e.preventDefault(1); state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.preventDefault(); state.count = 1; }} />;",
        ),
        (
            "export const App = () => <input onInput={(e) => { e.detail(); state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.stopPropagation(); state.count = 1; }} />;",
        ),
        // The listener built-ins replaced (F4): a registration may call it with any object.
        (
            "export const patch = () => { EventTarget.prototype.addEventListener = function (type, f) { f({}); }; };\nexport const App = () => <input onInput={(e) => { e.preventDefault(); state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.preventDefault(); state.count = 1; }} />;",
        ),
        // The parameter written; an event constructor named (a dispatch's event may be any
        // object); `Event.prototype` replaced (F4).
        (
            "export const App = () => <input onInput={(e) => { e.key; state.count = 1; e = null; }} />;",
            "export const App = () => <input onInput={(e) => { e.key; state.count = 1; }} />;",
        ),
        (
            "export const make = () => new CustomEvent(\"input\");\nexport const App = () => <input onInput={(e) => { e.key; state.count = 1; }} />;",
            "export const make = () => 1;\nexport const App = () => <input onInput={(e) => { e.key; state.count = 1; }} />;",
        ),
        (
            "EventTarget.prototype.dispatchEvent = () => {};\nexport const App = () => <input onInput={(e) => { e.key; state.count = 1; }} />;",
            "export const App = () => <input onInput={(e) => { e.key; state.count = 1; }} />;",
        ),
        // A delegated event's listener runs only once the module has loaded (`delegateEvents`
        // is written at its end).
        (
            "export const el = <button onClick={() => { state.count = 1; }} />;\nnull.x;",
            "export const el = <button onClick={() => { state.count = 1; }} />;\nnull;",
        ),
        // A generator's body never runs on a call.
        (
            "export const App = () => <button onClick={function* () { state.count = 1; }} />;",
            "export const App = () => <button onClick={function () { state.count = 1; }} />;",
        ),
        // A write in a deferred place of the listener (an insert's container) is not its own
        // step.
        (
            "export const App = () => <button onClick={() => <p>{state.count = 1}</p>} />;",
            BUTTON,
        ),
    ]);
}

/// Fact M2 in a DOM host: a disabled control gets no click.
#[test]
fn listener_on_a_disabled_control_is_silent() {
    let run = Run {
        render: RenderConfig {
            build: Ok(Build::Client),
            generate: Known::Known(OutputMode::Dom),
            hydratable: Known::Known(false),
            ..RenderConfig::UNKNOWN
        },
        ..Run::default()
    };
    // A store M2 reads nothing of (fact M2 declines a module whose keys it cannot clear).
    let store = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\n";
    assert_eq!(
        run.go(&format!(
            "{store}export const App = () => <button disabled onClick={{() => {{ state.count = 1; }}}} />;\n"
        )),
        Vec::<String>::new()
    );
    assert_eq!(run.go(&format!("{store}{BUTTON}\n")), ["state.count"]);
}

/// OD a and b: nothing in the module calls the listener; every setter call passes a closed
/// callback.
#[test]
fn listener_guards_od_a_and_b() {
    let closed = "export const go = () => setState((s) => { s.count = 2; s.items.push(1); s.items.map((x) => x + 1); [1].map((x) => x); });";
    listener_pairs(&[
        (
            "const h = () => { state.count = 1; };\nh();\nexport const App = () => <button onClick={h} />;",
            "const h = () => { state.count = 1; };\nexport const App = () => <button onClick={h} />;",
        ),
        // A call site anywhere (OD a, strict: even one never proven to run), or by itself.
        (
            "const h = () => { state.count = 1; };\nconst unused = () => h();\nexport const App = () => <button onClick={h} />;",
            "const h = () => { state.count = 1; };\nexport const App = () => <button onClick={h} />;",
        ),
        (
            "export const App = () => <button onClick={function h(n) { state.count = 1; if (n) h(0); }} />;",
            "export const App = () => <button onClick={function (n) { state.count = 1; }} />;",
        ),
        (
            &format!(
                "{BUTTON}\nlet btn;\nexport const go = () => setState(() => {{ btn.click(); }});"
            ),
            &format!("{BUTTON}\n{closed}"),
        ),
        // A callee `let`, even never written.
        (
            &format!(
                "{BUTTON}\nlet bump = () => 1;\nexport const go = () => setState((s) => {{ s.count = bump(); }});"
            ),
            &format!(
                "{BUTTON}\nconst bump = () => 1;\nexport const go = () => setState((s) => {{ s.count = bump(); }});"
            ),
        ),
        // The callback's own locals hold only what it put there.
        (
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ const o = {{ n: 1 }}; s.count = o.n.toFixed(); }});"
            ),
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ const o = {{ n: 1 }}; s.count = o.n; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nimport {{ update }} from \"./helper\";\nexport const go = () => setState(update);"
            ),
            &format!("{BUTTON}\n{closed}"),
        ),
        (
            &format!(
                "{BUTTON}\nimport {{ helper }} from \"./helper\";\nexport const go = () => setState((s) => {{ helper(); }});"
            ),
            &format!("{BUTTON}\n{closed}"),
        ),
        (
            &format!(
                "{BUTTON}\nlet f = (s) => {{ s.count = 2; }};\nexport const go = () => setState(f);"
            ),
            &format!(
                "{BUTTON}\nconst f = (s) => {{ s.count = 2; }};\nexport const go = () => setState(f);"
            ),
        ),
        (
            &format!("{BUTTON}\nexport const go = (f) => setState(f);"),
            &format!("{BUTTON}\n{closed}"),
        ),
        (
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ s.items.at(0).click(); }});"
            ),
            &format!("{BUTTON}\n{closed}"),
        ),
        // A local helper the callback calls is checked too.
        (
            &format!(
                "{BUTTON}\nlet btn;\nconst bump = () => btn.click();\nexport const go = () => setState((s) => {{ bump(); }});"
            ),
            &format!(
                "{BUTTON}\nconst one = () => 1;\nconst bump = () => one() + 1;\nexport const go = () => setState((s) => {{ s.count = bump(); }});"
            ),
        ),
        // Implicit code: an accessor, a conversion hook, a definer, a `Proxy`.
        (
            &format!("{BUTTON}\nexport const o = {{ get x() {{ return 1; }} }};\n{closed}"),
            &format!("{BUTTON}\nexport const o = {{ x: 1 }};\n{closed}"),
        ),
        (
            &format!("{BUTTON}\nexport const o = {{ valueOf() {{ return 1; }} }};\n{closed}"),
            &format!("{BUTTON}\nexport const o = {{ value() {{ return 1; }} }};\n{closed}"),
        ),
        (
            &format!(
                "{BUTTON}\nexport const o = Object.defineProperty({{}}, \"x\", {{ value: 1 }});\n{closed}"
            ),
            &format!("{BUTTON}\nexport const o = {{ x: 1 }};\n{closed}"),
        ),
        (
            &format!("{BUTTON}\nexport const o = new Proxy({{}}, {{}});\n{closed}"),
            &format!("{BUTTON}\nexport const o = {{ x: 1 }};\n{closed}"),
        ),
        // A module key named as an array method the callback calls (a stored object's own).
        (
            &format!("{BUTTON}\nexport const o = {{ push() {{}} }};\n{closed}"),
            &format!("{BUTTON}\nexport const o = {{ pushed() {{}} }};\n{closed}"),
        ),
        // `Array.prototype`, `Object`'s statics, `Object.prototype` (F4, executes' premise of
        // the store) or `Math` replaced where no key names it, or a definer called on another
        // object.
        (
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set(Array.prototype, \"map\", () => []);\n{closed}"
            ),
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set({{}}, \"map\", () => []);\n{closed}"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set(Object, \"keys\", () => []);\nexport const go = () => setState((s) => {{ s.names = Object.keys(s); }});"
            ),
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set({{}}, \"keys\", () => []);\nexport const go = () => setState((s) => {{ s.names = Object.keys(s); }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set(Object.prototype, \"toString\", () => \"x\");\nexport const go = () => setState((s) => {{ s.count = `${{s.user}}`; }});"
            ),
            &format!(
                "{BUTTON}\nexport const patch = () => Reflect.set({{}}, \"toString\", () => \"x\");\nexport const go = () => setState((s) => {{ s.count = `${{s.user}}`; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nexport const alias = () => Math;\nexport const go = () => setState((s) => {{ s.count = Math.max(1, 2); }});"
            ),
            &format!(
                "{BUTTON}\nexport const alias = () => 1;\nexport const go = () => setState((s) => {{ s.count = Math.max(1, 2); }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nexport const make = () => Reflect.defineProperty({{}}, \"x\", {{ value: 1 }});\n{closed}"
            ),
            &format!("{BUTTON}\nexport const make = () => Reflect.has({{}}, \"x\");\n{closed}"),
        ),
        (
            &format!("{BUTTON}\nexport const make = () => new Proxy({{}}, {{}});\n{closed}"),
            &format!("{BUTTON}\nexport const make = () => new Map();\n{closed}"),
        ),
        // `Array.prototype` or `Math` replaced.
        (
            &format!("{BUTTON}\nArray.prototype.push = () => {{}};\n{closed}"),
            &format!("{BUTTON}\n{closed}"),
        ),
        (
            &format!(
                "{BUTTON}\nMath.max = () => 0;\nexport const go = () => setState((s) => {{ s.count = Math.max(1, 2); }});"
            ),
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ s.count = Math.max(1, 2); }});"
            ),
        ),
        // A value of other code in the draft (stored by a callback or in the seed), read,
        // converted or iterated: its getter or hook runs while the draft is open. A primitive
        // `const` and the callback's own locals hold nothing of the kind.
        (
            &format!(
                "{BUTTON}\nimport {{ user }} from \"./helper\";\nexport const go = () => setState((s) => {{ s.user = user; }});"
            ),
            &format!(
                "{BUTTON}\nconst NAME = \"b\";\nexport const go = () => setState((s) => {{ let n = s.count; n += 1; s.user = {{ name: NAME, n }}; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nlet saved = 1;\nexport const go = () => setState((s) => {{ s.count = saved + 1; }});"
            ),
            &format!(
                "{BUTTON}\nconst saved = 1;\nexport const go = () => setState((s) => {{ s.count = saved + 1; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nconst o = {{ n: 1 }};\nexport const go = () => setState((s) => {{ s.count = o.n; }});"
            ),
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ const o = s.user; s.count = o.name.length; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nimport {{ list }} from \"./helper\";\nexport const go = () => setState((s) => {{ s.items.push(...list); }});"
            ),
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ s.items.push(...[1, 2]); }});"
            ),
        ),
        (
            &format!(
                "import {{ createStore }} from \"solid-js\";\nimport {{ user }} from \"./helper\";\nconst [state, setState] = createStore({{ count: 0, user }});\n{BUTTON}\n{closed}"
            ),
            &format!(
                "import {{ createStore }} from \"solid-js\";\nconst [state, setState] = createStore({{ count: 0, user: {{ name: \"a\", tags: [1, null] }} }});\n{BUTTON}\n{closed}"
            ),
        ),
        // Props may be stored: a draft read of them runs the parent's getters.
        (
            &format!(
                "{BUTTON}\nexport const Child = (props) => {{ setState((s) => {{ s.p = props; }}); return null; }};"
            ),
            &format!(
                "{BUTTON}\nexport const Child = (props) => {{ setState((s) => {{ s.p = 1; }}); return null; }};"
            ),
        ),
    ]);
}

/// OD c and d: the setter never escapes, the proxy is never nested into a store (P-H5), a
/// proxy handed on only where no code may reach the element; no projection (P-H6e).
#[test]
fn listener_guards_od_c_and_d() {
    listener_pairs(&[
        (
            &format!("{BUTTON}\nexport const outer = createStore({{ inner: state }});"),
            &format!("{BUTTON}\nexport const outer = createStore({{ inner: 1 }});"),
        ),
        (
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ s.user = state; }});"),
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ s.user = 1; }});"),
        ),
        // Nested by another store's setter.
        (
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther((d) => {{ d.x = state; }});"
            ),
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther((d) => {{ d.x = 1; }});"
            ),
        ),
        (
            &format!("{BUTTON}\nexport const set = setState;"),
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ s.count = 2; }});"),
        ),
        (
            &format!("{BUTTON}\nexport {{ setState }};"),
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ s.count = 2; }});"),
        ),
        (
            "export const Child = (props) => null;\nexport const App = () => <><Child s={state} /><button ref={(el) => el} onClick={() => { state.count = 1; }} /></>;",
            "export const App = () => <><button onClick={() => { state.count = 1; }} /></>;",
        ),
        (
            &format!(
                "import {{ createProjection }} from \"solid-js\";\n{BUTTON}\nexport const p = createProjection((d) => {{ d.n = 1; }}, {{ n: 0 }});"
            ),
            BUTTON,
        ),
        (
            &format!(
                "{BUTTON}\nexport const derived = createStore((d) => {{ d.n = 1; }}, {{ n: 0 }});"
            ),
            &format!("{BUTTON}\nexport const plain = createStore({{ n: 0 }});"),
        ),
    ]);
}

/// OD c's proxy handed on, where no code may reach an element (fact M2's `reached`: a store
/// M2 reads nothing of): reported only for an element whose JSX root is returned through
/// native elements and fragments.
#[test]
fn listener_guards_a_proxy_handed_on() {
    let store = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\n";
    for (body, expected) in [
        (
            "export { state };\nexport const App = () => <button onClick={() => { state.count = 1; }} />;",
            &["state.count"][..],
        ),
        (
            "export const el = <button onClick={() => { state.count = 1; }} />;",
            &["state.count"],
        ),
        (
            "export { state };\nexport const el = <button onClick={() => { state.count = 1; }} />;",
            &[],
        ),
        (
            "export { state };\nexport const App = () => <button ref={(el) => el} onClick={() => { state.count = 1; }} />;",
            &[],
        ),
    ] {
        assert_eq!(reported(&format!("{store}{body}\n")), expected, "{body}");
    }
    // The setter exported by its declaration.
    assert_eq!(
        reported(&format!(
            "import {{ createStore }} from \"solid-js\";\nexport const [state, setState] = createStore({{ count: 0 }});\n{BUTTON}\n"
        )),
        Vec::<String>::new()
    );
}

/// In the server build a listener never runs (P-H12), and an unknown build may be it: silent.
#[test]
fn listener_writes_in_the_server_build_are_silent() {
    let source = format!("{STORE}{BUTTON}\n");
    for render in [
        RenderConfig {
            build: Ok(Build::Server),
            ..RenderConfig::UNKNOWN
        },
        RenderConfig::UNKNOWN,
    ] {
        let run = Run {
            render,
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
}

/// The listener path is linear: `n` components with listeners, setter calls whose callbacks
/// call a shared chain of local helpers, event reads.
#[test]
fn linear_in_listeners() {
    assert_linear(
        "store rule's listeners",
        256,
        |n| {
            let mut source = STORE.to_string();
            for i in 0..n {
                source.push_str(&format!(
                    "const b{i} = () => {i} + b{}();\nexport const go{i} = () => setState((s) => {{ s.count = b{i}(); s.items.map((x) => x + {i}); }});\nexport const A{i} = () => <div><input onInput={{(e) => {{ e.preventDefault(); e.target.value; state.count = {i}; }}}} /></div>;\n",
                    (i + 1) % n,
                ));
            }
            source
        },
        |source| {
            assert!(!reported(source).is_empty());
        },
    );
}

/// Every store kind the rule knows: reported only where executes proves the registration
/// runs, which needs the store's creation in `completes`' list (F1-P: `createStore` over an
/// object or array literal, its tuple destructured with or without the setter; in the client
/// build an optimistic, derived or optioned store, and a projection, over a literal seed); the
/// others are lost recall.
#[test]
fn every_store_kind() {
    let header =
        "import { createStore, createOptimisticStore, createProjection } from \"solid-js\";\n";
    for (create, expected) in [
        ("const [a, setA] = createStore({ n: 0 });", &["a.n"][..]),
        ("const [a, setA] = createStore([1]);", &["a[0]"]),
        ("const [a] = createStore({ n: 0 });", &["a.n"]),
        (
            "const [a, setA] = createOptimisticStore({ n: 0 });",
            &["a.n"],
        ),
        (
            "const [a, setA] = createStore((draft) => { draft.n = 1; }, { n: 0 });",
            &["a.n"],
        ),
        (
            "const a = createProjection((draft) => { draft.n = 2; }, { n: 0 });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ n: 0 }, { shallow: true, key: \"id\" });",
            &["a.n"],
        ),
        // Lost: a development name option (it may be converted), a generator derive, a projection over no seed (not in `completes`' list).
        ("const [a] = createStore({ n: 0 }, { name: \"a\" });", &[]),
        (
            "const [a] = createStore(function* (draft) {}, { n: 0 });",
            &[],
        ),
        ("const a = createProjection((draft) => {});", &[]),
    ] {
        let write = if create.contains("[1]") {
            "a[0] = 2"
        } else {
            "a.n = 1"
        };
        let source = format!("{header}{create}\nsetTimeout(() => {{ {write}; }});\n");
        assert_eq!(reported(&source), expected, "{create}");
        // The rule's own logic, before the executes filter, reports every one.
        let own = solid_check::unfiltered(|| reported(&source));
        assert_eq!(own.len(), 1, "{create}: {own:?}");
    }
}

/// Solid serves a `markRaw`'d root (or one a shallow store ingested, or of an unwrappable
/// class) as is, where the write works: only a fresh object or array literal is a proxy.
#[test]
fn raw_or_unknown_roots_are_silent() {
    for create in [
        "import { markRaw } from \"solid-js\";\nconst [state] = createStore(markRaw({ n: 0 }));",
        "const init = { n: 0 };\nconst [state] = createStore(init);",
        "const [state] = createStore(new Map());",
        "const [state] = createStore({ __proto__: null, n: 0 });",
        "const [state] = createStore((d) => {}, makeSeed());",
        "const args = [{ n: 0 }];\nconst [state] = createStore(...args);",
        "import { createProjection } from \"solid-js\";\nconst state = createProjection(() => {}, seed);",
        "import { createOptimisticStore } from \"solid-js\";\nconst [state] = createOptimisticStore(seed);",
    ] {
        silent(&format!(
            "import {{ createStore }} from \"solid-js\";\n{create}\nsetTimeout(() => {{ state.n++; }});\n"
        ));
    }
}

/// A namespace import's member is the primitive too; `@solidjs/signals` exports it.
#[test]
fn namespace_and_signals() {
    let source = r#"import * as S from "solid-js";
import { createStore } from "@solidjs/signals";
const [a, setA] = S.createStore({ n: 0 });
const [b, setB] = createStore({ n: 0 });
setTimeout(() => { a.n = 1; });
setTimeout(() => { b.n = 1; });
"#;
    // The second registration follows the first, which returns in the client build (F1-T:
    // the global timer given a function, F4 vouching for the timers).
    assert_eq!(reported(source), ["a.n", "b.n"]);
    let source = r#"import { createStore } from "@solidjs/signals";
const [b, setB] = createStore({ n: 0 });
setTimeout(() => { b.n = 1; });
"#;
    assert_eq!(reported(source), ["b.n"]);
}

/// The draft write stays silent: inside a setter's callback, through the draft or the store's
/// own binding; a projection's or derived store's function; a helper a setter's callback calls.
#[test]
fn draft_writes_are_silent() {
    silent(&format!(
        r#"{STORE}function bump() {{ state.count++; }}
setTimeout(() => setState((s) => {{ s.count++; delete s.flag; s.items.push(2); }}));
setTimeout(() => setState(() => {{ state.count = 5; }}));
setTimeout(() => setState(() => bump()));
setTimeout(() => setState(function () {{ state.count = 1; }}));
"#
    ));
    silent(
        r#"import { createStore, createProjection } from "solid-js";
const [c] = createStore((draft) => { draft.n = 1; c.n = 2; }, { n: 0 });
const d = createProjection((draft) => { draft.n = 2; d.n = 3; }, { n: 0 });
"#,
    );
}

/// Only the callback's own code: a nested function may run anywhere (a callback, a helper).
#[test]
fn nested_functions_and_helpers_are_silent() {
    for callback in [
        "() => [1].forEach(() => { state.count = 3; })",
        "() => helper()",
        "function f(n) { if (n) f(0); state.count = 4; }",
        "async () => { state.count = 5; }",
        "function* () { state.count = 7; }",
        "() => { class A { static { state.count = 6; } } }",
    ] {
        silent(&format!(
            "{STORE}function helper() {{ state.count = 1; }}\nconst named = () => {{ state.count = 2; }};\nsetTimeout({callback});\n"
        ));
    }
}

/// Fact C4 (#83): a timer's callback passed by name, a `const` function used nowhere else,
/// and never a function that may reach itself (a named function expression, in place or by
/// name, or a function expression in a module that reads `arguments`).
#[test]
fn timer_callbacks_by_name() {
    for (code, expected) in [
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);",
            true,
        ),
        (
            "const named = function () { state.count = 2; };\nsetInterval(named, 10);",
            true,
        ),
        (
            "export const App = () => { const tick = () => { state.count = 2; }; setTimeout(tick); return <p />; };",
            true,
        ),
        // Ruling E: some importer calls `start` (the rule opts in to the entry).
        (
            "export function start() { const tick = () => { state.count = 2; }; setTimeout(tick); }",
            true,
        ),
        // The function also runs elsewhere, or may.
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);\nnamed();",
            false,
        ),
        (
            "export const named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "let named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nconst alias = named;\nsetTimeout(alias);",
            false,
        ),
        // Fact C4 reads a `const` registered in the function declaring it only, whatever
        // ruling E says of `start`.
        (
            "const named = () => { state.count = 2; };\nexport function start() { setTimeout(named); }",
            false,
        ),
        (
            "function named() { state.count = 2; }\nsetTimeout(named);",
            false,
        ),
        (
            "const named = async () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);\nsetTimeout(named);",
            false,
        ),
        // A microtask: not reported (#83), by name as in place.
        (
            "const named = () => { state.count = 2; };\nqueueMicrotask(named);",
            false,
        ),
        // A function that may reach itself hands itself to a setter.
        (
            "let armed = false;\nconst fn = function tick() { if (armed) state.count = 17; else { armed = true; setState(() => tick()); } };\nsetTimeout(fn);",
            false,
        ),
        (
            "let armed = false;\nsetTimeout(function tick() { if (armed) state.count = 18; else { armed = true; setState(() => tick()); } });",
            false,
        ),
        (
            "const fn = function () { state.count = 2; capture(arguments); };\nsetTimeout(fn);",
            false,
        ),
        (
            "setTimeout(function () { state.count = 2; });\nfunction f() { return arguments.length; }",
            false,
        ),
        // The module may replace the timer.
        (
            "globalThis.setTimeout = (fn) => fn();\nconst named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found.len(), usize::from(expected), "{code}: {found:?}");
    }
}

/// Ruling E (`Entries::exported_functions`): some importer calls each exported function that is
/// not component-shaped, after the module loaded. Only its own code is proven invoked: a timer
/// it registers runs its callback from the event loop, whatever the importer's context. Every
/// twin that is no such entry, or whose registration may not run, is silent.
#[test]
fn exported_functions_ruling_e() {
    for code in [
        "export function start() { setTimeout(() => { state.count = 2; }); }",
        "export const start = () => { setTimeout(() => { state.count = 2; }); };",
        "export const start = function () { setInterval(() => { state.count = 2; }, 10); };",
        "export default function start() { setTimeout(() => { state.count = 2; }); }",
        "function start() { setTimeout(() => { state.count = 2; }); }\nexport { start };",
        "function start() { setTimeout(() => { state.count = 2; }); }\nexport { start as begin };",
        // A Solid primitive after the registration does not stop it.
        "import { createMemo } from \"solid-js\";\nexport function start() { setTimeout(() => { state.count = 2; }); createMemo(() => 1); }",
        // Its parameters are opaque, but read nowhere before the registration.
        "export function start(e) { setTimeout(() => { state.count = 2; }); return e.target.name; }",
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found, ["state.count"], "{code}");
    }
    for code in [
        // Not entries: deferred, written, anonymous, a member, another module's.
        "export async function start() { setTimeout(() => { state.count = 2; }); }",
        "export function* start() { setTimeout(() => { state.count = 2; }); }",
        "export let start = () => { setTimeout(() => { state.count = 2; }); };\nstart = () => {};",
        "export function start() { setTimeout(() => { state.count = 2; }); }\nstart = () => {};",
        "export default function () { setTimeout(() => { state.count = 2; }); }",
        "export default () => { setTimeout(() => { state.count = 2; }); };",
        "export const api = { start() { setTimeout(() => { state.count = 2; }); } };",
        "export const api = { start: () => { setTimeout(() => { state.count = 2; }); } };",
        "export class Api { start() { setTimeout(() => { state.count = 2; }); } }",
        "export class Api { static start() { setTimeout(() => { state.count = 2; }); } }",
        "export { start } from \"./other\";\nexport * from \"./other\";",
        "function start() { setTimeout(() => { state.count = 2; }); }",
        // A function the export calls is not followed into by E's premise alone.
        "function inner() { setTimeout(() => { state.count = 2; }); }\nexport function start() { return [inner]; }",
        // The registration may not run: a parameter's member, `this`, a call before it.
        "export function start(e) { e.target.name; setTimeout(() => { state.count = 2; }); }",
        "export function start({ name }) { setTimeout(() => { state.count = 2; }); }",
        "export function start() { this.name; setTimeout(() => { state.count = 2; }); }",
        "import { prep } from \"./prep\";\nexport function start() { prep(); setTimeout(() => { state.count = 2; }); }",
        "export function start(n) { if (n) setTimeout(() => { state.count = 2; }); }",
        "export function start() { return; setTimeout(() => { state.count = 2; }); }",
        // The importer's context is unknown: a Solid primitive created before the registration
        // throws inside an effect's callback (development: `PRIMITIVE_IN_EFFECT_CALLBACK`), in
        // its own code or a local function's, and a compute function is not followed into.
        "import { createMemo } from \"solid-js\";\nexport function start() { createMemo(() => 1); setTimeout(() => { state.count = 2; }); }",
        "import { createMemo } from \"solid-js\";\nexport function start() { createMemo(() => { setTimeout(() => { state.count = 2; }); }); }",
        "import { createEffect } from \"solid-js\";\nexport function start() { createEffect(() => 1, () => {}); setTimeout(() => { state.count = 2; }); }",
        "import { createRenderEffect } from \"solid-js\";\nexport function start() { createRenderEffect(() => 1, () => {}); setTimeout(() => { state.count = 2; }); }",
        "import { createRenderEffect } from \"solid-js\";\nexport function start() { createRenderEffect(() => { setTimeout(() => { state.count = 2; }); }, () => {}); }",
        "import { createEffect } from \"solid-js\";\nexport function start() { createEffect(() => { setTimeout(() => { state.count = 2; }); }, () => {}); }",
        "import { createSignal } from \"solid-js\";\nexport function start() { const [a] = createSignal(0); setTimeout(() => { state.count = 2; }); }",
        "import { createMemo } from \"solid-js\";\nfunction make() { createMemo(() => 1); }\nexport function start() { make(); setTimeout(() => { state.count = 2; }); }",
        "export function start() { const s = createStore({ n: 0 }); setTimeout(() => { state.count = 2; }); }",
        // A local component it renders is not followed into either.
        "function Child() { setTimeout(() => { state.count = 2; }); return null; }\nexport function start() { return <Child />; }",
        // The module may not load: nothing calls its exports.
        "null.x;\nexport function start() { setTimeout(() => { state.count = 2; }); }",
        "throw new Error(\"no\");\nexport function start() { setTimeout(() => { state.count = 2; }); }",
        // The module reads `later` in its temporal dead zone: it never loads.
        "later;\nconst later = 1;\nexport function start() { setTimeout(() => { state.count = 2; }); }",
    ] {
        silent(&format!("{STORE}{code}\n"));
    }
    // F1-D: the module's own direct call runs the registration (a module chain, not ruling
    // E's); a call under a data condition does not.
    assert_eq!(
        reported(&format!(
            "{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\nstart();\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\nif (globalThis.go) start();\n"
    ));
    // From a component's body, transitively; not after a helper that throws first.
    assert_eq!(
        reported(&format!(
            "{STORE}function start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nfunction init() {{ start(); }}\nexport function App() {{ init(); return <p />; }}\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}function bad() {{ throw new Error(\"x\"); }}\nfunction start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nexport function App() {{ bad(); start(); return <p />; }}\n"
    ));
    silent(&format!(
        "{STORE}function start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nexport function App() {{ start?.(); return <p />; }}\n"
    ));
    // A server-function module: its exports are the server's, never the client's.
    silent(&format!(
        "\"use server\";\n{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\n"
    ));
}

/// Ruling E with fact M6's piece P3a in reach (the host attests the DOM's output): a
/// props-blind local component's tag completes only outside ruling E's context. Before the
/// registration, development's `createComponent` creates a root, which throws inside an
/// effect's callback (`PRIMITIVE_IN_EFFECT_CALLBACK`): silent. After it, the timer is
/// registered first: reported (the twin showing the rule reports under this host).
#[test]
fn exported_functions_ruling_e_component_tags() {
    let dom = Run {
        render: RenderConfig {
            build: Ok(Build::Client),
            generate: Known::Known(OutputMode::Dom),
            ..RenderConfig::UNKNOWN
        },
        ..Run::default()
    };
    let child = "function Child() { return null; }\n";
    assert_eq!(
        dom.go(&format!(
            "{STORE}{child}export function start() {{ setTimeout(() => {{ state.count = 2; }}); return <Child />; }}\n"
        )),
        ["state.count"]
    );
    assert_eq!(
        dom.go(&format!(
            "{STORE}{child}export function start() {{ const view = <Child />; setTimeout(() => {{ state.count = 2; }}); return view; }}\n"
        )),
        Vec::<String>::new()
    );
}

/// Ruling E's reports as whole modules (each a template the delta gate expands into a fixture):
/// a declaration and an arrow, each registering a timer an importer's call starts.
#[test]
fn exported_function_timers_as_modules() {
    assert_eq!(
        reported(&format!(
            r#"{STORE}export function start() {{
  setTimeout(() => {{ state.count = 1; }});
}}
"#
        )),
        ["state.count"]
    );
    assert_eq!(
        reported(&format!(
            r#"{STORE}export const start = () => {{
setTimeout(() => {{ state.count = 1; }});
}};
"#
        )),
        ["state.count"]
    );
}

/// Writes elsewhere: the module body, a component's body, an effect, a cleanup, a memo.
#[test]
fn other_places_are_silent() {
    silent(&format!(
        r#"{STORE}import {{ createEffect, onCleanup, createMemo }} from "solid-js";
state.count = 1;
export const App = () => {{
  state.count = 2;
  createEffect(() => state.count, () => {{ state.count = 3; }});
  onCleanup(() => {{ state.count = 4; }});
  createMemo(() => {{ state.count = 5; }});
  return <Child onClick={{() => {{ state.count = 6; }}}} />;
}};
"#
    ));
}

/// Deeper than the root: a value below it may be raw (a shallow store's, a `Date`, `markRaw`).
#[test]
fn deeper_paths_and_other_receivers_are_silent() {
    silent(&format!(
        r#"{STORE}const alias = state;
export function start(props) {{
  setTimeout(() => {{ state.user.name = "b"; state.items[0] = 2; state.items.push(3); }});
  setTimeout(() => {{ alias.count = 1; }});
  setTimeout(() => {{ Object.assign(state, {{ count: 1 }}); [state.count] = [1]; }});
  setTimeout((state) => {{ state.count = 1; }});
  setTimeout(() => {{ props.state.count = 1; }});
}}
"#
    ));
}

#[test]
fn not_solid_stores() {
    silent(
        r#"import { createStore } from "solid-js/store";
import { createMutable } from "solid-js";
import { createStore as mine } from "./store";
const [a] = createStore({ n: 0 });
const b = createMutable({ n: 0 });
const [c] = mine({ n: 0 });
setTimeout(() => { a.n = 1; b.n = 1; c.n = 1; });
"#,
    );
    // An opaque module: `eval` may reach any binding.
    silent(&format!(
        "{STORE}eval(\"\");\nsetTimeout(() => {{ state.count = 1; }});\n"
    ));
}

/// A bundler alias or the project's resolver may send Solid's specifiers elsewhere: no store is
/// proven then (`CheckCx::solid_host`).
#[test]
fn not_through_a_redirected_solid() {
    let source = format!("{STORE}setTimeout(() => {{ state.count = 1; }});\n");
    assert_eq!(reported(&source), ["state.count"]);
    for alias in [
        Alias::Text {
            find: "solid-js".to_owned(),
            replacement: "./compat.js".to_owned(),
        },
        Alias::Regex {
            source: "^solid".to_owned(),
            flags: String::new(),
        },
        Alias::Opaque,
    ] {
        let run = Run {
            render: RenderConfig {
                aliases: Known::Known(vec![alias]),
                ..client()
            },
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    let run = Run {
        redirects: Redirected::ALL,
        ..Run::default()
    };
    assert_eq!(run.go(&source), Vec::<String>::new());
}

/// Only a project's proven client build: `solid-js`'s server entry makes a store a plain
/// object, and an unknown build may be the server's.
#[test]
fn timers_in_the_client_build() {
    let source = format!("{STORE}setTimeout(() => {{ state.count++; }}, 10);\n");
    assert_eq!(reported(&source), ["state.count"]);
    for render in [
        RenderConfig::UNKNOWN,
        RenderConfig {
            build: Ok(Build::Server),
            ..RenderConfig::UNKNOWN
        },
    ] {
        let run = Run {
            render,
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    // A shadowed timer is anyone's function.
    let shadowed =
        format!("{STORE}const setTimeout = (f) => f();\nsetTimeout(() => {{ state.count++; }});\n");
    assert_eq!(reported(&shadowed), Vec::<String>::new());
}

/// A compile host (no resolver of its own: `Host::ask_redirects` is `None`) infers its build
/// from its output, and its bundler may resolve the server entry or redirect `solid-js`
/// (`resolve.conditions`, a plugin's `resolveId`): silent even for a client build.
#[test]
fn compile_hosts_are_silent() {
    let source = format!("{STORE}setTimeout(() => {{ state.count++; }}, 0);\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let render = client();
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    );
    assert!(diagnostics.is_empty());
}

/// A timer global the module writes, or the global object it names, may run the callback
/// synchronously (`globalThis.setTimeout = fn => fn()` inside a setter's callback).
#[test]
fn replaceable_timers_are_silent() {
    for replace in [
        "setState(() => {\n  const original = globalThis.setTimeout;\n  try { globalThis.setTimeout = fn => fn(); setTimeout(() => { state.count++; }, 0); }\n  finally { globalThis.setTimeout = original; }\n});",
        "window.setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "queueMicrotask = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "Object.assign(self, { setTimeout: (fn) => fn() });\nsetTimeout(() => { state.count++; });",
    ] {
        silent(&format!("{STORE}{replace}\n"));
    }
}

/// TypeScript: reported only where the coverage fact proves the file unchecked, or the type
/// layer answers that TypeScript reports none of the codes at the target.
#[test]
fn typescript() {
    let body = "setTimeout(() => { state.count = 1; });\n";
    let source = format!("{STORE}{body}");
    let tsx = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(tsx.go(&source), Vec::<String>::new(), "no type layer");
    let accepted = Run {
        accepted: Some(Answer::Yes),
        ..tsx.clone()
    };
    assert_eq!(accepted.go(&source), ["state.count"]);
    let rejected = Run {
        accepted: Some(Answer::No),
        ..tsx.clone()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
    let nocheck = format!("// @ts-nocheck\n{STORE}{body}");
    assert_eq!(tsx.go(&nocheck), ["state.count"]);
    // JavaScript under `// @ts-check`: asked, as TypeScript.
    let check = format!("// @ts-check\n{STORE}{body}");
    assert_eq!(reported(&check), Vec::<String>::new());
    let checked_js = Run {
        accepted: Some(Answer::Yes),
        ..Run::default()
    };
    assert_eq!(checked_js.go(&check), ["state.count"]);
    // JavaScript the host does not place, with no type layer: silent.
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(unknown.go(&source), Vec::<String>::new());
}

#[test]
fn server_only_code_is_silent() {
    silent(&format!(
        r#"{STORE}export async function act() {{
  "use server";
  setTimeout(() => {{ state.count = 1; }});
}}
"#
    ));
}

/// One walk and constant work per write: linear in the number of timers.
#[test]
fn linear_in_timers() {
    assert_linear(
        "store writes in timers",
        512,
        |n| {
            let mut source = String::from(STORE);
            for _ in 0..n {
                source.push_str("setTimeout(() => { state.count++; delete state.flag; });\n");
            }
            source
        },
        |source| {
            let found = reported(source);
            assert!(!found.is_empty());
        },
    );
}

/// The function graph (#274) is linear too: accessors, methods, member names, computed reads of
/// the store and getters of computations, each `n` times; one search back from the functions
/// that may call answers every accessor.
#[test]
fn linear_in_the_function_graph() {
    assert_linear(
        "store rule's function graph",
        512,
        |n| {
            let mut source = format!(
                "import {{ createMemo }} from \"solid-js\";\n{STORE}setTimeout(() => {{ state.count = 1; }});\n"
            );
            for i in 0..n {
                source.push_str(&format!(
                    "const o{i} = {{ get x{i}() {{ return 1; }}, m{i}() {{ return this.x{i} + f{i}(\"k\"); }} }};\nconst f{i} = (k) => state[k];\nconst g{i} = createMemo(() => o{i}.m{i}());\nexport const A{i} = () => <p>{{g{i}()}}</p>;\n"
                ));
            }
            source
        },
        |source| {
            reported(source);
        },
    );
}

/// #329: the window is linear too: `n` timers in components and in the module, each reaching a
/// shared chain of helpers (each node takes at most two timer labels), user listeners holding
/// loops, and `n` components rendering each other.
#[test]
fn linear_in_the_window() {
    assert_linear(
        "store rule's starvation window",
        256,
        |n| {
            let mut source = STORE.to_string();
            for i in 0..n {
                source.push_str(&format!(
                    "const h{i} = () => h{}();\nsetTimeout(() => {{ state.count = {i}; h0(); }}, 20);\nexport const A{i} = () => {{ setTimeout(() => {{ state.count = {i}; }}, 20); return <button onClick={{() => {{ while (Date.now() < {i}) {{}} }}}}><A{} /></button>; }};\n",
                    i + 1,
                    (i + 1) % n,
                ));
            }
            source.push_str(&format!(
                "const h{n} = () => {{ while (Date.now() < 0) {{}} }};\n"
            ));
            source
        },
        |source| {
            reported(source);
        },
    );
}

/// The first review's reproducers (`reviews/pr9.md`, findings 1 to 5): each write runs inside a
/// setter's callback, or below a root a raw value may hold, or where TypeScript reports it;
/// all silent.
#[test]
fn first_review_reproducers_stay_silent() {
    for body in [
        // 1: functions a setter's callback reaches.
        "class Counter { inc() { state.count++ } }\nconst c = new Counter(); setState(() => c.inc());",
        "function makeInc() { return () => { state.count++ } }\nconst inc = makeInc(); setState(() => inc());",
        "let handler; handler = () => { state.count++ };\nsetState(() => handler());",
        "const actions = { inc() { state.count++ } };\nconst { inc } = actions; setState(() => inc());",
        "const registry = []; registry.push(() => { state.count++ });\nsetState(() => registry.forEach(f => f()));",
        // 2: the setter escapes.
        "const api = { set: setState };\napi.set(() => { state.count++ });",
        "setState.call(null, () => { state.count = 3 });",
        "function Child(props) { return <button onClick={() => props.update(() => { state.count++ })} /> }\nexport function App() { return <Child update={setState} /> }",
        "function bump() { const up = setState; up(() => { state.count++ }) }",
        "function helper(set) { set(() => { state.count = 2 }) }\nhelper(setState);",
        // 4: a Solid call as the setter's argument.
        "import { untrack } from \"solid-js\";\nsetState(untrack(() => () => { state.count = 5 }));",
        // 5: a raw value below the root.
        "import { markRaw } from \"solid-js\";\nconst [raw] = createStore({ buffer: markRaw([]) });\nsetTimeout(() => { raw.buffer.push(1); raw.buffer.length = 0; });",
    ] {
        silent(&format!("{STORE}{body}\n"));
    }
    // 3: a declared `readonly` type: TypeScript reports the write (TS2540), the layer says so.
    let source = format!(
        "{STORE}type S = {{ readonly count: number }};\nconst [s]: [S, unknown] = createStore({{ count: 0 }});\nsetTimeout(() => {{ s.count = 1; }});\n"
    );
    let rejected = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        accepted: Some(Answer::No),
        ..Run::default()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
}

/// Review of F1-P: under `shallow`, Solid ingests each of the seed's values, and development
/// throws on one a deep store already wraps (`markRawOne`), so the store's creation (and the
/// registration after it) may not complete: silent. Its twins, whose seed holds fresh literals
/// only or whose `shallow` is `false`, report.
#[test]
fn a_shallow_store_ingesting_a_deep_store_s_value() {
    let header = "import { createStore, createMemo } from \"solid-js\";\nconst inner = { id: 1 };\nconst [deep, setDeep] = createStore({ inner });\ncreateMemo(() => deep.inner.id);\n";
    let timer = "setTimeout(() => { a.n = 1; });\n";
    for (create, expected) in [
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: true });",
            &[][..],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: 1 });",
            &[],
        ),
        (
            "const [a] = createStore((d) => {}, { inner, n: 0 }, { shallow: true });",
            &[],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: false });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { key: \"id\" });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ o: { inner }, l: [inner], n: 0 }, { shallow: true });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ count: 0, n: 0 }, { shallow: true });",
            &["a.n"],
        ),
    ] {
        let source = format!("{header}{create}\n{timer}");
        assert_eq!(reported(&source), expected, "{create}");
    }
}

/// The live controls the declines below are measured against: each shape reported alone.
const LIVE: [&str; 3] = [
    "setTimeout(() => { state.count = 1; });",
    "const tick = () => { state.count = 1; };\nsetTimeout(tick);",
    "setInterval(() => { state.count = 1; }, 10);",
];

#[test]
fn live_controls_report() {
    for live in LIVE {
        assert_eq!(
            reported(&format!("{STORE}{live}\n")),
            ["state.count"],
            "{live}"
        );
    }
}

/// A module that may replace a timer, cancel one, or reach the global object or code in a
/// string declines the rule's timer reasoning whole, for a callback written in place and one
/// passed by name alike (review blocker 1: `document.defaultView.setTimeout = …` landed).
#[test]
fn timer_replacement_declines_the_whole_rule() {
    for decline in [
        // A member named after a timer, written, whatever the receiver.
        "document.defaultView.setTimeout = (fn) => fn();",
        "parent.setTimeout = (fn) => fn();",
        "Function(\"return this\")().setTimeout = (fn) => fn();",
        "e.view.setInterval = (fn) => fn();",
        "x.queueMicrotask = (fn) => fn();",
        "w.requestAnimationFrame ??= (fn) => fn();",
        "delete w.setTimeout;",
        "[w.setTimeout] = [(fn) => fn()];",
        "w[\"setTimeout\"] = (fn) => fn();",
        "w[`setTimeout`] = (fn) => fn();",
        // A key computed the module cannot tell, on any receiver (F4, #328).
        "w[k] = (fn) => fn();",
        "const f = w[k];",
        "const { [k]: f } = w;",
        // A store's too: F4 makes the module opaque (#328: `state[k]` may be `constructor`,
        // `Object`, whose statics the module may then call through any name), and F1 proves
        // nothing in an opaque module.
        "const read = (key) => state[key];",
        // `Object.assign`, `defineProperty`, `defineProperties`, `Reflect.set`, with a timer's
        // key or any other.
        "Object.assign(w, { setTimeout: (fn) => fn() });",
        "Object.assign(w, patch);",
        "Object.defineProperty(w, \"setTimeout\", { value: (fn) => fn() });",
        "Object.defineProperties(w, descriptors);",
        "Reflect.set(w, key, value);",
        "const patch = { setTimeout: (fn) => fn() };",
        // A way to the global object, or to code in a string.
        "const w = document.defaultView;",
        "const w = opener;",
        "const w = top;",
        "const w = self;",
        "const w = frames;",
        "const w = globalThis;",
        "const w = window;",
        "const f = (() => {}).constructor;",
        "const f = Function;",
        "(0, eval)(\"1\");",
        "el.innerHTML = html;",
        "el.setAttribute(\"onclick\", code);",
        "s.textContent = code;",
        "document.write(html);",
        "const el = document.createElement(tag);",
        "const url = \"javascript:void 0\";",
        "import(url);",
        // A canceller, called or not, or named in a string.
        "clearTimeout(1);",
        "for (let i = 0; i < 99; i++) clearInterval(i);",
        "const c = cancelAnimationFrame;",
        "const name = \"clearTimeout\";",
        "w.clearTimeout(1);",
    ] {
        for live in LIVE {
            silent(&format!("{STORE}{decline}\n{live}\n"));
            silent(&format!("{STORE}{live}\n{decline}\n"));
        }
    }
    // JSX: markup or an inline handler as a string.
    for decline in [
        "export const A = () => <div innerHTML={html} />;",
        "export const A = () => <img onerror=\"x()\" />;",
    ] {
        for live in LIVE {
            silent(&format!("{STORE}{live}\n{decline}\n"));
        }
    }
    // A store's spelled computed key, a numeric key, a parameter or local named like a route: no
    // decline (after the registration: a member read is not in `completes`' list).
    for kept in [
        "const k = \"count\";\nconst read = () => state[k];",
        "const first = [1][0];",
        "function walk(parent, top) { return parent && top; }",
        "const node = { parent: null };",
    ] {
        for live in LIVE {
            assert_eq!(
                reported(&format!("{STORE}{live}\n{kept}\n")),
                ["state.count"],
                "{kept}"
            );
        }
    }
}

/// Review blocker 2: only a registration executes proves runs, of the whitelisted shape: a
/// whole expression statement in its holder's own statement list, after the callback's `const`
/// (no temporal dead zone), with nothing before it that may complete abruptly, in a holder that
/// runs, in a module that never names a canceller; `setTimeout` or `setInterval` alone, the
/// callback and at most a number literal.
#[test]
fn registrations_executes_proves() {
    for (code, expected) in [
        // In place.
        ("setTimeout(() => { state.count = 1; });", true),
        ("setTimeout(() => { state.count = 1; }, 0);", true),
        ("setTimeout((() => { state.count = 1; }));", true),
        // Not a whole statement directly in the holder's body.
        ("const id = setTimeout(() => { state.count = 1; });", false),
        ("if (ok) setTimeout(() => { state.count = 1; });", false),
        ("{ setTimeout(() => { state.count = 1; }); }", false),
        ("void setTimeout(() => { state.count = 1; });", false),
        ("setTimeout?.(() => { state.count = 1; });", false),
        // Arguments that may throw or run code, a delay not written as a number.
        ("setTimeout(() => { state.count = 1; }, delay);", false),
        ("setTimeout(() => { state.count = 1; }, Infinity);", false),
        ("setTimeout(() => { state.count = 1; }, 2147483647);", true),
        ("setTimeout(() => { state.count = 1; }, 1e10);", false),
        ("setTimeout(() => { state.count = 1; }, 0, extra);", false),
        ("setTimeout(...[() => { state.count = 1; }]);", false),
        // Dead or unreached.
        ("if (false) setTimeout(() => { state.count = 1; });", false),
        ("throw 1;\nsetTimeout(() => { state.count = 1; });", false),
        ("helper();\nsetTimeout(() => { state.count = 1; });", false),
        (
            "function never() { setTimeout(() => { state.count = 1; }); }",
            false,
        ),
        (
            "for (const x of []) setTimeout(() => { state.count = 1; });",
            false,
        ),
        // The callback throws before the write.
        ("setTimeout(() => { null.x; state.count = 1; });", false),
        ("setTimeout(() => { helper(); state.count = 1; });", false),
        // By name.
        (
            "const tick = () => { state.count = 1; };\nsetTimeout(tick);",
            true,
        ),
        (
            "const tick = () => { state.count = 1; };\nsetInterval(tick, 10);",
            true,
        ),
        (
            "const tick = () => { state.count = 1; };\nconst id = setTimeout(tick);",
            false,
        ),
        (
            "const tick = () => { state.count = 1; };\nif (ok) setTimeout(tick);",
            false,
        ),
        (
            "const tick = () => { state.count = 1; };\nhelper();\nsetTimeout(tick);",
            false,
        ),
        (
            "try { setTimeout(tick); } catch {}\nconst tick = () => { state.count = 1; };",
            false,
        ),
        (
            "function go() { setTimeout(tick); }\nconst tick = () => { state.count = 1; };\ngo();",
            false,
        ),
        (
            "function setup() { const tick = () => { state.count = 1; }; return; setTimeout(tick); }\nsetup();",
            false,
        ),
        (
            "function setup() { const tick = () => { state.count = 1; }; null.x; setTimeout(tick); }\ntry { setup(); } catch {}",
            false,
        ),
        (
            "function never() { const tick = () => { state.count = 1; }; setTimeout(tick); }",
            false,
        ),
        // Shadowed or imported timers are anyone's function.
        (
            "const setTimeout = (f) => f();\nsetTimeout(() => { state.count = 1; });",
            false,
        ),
        (
            "var setTimeout = (f) => f();\nsetTimeout(() => { state.count = 1; });",
            false,
        ),
        (
            "setTimeout(() => { state.count = 1; });\nfunction setTimeout(f) { f(); }",
            false,
        ),
        (
            "function run(setTimeout) { setTimeout(() => { state.count = 1; }); }\nrun((f) => f());",
            false,
        ),
        // Other schedulers.
        ("requestAnimationFrame(() => { state.count = 1; });", false),
        ("requestIdleCallback(() => { state.count = 1; });", false),
        ("queueMicrotask(() => { state.count = 1; });", false),
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found.len(), usize::from(expected), "{code}: {found:?}");
    }
    // A timer imported from another module.
    silent(&format!(
        "import {{ setTimeout }} from \"x\";\n{STORE}setTimeout(() => {{ state.count = 1; }});\n"
    ));
    // In an exported component, the module's code completing; in a local one it renders.
    assert_eq!(
        reported(&format!(
            "{STORE}export const App = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
        )),
        ["state.count"]
    );
    assert_eq!(
        reported(&format!(
            "{STORE}const Child = () => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p />; }};\nexport const App = () => <Child />;\n"
        )),
        ["state.count"]
    );
    // Given children: the closing tag is part of the element, so the component is an entry
    // (research F1) where its tag runs; never where nothing renders it.
    assert_eq!(
        reported(&format!(
            "{STORE}const Child = (props) => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p>{{props.children}}</p>; }};\nexport const App = () => <div><Child>x</Child></div>;\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}const Child = (props) => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p>{{props.children}}</p>; }};\nexport const App = () => <div>{{[].map(() => <Child>x</Child>)}}</div>;\n"
    ));
    // A local component nothing renders; an exported one in a module that may throw first.
    silent(&format!(
        "{STORE}const Never = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
    ));
    silent(&format!(
        "{STORE}helper();\nexport const App = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
    ));
    // A timer in a timer: the inner one's registration runs when the outer callback does.
    assert_eq!(
        reported(&format!(
            "{STORE}setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}); }});\n"
        )),
        ["state.count"]
    );
}

/// The registration and write every #274 row shares: reported alone (`live_controls_report`).
const TIMER: &str = "setTimeout(() => { state.count = 1; }, 20);";

/// Each `(silent, twin)`: the module with `silent` added is silent, with `twin` reported.
#[track_caller]
fn pairs(rows: &[(&str, &str)]) {
    let rows: Vec<(String, String)> = rows
        .iter()
        .map(|(silenced, twin)| (format!("{TIMER}\n{silenced}"), format!("{TIMER}\n{twin}")))
        .collect();
    let rows: Vec<(&str, &str)> = rows.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    whole_pairs(&rows);
}

/// #274, fact F4: code from a string may cancel the timer (`Intrinsics::intact(Timer)`): a timer
/// or interval given a string, a `javascript:` URL, an inline handler, in markup too. The
/// runtime's agreement: `solid_equiv`'s `store_writes_timers.rs` (`274 …`, never ran).
#[test]
fn string_code_cancelling_the_timer_274() {
    pairs(&[
        (
            "setTimeout(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");",
            "setTimeout(() => \"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");",
        ),
        (
            "setInterval(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\", 5);",
            "setInterval(() => {}, 5);",
        ),
        (
            "export const A = () => <a href={\"javasc\" + \"ript:for(let i=0;i<99;i++)clear\" + \"Timeout(i)\"}>x</a>;",
            "export const A = () => <a href={\"#\" + \"x\"}>x</a>;",
        ),
        (
            "export const A = () => <img src=\"x\" onerror={\"for(let i=0;i<99;i++)clear\" + \"Timeout(i)\"} />;",
            "export const A = () => <img src=\"x\" onError={() => {}} />;",
        ),
        (
            "export const A = () => <img src=\"x\" onerror=\"for(let i=0;i<99;i++)clear&#84;imeout(i)\" />;",
            "export const A = () => <img src=\"x\" title=\"for(let i=0;i<99;i++)c&#108;ear(i)\" />;",
        ),
        (
            "const b = document.createElement(\"button\");\nb.setAttribute(\"onclick\", [\"clear\", \"Timeout(1)\"].join(\"\"));",
            "const b = document.createElement(\"button\");\nb.setAttribute(\"title\", [\"clear\", \"Timeout(1)\"].join(\"\"));",
        ),
    ]);
}

/// The rule's own scan kept where F4 left the value to the premise (a computed read) but the
/// route reaches a canceller, the global object or code: silent here. Since #328 (F4: a key the
/// module cannot tell is opaque) F4 declines each input too, so the private scan is redundant
/// for them (kept, behaviour-neutral, in merge train 3). The runtime's agreement: `274 kept …`
/// (never ran).
#[test]
fn routes_f4_leaves_to_the_premise_stay_declined() {
    let rows: [(&str, &str); 5] = [
        (
            "const w = document[\"default\" + \"View\"];\nfor (let i = 0; i < 1000; i++) w[\"clear\" + \"Timeout\"](i);",
            "const b = document[\"body\"];\nfor (let i = 0; i < 1000; i++) b.id = \"x\" + i;",
        ),
        (
            "const w = Reflect.get(document, \"default\" + \"View\");\nconst c = Reflect.get(w, \"clear\" + \"Timeout\");\nfor (let i = 0; i < 1000; i++) Reflect.apply(c, w, [i]);",
            "const b = document.body;\nfor (let i = 0; i < 1000; i++) b.id = \"x\" + i;",
        ),
        (
            "const { [[\"default\", \"View\"].join(\"\")]: w } = document;\nconst { [[\"clear\", \"Timeout\"].join(\"\")]: c } = w;\nfor (let i = 0; i < 1000; i++) c.call(w, i);",
            "const { body } = document;\nfor (let i = 0; i < 1000; i++) body.id = \"x\" + i;",
        ),
        (
            "Object.values(document)[0].assign(\"javasc\" + \"ript:for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\");",
            "const keys = Object.keys(document);",
        ),
        (
            "const f = (() => {})[\"constr\" + \"uctor\"];\nf(\"for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\")();",
            "const f = (() => {})[\"name\"];",
        ),
    ];
    for (kept, _) in rows {
        let source = format!("{STORE}{TIMER}\n{kept}\n");
        let allocator = Allocator::default();
        let document = solid_kernel::Document::new(&source, "probe.jsx");
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        let scoping = solid_semantic::build_scoping(&module);
        let intrinsics = solid_semantic::intrinsics::Intrinsics::find(&module.program, &scoping);
        assert!(
            !intrinsics.intact(solid_semantic::intrinsics::Builtin::Timer),
            "F4 no longer declines it (#328): {kept}"
        );
    }
    pairs(&rows);
}

/// #274: the event loop never gets to the timer while the module's code does not end. An
/// endless loop, recursion (a microtask chain, a thenable resolving itself), production's
/// flush re-run by a write its own effect or JSX makes, a listener re-dispatching, a mutation
/// observer feeding itself: silent, each next to the finite twin still reported. The runtime's
/// agreement: `store_writes_timers.rs`' `starved_timers_never_run` (production never ends).
#[test]
fn starving_code_is_silent_274() {
    let signal = "import { createSignal, createEffect, createMemo } from \"solid-js\";\nconst [n, setN] = createSignal(0);\n";
    pairs(&[
        ("while (true) {}", "for (let i = 0; i < 1000; i++) {}"),
        ("for (;;) {}", "for (let i = 0; i <= 1000; i += 1) {}"),
        (
            "do {} while (1);",
            "for (var i = 0; i < 4294967296; ++i) {}",
        ),
        ("while (Date.now() > 0) {}", "for (const k in { a: 1 }) {}"),
        (
            "function spin() { while (true) {} }\nspin();",
            "for (const x of [1, 2]) {}",
        ),
        // Counted loops the rule does not prove end.
        (
            "for (let i = 0; i < 10; i++) { i--; }",
            "for (let i = 0; i < 10; i++) { i + 1; }",
        ),
        (
            "for (let i = 0; i < 1e300; i++) {}",
            "for (let i = 0; i < 1e9; i++) {}",
        ),
        (
            "for (let i = 0; i < n; i++) {}",
            "for (let i = 0; i < 9; i++) {}",
        ),
        (
            "for (let i = 0; i < 9; i += 0.5) {}",
            "for (let i = 0.5; i < 9; i += 1) {}",
        ),
        ("for (const x of list) {}", "for (const x of [list]) {}"),
        (
            "for (const x of [...list]) {}",
            "for (const x of [1, list]) {}",
        ),
        // Recursion, through bindings, members and microtasks.
        (
            "const f = () => queueMicrotask(f);\nf();",
            "const f = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const f = () => Promise.resolve().then(() => f());\nf();",
            "const f = () => Promise.resolve().then(() => {});\nf();",
        ),
        (
            "function fib(k) { return k < 2 ? k : fib(k - 1) + fib(k - 2); }\nfib(9);",
            "function fib(k) { return k < 2 ? k : fib(k - 1) + fib(k - 2); }",
        ),
        (
            "const a = () => b();\nconst b = () => a();\na();",
            "const a = () => b();\nconst b = () => 1;\na();",
        ),
        // Never called (neither has a site but the other's): it never runs.
        (
            "const a = () => b();\nconst b = () => a();\nexport { a };",
            "const a = () => b();\nconst b = () => a();",
        ),
        (
            "const o = { f() { this.f(); } };",
            "const o = { f() { this.g(); } };",
        ),
        (
            "class C { m() { this.m(); } }",
            "class C { m() { this.k(); } }",
        ),
        (
            "const f = function g() { queueMicrotask(g); };",
            "const f = function g() { queueMicrotask(() => {}); };",
        ),
        // Implicit calls: a thenable, an iterator, an accessor or a coercion that calls.
        (
            "const t = { then(resolve) { resolve(this); } };",
            "const t = { them(resolve) { resolve(this); } };",
        ),
        (
            "const it = { next() { return { done: false }; } };",
            "const it = { step() { return { done: false }; } };",
        ),
        (
            "const o = { get x() { return go(); } };",
            "const o = { get x() { return 1; } };",
        ),
        (
            "const o = { toString() { return go(); } };",
            "const o = { toString() { return \"a\"; } };",
        ),
        // Dispatch from a listener, a mutation observer.
        (
            "const el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => el.dispatchEvent(new Event(\"x\"))));",
            "const el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => {}));\nel.dispatchEvent(new Event(\"x\"));",
        ),
        (
            "const el = document.createElement(\"i\");\nnew MutationObserver(() => { el.append(\"x\"); }).observe(el, { childList: true });",
            "const el = document.createElement(\"i\");\nel.append(\"x\");",
        ),
        ("const p = new Proxy({}, {});", "const p = new Map();"),
        (
            "function f() { return arguments.callee; }\nf();",
            "function f() { return arguments.length; }\nf();",
        ),
    ]);
    // Production's flush spins while a write keeps re-running what reads it.
    pairs(&[
        (
            &format!("{signal}createEffect(() => n(), (v) => {{ setN(v + 1); }});"),
            &format!(
                "{signal}const seen = [];\ncreateEffect(() => n(), (v) => {{ seen.push(v); }});\nsetN(1);"
            ),
        ),
        (
            &format!(
                "{signal}export const A = () => <p>{{(queueMicrotask(() => setN(n() + 1)), n())}}</p>;"
            ),
            &format!(
                "{signal}export const A = () => <button onClick={{() => setN(n() + 1)}}>{{n()}}</button>;"
            ),
        ),
        (
            &format!("{signal}export const A = () => <p>{{setN(n() + 1)}}</p>;"),
            &format!("{signal}export const A = () => <p>{{n() + 1}}</p>;"),
        ),
        (
            &format!(
                "{signal}const bump = () => setN(n() + 1);\ncreateEffect(() => n(), () => bump());"
            ),
            &format!("{signal}const bump = () => setN(n() + 1);\nbump();"),
        ),
        (
            &format!(
                "{signal}let el;\nexport const A = () => <button ref={{el}} onClick={{() => setN(n() + 1)}}>x</button>;\ncreateEffect(() => n(), () => el.click());"
            ),
            &format!(
                "{signal}let el;\nexport const A = () => <button ref={{el}} onClick={{() => setN(n() + 1)}}>x</button>;\ncreateEffect(() => n(), () => {{}});"
            ),
        ),
        (
            &format!("{signal}const m = createMemo(() => m() + 1);"),
            &format!("{signal}const m = createMemo(() => n() + 1);"),
        ),
        // A setter held as a value: anything may call it, a computation included.
        (
            &format!("{signal}const api = {{ set: setN }};"),
            &format!("{signal}export {{ setN }};"),
        ),
        (
            &format!("{signal}export const A = () => <Child onClick={{setN}}>{{n()}}</Child>;"),
            &format!("{signal}setN(1);"),
        ),
        // A setter the facts do not bind.
        (
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(() => 0);",
            "import { createSignal } from \"solid-js\";\nconst [n] = createSignal(0);",
        ),
        (
            "import { createSignal, refresh } from \"solid-js\";\nconst [n] = createSignal(0);\nexport const A = () => <p>{refresh(n)}</p>;",
            "import { createSignal, refresh } from \"solid-js\";\nconst [n] = createSignal(0);\nrefresh(n);",
        ),
    ]);
}

/// #274 review B1/B2: an endless microtask chain through a function the graph does not follow
/// by its binding (an array element, a destructured element, a later assignment, a member
/// assignment, a container's `push`/`set`, an argument): fact Starvation's escaped node. Each
/// next to its finite twin (the callback queues a function that ends). The runtime's agreement:
/// `store_writes_timers.rs`' `starved_timers_never_run` (`274 escaped …`).
#[test]
fn escaped_microtask_chains_are_silent_274() {
    pairs(&[
        (
            "const fs = [() => queueMicrotask(fs[0])];\nfs[0]();",
            "const fs = [() => queueMicrotask(() => {})];\nfs[0]();",
        ),
        (
            "const [loop] = [() => queueMicrotask(loop)];\nloop();",
            "const [loop] = [() => queueMicrotask(() => {})];\nloop();",
        ),
        (
            "let f;\nf = () => queueMicrotask(f);\nf();",
            "let f;\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const box = {};\nbox.f = () => queueMicrotask(box.f);\nbox.f();",
            "const box = {};\nbox.f = () => queueMicrotask(() => {});\nbox.f();",
        ),
        (
            "let f = () => {};\nf = () => queueMicrotask(f);\nf();",
            "let f = () => {};\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "function f() {}\nf = () => queueMicrotask(f);\nf();",
            "function f() {}\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const q = [];\nq.push(() => queueMicrotask(q[0]));\nq[0]();",
            "const q = [];\nq.push(() => queueMicrotask(() => {}));\nq[0]();",
        ),
        (
            "const m = new Map();\nm.set(\"k\", () => queueMicrotask(m.get(\"k\")));\nm.get(\"k\")();",
            "const m = new Map();\nm.set(\"k\", () => queueMicrotask(() => {}));\nm.get(\"k\")();",
        ),
        (
            "const k = [];\nconst p = Promise.resolve();\nk[0] = () => p.then(k[0]);\nk[0]();",
            "const k = [];\nconst p = Promise.resolve();\nk[0] = () => p.then(() => {});\nk[0]();",
        ),
        (
            "const g = {};\ng.f = async () => { await 0; return g[\"f\"](); };\ng.f();",
            "const g = {};\ng.f = async () => { await 0; return 1; };\ng.f();",
        ),
        (
            "const o = {};\n[o.f] = [() => queueMicrotask(() => o.f())];\no.f();",
            "const o = {};\n[o.f] = [() => queueMicrotask(() => {})];\no.f();",
        ),
        (
            "const call = (g) => queueMicrotask(() => g.call(null, g));\ncall(call);",
            "const call = (g) => queueMicrotask(() => g.length);\ncall(call);",
        ),
        // B2: self-application through a parameter, all in the module.
        (
            "const f = (g) => queueMicrotask(() => g(g));\nf(f);",
            "const f = (g) => queueMicrotask(() => g);\nf(f);",
        ),
    ]);
    // Synchronous recursion through a stored function overflows the stack and throws: the
    // task ends and the timer runs, so it is not a cycle that starves.
    assert_eq!(
        reported(&format!(
            "{STORE}{TIMER}\nconst fs = [() => {{ fs[0](); }}];\ntry {{ fs[0](); }} catch {{}}\n"
        )),
        ["state.count"]
    );
}

/// #274 review B3: a loop with no loop syntax, a `Set`'s or `Map`'s `forEach` visiting what
/// its callback adds back (`starved_timers_never_run`'s `274 set forEach`).
#[test]
fn live_iteration_that_may_add_is_silent_274() {
    pairs(&[
        (
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); s.add(v); });",
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); });",
        ),
        (
            "const m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); m.set(k, v); });",
            "const m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); });",
        ),
        (
            "const s = new Set([0]);\nArray.from(s, (v) => s.add(v + 1));",
            "const s = new Set([0]);\nArray.from(s);\ns.add(1);",
        ),
        (
            "const s = new Set([0]);\nconst k = \"for\" + \"Each\";\ns[k]((v) => { s.delete(v); s.add(v); });",
            "const s = new Set([0]);\nconst k = \"has\";\ns.add(1);",
        ),
    ]);
}

/// Known gap (#328, review B4, F4's to fix on `facts/f4-computed-keys`): code from a string
/// reached through an `Attr` (`toggleAttribute` then `getAttributeNode(…).value`) cancels the
/// timer (runtime: never ran), and the rule still reports it.
#[test]
#[ignore = "known gap #328: F4 does not yet treat `toggleAttribute`/`Attr.value` as string code"]
fn attr_string_code_cancelling_the_timer_328() {
    silent(&format!(
        "{STORE}{TIMER}\nconst b = document.createElement(\"button\");\ndocument.body.append(b);\nb.toggleAttribute(\"onclick\");\nb.getAttributeNode(\"onclick\").value = [\"for(let i=0;i<1e4;i++)clear\", \"Timeout(i)\"].join(\"\");\nb.click();\n"
    ));
}

/// Each `(silent, twin)`, whole modules after the store: the module with `silent` is silent,
/// with `twin` reported.
#[track_caller]
fn whole_pairs(rows: &[(&str, &str)]) {
    let mut failures = Vec::new();
    for (silenced, twin) in rows {
        let reports = reported(&format!("{STORE}{silenced}\n"));
        if !reports.is_empty() {
            failures.push(format!(
                "reported {reports:?}, silent expected:\n{silenced}"
            ));
        }
        let reports = reported(&format!("{STORE}{twin}\n"));
        if reports != ["state.count"] {
            failures.push(format!("twin of {silenced}:\n{twin}\nreported {reports:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n---\n"));
}

/// A loop that may not end, where the module provably ends otherwise.
const SPIN: &str = "while (Date.now() > 0) {}";

/// #329: only the code that may run between the registration and the timer's task counts
/// (fact Starvation's window): each silent row's code runs there and may never end, its twin's
/// runs only outside it and the write is reported. The runtime's agreement:
/// `store_writes_timers.rs`' `329 …` rows (the twins ignored, the silent ones starved).
#[test]
fn only_the_window_starves_329() {
    // Code proven never to run (the dead-code fact): a loop, recursion, a host loop, a
    // thenable, an iterator, in a function nothing calls.
    pairs(&[
        (
            &format!("function spin() {{ {SPIN} }}\nspin();"),
            &format!("function spin() {{ {SPIN} }}"),
        ),
        (
            "function never() { return new Proxy({}, {}); }\nnever();",
            "function never() { return new Proxy({}, {}); }",
        ),
        (
            "function never() { new MutationObserver(() => {}).observe(document.body, { childList: true }); }\nnever();",
            "function never() { new MutationObserver(() => {}).observe(document.body, { childList: true }); }",
        ),
        (
            "function never() { return { then(resolve) { resolve(this); } }; }\nnever();",
            "function never() { return { then(resolve) { resolve(this); } }; }",
        ),
        (
            "function never() { return { next() { return { done: false }; } }; }\nnever();",
            "function never() { return { next() { return { done: false }; } }; }",
        ),
    ]);
    // A native element's listener for a user's input only: it runs at the user's input (the
    // premise) or where the module dispatches. Another event, a component's prop, a dispatch
    // (a member read: `click`, Solid's delegated `$$click`) keep it in the window.
    pairs(&[
        (
            &format!("export const A = () => <img onLoad={{() => {{ {SPIN} }}}} />;"),
            &format!("export const A = () => <button onClick={{() => {{ {SPIN} }}}}>x</button>;"),
        ),
        (
            &format!("export const A = () => <Child onClick={{() => {{ {SPIN} }}}} />;"),
            &format!("export const A = () => <button onKeyDown={{() => {{ {SPIN} }}}}>x</button>;"),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.click());"
            ),
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.id);"
            ),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.$$click());"
            ),
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} on:click={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.id);"
            ),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el[\"cl\" + \"ick\"]());"
            ),
            "export const A = () => <button onClick={() => Promise.resolve({ then(resolve) { resolve(this); } })}>x</button>;",
        ),
        // Recursion reached only from a listener (a helper whose every run is a site there),
        // a microtask chain too (its callback exists only once the helper ran).
        (
            "const walk = () => { queueMicrotask(() => walk()); };\nlet el;\nexport const A = () => <button ref={el} onClick={() => walk()}>x</button>;\nqueueMicrotask(() => el.click());",
            "const walk = () => { queueMicrotask(() => walk()); };\nexport const A = () => <button onClick={() => walk()}>x</button>;",
        ),
        (
            "const walk = (k) => { if (k > 0) walk(k - 1); };\nwalk(3);",
            "const walk = (k) => { if (k > 0) walk(k - 1); };\nexport const A = () => <button onClick={() => walk(3)}>x</button>;",
        ),
        (
            "new MutationObserver(() => {}).observe(document.body, { childList: true });",
            "export const A = () => <button onClick={() => new MutationObserver(() => {}).observe(document.body, { childList: true })}>x</button>;",
        ),
        // A setter given as a native element's listener: no computation calls it, unless
        // code Solid re-runs dispatches.
        (
            "import { createSignal, createEffect } from \"solid-js\";\nconst [n, setN] = createSignal(0);\nlet el;\nexport const A = () => <button ref={el} onClick={setN}>{n()}</button>;\ncreateEffect(() => n(), () => el.click());",
            "import { createSignal } from \"solid-js\";\nconst [n, setN] = createSignal(0);\nexport const A = () => <button onClick={setN}>{n()}</button>;",
        ),
        // A tuple's setter bound by name (`let`): its reads are the setter's.
        (
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(0);\nconst api = { set: setN };",
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(0);\nsetN(1);",
        ),
    ]);
    // The timers: another timer's callback may run first; the reported timer's own code, and
    // a timer it registers, run after its write.
    whole_pairs(&[
        (
            &format!("setTimeout(() => {{ {SPIN} }}, 0);\n{TIMER}"),
            &format!("setTimeout(() => {{ state.count = 1; {SPIN} }}, 20);"),
        ),
        (
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }}, 0);"
            ),
            &format!(
                "setTimeout(() => {{ state.count = 1; setTimeout(() => {{ {SPIN} }}); }}, 20);"
            ),
        ),
        (
            &format!("{TIMER}\nsetTimeout(() => queueMicrotask(() => {{ {SPIN} }}), 0);"),
            &format!(
                "setTimeout(() => {{ state.count = 1; queueMicrotask(() => {{ {SPIN} }}); }}, 20);"
            ),
        ),
        // A component registering it: its code after the registration, and the user's
        // listeners it renders.
        (
            &format!(
                "export const A = () => {{ {TIMER} for (const x of document.body.children) x.id; return <p />; }};"
            ),
            &format!(
                "export const A = () => {{ {TIMER} return <button onClick={{() => {{ for (const x of document.body.children) x.id; }}}}>x</button>; }};"
            ),
        ),
    ]);
}

/// F1-Q × #329: F1-Q's registrations (nested in an entered callback, a microtask's, a timer's)
/// are vouched on each one's own window (`CheckCx::vouch_event_loop`, `Starvation::starving`),
/// never the module-wide answer: each twin's starving code runs outside the reported timer's
/// window, and each would be silent if the vouch fell back to `Starvation::may_starve`. The
/// runtime's agreement: `store_writes_timers.rs`' `Q329 …` rows.
#[test]
fn each_registration_on_its_own_window_f1q_329() {
    whole_pairs(&[
        // A timer nested in a microtask's callback: the microtask's code after it is in its
        // window; a loop in a function never run is in none.
        (
            &format!(
                "queueMicrotask(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }});"
            ),
            &format!(
                "queueMicrotask(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); }});\nfunction spin() {{ {SPIN} }}"
            ),
        ),
        // A timer nested in a timer's callback: the outer's code after it is in its window
        // (the outer's own label is not the inner's).
        (
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }}, 0);"
            ),
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); }}, 0);\nexport const A = () => <button onClick={{() => {{ {SPIN} }}}}>x</button>;"
            ),
        ),
        // Per callback: a loop in one timer's own code silences the other timer, never its
        // own write before it.
        (
            &format!(
                "setTimeout(() => {{ document.title = \"x\"; {SPIN} }}, 5);\nsetTimeout(() => {{ state.count = 1; }}, 20);"
            ),
            &format!(
                "setTimeout(() => {{ state.count = 1; {SPIN} }}, 5);\nsetTimeout(() => {{ state.flag = false; }}, 20);\nfunction spin() {{ {SPIN} }}"
            ),
        ),
    ]);
}

/// Fact M6, piece P4: a component an insert container of the client build's template renders
/// runs there (the client half of `!isServer ? <C /> : null`), once what the template runs
/// before the insert completes, so a timer it registers runs its callback. Runtime twins:
/// `solid_equiv`'s `inserts`.
#[test]
fn timers_registered_in_an_insert_container() {
    let run = Run {
        dialect: SourceType::tsx(),
        render: RenderConfig {
            build: Ok(Build::Client),
            ..support::dom_render()
        },
        ..Run::default()
    };
    let module = |jsx: &str| {
        format!(
            "// @ts-nocheck\nimport {{ createStore }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst [state] = createStore({{ count: 0 }});\nfunction C() {{ setTimeout(() => {{ state.count = 2; }}); return null; }}\nexport function App() {{ return {jsx}; }}\n"
        )
    };
    assert_eq!(
        run.go(&module(
            "<div title={null.x}>{!isServer ? <C /> : null}</div>"
        )),
        ["state.count"]
    );
    for jsx in [
        "<div>{null.x}{!isServer ? <C /> : null}</div>",
        "<div>{isServer ? <C /> : null}</div>",
    ] {
        assert_eq!(run.go(&module(jsx)), Vec::<String>::new(), "{jsx}");
    }
}

/// Review of ruling HI + OD (`reviews/store-handler-writes`): a child proxy (`state.user`) served
/// by another store's draft opens the proxy's own store (Solid 2.0.4's `draftServe`), so it
/// counts as the proxy nested or handed on unless its value is consumed where it stands; a
/// setter's callback hands a draft value on by assigning an outer binding or throwing it; a
/// store-making primitive under another name, or a namespace's, is read like the plain name.
/// Each silent row's runtime twin lands (`solid_equiv/tests/store_writes_handlers.rs`, the `X`
/// rows).
#[test]
fn listener_guards_child_proxies_and_renamed_primitives() {
    let own = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\n";
    listener_pairs(&[
        (
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther((d) => {{ d.x = state.user; }});"
            ),
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther((d) => {{ d.x = state.count + 1; }});"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther(() => ({{ x: state.user }}));"
            ),
            &format!(
                "{BUTTON}\nconst [other, setOther] = createStore({{ x: null }});\nexport const go = () => setOther(() => ({{ x: `${{state.count}}` }}));"
            ),
        ),
        (
            &format!(
                "{BUTTON}\nlet leak;\nexport const go = () => setState((s) => {{ leak = s.user; }});"
            ),
            &format!(
                "{BUTTON}\nexport const go = () => setState((s) => {{ let mine; mine = s.user; }});"
            ),
        ),
        (
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ throw s.user; }});"),
            &format!("{BUTTON}\nexport const go = () => setState((s) => {{ throw 1; }});"),
        ),
        (
            &format!(
                "{own}import {{ createStore as cs }} from \"solid-js\";\n{BUTTON}\nexport const o = cs({{ n: 0 }});"
            ),
            &format!("{own}{BUTTON}\nexport const o = createStore({{ n: 0 }});"),
        ),
        (
            &format!(
                "{own}import * as S from \"solid-js\";\nimport {{ user }} from \"./helper\";\n{BUTTON}\nexport const o = S.createStore({{ user }});"
            ),
            &format!(
                "{own}import * as S from \"solid-js\";\n{BUTTON}\nexport const o = S.createStore({{ n: 0 }});"
            ),
        ),
        (
            &format!(
                "{own}import * as S from \"solid-js\";\n{BUTTON}\nexport const o = S.createStore((d) => {{}}, {{ n: 0 }});"
            ),
            &format!(
                "{own}import * as S from \"solid-js\";\n{BUTTON}\nexport const o = S.createStore({{ n: 0 }});"
            ),
        ),
        (
            &format!(
                "{own}import {{ createProjection as cp }} from \"solid-js\";\n{BUTTON}\nexport const p = cp((d) => {{}}, {{ n: 0 }});"
            ),
            &format!("{own}{BUTTON}"),
        ),
    ]);
}

/// Second review: another module's open draft (its setter's, serving a child proxy handed to it,
/// or any projection's: Solid's `writeOverride` is global) may fire the listener without touching
/// the module's element. Focus moving elsewhere fires `blur`, `focusout` and `change`, another
/// popover shown fires `beforetoggle`; a node of other code in the element's subtree bubbles its
/// own events to the listener; code of the module that reaches an element may be called back.
/// Each silent row's runtime twin lands (`solid_equiv/tests/store_writes_handlers.rs`, the `Y`
/// rows).
#[test]
fn listener_guards_events_other_code_fires() {
    let write = "() => { state.count = 1; }";
    let blur = format!("export const App = () => <input onBlur={{{write}}} />;");
    let focusout = format!("export const App = () => <div onFocusOut={{{write}}} />;");
    let change = format!("export const App = () => <input onChange={{{write}}} />;");
    let toggle = format!("export const App = () => <div popover onBeforeToggle={{{write}}} />;");
    let invalid = format!("export const App = () => <input required onInvalid={{{write}}} />;");
    let focus = format!("export const App = () => <input onFocus={{{write}}} />;");
    let component = format!(
        "import {{ Child }} from \"./helper\";\nexport const App = () => <div onClick={{{write}}}><Child /></div>;"
    );
    let component_twin = format!(
        "import {{ Child }} from \"./helper\";\nexport const App = () => <><div onClick={{{write}}}><span /></div><Child /></>;"
    );
    let nested = format!(
        "import {{ Child }} from \"./helper\";\nexport const App = () => <div onClick={{{write}}}><p><Child /></p></div>;"
    );
    let node = format!(
        "import {{ node }} from \"./helper\";\nexport const App = () => <div onClick={{{write}}}>{{node()}}</div>;"
    );
    let text = format!(
        "import {{ node }} from \"./helper\";\nexport const App = () => <div onClick={{{write}}}>{{`${{node()}}`}}{{state.count + 1}}{{state.user.name}}</div>;"
    );
    let handed = format!(
        "import {{ sink }} from \"./helper\";\nexport const go = () => sink(state.user);\nexport const App = () => <div onClick={{{write}}}>{{state.user.name}}</div>;"
    );
    let handed_twin = format!(
        "import {{ sink }} from \"./helper\";\nexport const go = () => sink(state.user);\nexport const App = () => <div onClick={{{write}}}>{{\"a\"}}</div>;"
    );
    let reach = format!("{BUTTON}\nlet b;\nexport const Other = () => <i ref={{b}} />;");
    listener_pairs(&[
        (&blur, &focus),
        (&focusout, &focus),
        (&change, &focus),
        (&toggle, &focus),
        (&invalid, &focus),
        (&component, &component_twin),
        (&nested, &component_twin),
        (&node, &text),
        (&handed, &handed_twin),
        (&reach, BUTTON),
    ]);
}

/// Second review: a store-making primitive named by a string or destructured under another name
/// is read like a renamed import (a projection; `X computed-member projection …` lands).
#[test]
fn listener_guards_primitives_named_by_strings() {
    let own = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nimport * as S from \"solid-js\";\n";
    let row = |go: &str| format!("{own}{BUTTON}\nexport const go = () => {go};");
    listener_pairs(&[
        (
            &row("S[\"createProjection\"]((d) => {}, { n: 0 })"),
            &row("S.other((d) => {}, { n: 0 })"),
        ),
        (
            &row("S[`createOptimisticStore`]((d) => {}, { n: 0 })"),
            &row("S.other((d) => {}, { n: 0 })"),
        ),
        (
            &row("{ const { createProjection: cp } = S; return cp((d) => {}, { n: 0 }); }"),
            &row("{ const { other: cp } = S; return cp((d) => {}, { n: 0 }); }"),
        ),
    ]);
}

/// Second review: a listener's write is vouched only where every element and event it listens
/// on holds (`Y one listener …` lands).
#[test]
fn listener_guards_every_use_of_a_listener() {
    listener_pairs(&[
        (
            "const h = () => { state.count = 1; };\nexport const App = () => <input onFocus={h} onBlur={h} />;",
            "const h = () => { state.count = 1; };\nexport const App = () => <input onFocus={h} onInput={h} />;",
        ),
        (
            "import { Child } from \"./helper\";\nconst h = () => { state.count = 1; };\nexport const App = () => <><button onClick={h} /><div onClick={h}><Child /></div></>;",
            "import { Child } from \"./helper\";\nconst h = () => { state.count = 1; };\nexport const App = () => <><button onClick={h} /><div onClick={h}><i /></div><Child /></>;",
        ),
    ]);
}
