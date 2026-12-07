mod support;
use oxc_allocator::Allocator;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Alias, Host, Known, RenderConfig};
use support::scaling::assert_linear;
use support::*;

const RULE: &str = "solid/no-restated-default-options";

const FOR: &str = "import { For } from \"solid-js\";\n";
const SHOW: &str = "import { Show } from \"solid-js\";\n";

/// The rule with `lower_show` as the analysis options carry it and `aliases` as the host knows
/// them.
fn check_host(
    source: &str,
    lower_show: Option<&str>,
    aliases: Known<Vec<Alias>>,
) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = RenderConfig {
        aliases,
        ..dom_render()
    };
    let options = AnalysisOptions {
        built_ins: &built_ins,
        lower_show,
        wrap_conditionals: true,
        memo_wrapper: true,
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(
            solid_check::rule(RULE).unwrap(),
            Severity::Warning,
        )],
    )
}

#[test]
fn restated_defaults() {
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{FOR}let el = <For each={{items()}} keyed={{true}}>{{(item) => <div />}}</For>;"
            )
        ),
        format!("{FOR}let el = <For each={{items()}}>{{(item) => <div />}}</For>;")
    );
    assert_eq!(
        fixed(
            RULE,
            &format!("{FOR}let el = <For each={{items()}} keyed>{{(item) => <div />}}</For>;")
        ),
        format!("{FOR}let el = <For each={{items()}}>{{(item) => <div />}}</For>;")
    );
    // A component's non-sole child: `lowerShow` keeps it a component either way.
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{SHOW}let el = <A><Show when={{user()}} keyed={{false}}><div /></Show><b /></A>;"
            )
        ),
        format!("{SHOW}let el = <A><Show when={{user()}}><div /></Show><b /></A>;")
    );
    // Aliased locally, from `@solidjs/web`, and a namespace member.
    assert_eq!(
        fixed(
            RULE,
            "import { For as List } from \"@solidjs/web\";\nlet el = <List each={items()} keyed={true}>{(item) => <div />}</List>;"
        ),
        "import { For as List } from \"@solidjs/web\";\nlet el = <List each={items()}>{(item) => <div />}</List>;"
    );
    assert_eq!(
        fixed(
            RULE,
            "import * as S from \"solid-js\";\nlet el = <S.For each={items()} keyed>{(item) => <div />}</S.For>;"
        ),
        "import * as S from \"solid-js\";\nlet el = <S.For each={items()}>{(item) => <div />}</S.For>;"
    );
    // The forms TypeScript 7.0.2 accepts on both components whenever they fold to the default.
    for value in [
        "{(true)}",
        "{true as const}",
        "{(true as const)}",
        "{(true) as const}",
        "{!0}",
        "{(!0)}",
        "{!(0)}",
    ] {
        let source = format!(
            "{FOR}let el = <For each={{items()}} keyed={value}>{{(item) => <div />}}</For>;"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    for value in [
        "{(false)}",
        "{false as const}",
        "{(false as const)}",
        "{!1}",
        "{!(1)}",
    ] {
        let source = format!(
            "{SHOW}let el = <A><Show when={{user()}} keyed={value}><div /></Show><b /></A>;"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    let diagnostics = check(
        RULE,
        &format!("{SHOW}let el = <A><Show when={{a}} keyed={{false}} /><b /></A>;"),
    );
    assert_eq!(
        diagnostics[0].message,
        "Passing `keyed={false}` restates the default for `<Show>`; omit it."
    );
}

/// C9 (#77 item 4): a chain of `const` aliases read where each holds its value is the
/// primitive; a `let` alias, an alias read from a hoisted function, or any spread argument (the
/// options are found by their index as written) stays silent.
#[test]
fn through_const_aliases() {
    assert_eq!(
        fixed(
            RULE,
            "import { createMemo } from \"solid-js\";\nconst memo = createMemo;\nconst derive = (memo);\nexport const a = derive(() => 1, { lazy: false });"
        ),
        "import { createMemo } from \"solid-js\";\nconst memo = createMemo;\nconst derive = (memo);\nexport const a = derive(() => 1);"
    );
    for source in [
        "import { createMemo } from \"solid-js\";\nlet memo = createMemo;\nexport const a = memo(() => 1, { lazy: false });",
        "import { createMemo } from \"solid-js\";\nconst memo = createMemo;\nexport function f() { return memo(() => 1, { lazy: false }); }",
        "import { createMemo } from \"solid-js\";\nexport const a = createMemo(...[() => 1], { lazy: false });",
        "import { createMemo } from \"solid-js\";\nexport const a = createMemo(() => 1, { lazy: false }, ...[]);",
        "import { createEffect } from \"solid-js\";\ncreateEffect(...[() => 1, () => 2], { defer: false }, ...[]);",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn not_reported() {
    for source in [
        // Not the default.
        format!("{FOR}let el = <For each={{items()}} keyed={{false}}>{{(item) => <div />}}</For>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed>{{(u) => <div />}}</Show><b /></A>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed={{true}}><div /></Show><b /></A>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed={{!0}}><div /></Show><b /></A>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{rowKey}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{(item) => item.id}}>{{(item) => <div />}}</For>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed=\"false\"><div /></Show><b /></A>;"),
        // A read or a call: removing it could remove an effect or a throw.
        format!("{FOR}const K = true;\nlet el = <For each={{items()}} keyed={{K}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{(f(), true)}}>{{(item) => <div />}}</For>;"),
        // Comparisons, conditionals and templates: `boolean` to TypeScript, already its TS2769.
        format!("{FOR}let el = <For each={{items()}} keyed={{1 > 0}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{0 === 0}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{!(0 > 1)}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{typeof 1 === \"number\"}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{1 ? true : false}}>{{(item) => <div />}}</For>;"),
        format!("{FOR}let el = <For each={{items()}} keyed={{`a` === \"a\"}}>{{(item) => <div />}}</For>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed={{1 < 0}}><div /></Show><b /></A>;"),
        format!("{SHOW}let el = <A><Show when={{user()}} keyed={{0 ? true : false}}><div /></Show><b /></A>;"),
        // `undefined` is the default too, but not a boolean.
        format!("{FOR}let el = <For each={{items()}} keyed={{undefined}}>{{(item) => <div />}}</For>;"),
        // No `keyed`.
        format!("{FOR}let el = <For each={{items()}}>{{(item) => <div />}}</For>;"),
        // Not Solid's.
        "let el = <Grid keyed={true} />;".to_owned(),
        "import { For } from \"another-library\";\nlet el = <For each={items()} keyed={true}>{(item) => <div />}</For>;".to_owned(),
        "import { Show } from \"./show\";\nlet el = <A><Show when={user()} keyed={false}><div /></Show><b /></A>;".to_owned(),
        "const For = (props) => <div>{props.children}</div>;\nlet el = <For each={items()} keyed={true}>{(item) => <div />}</For>;".to_owned(),
        "function f(Show) { return <A><Show when={a} keyed={false} /><b /></A>; }".to_owned(),
        "import * as S from \"solid-js\";\nlet el = <S.Switch keyed={false} />;".to_owned(),
        "import { Switch } from \"solid-js\";\nlet el = <Switch keyed={false} />;".to_owned(),
        "import type { For } from \"solid-js\";\nlet el = <For each={items()} keyed>{(item) => <div />}</For>;".to_owned(),
        // A spread before or after: the props merge is the runtime's.
        format!("{SHOW}let el = <A><Show {{...p}} keyed={{false}} when={{a}} /><b /></A>;"),
        format!("{FOR}let el = <For each={{[1]}} keyed {{...opts}}>{{(item) => <b>{{item}}</b>}}</For>;"),
        // Written twice (TypeScript's TS17001).
        format!("{SHOW}let el = <A><Show keyed keyed={{false}} when={{a}} /><b /></A>;"),
        format!("{FOR}let el = <For keyed keyed={{true}} each={{a}} />;"),
        // Server-only code.
        format!("{SHOW}async function f() {{ 'use server'; return <A><Show when={{a}} keyed={{false}} /><b /></A>; }}"),
    ] {
        assert_none(RULE, &source);
    }
}

/// sol-pr28 (round 3) 1: a value TypeScript rejects, or flags inside, is TypeScript's. Each of
/// these folds to the default, and TypeScript 7.0.2 reports it (TS2769 on `keyed`, or TS1360,
/// TS2304, TS2869, TS2871-TS2873 on an operand or type), or the form is not one it was checked
/// to accept on both components.
#[test]
fn typescript_overlap_is_silent() {
    for value in [
        "{true as boolean}",
        "{true as unknown}",
        "{true as unknown as number}",
        "{(true as boolean)!}",
        "{true!}",
        "{false || (true as boolean)}",
        "{true satisfies false}",
        "{true satisfies Missing}",
        "{true satisfies boolean}",
        "{!null}",
        "{!\"\"}",
        "{!void 0}",
        "{!!1}",
        "{!!\"a\"}",
        "{null ?? true}",
        "{false ?? true}",
        "{true || false}",
        "{true && true}",
        "{\"x\" && true}",
        "{!0x0}",
        "{!0.0}",
        "{-1 < 0}",
    ] {
        assert_none(
            RULE,
            &format!(
                "{FOR}let el = <For each={{items()}} keyed={value}>{{(item) => <div />}}</For>;"
            ),
        );
    }
    for value in [
        "{false as boolean}",
        "{false as unknown}",
        "{(false as boolean)!}",
        "{false satisfies boolean}",
        "{null ?? false}",
        "{!true}",
        "{!!0}",
        "{false && true}",
        "{!1.0}",
    ] {
        assert_none(
            RULE,
            &format!(
                "{SHOW}let el = <A><Show when={{user()}} keyed={value}><div /></Show><b /></A>;"
            ),
        );
    }
}

/// sol-pr28 (round 3) 2: a module that spells `__proto__` as a prop may write
/// `Object.prototype` (F4's `Builtin::ObjectProto`), and the rule stays silent there. (Since #55 a `__proto__`
/// prop is an own prop, `["__proto__"]: value`, not the props object's prototype.)
#[test]
fn explicit_proto_is_silent() {
    for source in [
        format!(
            "{SHOW}let el = <A><Show when={{true}} __proto__={{{{ keyed: true }}}} keyed={{false}}>{{function (v) {{ return <b />; }}}}</Show><b /></A>;"
        ),
        format!(
            "{SHOW}let el = <A><Show when={{true}} keyed={{false}} __proto__={{{{ keyed: true }}}}><div /></Show><b /></A>;"
        ),
        format!(
            "{FOR}let el = <For each={{[1]}} __proto__={{{{ keyed: false }}}} keyed>{{(item) => <b>{{item}}</b>}}</For>;"
        ),
        format!(
            "{FOR}let el = <For each={{[1]}} keyed={{true}} __proto__={{p}}>{{(item) => <b>{{item}}</b>}}</For>;"
        ),
    ] {
        assert_none(RULE, &source);
    }
}

/// rev2-pr28 B3, sol-pr28 (round 3) 3: a comment inside the attribute would be deleted with it,
/// and the build reads file pragmas from any comment (`@jsxImportSource` under
/// `requireImportSource`, `@refresh skip`).
#[test]
fn comment_inside_the_attribute_refuses_or_keeps_the_fix() {
    // rev2-facts-pr28 B3, sol-facts-pr28 #3: a comment that means something (a file pragma the
    // build reads wherever it is) would go with the attribute: reported, no fix.
    for value in [
        "{/* @jsxImportSource @solidjs/web */ true}",
        "{/* @refresh skip */ true}",
        "{/* @refresh reload */ true}",
        "{/* @__PURE__ */ true}",
        "{/* @ts-ignore */ true}",
    ] {
        let source = format!(
            "{FOR}let el = <For each={{items()}} keyed={value}>{{(item) => <div />}}</For>;"
        );
        let found = check(RULE, &source);
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].suggestions.is_empty(), "{source}: {found:#?}");
    }
    let found = check(
        RULE,
        &format!(
            "{SHOW}let el = <A><Show when={{user()}} keyed={{/* @refresh skip */ false}}><div /></Show><b /></A>;"
        ),
    );
    assert_eq!(found.len(), 1);
    assert!(found[0].suggestions.is_empty());
    // A plain comment is part of the attribute's text: it goes with it.
    for value in [
        "{/* c */ true}",
        "{true /* c */}",
        "{// c\n true}",
        "{(/* c */ true)}",
        "{!/* c */0}",
    ] {
        assert_eq!(
            fixed(
                RULE,
                &format!(
                    "{FOR}let el = <For each={{items()}} keyed={value}>{{(item) => <div />}}</For>;"
                )
            ),
            format!("{FOR}let el = <For each={{items()}}>{{(item) => <div />}}</For>;"),
            "{value}"
        );
    }
    // Around the attribute, a plain comment stays where it is.
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{FOR}let el = <For each={{items()}} /* note */ keyed={{true}} /* after */>{{(item) => <div />}}</For>;"
            )
        ),
        format!(
            "{FOR}let el = <For each={{items()}} /* note */ /* after */>{{(item) => <div />}}</For>;"
        )
    );
    // One that applies to the next node (the comments fact's `applies_to_next`: `@refresh`,
    // `@__PURE__`, `@ts-ignore`, ...) would then apply to what follows: no fix.
    let found = check(
        RULE,
        &format!(
            "{FOR}let el = <For each={{items()}} /* @refresh skip */ keyed={{true}}>{{(item) => <div />}}</For>;"
        ),
    );
    assert_eq!(found.len(), 1);
    assert!(found[0].suggestions.is_empty());
}

/// gate-pr28: the compiler imports an unbound built-in from the configured `moduleName`, whose
/// `For` may read `keyed` as it likes; the check's facts do not carry that module.
#[test]
fn unbound_built_in_is_not_reported() {
    assert_none(
        RULE,
        "let el = <For each={[1]} keyed>{item => <b>{item}</b>}</For>;",
    );
    assert_none(
        RULE,
        "let el = <A><Show when={a} keyed={false} /><b /></A>;",
    );
    let diagnostics = check_host(
        "let el = <For each={[1]} keyed>{item => <b>{item}</b>}</For>;",
        Some("test-renderer"),
        Known::Unknown,
    );
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
}

/// sol-pr28 P1: `Match` returns its props, so `keyed`'s presence is observable.
#[test]
fn match_is_not_reported() {
    for source in [
        "import { Match } from \"solid-js\";\nlet el = <Inspect><Match when={true} keyed={false}><b>case</b></Match></Inspect>;",
        "import { Match, Switch } from \"solid-js\";\nlet el = <Switch><Match when={a()} keyed={false}><b /></Match></Switch>;",
    ] {
        assert_none(RULE, source);
    }
}

/// sol-pr28 P1: without `keyed`, `lowerShow` rewrites these into ternaries (an escaped accessor
/// stops throwing once stale; hydration keys move): the verdict changes, so no report, whatever
/// the build's `lowerShow` (its default is `!dev`).
#[test]
fn show_not_reported_where_removal_lets_it_lower() {
    for body in [
        "<div><Show when={a()} keyed={false}><b /></Show></div>",
        "<A><Show when={a()} keyed={false}><b /></Show></A>",
        "<><Show when={a()} keyed={false}><b /></Show></>",
        "<Show when={a()} keyed={false} fallback={<i />}><b /></Show>",
        // codeimage's two: a child of a `<div>` with JSX children.
        "<div><span /><Show when={a()} keyed={false}><b /></Show></div>",
    ] {
        let source = format!("{SHOW}let el = {body};");
        assert_none(RULE, &source);
        for lower_show in [Some("@solidjs/web"), Some("solid-js")] {
            let diagnostics = check_host(&source, lower_show, Known::Unknown);
            assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
        }
    }
    // The review's case: an accessor escaping through a component prop.
    let source = "import { createSignal, Show } from \"solid-js\";\nconst [when, setWhen] = createSignal(true);\nexport const App = () =>\n  <Show when={when()} keyed={false}>{value => <Expose read={value} />}</Show>;";
    assert_none(RULE, source);
    assert!(check_host(source, Some("@solidjs/web"), Known::Unknown).is_empty());
    // The same when lowered from a custom runtime the options name.
    let source = "import { Show } from \"my-runtime\";\nimport { Show as S } from \"solid-js\";\nlet el = <Show when={a()}><A><S when={b()} keyed={false}><b /></S><i /></A></Show>;";
    assert!(check_host(source, Some("my-runtime"), Known::Unknown).len() == 1);
}

#[test]
fn show_reported_where_it_never_lowers() {
    for body in [
        // A component's non-sole child.
        "<A><Show when={a()} keyed={false}><b /></Show><i /></A>",
        // Inside an expression container, or an attribute.
        "<div>{c() && <Show when={a()} keyed={false}><b /></Show>}</div>",
        "<A x={<Show when={a()} keyed={false}><b /></Show>} />",
        // A function child the lowering keeps.
        "<div><Show when={a()} keyed={false}>{function (v) { return <b />; }}</Show></div>",
        // Another attribute keeps it a component.
        "<div><Show when={a()} keyed={false} data-x=\"1\"><b /></Show></div>",
    ] {
        let source = format!("{SHOW}let el = {body};");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
        assert_eq!(
            check_host(&source, Some("@solidjs/web"), Known::Unknown).len(),
            1
        );
    }
    // A namespace member: the lowering reads identifier tags only.
    let source = "import * as S from \"solid-js\";\nlet el = <div><S.Show when={a()} keyed={false}><b /></S.Show></div>;";
    assert_eq!(check(RULE, source).len(), 1);
}

/// Without the configured runtime module, a `Show` or a primitive imported from another module
/// may be that module's, which `lowerShow` reads: the verdict is unknown, so no report.
#[test]
fn unknown_runtime_module_is_silent() {
    let source = "import { Show as Outer } from \"my-runtime\";\nimport { Show } from \"solid-js\";\nlet el = <Outer when={x()}><A><Show when={a()} keyed={false}><b /></Show><i /></A></Outer>;";
    assert_none(RULE, source);
    let source = "import { createSignal } from \"my-runtime\";\nimport { Show } from \"solid-js\";\nlet el = <A><Show when={a()} keyed={false}><b /></Show><i /></A>;";
    assert_none(RULE, source);
    // `For` does not ask the lowering.
    let source = "import { Show as Outer } from \"my-runtime\";\nimport { For } from \"solid-js\";\nlet el = <For each={a()} keyed>{x => <b />}</For>;";
    assert_eq!(check(RULE, source).len(), 1);
}

/// sol-pr28 P2: only `solid-js` and `@solidjs/web`, as the host proves them.
#[test]
fn only_solid_js_and_solidjs_web() {
    for module in [
        "@solidjs/signals",
        "solid-js/web",
        "solid-js/store",
        "solid-js/dist/solid.js",
    ] {
        assert_none(
            RULE,
            &format!(
                "import {{ For }} from \"{module}\";\nlet el = <For each={{a()}} keyed>{{x => <b />}}</For>;"
            ),
        );
    }
    let source = format!("{FOR}let el = <For each={{a()}} keyed>{{x => <b />}}</For>;");
    // An alias the host knows that may apply to Solid: not proven.
    for aliases in [
        vec![text("solid-js", "./shim")],
        vec![regex("solid")],
        vec![text("./", "/src/")],
        vec![Alias::Opaque],
    ] {
        assert!(check_host(&source, None, Known::Known(aliases)).is_empty());
    }
    // One that does not.
    let aliases = vec![text("~", "/src")];
    assert_eq!(check_host(&source, None, Known::Known(aliases)).len(), 1);
    // #86: a plugin's hook the host's resolver showed keeps Solid's packages in place.
    let aliases = vec![text("~", "/src"), Alias::OpaqueSolidAsk];
    assert_eq!(check_host(&source, None, Known::Known(aliases)).len(), 1);
}

fn text(find: &str, replacement: &str) -> Alias {
    Alias::Text {
        find: find.to_owned(),
        replacement: replacement.to_owned(),
    }
}

fn regex(source: &str) -> Alias {
    Alias::Regex {
        source: source.to_owned(),
        flags: String::new(),
    }
}

/// The aliases every Vite config holds (Vite 8.3.5's `resolveConfig`: `/^\/?@vite\/env/` and
/// `/^\/?@vite\/client/`), as the plugin forwards them.
fn vite() -> Vec<Alias> {
    vec![regex(r"^\/?@vite\/env"), regex(r"^\/?@vite\/client")]
}

/// gate-pr28: the edit keeps adjacent tokens apart.
#[test]
fn edit_keeps_tokens_apart() {
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{FOR}let el = <For keyed={{true}}each={{[1]}}>{{item => <b>{{item}}</b>}}</For>;"
            )
        ),
        format!("{FOR}let el = <For each={{[1]}}>{{item => <b>{{item}}</b>}}</For>;")
    );
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{FOR}let el = <For fallback keyed={{true}}each={{[1]}}>{{item => <b>{{item}}</b>}}</For>;"
            )
        ),
        format!("{FOR}let el = <For fallback each={{[1]}}>{{item => <b>{{item}}</b>}}</For>;")
    );
    assert_eq!(
        fixed(
            RULE,
            &format!("{SHOW}let el = <A><Show keyed={{false}}when={{a()}}><b /></Show><i /></A>;")
        ),
        format!("{SHOW}let el = <A><Show when={{a()}}><b /></Show><i /></A>;")
    );
    assert_eq!(
        fixed(
            RULE,
            &format!("{FOR}let el = <For\n  each={{a()}}\n  keyed\n>{{x => <b />}}</For>;")
        ),
        format!("{FOR}let el = <For\n  each={{a()}}\n>{{x => <b />}}</For>;")
    );
    assert_eq!(
        fixed(RULE, &format!("{FOR}let el = <For each={{a()}} keyed/>;")),
        format!("{FOR}let el = <For each={{a()}}/>;")
    );
}

/// rev-facts-pr28 B1: a line comment right before `keyed` keeps its line break, so the tag's
/// `>` or `/>` stays out of it (Prettier's `bracketSameLine`); every fixed source re-parses
/// (`fixed`).
#[test]
fn edit_keeps_line_comments_closed() {
    // The comments fact's removal (`fix::remove_attribute`): no line break that ends a `//`
    // comment is deleted, so `>` and `/>` stay out of it; every comment stays.
    for (body, expected) in [
        (
            "<For\n  each={a()}\n  // keep identity\n  keyed>\n  {x => <b />}\n</For>",
            "<For\n  each={a()}\n  // keep identity\n  >\n  {x => <b />}\n</For>",
        ),
        (
            "<For each={a()} // c\n keyed>{x => <b />}</For>",
            "<For each={a()} // c\n >{x => <b />}</For>",
        ),
        (
            "<For each={a()} // c\r\n keyed>{x => <b />}</For>",
            "<For each={a()} // c\r\n >{x => <b />}</For>",
        ),
        (
            "<For each={a()} // c\r keyed>{x => <b />}</For>",
            "<For each={a()} // c\r >{x => <b />}</For>",
        ),
        (
            "<For each={a()} // c\u{2028} keyed>{x => <b />}</For>",
            "<For each={a()} // c\u{2028} >{x => <b />}</For>",
        ),
        (
            "<For each={a()} // c\u{2029} keyed>{x => <b />}</For>",
            "<For each={a()} // c\u{2029} >{x => <b />}</For>",
        ),
        (
            "<For each={a()} // c   \n\t keyed />",
            "<For each={a()} // c   \n\t />",
        ),
        (
            "<For each={a()} // c\n keyed/>",
            "<For each={a()} // c\n />",
        ),
        (
            "<For each={a()} // c\n\n  keyed={true}>{x => <b />}</For>",
            "<For each={a()} // c\n\n  >{x => <b />}</For>",
        ),
        // A line comment before a block comment before `keyed`.
        (
            "<For each={a()} // c\n /* d */ keyed>{x => <b />}</For>",
            "<For each={a()} // c\n /* d */ >{x => <b />}</For>",
        ),
        (
            "<For each={a()} /* c */\n keyed>{x => <b />}</For>",
            "<For each={a()} /* c */\n >{x => <b />}</For>",
        ),
        (
            "<For each={a()}\n  /* c */\n  keyed\n/>",
            "<For each={a()}\n  /* c */\n/>",
        ),
        // A line comment after `keyed`, and a JSX comment child.
        (
            "<For\n  each={a()}\n  keyed // c\n>{x => <b />}</For>",
            "<For\n  each={a()}\n  // c\n>{x => <b />}</For>",
        ),
        (
            "<For each={a()} keyed>{/* c */}{x => <b />}</For>",
            "<For each={a()}>{/* c */}{x => <b />}</For>",
        ),
    ] {
        let source = format!("{FOR}let el = {body};");
        let fixed = fixed(RULE, &source);
        assert_eq!(fixed, format!("{FOR}let el = {expected};"), "{body:?}");
        // The fixed source parses, and the rule has nothing left to say.
        let allocator = Allocator::default();
        assert!(
            solid_syntax::parse_source(&allocator, &fixed, SourceType::tsx()).is_ok(),
            "{fixed:?}"
        );
        assert_none(RULE, &fixed);
    }
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{SHOW}let el = <A><Show when={{a()}} // c\n keyed={{false}}><b /></Show><i /></A>;"
            )
        ),
        format!("{SHOW}let el = <A><Show when={{a()}} // c\n ><b /></Show><i /></A>;")
    );
}

/// gate-pr28: one lowering analysis per module, however many `<Show>`s (an analysis per
/// `<Show>` was quadratic: ~370 ms optimized at 3,200). Counted work (`solid_kernel::work`),
/// never timed.
#[test]
fn many_shows_in_one_module() {
    fn shows(count: usize) -> String {
        let mut source = String::from(SHOW);
        source.push_str("export const all = [\n");
        for _ in 0..count {
            source.push_str(
                "  <Show when={ready()} keyed={false}>{function () { return <b />; }}</Show>,\n",
            );
        }
        source.push_str("];\n");
        source
    }
    assert_linear(
        "one lowering analysis, many <Show>s",
        400,
        shows,
        |source| {
            let diagnostics = check(RULE, source);
            assert_eq!(diagnostics.len(), source.matches("<Show").count());
        },
    );
}

/// sol-pr28 (round 3) 4: with no lowering facts from the host, the rule asks
/// `ShowFacts::as_if_lowered`, which decided each `<Show>` callback by walking its subtree:
/// callbacks nested in callbacks were walked once per enclosing one (quadratic in depth: 238 ms
/// at depth 2,400). The analysis walks each callback once; its counted work
/// (`solid_kernel::work`) grows linearly in depth and in breadth.
#[test]
fn show_analysis_scales_linearly() {
    fn nested(depth: usize) -> String {
        let mut source = format!(
            "{SHOW}import {{ createSignal }} from \"solid-js\";\nconst [read] = createSignal(1);\nexport const App = () => "
        );
        for _ in 0..depth {
            source.push_str("<div><Show when={read()}>{v => ");
        }
        source.push_str(
            "<div><Show when={read()} keyed={false}>{function (x) { return <b />; }}</Show></div>",
        );
        for _ in 0..depth {
            source.push_str("}</Show></div>");
        }
        source.push_str(";\n");
        source
    }
    fn flat(count: usize) -> String {
        let mut source = format!(
            "{SHOW}import {{ createSignal }} from \"solid-js\";\nconst [read] = createSignal(1);\nexport const all = [\n"
        );
        for _ in 0..count {
            source.push_str("  <div><Show when={read()}>{v => <b>{v()}</b>}</Show></div>,\n");
        }
        source.push_str("];\n");
        source
    }
    /// A module parsed and analyzed outside the count (its allocator leaked for the test).
    struct Analyzed {
        module: solid_syntax::Module<'static>,
        facts: solid_semantic::Facts,
        built_ins: Vec<String>,
        callbacks: usize,
    }
    fn analyzed(source: String, callbacks: usize) -> Analyzed {
        let allocator: &'static Allocator = Box::leak(Box::default());
        let source: &'static str = Box::leak(source.into_boxed_str());
        let module = solid_syntax::parse_source(allocator, source, SourceType::tsx()).unwrap();
        let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
        let options = AnalysisOptions {
            built_ins: &built_ins,
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        Analyzed {
            module,
            facts,
            built_ins,
            callbacks,
        }
    }
    // Deep JSX needs a deep stack (the parser's and the walks' recursion).
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            for (shape, make) in [
                ("nested", nested as fn(usize) -> String),
                ("flat", flat as fn(usize) -> String),
            ] {
                assert_linear(
                    &format!("ShowFacts::as_if_lowered, {shape}"),
                    400,
                    |n| analyzed(make(n), n),
                    |input| {
                        let show = solid_semantic::ShowFacts::as_if_lowered(
                            &input.module,
                            &input.facts.scoping,
                            "solid-js",
                            &input.built_ins,
                            "@static",
                        );
                        // Every callback lowers: the walk decided each one.
                        assert_eq!(show.len(), input.callbacks, "{shape}");
                    },
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

const MEMO: &str = "import { createMemo } from \"solid-js\";\n";
const EFFECTS: &str = "import { createEffect, createRenderEffect } from \"solid-js\";\n";
const SIGNALS: &str = "import { createSignal, createOptimistic } from \"solid-js\";\n";

/// Solid 2.0.4's option defaults (`solid_semantic::defaults`), each restated, with the fix.
#[test]
fn restated_options() {
    for (source, expected) in [
        // The only option: the whole options argument goes.
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ lazy: false }});"),
            format!("{MEMO}const m = createMemo(() => a());"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ sync: false }},);"),
            format!("{MEMO}const m = createMemo(() => a(),);"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ transparent: !1 }});"),
            format!("{MEMO}const m = createMemo(() => a());"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ \"lazy\": (false as const) }});"),
            format!("{MEMO}const m = createMemo(() => a());"),
        ),
        // Beside another option: the property and its comma.
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ lazy: false, name: \"m\" }});"),
            format!("{MEMO}const m = createMemo(() => a(), {{ name: \"m\" }});"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{ name: \"m\", lazy: false }});"),
            format!("{MEMO}const m = createMemo(() => a(), {{ name: \"m\" }});"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{\n  name: \"m\",\n  lazy: false,\n}});"),
            format!("{MEMO}const m = createMemo(() => a(), {{\n  name: \"m\",\n}});"),
        ),
        (
            format!("{MEMO}const m = createMemo(() => a(), {{\n  lazy: false,\n  name: \"m\",\n}});"),
            format!("{MEMO}const m = createMemo(() => a(), {{\n  name: \"m\",\n}});"),
        ),
        // A comment after the comma before it stays (it may end the line before): the comma
        // stays with it.
        (
            format!("{MEMO}const m = createMemo(() => a(), {{\n  name: \"m\", // why\n  lazy: false\n}});"),
            format!("{MEMO}const m = createMemo(() => a(), {{\n  name: \"m\", // why\n}});"),
        ),
        (
            format!("{EFFECTS}createEffect(() => a(), (v) => log(v), {{ defer: false }});"),
            format!("{EFFECTS}createEffect(() => a(), (v) => log(v));"),
        ),
        (
            format!("{EFFECTS}createEffect(() => a(), (v) => log(v), {{ name: \"e\", schedule: false }});"),
            format!("{EFFECTS}createEffect(() => a(), (v) => log(v), {{ name: \"e\" }});"),
        ),
        (
            format!("{EFFECTS}createRenderEffect(() => a(), (v) => log(v), {{ sync: false }});"),
            format!("{EFFECTS}createRenderEffect(() => a(), (v) => log(v));"),
        ),
        (
            format!("{EFFECTS}createRenderEffect(() => a(), (v) => log(v), {{ transparent: false }});"),
            format!("{EFFECTS}createRenderEffect(() => a(), (v) => log(v));"),
        ),
        (
            format!("{SIGNALS}const [a, setA] = createSignal(0, {{ ownedWrite: false }});"),
            format!("{SIGNALS}const [a, setA] = createSignal(0);"),
        ),
        (
            format!("{SIGNALS}const [a, setA] = createSignal(() => 1, {{ ownedWrite: false }});"),
            format!("{SIGNALS}const [a, setA] = createSignal(() => 1);"),
        ),
        (
            format!("{SIGNALS}const [a, setA] = createOptimistic(0, {{ ownedWrite: false }});"),
            format!("{SIGNALS}const [a, setA] = createOptimistic(0);"),
        ),
        (
            "import { mapArray } from \"@solidjs/signals\";\nconst rows = mapArray(list, (x) => x, { keyed: true });".to_owned(),
            "import { mapArray } from \"@solidjs/signals\";\nconst rows = mapArray(list, (x) => x);".to_owned(),
        ),
        (
            "import * as S from \"solid-js\";\nconst m = S.createMemo(() => a(), { lazy: false });".to_owned(),
            "import * as S from \"solid-js\";\nconst m = S.createMemo(() => a());".to_owned(),
        ),
        (
            "import { createMemo as memo } from \"solid-js\";\nconst m = memo(() => a(), { lazy: false });".to_owned(),
            "import { createMemo as memo } from \"solid-js\";\nconst m = memo(() => a());".to_owned(),
        ),
    ] {
        assert_eq!(fixed(RULE, &source), expected, "{source}");
    }
    let found = check(
        RULE,
        &format!("{MEMO}const m = createMemo(() => a(), {{ lazy: false }});"),
    );
    assert_eq!(
        found[0].message,
        "Passing `lazy: false` restates the default for `createMemo`; omit it."
    );
    // Two in one object: two reports; `--fix` applies the first, the second on the next pass.
    let found = check(
        RULE,
        &format!("{MEMO}const m = createMemo(() => a(), {{ lazy: false, sync: false }});"),
    );
    assert_eq!(found.len(), 2);
}

#[test]
fn options_not_reported() {
    for source in [
        // Not the default, or no default listed.
        format!("{MEMO}createMemo(() => a(), {{ lazy: true }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: lazy }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: 0 }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: undefined }});"),
        format!("{MEMO}createMemo(() => a(), {{ equals: undefined }});"),
        // Read by presence: `loadingValue: undefined` is a first value.
        format!("{MEMO}createMemo(() => a(), {{ loadingValue: undefined }});"),
        format!("{MEMO}createMemo(() => a(), {{ keyed: true }});"),
        format!("{MEMO}createMemo(() => a(), {{ ownedWrite: false }});"),
        format!("{SIGNALS}createSignal(0, {{ lazy: false }});"),
        format!("{SIGNALS}createSignal(0, {{ ownedWrite: true }});"),
        "import { mapArray } from \"solid-js\";\nmapArray(list, (x) => x, { keyed: false });".to_owned(),
        // Forms TypeScript reports, or widens.
        format!("{MEMO}createMemo(() => a(), {{ lazy: false as boolean }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: !true }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: 1 > 2 }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: false satisfies boolean }});"),
        // Someone else may supply it.
        format!("{MEMO}createMemo(() => a(), {{ ...base, lazy: false }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: false, ...base }});"),
        format!("{MEMO}createMemo(() => a(), {{ __proto__: base, lazy: false }});"),
        format!("{MEMO}createMemo(() => a(), {{ lazy: false, lazy: false }});"),
        format!("{MEMO}createMemo(() => a(), {{ [key]: true, lazy: false }});"),
        format!("{MEMO}createMemo(() => a(), {{ get lazy() {{ return false; }} }});"),
        format!("{MEMO}const lazy = false;\ncreateMemo(() => a(), {{ lazy }});"),
        // Through a name, at another index, after a spread argument.
        format!("{MEMO}const o = {{ lazy: false }};\ncreateMemo(() => a(), o);"),
        format!("{MEMO}createMemo({{ lazy: false }});"),
        format!("{MEMO}createMemo(...args, {{ lazy: false }});"),
        format!("{MEMO}createMemo(() => a(), ({{ lazy: false }}) as any);"),
        // Not Solid's: a local, another module, a `let` alias of the import (a `const` one is:
        // `through_const_aliases`), an untyped namespace.
        "function createMemo(f: any, o: any) {}\ncreateMemo(() => 1, { lazy: false });".to_owned(),
        "import { createMemo } from \"other\";\ncreateMemo(() => 1, { lazy: false });".to_owned(),
        format!("{MEMO}let memo = createMemo;\nmemo(() => a(), {{ lazy: false }});"),
        "import { createMemo } from \"solid-js/web\";\ncreateMemo(() => 1, { lazy: false });".to_owned(),
        // Not listed: their options have no default a value restates here.
        "import { createTrackedEffect } from \"solid-js\";\ncreateTrackedEffect(() => {}, { defer: false });".to_owned(),
        "import { createStore } from \"solid-js\";\ncreateStore({}, { shallow: false });".to_owned(),
    ] {
        assert_none(RULE, &source);
    }
}

/// sol-pr28-r2 P1 (aliases): one view of the host. An alias that may apply to a Solid
/// specifier unproves every primitive and component; an ordinary Vite config, whose regular
/// expressions are Vite's own, does not.
#[test]
fn options_under_aliases() {
    let memo = format!("{MEMO}createMemo(() => a(), {{ lazy: false }});");
    let list = format!("{FOR}let el = <For each={{a()}} keyed>{{x => <b />}}</For>;");
    for source in [&memo, &list] {
        let reports = |aliases: Vec<Alias>| check_host(source, None, Known::Known(aliases)).len();
        assert_eq!(check_host(source, None, Known::Unknown).len(), 1);
        // Reported: no alias, Vite's own, the usual project aliases beside them.
        assert_eq!(reports(Vec::new()), 1);
        assert_eq!(reports(vite()), 1);
        let mut project = vite();
        project.extend([
            text("~", "/src"),
            text("@", "/src"),
            text("react", "preact/compat"),
            regex(r"^@\/"),
            regex(r"^~\/(.*)$"),
            regex(r"^#components\/"),
        ]);
        assert_eq!(reports(project), 1);
        // Silent: an alias that may apply to Solid, in any place of the list.
        for alias in [
            text("solid-js", "./shim"),
            text("@solidjs", "./shim"),
            text("solid-js/internal", "./shim"),
            text(".", "/src"),
            text("/node_modules", "/vendor"),
            // A custom resolver, or an entry the host could not describe.
            Alias::Opaque,
            // Regular expressions that match a Solid specifier or may match anything.
            regex("solid"),
            regex("^solid-js$"),
            regex(r"^solid-js\/"),
            regex("^solid"),
            regex("^@solidjs"),
            regex("^@?solidjs"),
            regex("^s?olid-js"),
            regex("^@s*"),
            regex("^.*"),
            regex("^(solid-js|react)$"),
            regex("^react|solid-js"),
            regex("^[a-z]"),
            regex(r"^\w+"),
            regex(r"^\.\/"),
            regex(r"^\/"),
            regex(r"^\/?node_modules"),
            regex(""),
            Alias::Regex {
                source: "^SOLID-JS".to_owned(),
                flags: "i".to_owned(),
            },
            Alias::Regex {
                source: "^x".to_owned(),
                flags: "m".to_owned(),
            },
        ] {
            let mut aliases = vite();
            aliases.push(alias.clone());
            assert_eq!(reports(aliases.clone()), 0, "{alias:?}");
            aliases.reverse();
            assert_eq!(reports(aliases), 0, "{alias:?} first");
        }
    }
}

/// sol-pr28-r2 P2: the host's aliases are read once per run, not once per candidate: n
/// candidates under n aliases cost what n candidates and n aliases cost (the review measured
/// 16x from n to 4n: 1.39 ms at 500, 121 ms at 8,000). Counted work (`solid_kernel::work`:
/// `Host::of_bundler` charges each alias it reads), never timed.
#[test]
fn aliases_are_read_once() {
    fn calls(count: usize) -> String {
        let mut source = MEMO.to_owned();
        for _ in 0..count {
            source.push_str("createMemo(() => 1, { lazy: false });\n");
        }
        source
    }
    fn elements(count: usize) -> String {
        let mut source = format!("{FOR}export const all = [\n");
        for _ in 0..count {
            source.push_str("  <For each={a()} keyed>{x => <b />}</For>,\n");
        }
        source.push_str("];\n");
        source
    }
    for (shape, make) in [
        ("calls", calls as fn(usize) -> String),
        ("elements", elements as fn(usize) -> String),
    ] {
        assert_linear(
            &format!("n candidates under n aliases, {shape}"),
            250,
            |count| {
                let aliases: Vec<Alias> = (0..count)
                    .map(|index| text(&format!("unrelated-package-{index}"), "/review"))
                    .chain(vite())
                    .collect();
                (make(count), aliases, count)
            },
            |(source, aliases, count)| {
                let found = check_host(source, None, Known::Known(aliases.clone()));
                assert_eq!(found.len(), *count);
            },
        );
    }
}

/// sol-pr28-r2 P1: another property of the options object can observe it (a getter or setter
/// through `this`, a function Solid calls on the object): silent.
#[test]
fn options_observed_by_a_sibling_are_silent() {
    for source in [
        // The review's reproducers.
        format!("{EFFECTS}createRenderEffect(() => 1, () => log(), {{ schedule: false, get defer() {{ return Object.hasOwn(this, \"schedule\"); }} }});"),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, get fallback() { return () => \"keyed\" in this; } });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback() { return \"keyed\" in this; } });".to_owned(),
        format!("{EFFECTS}createEffect(() => 1, () => {{}}, {{ defer: false, get name() {{ return Object.keys(this).join(); }} }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, get name() {{ return JSON.stringify(this); }} }});"),
        // A setter, and an accessor of an unlisted name.
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, set name(v) {{}} }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, get other() {{ return 1; }} }});"),
        // Values that may be a function with its own `this`.
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: function () { return \"keyed\" in this; } });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: fb });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: o.f });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: make() });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: class { static x = 1 } });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: (function () { return this; }) as any });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, async fallback() {} });".to_owned(),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, *fallback() {} });".to_owned(),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, equals: isEqual }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, equals(a, b) {{ return a === b; }} }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, name }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, name: cond ? \"a\" : f }});"),
        // A listed option whose value is not a literal is a sibling like any other.
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, sync: flag }});"),
    ] {
        assert_none(RULE, &source);
    }
    // Values that observe no receiver: a literal, a template, an arrow function.
    for source in [
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, name: \"m\" }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, name: `m${{i}}` }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, equals: false }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, equals: (a, b) => a === b }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, equals: ((a, b) => a === b) as any }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, sync: true }});"),
        format!("{MEMO}createMemo(() => 1, {{ lazy: false, loadingValue: -1 }});"),
        "import { mapArray } from \"solid-js\";\nmapArray(() => [], (x) => x, { keyed: true, fallback: () => \"none\" });".to_owned(),
    ] {
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// sol-pr28-r2 P2: a module that names a prototype may define the option or prop on
/// `Object.prototype`, which the runtime reads once the own one is removed: silent.
#[test]
fn a_module_that_names_a_prototype_is_silent() {
    for prelude in [
        "Object.defineProperty(Object.prototype, \"keyed\", { value: false, configurable: true });",
        "Object.prototype.lazy = true;",
        "(Object as any)[\"prototype\"].lazy = true;",
        "({} as any).__proto__.lazy = true;",
        "Object.getPrototypeOf({}).lazy = true;",
        "Reflect.getPrototypeOf({})!.lazy = true;",
        "Object.setPrototypeOf(Object.prototype, null);",
        "({} as any).constructor.prototype.keyed = false;",
    ] {
        for source in [
            format!("{FOR}{prelude}\nlet el = <For each={{a()}} keyed>{{x => <b />}}</For>;"),
            format!("{SHOW}{prelude}\nlet el = <A><Show when={{a()}} keyed={{false}}><b /></Show><i /></A>;"),
            format!("{MEMO}{prelude}\ncreateMemo(() => 1, {{ lazy: false }});"),
            format!("{MEMO}{prelude}\ncreateMemo(() => 1, {{ name: \"m\", lazy: false }});"),
            "import { mapArray } from \"solid-js\";\nPRELUDE\nmapArray(() => [1], (x) => typeof x, { keyed: true });".replace("PRELUDE", prelude),
        ] {
            assert_none(RULE, &source);
        }
    }
}

/// sol-pr28-r2 follow-up: the options argument is the primitive's, whatever an earlier
/// argument looks like.
#[test]
fn the_options_argument_is_the_primitives() {
    assert_eq!(
        fixed(
            RULE,
            &format!(
                "{SIGNALS}const [a] = createSignal({{ lazy: false }}, {{ ownedWrite: false }});"
            )
        ),
        format!("{SIGNALS}const [a] = createSignal({{ lazy: false }});")
    );
    // An object that restates nothing at the options index, one that does elsewhere.
    assert_none(
        RULE,
        &format!("{SIGNALS}createSignal({{ ownedWrite: false }}, {{ name: \"s\" }});"),
    );
}

/// Each report asks the type layer whether TypeScript rejects the span itself (the non-gate
/// form: the forms are accepted, so without an answer it reports).
#[test]
fn type_layer_answers_silence_a_rejected_span() {
    use solid_check::types::{Answer, Ask};
    for source in [
        format!("{MEMO}const m = createMemo(() => a(), {{ lazy: false }});"),
        format!("{FOR}let el = <For each={{items()}} keyed>{{(item) => <div />}}</For>;"),
    ] {
        let (found, pending) = check_typed(RULE, &source, |ask, _| match ask {
            Ask::Rejected(_) => Answer::Yes,
            _ => Answer::Unknown,
        });
        assert!(found.is_empty(), "{source}: {found:#?}");
        assert_eq!(pending.len(), 1, "{source}");
        let (found, _) = check_typed(RULE, &source, |_, _| Answer::No);
        assert_eq!(found.len(), 1, "{source}");
        let (found, _) = check_typed(RULE, &source, |_, _| Answer::Unknown);
        assert_eq!(found.len(), 1, "{source}");
    }
}

/// Whole modules, one per fix shape: the fix check (`solid_fuzz::fixes`) reads every literal of
/// the rules' tests, compiles each one and its fixed source in every mode and runs both under
/// Solid 2.0.4 (`Contract::SAME_BEHAVIOUR`).
const MODULES: &[&str] = &[
    r#"import { For, createSignal } from "solid-js";
const [rows, setRows] = createSignal([1, 2, 3]);
export const App = () => (
  <ul onClick={() => setRows((r) => [r[2], r[0]])}>
    <For each={rows()} keyed fallback={<i>none</i>}>{(row, i) => <li>{row}:{i()}</li>}</For>
  </ul>
);
"#,
    r#"import { For as List } from "@solidjs/web";
import * as S from "solid-js";
export const App = (props: { rows: string[] }) => (
  <p>
    <List
      each={props.rows}
      // keep identity
      keyed={true}
    >
      {(row) => <b>{row}</b>}
    </List>
    <S.For each={props.rows} keyed={!0}>{(row, i) => <i>{row}{i()}</i>}</S.For>
  </p>
);
"#,
    r#"import { Show, createSignal } from "solid-js";
const [user, setUser] = createSignal<{ name: string } | null>({ name: "ada" });
function A(props: { children: any }) {
  return <section>{props.children}</section>;
}
export const App = () => (
  <div onClick={() => setUser(user() ? null : { name: "bob" })}>
    <A>
      <Show when={user()} keyed={false} fallback={<i>none</i>}>
        {(u) => <b>{u().name}</b>}
      </Show>
      <hr />
    </A>
    <p>{user() !== undefined && <Show when={user()} keyed={(false as const)}><em>here</em></Show>}</p>
  </div>
);
"#,
    r#"import { createMemo, createSignal } from "solid-js";
const [n, setN] = createSignal(1);
export const App = () => {
  const a = createMemo(() => n() * 2, { lazy: false });
  const b = createMemo(() => n() + 1, { name: "b", sync: false });
  const c = createMemo(() => a() + b(), {
    transparent: false, // the default
    name: "c",
  });
  return <button onClick={() => setN(n() + 1)}>{a()} {b()} {c()}</button>;
};
"#,
    r#"import { createEffect, createRenderEffect, createSignal } from "solid-js";
const [n, setN] = createSignal(1);
export const App = (props: { log: (v: number) => void }) => {
  createEffect(() => n(), (v) => { props.log(v); }, { defer: false });
  createEffect(() => n() * 2, (v) => { props.log(v); }, { schedule: false, name: "s" });
  createRenderEffect(() => n(), (v) => { props.log(v); }, { sync: false });
  createRenderEffect(() => n() + 1, (v) => { props.log(v); }, { transparent: !1 });
  return <button onClick={() => setN(n() + 1)}>{n()}</button>;
};
"#,
    r#"import { createOptimistic, createSignal, mapArray } from "solid-js";
export const App = (props: { rows: number[] }) => {
  const [n, setN] = createSignal(1, { ownedWrite: false });
  const [o, setO] = createOptimistic(1, { ownedWrite: false });
  const [d] = createSignal(() => n() * 10, { ownedWrite: false });
  const rows = mapArray(() => props.rows, (row, i) => <li>{row}:{i()}</li>, { keyed: true });
  return <ul onClick={() => { setN(n() + 1); setO(o() + 1); }}>{n()} {o()} {d()} {rows()}</ul>;
};
"#,
    // sol-pr28-r2: beside properties that observe no receiver (a literal, a template, an arrow
    // function), and an initial value that looks like options.
    r#"import { createEffect, createMemo, createSignal, mapArray } from "solid-js";
export const App = (props: { rows: number[] }) => {
  const [state, setState] = createSignal({ lazy: false }, { ownedWrite: false });
  const rows = mapArray(() => props.rows, (row) => <li>{row}</li>, {
    keyed: true,
    fallback: () => <i>none</i>,
  });
  const m = createMemo(() => props.rows.length, { equals: (a, b) => a === b, lazy: false, name: `m${1}` });
  createEffect(() => m(), (v) => { console.log("effect", v); }, { name: "e", defer: false });
  return <ul onClick={() => setState({ lazy: true })}>{String(state().lazy)} {m()} {rows()}</ul>;
};
"#,
];

#[test]
fn the_fix_check_modules_are_reported_and_fixed() {
    for module in MODULES {
        let found = check(RULE, module);
        assert!(!found.is_empty(), "{module}");
        for diagnostic in &found {
            let fix = diagnostic.suggestions.first().expect("a fix");
            let fixed = fix.apply(module);
            assert!(check(RULE, &fixed).len() < found.len(), "{module}\n{fixed}");
        }
    }
}

/// #71 item 5 (research C5): a value written in another form than a literal restates the
/// default where the constants fold it to that boolean and the effects oracle proves that
/// evaluating it runs no user code. TypeScript has diagnostics of its own on many such forms,
/// so these are reported only where it reports nothing in the span: a file it does not check.
#[test]
fn values_the_facts_prove() {
    const NOCHECK: &str = "// @ts-nocheck\n";
    for value in [
        "{(0, true)}",
        "{!!1}",
        "{1 === 1}",
        "{void 0 === undefined}",
        "{true as boolean}",
        "{(true satisfies boolean)}",
    ] {
        let source = format!(
            "{NOCHECK}{FOR}let el = <For each={{items()}} keyed={value}>{{(item) => <div />}}</For>;"
        );
        assert_eq!(
            fixed(RULE, &source),
            format!("{NOCHECK}{FOR}let el = <For each={{items()}}>{{(item) => <div />}}</For>;"),
            "{source}"
        );
    }
    for value in ["{(0, false)}", "{!!0}", "{1 !== 1}"] {
        let source = format!(
            "{NOCHECK}{SHOW}let el = <A><Show when={{user()}} keyed={value}><div /></Show><b /></A>;"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    for value in [
        "(0, false)",
        "!!0",
        "1 !== 1",
        "void 0 === undefined ? false : true",
    ] {
        let source = format!("{NOCHECK}{MEMO}createMemo(() => a(), {{ lazy: {value} }});");
        assert_eq!(
            fixed(RULE, &source),
            format!("{NOCHECK}{MEMO}createMemo(() => a());"),
            "{source}"
        );
        let source =
            format!("{NOCHECK}{MEMO}createMemo(() => a(), {{ name: \"m\", lazy: {value} }});");
        assert_eq!(
            fixed(RULE, &source),
            format!("{NOCHECK}{MEMO}createMemo(() => a(), {{ name: \"m\" }});"),
            "{source}"
        );
    }
}

/// The values the facts do not prove stay silent, even where TypeScript checks nothing: a read
/// of a `const` the oracle does not prove initialized (a component may render before the
/// module's `const` is, and the read throws), a call, a conversion, a member read, a global (a
/// getter of the global object), a `let`, an import, an `await`, a value that is not the
/// default, and the other properties' test, which is not an effects question.
#[test]
fn values_the_facts_do_not_prove_are_silent() {
    const NOCHECK: &str = "// @ts-nocheck\n";
    for (prelude, value) in [
        ("const K = true;\n", "K"),
        ("", "K"),
        ("let K = true;\n", "K"),
        ("var K = true;\n", "K"),
        ("import { K } from \"./k\";\n", "K"),
        ("", "globalThis.K"),
        ("const o = { k: true };\n", "o.k"),
        ("", "(f(), true)"),
        ("", "1 > 0"),
        ("", "!!K"),
        ("const K = true;\n", "K === true"),
        ("", "undefined"),
        ("", "!!0"),
        ("", "x === x"),
    ] {
        let source = format!(
            "{NOCHECK}{FOR}{prelude}let el = <For each={{items()}} keyed={{{value}}}>{{(item) => <div />}}</For>;"
        );
        assert_none(RULE, &source);
        let source = format!(
            "{NOCHECK}{MEMO}{prelude}createMemo(() => a(), {{ lazy: {} }});",
            value.replace("true", "false").replace("!!0", "!!1")
        );
        assert_none(RULE, &source);
    }
    // A `const` declared in the same function, before the read: still not proven initialized
    // by the oracle, which walks the value alone.
    assert_none(
        RULE,
        &format!(
            "{NOCHECK}{FOR}function App() {{ const K = true; return <For each={{items()}} keyed={{K}}>{{(item) => <div />}}</For>; }}"
        ),
    );
    // A value the build decides: not the same in every build, or not proven so.
    for value in [
        "!isServer",
        "isServer || true",
        "isServer",
        "import.meta.env.SSR",
        "typeof window === \"undefined\"",
    ] {
        for source in [
            format!(
                "{NOCHECK}{FOR}import {{ isServer }} from \"@solidjs/web\";\nlet el = <For each={{items()}} keyed={{{value}}}>{{(item) => <div />}}</For>;"
            ),
            format!(
                "{NOCHECK}{MEMO}import {{ isServer }} from \"@solidjs/web\";\ncreateMemo(() => a(), {{ lazy: {value} }});"
            ),
        ] {
            assert_none(RULE, &source);
        }
    }
    // `undefined` shadowed: a binding the constants do not follow.
    assert_none(
        RULE,
        &format!(
            "{NOCHECK}{MEMO}function f(undefined) {{ createMemo(() => a(), {{ lazy: undefined === null }}); }}"
        ),
    );
    // An `await` lets other jobs run where it is written.
    assert_none(
        RULE,
        &format!(
            "{NOCHECK}{FOR}async function App() {{ return <For each={{items()}} keyed={{await true}}>{{(item) => <div />}}</For>; }}"
        ),
    );
    // The sibling test is about what a value is: `fb` runs nothing, and may be a function the
    // server's `mapArray` calls on the options object.
    for source in [
        format!(
            "{NOCHECK}import {{ mapArray }} from \"solid-js\";\nfunction fb() {{ return \"keyed\" in this; }}\nmapArray(() => [], (x) => x, {{ keyed: !!1, fallback: fb }});"
        ),
        format!(
            "{NOCHECK}import {{ mapArray }} from \"solid-js\";\nfunction fb() {{ return \"keyed\" in this; }}\nmapArray(() => [], (x) => x, {{ keyed: true, fallback: fb }});"
        ),
        format!(
            "{NOCHECK}{MEMO}createMemo(() => a(), {{ lazy: !!0, get name() {{ return \"lazy\" in this ? \"a\" : \"b\"; }} }});"
        ),
        format!("{NOCHECK}{MEMO}createMemo(() => a(), {{ lazy: !!0, ...o }});"),
        format!("{NOCHECK}{MEMO}createMemo(() => a(), {{ lazy: !!0, lazy: false }});"),
        format!("{NOCHECK}{SHOW}let el = <A><Show {{...p}} keyed={{!!0}} when={{a}} /><b /></A>;"),
        format!("{NOCHECK}{FOR}let el = <For keyed={{!!1}} keyed each={{a}} />;"),
    ] {
        assert_none(RULE, &source);
    }
}

/// A value not a literal form is reported only where TypeScript is known to report nothing in
/// its span (the gate form of `Ask::Reported`): with no type layer, nothing in a checked file.
#[test]
fn values_the_facts_prove_wait_for_typescript() {
    use solid_check::types::{Answer, Ask};
    for source in [
        format!("{MEMO}const m = createMemo(() => a(), {{ lazy: !!0 }});"),
        format!("{FOR}let el = <For each={{items()}} keyed={{!!1}}>{{(item) => <div />}}</For>;"),
    ] {
        assert_none(RULE, &source);
        let (found, pending) = check_typed(RULE, &source, |ask, _| match ask {
            Ask::Reported => Answer::Yes,
            _ => Answer::Unknown,
        });
        assert!(found.is_empty(), "{source}: {found:#?}");
        assert_eq!(pending.len(), 1, "{source}");
        let (found, _) = check_typed(RULE, &source, |_, _| Answer::No);
        assert_eq!(found.len(), 1, "{source}");
        let (found, _) = check_typed(RULE, &source, |_, _| Answer::Unknown);
        assert!(found.is_empty(), "{source}: {found:#?}");
        // JavaScript with no pragma: TypeScript may check it, so the same question.
        let (found, _) = check_typed_as(
            RULE,
            &source.replace(": string", ""),
            SourceType::jsx(),
            |_, _| Answer::No,
        );
        assert_eq!(found.len(), 1, "{source}");
    }
}
