//! The evaluation fact (`solid_semantic::evaluation`, FACTS2 E) and closed data
//! (`Calls::data`, FACTS2 D): the confident core's edges, the #33 review rounds' const-object
//! cases (rev5 B2, rev6 B1/B2, sol3), and linear cost when every expression is asked. Runtime
//! agreement (an evaluation counter under Solid 2.0.4) is `solid_equiv/tests/evaluation.rs`.

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, Expression, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Data, DataOrigin, Host, Tracked, Undecided as DataUndecided};
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns, Settled, Undecided};
use solid_semantic::{Imports, Origins, Values, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The answers for the `const`s whose names start with `q`, by name, and closed data for every
/// binding named `o*` or `s*`.
struct Answers {
    reruns: Vec<(String, Reruns)>,
    data: Vec<(String, Data)>,
}

impl Answers {
    fn get(&self, name: &str) -> Reruns {
        self.reruns
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap_or_else(|| panic!("no const {name}"))
            .1
    }

    fn data(&self, name: &str) -> Data {
        self.data
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
            .1
    }
}

fn answers(source: &str) -> Answers {
    answers_in(source, Host::SOLID)
}

fn answers_in(source: &str, host: Host) -> Answers {
    answers_at(source, "test.tsx", host)
}

fn answers_at(source: &str, path: &str, host: Host) -> Answers {
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, host);
    let values = Values::find(&module.program, &scoping, &imports, None);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
    };
    let evaluation = Evaluation::new();
    struct Asked<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: &'s Evaluation,
        reruns: Vec<(String, Reruns)>,
    }
    impl<'a> Visit<'a> for Asked<'_, '_> {
        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                && id.name.starts_with('q')
                && let Some(init) = &declarator.init
            {
                let answer = self.evaluation.of(self.inputs, init);
                self.reruns.push((id.name.to_string(), answer));
            }
            walk::walk_variable_declarator(self, declarator);
        }
    }
    let mut asked = Asked {
        inputs: &inputs,
        evaluation: &evaluation,
        reruns: Vec::new(),
    };
    asked.visit_program(&module.program);
    let data = scoping
        .symbol_ids()
        .filter(|&symbol| {
            let name = scoping.symbol_name(symbol);
            name.starts_with('o') || name.starts_with('s')
        })
        .map(|symbol| (scoping.symbol_name(symbol).to_owned(), calls.data(symbol)))
        .collect();
    Answers {
        reruns: asked.reruns,
        data,
    }
}

fn yes(answer: Reruns) -> Option<Tracked> {
    match answer {
        Reruns::Yes(evidence) => Some(evidence.kind),
        _ => None,
    }
}

/// `<T>x` is TypeScript's assertion outside TSX.
#[test]
fn closed_through_an_angle_bracket_assertion() {
    let a = answers_at(
        "const o = <{ on: boolean }>{ on: true };\nvoid o.on;",
        "test.ts",
        Host::SOLID,
    );
    assert!(matches!(a.data("o"), Data::Closed(_)));
}

const PRELUDE: &str = "import { createSignal, createMemo, createStore, untrack, isServer } from 'solid-js';\nconst [read, setRead] = createSignal(0);\nconst memo = createMemo(() => read());\nconst [store, setStore] = createStore({ on: true, list: [] });\n";

#[test]
fn proven_reads_are_yes() {
    let a = answers(&format!(
        "{PRELUDE}const q1 = read();\nconst q2 = memo() + 1;\nconst q3 = store.on ? 'a' : 'b';\nconst q4 = `x ${{store.list.length}}`;\nfunction Row(props) {{ const q5 = props.name; return <i title={{props.name}} />; }}\nconst q6 = <Row name='a' />;\nfunction Helper(props) {{ const q7 = props.name; return 1; }}\nHelper({{ name: 'a' }});\nconst q8 = [read(), 'b'].join(' ');\nconst q9 = read() && 'on';\n"
    ));
    assert_eq!(yes(a.get("q1")), Some(Tracked::Accessor));
    assert_eq!(yes(a.get("q2")), Some(Tracked::Memo));
    assert_eq!(yes(a.get("q3")), Some(Tracked::Store));
    assert_eq!(yes(a.get("q4")), Some(Tracked::Store));
    assert_eq!(yes(a.get("q5")), Some(Tracked::Props));
    // Not rendered as a component: its parameter is whatever the call passes.
    assert!(matches!(
        a.get("q7"),
        Reruns::Unknown(why) if why.kind == Undecided::Member
    ));
    assert_eq!(yes(a.get("q8")), Some(Tracked::Accessor));
    assert_eq!(yes(a.get("q9")), Some(Tracked::Accessor));
    // The evidence is the first tracked read in evaluation order.
    let a = answers(&format!("{PRELUDE}const q = store.on + read();"));
    assert_eq!(yes(a.get("q")), Some(Tracked::Store));
}

#[test]
fn untracked_and_unreachable_reads_are_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const OFF = false;\nconst q1 = untrack(() => read());\nconst q2 = OFF && read();\nconst q3 = OFF ? read() : 'x';\nconst q4 = () => read();\nconst q5 = untrack(read);\n"
    ));
    assert_eq!(a.get("q1"), Reruns::No(Settled::Snapshot));
    assert_eq!(a.get("q2"), Reruns::No(Settled::Constant));
    assert_eq!(a.get("q3"), Reruns::No(Settled::Constant));
    assert_eq!(a.get("q4"), Reruns::No(Settled::Constant));
    assert_eq!(a.get("q5"), Reruns::No(Settled::Snapshot));
    // A local `untrack` is not Solid's: not proven.
    let a = answers(
        "const untrack = (f) => f();\nimport { createSignal } from 'solid-js';\nconst [read] = createSignal(0);\nconst q = untrack(() => read());",
    );
    assert!(matches!(a.get("q"), Reruns::Unknown(why) if why.kind == Undecided::Call));
}

#[test]
fn leaves_that_subscribe_to_nothing_are_no() {
    let a = answers(&format!(
        "{PRELUDE}const NAME = 'x';\nconst flag = isServer;\nconst t = 'a b';\nlet changing = 1;\nfunction f(p) {{ const q7 = p; const q8 = `${{p}}`; return 1; }}\nconst q1 = `btn ${{NAME}}`;\nconst q2 = typeof window === 'undefined';\nconst q3 = flag ? NAME : undefined;\nconst q4 = String(t).trim() + t.trim() + t.length;\nconst q5 = ['a', NAME, null].filter(Boolean).join(' ');\nconst q6 = changing;\nconst q9 = `${{changing}}`;\nconst q10 = !changing;\n"
    ));
    for name in ["q1", "q2", "q3", "q4", "q5"] {
        assert_eq!(a.get(name), Reruns::No(Settled::Constant), "{name}");
    }
    // Read as a whole value, a binding runs no code; converted, it may be an object.
    assert_eq!(a.get("q6"), Reruns::No(Settled::Snapshot));
    assert_eq!(a.get("q7"), Reruns::No(Settled::Snapshot));
    assert!(matches!(a.get("q8"), Reruns::Unknown(why) if why.kind == Undecided::Converted));
    assert!(matches!(a.get("q9"), Reruns::Unknown(why) if why.kind == Undecided::Converted));
    assert_eq!(a.get("q10"), Reruns::No(Settled::Snapshot));
}

#[test]
fn undecided_leaves_carry_their_reason() {
    let a = answers(&format!(
        "{PRELUDE}import {{ items }} from './items';\nconst f = () => 1;\nconst q1 = f();\nconst q2 = items.map((x) => x);\nconst q3 = items.length;\nconst q4 = window.innerWidth;\nconst q5 = <div />;\nconst q6 = new Date();\nconst q7 = {{ ...items }};\nconst q8 = 'k' in items;\nlet maybe = true;\nconst q9 = maybe && read();\n"
    ));
    let kind = |name: &str| match a.get(name) {
        Reruns::Unknown(why) => why.kind,
        answer => panic!("{name}: {answer:?}"),
    };
    assert_eq!(kind("q1"), Undecided::Call);
    assert_eq!(kind("q2"), Undecided::Call);
    assert_eq!(kind("q3"), Undecided::Member);
    assert_eq!(kind("q4"), Undecided::Global);
    assert_eq!(kind("q5"), Undecided::Jsx);
    assert_eq!(kind("q6"), Undecided::Other);
    assert_eq!(kind("q7"), Undecided::Other);
    assert_eq!(kind("q8"), Undecided::Other);
    // A proven read on a branch not decided may never run: no evidence.
    assert_eq!(kind("q9"), Undecided::Conditional);
}

#[test]
fn opaque_modules_keep_only_the_leaves_that_need_no_module_fact() {
    let a = answers(
        "const NAME = 'x';\nlet v = 1;\neval('v = 2');\nconst q1 = typeof window === 'undefined';\nconst q2 = v;\nconst q3 = NAME + '!';",
    );
    assert_eq!(a.get("q1"), Reruns::No(Settled::Constant));
    assert!(matches!(a.get("q2"), Reruns::Unknown(why) if why.kind == Undecided::Opaque));
    assert_eq!(a.get("q3"), Reruns::No(Settled::Constant));
}

/// The const objects of #33's review rounds (rev5 B2, rev6 B1/B2, sol3's alias): closed data
/// through TypeScript wrappers and `Object.freeze`, with methods, written with primitives; and
/// every declined form.
#[test]
fn closed_data_core() {
    let cases: &[(&str, Option<bool>)] = &[
        // (declaration and uses, Some(written) when closed)
        ("const o = { on: true };\nvoid o.on;", Some(false)),
        ("const o = { on: true } as const;\nvoid o.on;", Some(false)),
        (
            "type F = { on: boolean };\nconst o = { on: true } satisfies F;\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = Object.freeze({ on: true });\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = Object.freeze({ on: true } as const);\nvoid o.on;",
            Some(false),
        ),
        ("const o = ({ on: true })!;\nvoid o.on;", Some(false)),
        (
            "const o = { on: true, f() { return 1; }, g: () => 2 };\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = { on: true };\no.on = false;\nvoid o.on;",
            Some(true),
        ),
        (
            "const o = { on: true };\nexport const flip = () => { o.on = !o.on; };",
            Some(true),
        ),
        ("const o = { on: true };\ndelete o.on;", Some(true)),
        ("const o = { n: 0 };\no.n++;\no.n += 2;", Some(true)),
        (
            "const o = { a: 'x', inner: { on: true } };\nf(o.inner.on);\nfunction f(x) {}",
            Some(false),
        ),
        (
            "const o = { a: 'x' };\nconst v = o.a;\nf(`${o.a}`);\nfunction f(x) {}",
            Some(false),
        ),
        (
            "const o = ['a', , 'b'];\nconst v = o[0] + o.length;",
            Some(false),
        ),
        (
            "const o = { 'quoted': 1, 2: 'two' };\nvoid o.quoted;",
            Some(false),
        ),
        (
            "const o = { s: 'a' };\nconst v = o.s.toUpperCase();",
            Some(false),
        ),
        // Declined.
        ("const o = { get on() { return true; } };\nvoid o.on;", None),
        ("const o = { set on(v) {} };\nvoid o.on;", None),
        (
            "const k = 'on';\nconst o = { [k]: true };\nvoid o.on;",
            None,
        ),
        ("const on = true;\nconst o = { on };\nvoid o.on;", None),
        (
            "const base = { on: true };\nconst o = { ...base };\nvoid o.on;",
            None,
        ),
        ("const o = { __proto__: null };\nvoid o.on;", None),
        (
            "const o = { toString() { return 'x'; } };\nvoid o.on;",
            None,
        ),
        (
            "const o = { on: true };\nObject.defineProperty(o, 'on', { get() { return 1; } });",
            None,
        ),
        (
            "const o = { inner: { on: true } };\nObject.defineProperty(o.inner, 'on', { get() { return 1; } });",
            None,
        ),
        (
            "const o = { child: { on: true } };\nconst alias = o.child;",
            None,
        ),
        // Conservative: a chain passed on is judged by its depth, not its keys (`o.a` is a
        // primitive, but the literal holds an object at that depth).
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o.a;",
            None,
        ),
        (
            "const o = { on: true };\no.__proto__ = { get on() { return 1; } };",
            None,
        ),
        ("const o = { on: true };\no['__proto__'] = 1;", None),
        ("const k = 'a';\nconst o = { on: true };\no[k] = 1;", None),
        ("const o = { inner: {} };\no.inner = { on: true };", None),
        ("const o = { on: true };\no.on = window.value;", None),
        ("export const o = { on: true };\nvoid o.on;", None),
        ("let o = { on: true };\nvoid o.on;", None),
        ("const o = { on: true, f() {} };\no.f();", None),
        ("const o = { on: true };\nconst p = o;", None),
        ("const o = { re: /x/ };\nvoid o.re;", None),
        ("const o = { t: `${1}` };\nvoid o.t;", None),
        (
            "const Object = { freeze: (x) => x };\nconst o = Object.freeze({ on: true });\nvoid o.on;",
            None,
        ),
        ("const o = { list: [1] };\no.list.push(2);", None),
    ];
    for (source, expected) in cases {
        let a = answers(source);
        let data = a.data("o");
        match (expected, data) {
            (Some(written), Data::Closed(closed)) => {
                assert_eq!(closed.written, *written, "{source}");
                assert_eq!(closed.origin, DataOrigin::Literal, "{source}");
            }
            (None, Data::Unknown(_)) => {}
            _ => panic!("{source}: {data:?}, expected closed {expected:?}"),
        }
    }
    let a = answers("export const o = {};");
    assert_eq!(a.data("o"), Data::Unknown(DataUndecided::Exported));
}

/// What closed data means to the evaluation: `No`, `Constant` when nothing writes it.
#[test]
fn closed_members_are_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const o = {{ on: true, label: 'x' }} as const;\nconst w = {{ on: true }};\nexport const flip = () => {{ w.on = !w.on; }};\nconst q1 = 'base ' + (o.on ? 'on' : '');\nconst q2 = [o.label, w.on && 'x'].join(' ');\nconst q3 = `${{o.label}} ${{read() ? 'a' : ''}}`;\n"
    ));
    assert_eq!(a.get("q1"), Reruns::No(Settled::Constant));
    assert_eq!(a.get("q2"), Reruns::No(Settled::Snapshot));
    assert_eq!(yes(a.get("q3")), Some(Tracked::Accessor));
}

/// A stylesheet import is closed only under a host that knows its bundler.
#[test]
fn stylesheet_imports_need_the_bundler_premise() {
    let source = "import styles from './x.module.css';\nimport * as other from './y.css?inline';\nconst q = `${styles.a} ${other.b}`;";
    let a = answers(source);
    assert!(matches!(a.data("styles"), Data::Unknown(_)));
    assert!(matches!(a.get("q"), Reruns::Unknown(_)));
    let a = answers_in(source, Host::SOLID.bundled(true));
    assert!(matches!(
        a.data("styles"),
        Data::Closed(closed) if closed.origin == DataOrigin::Stylesheet
    ));
    assert_eq!(a.get("q"), Reruns::No(Settled::Constant));
}

/// A store or a rendered component's props is open data: its reads are tracked.
#[test]
fn reactive_sources_are_open() {
    let a = answers(&format!(
        "{PRELUDE}function Row(props) {{ return <i title={{props.t}} />; }}\nconst e = <Row t='a' />;\n"
    ));
    assert_eq!(a.data("store"), Data::Open(Tracked::Store));
}

/// Every expression of the module asked (the most a rule can ask): linear in the module on
/// the shapes that grow what the fact walks.
#[test]
fn asking_every_expression_is_linear() {
    fn sweep(source: &str) -> usize {
        let allocator = Allocator::default();
        let document = Document::new(source, "test.tsx");
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        let scoping = build_scoping(&module);
        let imports = Imports::find(&module.program);
        let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
        let values = Values::find(&module.program, &scoping, &imports, None);
        let origins = Origins::find(&module.program, &scoping, &imports);
        let inputs = Inputs {
            scoping: &scoping,
            calls: &calls,
            values: &values,
            origins: &origins,
            imports: &imports,
        };
        let evaluation = Evaluation::new();
        struct Every<'s, 'f> {
            inputs: &'s Inputs<'f>,
            evaluation: &'s Evaluation,
            yes: usize,
        }
        impl<'a> Visit<'a> for Every<'_, '_> {
            fn visit_expression(&mut self, expression: &Expression<'a>) {
                if self.evaluation.of(self.inputs, expression).is_yes() {
                    self.yes += 1;
                }
                walk::walk_expression(self, expression);
            }
        }
        let mut every = Every {
            inputs: &inputs,
            evaluation: &evaluation,
            yes: 0,
        };
        every.visit_program(&module.program);
        every.yes
    }
    let prelude = "import { createSignal } from 'solid-js';\nconst [a] = createSignal(0);\n";
    type Shape = (&'static str, fn(usize) -> String);
    let shapes: [Shape; 6] = [
        ("many candidates", |n| {
            let mut source =
                String::from("const o = { k: 'x' };\nexport const C = () => <section>\n");
            for index in 0..n {
                writeln!(source, "<p class={{a() + ' ' + o.k + '{index}'}} />").unwrap();
            }
            source.push_str("</section>;\n");
            source
        }),
        ("long && chain", |n| {
            let mut source = String::from("export const q = a()");
            for index in 0..n {
                write!(source, " && x{}", index % 10).unwrap();
            }
            source.push_str(";\n");
            source
        }),
        ("long ?? chain", |n| {
            let mut source = String::from("export const q = a()");
            for index in 0..n {
                write!(source, " ?? 'v{index}'").unwrap();
            }
            source.push_str(";\n");
            source
        }),
        ("big array joined", |n| {
            let mut source = String::from("export const q = [");
            for index in 0..n {
                write!(source, "'c{index}', a() ? 'x' : '', ").unwrap();
            }
            source.push_str("].filter(Boolean).join(' ');\n");
            source
        }),
        ("deep member chain", |n| {
            let mut source = String::from("export const q = [store");
            for index in 0..n {
                write!(source, ".m{index}").unwrap();
            }
            source.push_str("];\n");
            source
        }),
        ("many const objects", |n| {
            let mut source = String::new();
            for index in 0..n {
                writeln!(
                    source,
                    "const o{index} = {{ on: {index} > 1, inner: {{ k: 'v' }} }} as const;\nexport const q{index} = o{index}.on ? o{index}.inner.k : 'no';"
                )
                .unwrap();
            }
            source
        }),
    ];
    for (name, shape) in shapes {
        scaling::assert_linear(
            &format!("evaluation: {name}"),
            64,
            |n| {
                format!(
                    "{prelude}const x0 = 1, x1 = 2, x2 = 3, x3 = 4, x4 = 5, x5 = 6, x6 = 7, x7 = 8, x8 = 9, x9 = 0;\nconst store = {{}};\n{}",
                    shape(n)
                )
            },
            |source| sweep(source),
        );
    }
}
