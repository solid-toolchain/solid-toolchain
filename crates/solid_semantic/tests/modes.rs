//! Mode reachability (`solid_semantic::modes`): each probe marks nodes with `m("name")` and
//! states each one's answer in both builds as two letters (client, server): `R` runs, `N`
//! never, `D` unknown for runtime data, `E` unknown for the environment, `X` entangled, `C` a
//! component's props or children (`Y` in an entangled module), `B` a fold through a built-in, `T`
//! too deep. The runtime's own agreement is `solid_equiv`'s `tests/modes.rs`.

use oxc_allocator::Allocator;
use oxc_ast::ast::{CallExpression, Expression};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::modes::{MetaEnv, Modes, Reach, Run, ServerDom, Why};
use solid_semantic::values::{Outside, Value};
use solid_semantic::{Import, Imports, build_scoping};

fn letter(run: Run) -> char {
    match run {
        Run::Runs => 'R',
        Run::Never => 'N',
        Run::Unknown(Why::Data(_)) => 'D',
        Run::Unknown(Why::Environment(_)) => 'E',
        Run::Unknown(Why::Entangled(_)) => 'X',
        Run::Unknown(Why::Component {
            entangled: false, ..
        }) => 'C',
        Run::Unknown(Why::Component {
            entangled: true, ..
        }) => 'Y',
        Run::Unknown(Why::Builtins(_)) => 'B',
        Run::Unknown(Why::TooDeep) => 'T',
        Run::Unknown(Why::Iterates(_)) => 'I',
    }
}

fn code(reach: Reach) -> String {
    format!("{}{}", letter(reach.client), letter(reach.server))
}

/// The answers at each `m("name")` call of `source` (a `.tsx` module), in source order.
pub fn marks(source: &str) -> Vec<(String, String)> {
    marks_with(source, None, MetaEnv::default())
}

/// [`marks`], with `outside` answering for the imports and `env` the flags the host attests.
fn marks_with(source: &str, outside: Option<&dyn Outside>, env: MetaEnv) -> Vec<(String, String)> {
    marks_premised(source, outside, env, ServerDom::Unknown)
}

/// [`marks_with`], under the premise `dom` on the server's `document`.
fn marks_premised(
    source: &str,
    outside: Option<&dyn Outside>,
    env: MetaEnv,
    dom: ServerDom,
) -> Vec<(String, String)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find_with(&module.program, &scoping, &imports, None, outside, env, dom);
    struct Find<'m> {
        modes: &'m Modes,
        found: Vec<(String, String)>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if let Expression::Identifier(callee) = &call.callee
                && callee.name == "m"
                && let Some(Expression::StringLiteral(name)) = call
                    .arguments
                    .first()
                    .and_then(|argument| argument.as_expression())
            {
                self.found.push((
                    name.value.display().to_string(),
                    code(self.modes.of(call.span)),
                ));
            }
            walk::walk_call_expression(self, call);
        }
    }
    let mut find = Find {
        modes: &modes,
        found: Vec::new(),
    };
    find.visit_program(&module.program);
    find.found
}

#[track_caller]
fn check(source: &str, expected: &[(&str, &str)]) {
    let found = marks(source);
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(name, code)| (name.as_str(), code.as_str()))
        .collect();
    assert_eq!(found, expected, "\n{source}");
}

const WEB: &str = "import { isServer } from \"@solidjs/web\";\ndeclare function m(name: string): void;\ndeclare const data: any;\n";
const PLAIN: &str =
    "export {};\ndeclare function m(name: string): void;\ndeclare const data: any;\n";

#[test]
fn literal_and_constant_tests() {
    check(
        &format!(
            "{PLAIN}const DEBUG = false;
            if (false) m(\"a\");
            if (DEBUG) m(\"b\"); else m(\"c\");
            0 && m(\"d\");
            1 || m(\"e\");
            null ?? m(\"f\");
            \"x\" ?? m(\"g\");
            true ? m(\"h\") : m(\"i\");
            data ? m(\"j\") : m(\"k\");
            m(\"l\");"
        ),
        &[
            ("a", "NN"),
            ("b", "NN"),
            ("c", "RR"),
            ("d", "NN"),
            ("e", "NN"),
            ("f", "RR"),
            ("g", "NN"),
            ("h", "RR"),
            ("i", "NN"),
            ("j", "DD"),
            ("k", "DD"),
            ("l", "RR"),
        ],
    );
}

#[test]
fn is_server_branches() {
    check(
        &format!(
            "{WEB}if (isServer) m(\"a\"); else m(\"b\");
            isServer && m(\"c\");
            isServer || m(\"d\");
            !isServer ? m(\"e\") : m(\"f\");
            const server = isServer;
            if (server) m(\"g\");
            const client = !server;
            client && m(\"h\");"
        ),
        &[
            ("a", "NR"),
            ("b", "RN"),
            ("c", "NR"),
            ("d", "RN"),
            ("e", "RN"),
            ("f", "NR"),
            ("g", "NR"),
            ("h", "RN"),
        ],
    );
}

#[test]
fn early_returns_per_build() {
    check(
        &format!(
            "{WEB}function f() {{
                if (isServer) return;
                m(\"a\");
                function g() {{ m(\"hoisted\"); }}
                return g;
            }}
            function h() {{
                if (!isServer) {{ m(\"b\"); return 1; }}
                m(\"c\");
                throw new Error();
                m(\"d\");
            }}
            export {{ f, h }};"
        ),
        &[
            ("a", "RN"),
            ("hoisted", "RR"),
            ("b", "RN"),
            ("c", "NR"),
            ("d", "NN"),
        ],
    );
}

#[test]
fn data_conditions_stay_data() {
    check(
        &format!(
            "{WEB}function f(x: any) {{
                if (x) return;
                m(\"a\");
                x?.y(m(\"b\"));
                const {{ z = m(\"c\") }} = x;
                for (const item of x) m(\"d\");
                try {{ x(); }} catch {{ m(\"e\"); }}
                if (isServer) return;
                m(\"f\");
            }}
            export {{ f }};"
        ),
        &[
            ("a", "DD"),
            ("b", "DD"),
            ("c", "DD"),
            ("d", "DD"),
            ("e", "DD"),
            ("f", "DN"),
        ],
    );
}

#[test]
fn environment_without_a_fold() {
    check(
        &format!(
            "{PLAIN}if (typeof window === \"undefined\") m(\"a\"); else m(\"b\");
            if (import.meta.env.SSR) m(\"c\");
            if (process.env.NODE_ENV === \"production\") m(\"d\");
            const browser = typeof document !== \"undefined\";
            browser && m(\"e\");"
        ),
        &[
            ("a", "NE"),
            ("b", "RE"),
            ("c", "EE"),
            ("d", "EE"),
            ("e", "RE"),
        ],
    );
}

#[test]
fn is_server_elsewhere_is_environment() {
    check(
        "import { isServer } from \"solid-js\";
            import * as web from \"@solidjs/web\";
            declare function m(name: string): void;
            if (isServer) m(\"a\");
            if (web.isServer) m(\"b\");",
        &[("a", "EE"), ("b", "NR")],
    );
}

#[test]
fn is_server_through_the_namespace_folds_as_the_import() {
    check(
        "import * as web from \"@solidjs/web\";
            import * as solid from \"solid-js\";
            declare function m(name: string): void;
            if (web.isServer) m(\"a\"); else m(\"b\");
            const server = web.isServer;
            if (!server) m(\"c\");
            if (web?.isServer) m(\"d\");
            if (web[\"isServer\"]) m(\"e\");
            if (solid.isServer) m(\"f\");",
        &[
            ("a", "NR"),
            ("b", "RN"),
            ("c", "RN"),
            ("d", "EE"),
            ("e", "EE"),
            ("f", "EE"),
        ],
    );
}

/// An outside whose imports from `./env` re-export `isServer`.
struct Reexports;

impl Outside for Reexports {
    fn import(&self, _: &Import) -> Option<Value> {
        None
    }

    fn reexports_is_server(&self, import: &Import) -> bool {
        &*import.source == "./env"
    }
}

#[test]
fn a_reexported_is_server_folds_as_the_import() {
    let source = "import { onServer } from \"./env\";
        import { other } from \"./other\";
        declare function m(name: string): void;
        if (onServer) m(\"a\"); else m(\"b\");
        if (other) m(\"c\");";
    let found = marks_with(source, Some(&Reexports), MetaEnv::default());
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(n, c)| (n.as_str(), c.as_str()))
        .collect();
    assert_eq!(found, [("a", "NR"), ("b", "RN"), ("c", "DD")]);
    // Without the host's answer: an import like any other (data, not the environment).
    let found = marks(source);
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(n, c)| (n.as_str(), c.as_str()))
        .collect();
    assert_eq!(found, [("a", "DD"), ("b", "DD"), ("c", "DD")]);
}

#[test]
fn import_meta_env_folds_only_as_the_host_attests() {
    let source = format!(
        "{PLAIN}if (import.meta.env.SSR) m(\"ssr\"); else m(\"client\");
        if (import.meta.env.DEV) m(\"dev\");
        if (import.meta.env.PROD) m(\"prod\");
        const ssr = import.meta.env.SSR;
        ssr || m(\"const\");
        if (import.meta.env?.SSR) m(\"optional\");
        if (import.meta.env[\"SSR\"]) m(\"computed\");
        if (import.meta.env.MODE === \"production\") m(\"mode\");"
    );
    let run = |env: MetaEnv| -> Vec<String> {
        marks_with(&source, None, env)
            .into_iter()
            .map(|(name, code)| format!("{name} {code}"))
            .collect()
    };
    // Not attested (research 2.10): every flag the environment's.
    assert_eq!(
        run(MetaEnv::default()),
        [
            "ssr EE",
            "client EE",
            "dev EE",
            "prod EE",
            "const EE",
            "optional EE",
            "computed EE",
            "mode EE"
        ]
    );
    // Vite's `SSR` per build; `DEV` and `PROD` unknown without `dev`.
    assert_eq!(
        run(MetaEnv {
            ssr: true,
            dev: None
        }),
        [
            "ssr NR",
            "client RN",
            "dev EE",
            "prod EE",
            "const RN",
            "optional EE",
            "computed EE",
            "mode EE"
        ]
    );
    assert_eq!(
        run(MetaEnv {
            ssr: true,
            dev: Some(false)
        }),
        [
            "ssr NR",
            "client RN",
            "dev NN",
            "prod RR",
            "const RN",
            "optional EE",
            "computed EE",
            "mode EE"
        ]
    );
    assert_eq!(
        run(MetaEnv {
            ssr: true,
            dev: Some(true)
        })[2..4],
        ["dev RR", "prod NN"]
    );
}

#[test]
fn import_meta_env_is_not_folded_where_the_module_may_change_it() {
    let attested = MetaEnv {
        ssr: true,
        dev: Some(false),
    };
    for (setup, why) in [
        ("import.meta.env.SSR = true;", "a write"),
        (
            "(import.meta.env as any).SSR = true;",
            "a write through a cast",
        ),
        ("(import.meta.env.SSR as any) = true;", "a cast target"),
        ("import.meta.env[\"SSR\"] = true;", "a computed write"),
        ("delete import.meta.env.SSR;", "a delete"),
        ("const env = import.meta.env; env.SSR = true;", "an alias"),
        (
            "Object.assign(import.meta.env, { SSR: true });",
            "handed out",
        ),
        (
            "const meta = import.meta; meta.env.SSR = true;",
            "import.meta handed out",
        ),
        (
            "const env = import.meta[\"env\"]; env.SSR = true;",
            "a computed env",
        ),
        (
            "({ SSR: import.meta.env.SSR } = { SSR: true });",
            "a destructuring target",
        ),
        ("for (import.meta.env.SSR of [true]);", "a loop target"),
    ] {
        let source = format!("{PLAIN}{setup}\nif (!import.meta.env.SSR) m(\"client\");");
        let found = marks_with(&source, None, attested);
        assert_eq!(
            found,
            [("client".to_owned(), "EE".to_owned())],
            "{why}\n{source}"
        );
    }
    // Other reads leave the flags answered.
    let source = format!(
        "{PLAIN}const url = import.meta.url;\nconst name = import.meta.env[\"MODE\"];\nconst ssr = {{ SSR: false }}.SSR || import.meta.env.SSR;\nif (!import.meta.env.SSR) m(\"client\");"
    );
    assert_eq!(
        marks_with(&source, None, attested),
        [("client".to_owned(), "RN".to_owned())]
    );
}

#[test]
fn entangled_modules() {
    // The environment reaches a `let`: data conditions may depend on the build.
    check(
        &format!(
            "{WEB}let server = isServer;
            if (server) m(\"a\");
            m(\"b\");"
        ),
        &[("a", "XX"), ("b", "RR")],
    );
    // A write in code only one build runs.
    check(
        &format!(
            "{WEB}let flag = false;
            if (isServer) flag = true;
            if (flag) m(\"a\");"
        ),
        &[("a", "XX")],
    );
    // Folded tests and pure branches leave data conditions alone.
    check(
        &format!(
            "{WEB}function f() {{ if (isServer) return; }}
            if (data) m(\"a\");
            export {{ f }};"
        ),
        &[("a", "DD")],
    );
}

#[test]
fn loops_labels_and_switches() {
    check(
        &format!(
            "{WEB}function f() {{
                while (true) {{ if (isServer) break; return; }}
                m(\"a\");
                outer: for (;;) {{
                    for (;;) {{ break outer; }}
                    m(\"b\");
                }}
                m(\"c\");
                label: {{ if (data) break label; return; }}
                m(\"d\");
                do {{ m(\"e\"); continue; }} while (false);
                m(\"f\");
                switch (isServer) {{
                    case true: m(\"g\");
                    case false: m(\"h\"); break;
                    default: m(\"i\");
                }}
                switch (data) {{ case 1: m(\"j\"); return; default: m(\"k\"); }}
                m(\"l\");
            }}
            export {{ f }};"
        ),
        &[
            ("a", "NR"),
            ("b", "NN"),
            ("c", "NR"),
            ("d", "ND"),
            ("e", "ND"),
            ("f", "ND"),
            ("g", "ND"),
            ("h", "ND"),
            ("i", "NN"),
            ("j", "ND"),
            ("k", "ND"),
            ("l", "ND"),
        ],
    );
}

#[test]
fn try_finally_and_unreferenced_functions() {
    check(
        &format!(
            "{PLAIN}function f() {{
                try {{ return; }} finally {{ m(\"a\"); }}
                m(\"b\");
            }}
            function unused() {{ m(\"c\"); }}
            function g() {{ function inner() {{ m(\"d\"); }} }}
            export function exported() {{ m(\"e\"); }}
            export {{ f, g }};"
        ),
        &[
            ("a", "RR"),
            ("b", "NN"),
            ("c", "NN"),
            ("d", "NN"),
            ("e", "RR"),
        ],
    );
}

#[test]
fn functions_take_the_reach_of_their_creation() {
    check(
        &format!(
            "{WEB}const f = isServer ? () => m(\"a\") : function () {{ m(\"b\"); }};
            if (isServer) {{ class C {{ static {{ m(\"c\"); }} }} }}
            export {{ f }};"
        ),
        &[("a", "NR"), ("b", "RN"), ("c", "NR")],
    );
}

#[test]
fn opaque_constants_still_fold_literals() {
    // A classic script: the constants are opaque, the literal tests still fold.
    let found = marks(
        "declare function m(name: string): void;\nif (0) m(\"a\");\nconst no = false;\nif (no) m(\"b\");",
    );
    assert_eq!(
        found,
        [
            ("a".to_owned(), "NN".to_owned()),
            ("b".to_owned(), "DD".to_owned())
        ]
    );
}

#[test]
fn too_deep_is_unknown() {
    let depth = solid_semantic::modes::MAX_DEPTH + 10;
    let source = format!(
        "{PLAIN}m(\"a\");\nconst x = {}1{};",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    // The parser and the scoping recurse on the parentheses; M's walks do not.
    let found = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || marks(&source))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(found, [("a".to_owned(), "TT".to_owned())]);
}

#[test]
fn answers_are_ranges() {
    let allocator = Allocator::default();
    let source = format!("{WEB}if (isServer) {{ m(\"a\"); }}\nm(\"b\");");
    let document = Document::new(&source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find(&module.program, &scoping, &imports, None);
    assert_eq!(modes.at(0), Reach::RUNS);
    assert!(modes.ranges() <= 3);
}

#[test]
fn branches_that_cut_nothing_end_where_they_start() {
    check(
        &format!(
            "{PLAIN}function f(x: any) {{
                if (x) {{ m(\"a\"); }} else {{ m(\"b\"); }}
                m(\"c\");
                if (x) while (data) {{}}
                m(\"d\");
            }}
            function g(x: any) {{
                if (x) {{ if (data) return; }}
                m(\"e\");
            }}
            export {{ f, g }};"
        ),
        &[
            ("a", "DD"),
            ("b", "DD"),
            ("c", "RR"),
            ("d", "DD"),
            ("e", "DD"),
        ],
    );
}

#[test]
fn component_props_and_children_are_data() {
    check(
        &format!(
            "{WEB}declare const Show: any;
            const a = <Show when={{!isServer}}>{{isServer && m(\"a\")}}</Show>;
            const b = <div title={{m(\"b\")}}>{{m(\"c\")}}</div>;
            const c = <Show when={{m(\"d\")}} />;
            m(\"e\");"
        ),
        &[
            ("a", "NY"),
            ("b", "RR"),
            ("c", "RR"),
            ("d", "YY"),
            ("e", "RR"),
        ],
    );
    // #185: any other condition on the way, outside the element or inside it, wins over the
    // component's: only a use every undecided condition of which is a component's is `C`.
    check(
        &format!(
            "{PLAIN}declare const Show: any;
            const a = <Show>{{m(\"a\")}}<b>{{m(\"b\")}}</b><Show x={{m(\"c\")}} /></Show>;
            const d = data && <Show>{{m(\"d\")}}</Show>;
            const e = <Show>{{data ? m(\"e\") : null}}</Show>;
            const f = <Show>{{() => {{ if (data) return; m(\"f\"); }}}}</Show>;"
        ),
        &[
            ("a", "CC"),
            ("b", "CC"),
            ("c", "CC"),
            ("d", "DD"),
            ("e", "DD"),
            ("f", "DD"),
        ],
    );
    check(
        &format!(
            "{PLAIN}declare const Show: any;\nexport const g = <Show>{{import.meta.env.SSR || m(\"g\")}}</Show>;"
        ),
        &[("g", "EE")],
    );
    // An entangled module: the component's stay `Y`, data in it `X`.
    check(
        &format!(
            "{WEB}declare const Show: any;
            let on = isServer;
            const a = <Show>{{m(\"a\")}}</Show>;
            const b = <Show>{{on && m(\"b\")}}</Show>;
            const c = on && <Show>{{m(\"c\")}}</Show>;"
        ),
        &[("a", "YY"), ("b", "XX"), ("c", "XX")],
    );
    // A `<Show>` `lowerShow` may rewrite (an import of `Show`, an unresolved one) is a ternary
    // on `when` in the output: data, as written.
    check(
        "import { Show } from \"solid-js\";\ndeclare function m(name: string): void;
            const a = <Show when={1}>{m(\"a\")}</Show>;
            const b = <Show.X>{m(\"b\")}</Show.X>;",
        &[("a", "DD"), ("b", "CC")],
    );
    check(
        "declare function m(name: string): void;\nexport const a = <Show fallback={m(\"a\")} />;",
        &[("a", "DD")],
    );
}

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The mode facts' own shapes, at size `n`: each reads `isServer` (two constants tables, the
/// environment walk) unless said otherwise.
/// A shape: its name, and its source at a size.
type Shape = (&'static str, fn(usize) -> String);

const SHAPES: &[Shape] = &[
    ("nested ifs", |n| {
        format!(
            "{WEB}{}m(\"x\");{}",
            "if (isServer) { if (data) ".repeat(n),
            "}".repeat(n)
        )
    }),
    ("nested ternaries", |n| {
        format!(
            "{WEB}export const q = {}0{};",
            "isServer ? (data ? (".repeat(n),
            ") : 1) : 2".repeat(n)
        )
    }),
    ("long && chain", |n| {
        format!(
            "{WEB}export const q = isServer{} && m(\"x\");",
            " && data".repeat(n)
        )
    }),
    ("many early returns", |n| {
        let mut body = String::new();
        for index in 0..n {
            body.push_str(&format!(
                "if (isServer || data === {index}) return;\nm(\"x\");\n"
            ));
        }
        format!("{WEB}export function f() {{\n{body}}}")
    }),
    ("many isServer branches", |n| {
        let mut body = String::new();
        for index in 0..n {
            body.push_str(&format!(
                "if (!isServer) m(\"c{index}\"); else m(\"s{index}\");\nconst k{index} = isServer ? {index} : -1;\n"
            ));
        }
        format!("{WEB}{body}")
    }),
    ("big switch", |n| {
        let mut cases = String::new();
        for index in 0..n {
            cases.push_str(&format!("case {index}: m(\"c{index}\"); break;\n"));
        }
        format!("{WEB}switch (isServer ? data : -1) {{\n{cases}default: m(\"d\");\n}}")
    }),
    ("entangled lets", |n| {
        let mut body = String::new();
        for index in 0..n {
            body.push_str(&format!(
                "let v{index} = isServer;\nif (v{index}) v{index} = false;\nif (data) m(\"x{index}\");\n"
            ));
        }
        format!("{WEB}{body}")
    }),
    ("labelled loops", |n| {
        let mut body = String::new();
        for index in 0..n {
            body.push_str(&format!(
                "l{index}: for (;;) {{ while (data) {{ if (isServer) break l{index}; continue l{index}; }} break; }}\n"
            ));
        }
        format!("{WEB}{body}")
    }),
];

/// Finding the facts and asking every mark is linear: on the scaling kit's catalog and on the
/// mode facts' own shapes (past `MAX_DEPTH`, opaque).
#[test]
fn the_facts_are_linear_on_every_shape() {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            let measure = |source: &String| {
                let allocator = Allocator::default();
                let document = Document::new(source, "probe.tsx");
                let module = solid_syntax::parse(&allocator, &document).unwrap_or_else(|error| {
                    panic!("{error:?}\n{}", &source[..source.len().min(600)])
                });
                let scoping = build_scoping(&module);
                let imports = Imports::find(&module.program);
                let modes = Modes::find(&module.program, &scoping, &imports, None);
                std::hint::black_box(modes.at(source.len() as u32 / 2));
            };
            // The parse and the scoping are counted too: the ratio bounds them all.
            for (name, shape) in SHAPES {
                let n = if name.starts_with("nested") { 64 } else { 500 };
                scaling::assert_linear(&format!("Modes::find, {name}"), n, shape, measure);
            }
            for (name, shape) in scaling::shapes::ALL {
                scaling::assert_linear(
                    &format!("Modes::find, {name}"),
                    2_000,
                    |n| format!("{WEB}{}", shape(n)),
                    measure,
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// sol-pr76: the review's reproducers and the shapes that share their causes.

/// §1: a case's test runs whenever no earlier case matched, whatever its own case's reach.
#[test]
fn a_case_test_runs_though_its_case_does_not() {
    check(
        &format!(
            "{PLAIN}function f(x: any) {{
              switch (0) {{ case (m(\"test\"), 1): m(\"body\"); break; }}
              switch (0) {{ case 0: break; case (m(\"after match\"), 1): break; }}
              switch (0) {{ case (m(\"first\"), 1): case (m(\"second\"), 2): m(\"both\"); default: m(\"default\"); }}
              switch (0) {{ case 1: m(\"skipped\"); case (m(\"later\"), 0): m(\"entered\"); }}
              switch (x) {{ case (m(\"data\"), 1): m(\"data body\"); }}
            }}
            f(0);"
        ),
        &[
            ("test", "RR"),
            ("body", "NN"),
            ("after match", "NN"),
            ("first", "RR"),
            ("second", "RR"),
            ("both", "NN"),
            ("default", "RR"),
            ("skipped", "NN"),
            ("later", "RR"),
            ("entered", "RR"),
            ("data", "RR"),
            ("data body", "DD"),
        ],
    );
}

/// §2: a function declared in a case is created with the `switch`'s scope: any case calls it.
#[test]
fn a_function_declared_in_a_case_is_the_switchs() {
    check(
        &format!(
            "{PLAIN}function f(x: any) {{
              switch (0) {{
                case 0: return g();
                case 1: function g() {{ m(\"hoisted\"); }} m(\"case 1\");
              }}
            }}
            function h(x: any) {{
              if (false) {{ switch (x) {{ case 1: function k() {{ m(\"dead switch\"); }} k(); }} }}
              return;
              switch (x) {{ case 1: function j() {{ m(\"after return\"); }} j(); }}
            }}
            f(0); h(0);"
        ),
        &[
            ("hoisted", "RR"),
            ("case 1", "NN"),
            ("dead switch", "NN"),
            ("after return", "NN"),
        ],
    );
}

/// §3: a fold through a built-in a program may replace is no proof.
#[test]
fn folds_through_builtins_prove_nothing() {
    check(
        &format!(
            "{PLAIN}const EMPTY = String(\"\");
            const VIA = EMPTY + \"\";
            const LIST = [1, 2];
            const N = \"ab\".length;
            if (String(\"\")) m(\"string\");
            if (\" \".trim()) m(\"trim\");
            if ([].join(\"\")) m(\"join\");
            if ([0].filter(Boolean).length) m(\"filter\");
            if ([] + \"\") m(\"array plus\");
            if (`${{[]}}`) m(\"array template\");
            if ([0] == 0) m(\"array loose\"); else m(\"array loose else\");
            if (+[]) m(\"array number\");
            if (EMPTY) m(\"const\");
            if (VIA) m(\"const chain\");
            if (!EMPTY) m(\"negated\"); else m(\"negated else\");
            EMPTY && m(\"and\");
            EMPTY ?? m(\"nullish\");
            if ([]) m(\"array truthy\");
            if (![]) m(\"array falsy\");
            if (typeof [] === \"string\") m(\"array typeof\");
            if ([1, 2].length === 3) m(\"array length\");
            if (LIST) m(\"array binding\");
            if (N === 3) m(\"string length\");
            if (1 + 1 === 3) m(\"arithmetic\");
            if (`a${{1}}` === \"b\") m(\"template\");
            switch (String(1)) {{ case \"2\": m(\"case\"); }}
            switch (\"2\") {{ case String(1): m(\"case test\"); }}"
        ),
        &[
            ("string", "BB"),
            ("trim", "BB"),
            ("join", "BB"),
            ("filter", "BB"),
            ("array plus", "BB"),
            ("array template", "BB"),
            ("array loose", "BB"),
            ("array loose else", "BB"),
            ("array number", "BB"),
            ("const", "BB"),
            ("const chain", "BB"),
            ("negated", "BB"),
            ("negated else", "BB"),
            ("and", "BB"),
            ("nullish", "BB"),
            ("array truthy", "RR"),
            ("array falsy", "NN"),
            ("array typeof", "NN"),
            ("array length", "NN"),
            ("array binding", "DD"),
            ("string length", "NN"),
            ("arithmetic", "NN"),
            ("template", "NN"),
            ("case", "BB"),
            ("case test", "BB"),
        ],
    );
}

/// §6: a jump out of a `try` leaves through its finalizer, which may not let it go on.
#[test]
fn a_finalizer_decides_the_jumps_through_it() {
    check(
        &format!(
            "{WEB}function a() {{
              while (true) {{ try {{ break; }} finally {{ if (isServer) return; }} }}
              m(\"break\");
            }}
            function b() {{
              out: {{ try {{ break out; }} finally {{ if (isServer) return; }} }}
              m(\"labelled\");
            }}
            function c() {{
              do {{ try {{ continue; }} finally {{ if (isServer) break; }} }} while (m(\"test\"), false);
              m(\"continue\");
            }}
            function d() {{
              while (true) {{ try {{ break; }} finally {{ return; }} }}
              m(\"always returns\");
            }}
            function e() {{
              while (true) {{ try {{ try {{ break; }} finally {{ m(\"inner\"); }} }} finally {{ if (isServer) return; }} }}
              m(\"nested\");
            }}
            function f() {{
              while (true) {{ try {{ throw 0; }} catch {{ break; }} finally {{ if (isServer) return; }} }}
              m(\"handler\");
            }}
            function g() {{
              while (true) {{ try {{ return; }} finally {{ break; }} }}
              m(\"overridden return\");
            }}
            function h() {{
              try {{ m(\"tried\"); }} finally {{ if (data) return; }}
              m(\"data finalizer\");
            }}
            function i() {{
              while (true) {{ try {{ break; }} finally {{ if (data) return; }} }}
              m(\"data break\");
            }}
            function j() {{
              while (true) {{ try {{ break; }} finally {{ m(\"plain\"); }} }}
              m(\"plain break\");
            }}
            a(); b(); c(); d(); e(); f(); g(); h(); i(); j();"
        ),
        &[
            ("break", "RN"),
            ("labelled", "RN"),
            ("test", "RN"),
            ("continue", "RR"),
            ("always returns", "NN"),
            ("inner", "RR"),
            ("nested", "RN"),
            ("handler", "DN"),
            ("overridden return", "RR"),
            ("tried", "RR"),
            ("data finalizer", "DD"),
            ("data break", "DD"),
            ("plain", "RR"),
            ("plain break", "RR"),
        ],
    );
}

/// A `for … in`/`of` body that leaves for somewhere else: what follows the loop is data.
#[test]
fn a_loop_over_items_that_leaves() {
    check(
        &format!(
            "{PLAIN}function a() {{ for (const x of [1]) return; m(\"return\"); }}
            function b() {{ for (const x of data) {{ if (x) break; }} m(\"break\"); }}
            function c() {{ for (const x in data) {{ if (x) continue; }} m(\"continue\"); }}
            function d() {{ out: for (const x of data) {{ for (const y of x) {{ break out; }} m(\"inner\"); }} m(\"outer\"); }}
            function e() {{ for (const x of data) {{ throw x; }} m(\"throw\"); }}
            function f() {{ for (const x of data) {{ (() => {{ return; }})(); }} m(\"callback\"); }}
            a(); b(); c(); d(); e(); f();"
        ),
        &[
            ("return", "DD"),
            ("break", "RR"),
            ("continue", "RR"),
            ("inner", "DD"),
            ("outer", "RR"),
            ("throw", "DD"),
            ("callback", "RR"),
        ],
    );
}

/// A loop whose first iteration enters its body: a counted `for` runs it (`Runs`), a `for … of`
/// over a non-empty array literal with no spread runs it where the array iterator is the
/// built-in one (`Iterates`: F4 is the caller's); every other condition on the way wins the
/// meet; what follows a loop whose body leaves is data again.
#[test]
fn a_loop_entered_at_once() {
    check(
        &format!(
            "{PLAIN}function a() {{ for (let i = 0; i < 2; i++) {{ m(\"counted\"); }} }}
            function b() {{ for (let i = 0; i < 0; i++) {{ m(\"zero\"); }} }}
            function c() {{ for (const x of [1]) {{ m(\"array\"); if (data) {{ m(\"inner data\"); }} }} }}
            function d() {{ for (const x of []) {{ m(\"empty\"); }} for (const x of [...data]) {{ m(\"spread\"); }} }}
            async function e() {{ for await (const x of [1]) {{ m(\"await\"); }} }}
            function f() {{ for (const x of [1]) return; m(\"after\"); }}
            function g() {{ for (let i = 0; i < 2; i += 1) {{ m(\"compound\"); }} }}
            a(); b(); c(); d(); e(); f(); g();"
        ),
        &[
            ("counted", "RR"),
            ("zero", "DD"),
            ("array", "II"),
            ("inner data", "DD"),
            ("empty", "DD"),
            ("spread", "DD"),
            ("await", "DD"),
            ("after", "DD"),
            ("compound", "DD"),
        ],
    );
}

/// `typeof document` under the premise that the server defines none (`ServerDom::Absent`,
/// gaps-server-rules D, ruling U): `"undefined"` in the server build, so a guard on it folds
/// there; without the premise it stays the environment's. `window` is never folded on the
/// server (Deno 1 defines it). `solid_equiv`'s `server_dom` runs these on Node.
#[test]
fn typeof_document_folds_on_the_server_only_under_the_premise() {
    let source = r#"declare function m(name: string): void;
if (typeof document !== "undefined") m("defined");
if (typeof document === "undefined") m("undefined");
const ssr = typeof document === "undefined";
if (ssr) m("const");
if (typeof window === "undefined") m("window");
if (typeof document.title === "string") m("member");
export {};
"#;
    let premised = marks_premised(source, None, MetaEnv::default(), ServerDom::Absent);
    assert_eq!(
        premised,
        [
            ("defined".to_owned(), "RN".to_owned()),
            ("undefined".to_owned(), "NR".to_owned()),
            ("const".to_owned(), "NR".to_owned()),
            ("window".to_owned(), "NE".to_owned()),
            ("member".to_owned(), "EE".to_owned()),
        ]
    );
    let unknown = marks_with(source, None, MetaEnv::default());
    assert_eq!(
        unknown
            .iter()
            .map(|(_, code)| code.as_str())
            .collect::<Vec<_>>(),
        ["RE", "NE", "NE", "NE", "EE"]
    );
    // A binding named `document` is not the global.
    let local = r#"declare function m(name: string): void;
export function f(document: unknown) { if (typeof document === "undefined") m("local"); }
"#;
    assert_eq!(
        marks_premised(local, None, MetaEnv::default(), ServerDom::Absent)[0].1,
        "DD"
    );
}

/// #282: the DOM and SSR transforms drop a void element's children unevaluated, the universal
/// one keeps them: never `Runs`, whatever the build (a `Never` around them stays). Its
/// attributes, its siblings and a fragment in its attribute are unaffected.
#[test]
fn a_void_elements_children_are_the_builds() {
    check(
        &format!(
            "{WEB}const a = <br>{{m(\"a\")}}</br>;
            const b = <div><input title={{m(\"b\")}}>{{m(\"c\")}}<b>{{m(\"d\")}}</b></input>{{m(\"e\")}}</div>;
            const c = <img alt={{<>{{m(\"f\")}}</>}}><>{{m(\"g\")}}</></img>;
            const d = <hr>{{isServer ? m(\"h\") : null}}{{false && m(\"i\")}}</hr>;
            const e = <wbr>text</wbr>;
            const g = <Br>{{m(\"j\")}}</Br>;"
        ),
        &[
            ("a", "EE"),
            ("b", "RR"),
            ("c", "EE"),
            ("d", "EE"),
            ("e", "RR"),
            ("f", "RR"),
            ("g", "EE"),
            ("h", "NE"),
            ("i", "NN"),
            // A component's children (the module reads `isServer`: entangled).
            ("j", "YY"),
        ],
    );
}

/// #355: every build drops a native element's `children` attribute it does not render (beside
/// JSX children that render something, or shadowed by a later valued one) unevaluated: never
/// `Runs`, the build's (a `Never` inside stays). Where Solid's transform is proven to compile
/// the module, the dead-code facts read it `Never` (`solid_check`'s `CheckCx::dead`). The one
/// it renders, and one where the builds disagree (beside children that render nothing, a bare
/// `children` after it, a spread, a component's), keep their reach.
#[test]
fn an_unrendered_children_attribute_is_the_builds() {
    check(
        &format!(
            "{WEB}const a = <div children={{m(\"a\")}}>text</div>;
            const b = <div children={{m(\"b\")}} children={{m(\"c\")}} />;
            const c = <div children=\"s\" children={{m(\"d\")}}>{{m(\"e\")}}</div>;
            const d = <div children={{(m(\"f\"), <i title={{m(\"g\")}} />)}}><b /></div>;
            const e = <div children={{false && m(\"h\")}}>text</div>;
            const f = <div children={{m(\"i\")}}>{{/* c */}}</div>;
            const g = <div children={{m(\"j\")}} children />;
            const h = <div {{...data}} children={{m(\"k\")}}>text</div>;
            const i = <p children={{m(\"l\")}} children=\"s\"><svg:g children={{m(\"m\")}}>t</svg:g></p>;"
        ),
        &[
            ("a", "EE"),
            ("b", "EE"),
            ("c", "RR"),
            ("d", "EE"),
            ("e", "RR"),
            ("f", "EE"),
            ("g", "EE"),
            ("h", "NN"),
            ("i", "RR"),
            ("j", "RR"),
            ("k", "RR"),
            ("l", "EE"),
            ("m", "EE"),
        ],
    );
}

/// Every build drops a component's `ref` that is no ref target (`ref={<b />}`, a sequence, a
/// conditional, spread or not) unevaluated, as official 2.0.3 and the Babel plugin do: never
/// `Runs`, the build's. One it applies (a call, an array, a function, an identifier, a member,
/// `as`/`satisfies` around one) keeps a component prop's reach, a native element's `ref` its own.
#[test]
fn a_dropped_component_ref_is_the_builds() {
    check(
        &format!(
            "{WEB}const a = <C ref={{<b title={{m(\"a\")}} />}} />;
            const b = <C ref={{(m(\"b\"), r)}} />;
            const c = <C {{...data}} ref={{data.c ? m(\"c\") : r}} />;
            const d = <C ref={{m(\"d\")}} />;
            const e = <C ref={{[m(\"e\")]}} />;
            const f = <C ref={{(m(\"f\") as any)}} />;
            const g = <div ref={{(m(\"g\"), r)}} />;
            const h = <C.D ref={{`${{m(\"h\")}}`}} />;"
        ),
        &[
            ("a", "EE"),
            ("b", "EE"),
            ("c", "EE"),
            ("d", "CC"),
            ("e", "CC"),
            ("f", "CC"),
            ("g", "RR"),
            ("h", "EE"),
        ],
    );
}

/// Beside a spread, the server build drops a native element's `ref` whose evaluation calls
/// nothing, with the JSX in it (official 2.0.3 and the Babel plugin alike); the client builds
/// apply it. One that calls something (a call in its JSX too) and one without a spread keep
/// their reach.
#[test]
fn a_spread_s_ref_calling_nothing_is_the_server_build_s() {
    check(
        &format!(
            "{WEB}const a = <div {{...data}} ref={{<b title={{() => m(\"a\")}} />}} />;
            const b = <div ref={{data.c ? <i title={{() => m(\"b\")}} /> : r}} {{...data}} />;
            const c = <div {{...data}} ref={{(m(\"c\"), r)}} />;
            const d = <div ref={{<b title={{() => m(\"d\")}} />}} />;
            const e = <div {{...data}} ref={{() => m(\"e\")}} />;
            const f = <div {{...data}} ref={{<b title={{m(\"f\")}} />}} />;"
        ),
        &[
            ("a", "RE"),
            ("b", "DE"),
            ("c", "RR"),
            ("d", "RR"),
            ("e", "RE"),
            ("f", "RR"),
        ],
    );
}
