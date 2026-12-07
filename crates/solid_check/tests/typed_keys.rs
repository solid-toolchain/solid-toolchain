//! R4b + RW1 through the rules (`Shared::told`, `run_typed`'s second run): a key F4 cannot
//! tell that the type layer tells makes what rests on F4 report again, only where every
//! question answers yes, and only for a host that answers type questions
//! (`Host::answers_types`). `solid/no-restated-default-options` reads `ObjectProto` (F4): its
//! restated option is reported only where the module leaves `Object.prototype` intact, a case
//! left to the type layer (TypeScript's rejection). `solid/require-async-server-function`
//! reads `ObjectStatics` and `ArrayProto` and asks nothing: a plain report.

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{AskRedirects, Build, Host, RenderConfig};

const RESTATED: &str = "solid/no-restated-default-options";

const STORE: &str = "import { createSignal } from \"solid-js\";\nexport const [a, b] = createSignal(0, { ownedWrite: false });\n";

const SHOWN: &str = "ownedWrite: false";

const SERVER: &str = "solid/require-async-server-function";

const HEAD: &str = "export function get(n: number) { \"use server\"; return n + 1; }\n";

struct Run {
    answers_types: bool,
    programs: TypeScope,
    /// The rule, and the source before each case's.
    rule: (&'static str, &'static str),
    dialect: SourceType,
}

impl Run {
    /// The reported spans' texts, each case resolved by `answer` (a fix's or TypeScript's
    /// other questions answer that nothing is rejected); and the key gates asked.
    fn go(&self, source: &str, answer: impl Fn(Ask) -> Answer) -> (Vec<String>, Vec<Ask>) {
        // The case's leading line comments (pragmas) lead the module.
        let (rule, prefix) = self.rule;
        let split = source
            .lines()
            .take_while(|line| line.starts_with("//"))
            .map(|line| line.len() + 1)
            .sum::<usize>();
        let (pragmas, source) = source.split_at(split);
        let source = format!("{pragmas}{prefix}{source}");
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &source, self.dialect)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let render = RenderConfig {
            build: Ok(Build::Client),
            ..support::dom_render()
        };
        let redirects = || Redirected::NONE;
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                ask_redirects: Some(AskRedirects(&redirects)),
                render: &render,
                answers_types: self.answers_types,
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(rule).expect("the rule");
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Error)],
            &solid_check::Shared::default(),
        );
        let mut diagnostics = checked.diagnostics;
        let mut asked = Vec::new();
        for case in &checked.pending {
            asked.extend(case.questions.iter().map(|question| question.ask));
            let resolved = case.resolve(|question| match question.ask {
                Ask::Rejected(_) => Answer::No,
                ask if ask.is_key_names() => answer(ask),
                _ => Answer::Yes,
            });
            diagnostics.extend(resolved.iter().cloned());
        }
        asked.retain(|ask| ask.is_key_names());
        asked.sort();
        asked.dedup();
        let reported = diagnostics
            .iter()
            .map(|diagnostic| {
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect();
        (reported, asked)
    }
}

const TYPED: Run = Run {
    answers_types: true,
    programs: TypeScope::Unknown,
    rule: (RESTATED, STORE),
    dialect: SourceType::tsx(),
};

const TYPED_SERVER: Run = Run {
    rule: (SERVER, HEAD),
    ..TYPED
};

fn yes(_: Ask) -> Answer {
    Answer::Yes
}

/// A told key gives back what F4's other answers allow; any other answer, or no type layer,
/// keeps the facts' result.
#[test]
fn a_told_key_reports_only_where_every_answer_is_yes() {
    for key in [
        "export const f = (i: number, xs: any) => xs[i];",
        "export function f(seg: { type: \"a\" }, m: any) { return m[seg.type]; }",
        "export function f(t: { index(): number }, xs: any) { return xs[t.index()].x; }",
        // A destructuring pattern's key.
        "export function f(k: number, o: any) { const { [k]: w } = o; return w; }",
    ] {
        let (reported, asked) = TYPED.go(key, yes);
        assert_eq!(reported, [SHOWN], "{key}");
        // A key gate per key: coverage and a member's declaration fold into each.
        assert!(!asked.is_empty(), "{key}");
        for refused in asked {
            for other in [Answer::No, Answer::Unknown] {
                let (reported, _) =
                    TYPED.go(key, |ask| if ask == refused { other } else { Answer::Yes });
                assert!(reported.is_empty(), "{key}: {refused:?} {other:?}");
            }
        }
        // No type layer: no question, the facts' result.
        let untyped = Run {
            answers_types: false,
            ..TYPED
        };
        let (reported, asked) = untyped.go(key, yes);
        assert!(reported.is_empty() && asked.is_empty(), "{key}");
    }
}

/// RW1: a write through a told key, to a value that may be anything, still touches
/// `Object.prototype` (the key may be `"__proto__"`'s neighbour on a prototype the value is):
/// told, nothing changes for this rule, and nothing is asked.
#[test]
fn a_told_write_keeps_object_prototype() {
    let (reported, asked) = TYPED.go("export function f(o: any, i: number) { o[i] = 1; }", yes);
    assert!(reported.is_empty() && asked.is_empty(), "{asked:?}");
}

/// Nothing is asked where the file is unchecked, a comment suppresses TypeScript's reports,
/// the key cannot be told, or telling it changes nothing.
#[test]
fn nothing_asked() {
    // JavaScript: no program checks it, or one may.
    let js = |programs| Run {
        programs,
        dialect: SourceType::jsx(),
        ..TYPED
    };
    let script = "export const f = (i, xs) => xs[i];";
    let (reported, asked) = js(TypeScope::Unchecked).go(script, yes);
    assert!(
        reported.is_empty() && asked.is_empty(),
        "{reported:?} {asked:?}"
    );
    let (reported, asked) = js(TypeScope::Unknown).go(script, yes);
    assert_eq!(
        (reported, asked),
        (vec![SHOWN.to_owned()], vec![Ask::KeyNames])
    );
    let key = "export const f = (i: number, xs: any) => xs[i];";
    let (reported, asked) = TYPED.go(&format!("// @ts-nocheck\n{key}"), yes);
    assert!(
        reported.is_empty() && asked.is_empty(),
        "{reported:?} {asked:?}"
    );
    for source in [
        &format!("// @ts-ignore\n{key}") as &str,
        &format!("{key}\n/* @ts-expect-error */ const n: number = \"\";"),
        // Not a told shape: a `let`, an operator.
        "export function f(s: any, xs: any) { let i = s.k(); return xs[i]; }",
        "export const f = (a: string, xs: any) => xs[a + \"\"];",
        // Told, but the module is opaque anyway.
        &format!("{key}\neval(\"x\");"),
    ] {
        let (reported, asked) = TYPED.go(source, yes);
        assert!(
            reported.is_empty() && asked.is_empty(),
            "{source}: {asked:?}"
        );
    }
}

/// Each key shape asks its own gate: a binding at its declaration, a member at its name, a
/// call at its callee; and a pragma changes no question (the oracle reads coverage).
#[test]
fn each_key_asks_its_gate() {
    for (key, gate) in [
        (
            "export const f = (i: number, xs: any) => xs[i];",
            Ask::KeyNames,
        ),
        (
            "export function f(seg: { type: \"a\" }, m: any) { return m[seg.type]; }",
            Ask::KeyNamesMember,
        ),
        (
            "export function f(t: { index(): number }, xs: any) { return xs[t.index()].x; }",
            Ask::KeyNamesCalled,
        ),
    ] {
        for pragma in ["", "// @ts-check\n"] {
            let (reported, asked) = TYPED.go(&format!("{pragma}{key}"), yes);
            assert_eq!(reported, [SHOWN], "{key}");
            assert_eq!(asked, [gate], "{pragma}{key}");
        }
    }
}

/// What only the told run reports outright is reported only where every key gate answers
/// yes; what the facts report stays reported whatever the answers.
#[test]
fn a_plain_report_waits_on_the_gates() {
    let key = "export const f = (i: number, xs: any) => xs[i];";
    let head = "function get(n: number) ";
    let (reported, asked) = TYPED_SERVER.go(key, yes);
    assert_eq!(reported, [head]);
    assert_eq!(asked, [Ask::KeyNames]);
    for other in [Answer::No, Answer::Unknown] {
        let (reported, _) = TYPED_SERVER.go(key, |_| other);
        assert!(reported.is_empty(), "{other:?}");
    }
    // Pragmas TypeScript versions read apart: the rule does not read the coverage, but the
    // key's type may hold for one version only.
    let (reported, asked) = TYPED_SERVER.go(&format!("// @ts-checked\n{key}"), yes);
    assert!(
        reported.is_empty() && asked.is_empty(),
        "{reported:?} {asked:?}"
    );
    // Reported by the facts already: nothing asked.
    let (reported, asked) = TYPED_SERVER.go("export const f = (xs: any) => xs[0];", |_| Answer::No);
    assert_eq!(reported, [head]);
    assert!(asked.is_empty());
}

/// Past 64 keys (`MAX_TOLD_KEYS`), the facts' verdict: each case the told run adds carries
/// every key's question.
#[test]
fn at_most_64_keys() {
    let keys = |n: usize| {
        let mut source = String::from("export function f(xs: any");
        for index in 0..n {
            source.push_str(&format!(", k{index}: number"));
        }
        source.push_str(") {\n");
        for index in 0..n {
            source.push_str(&format!("xs[k{index}].x;\n"));
        }
        source + "}\n"
    };
    let (reported, asked) = TYPED.go(&keys(64), yes);
    assert_eq!(
        (reported, asked),
        (vec![SHOWN.to_owned()], vec![Ask::KeyNames])
    );
    let (reported, asked) = TYPED.go(&keys(65), yes);
    assert!(reported.is_empty() && asked.is_empty());
}

/// The second run and the combination are linear: n restated options (n cases each run, each
/// gated once) beside one told key.
#[test]
fn n_cases_beside_a_told_key_are_linear() {
    support::scaling::assert_linear(
        "run_typed, n restated options and one told key",
        256,
        |n| {
            let mut source = String::from("export const f = (i: number, xs: any) => xs[i];\n");
            for index in 0..n {
                source.push_str(&format!(
                    "export const [a{index}] = createSignal(0, {{ ownedWrite: false }});\n"
                ));
            }
            source
        },
        |source: &String| {
            let (reported, _) = TYPED.go(source, yes);
            assert!(reported.len() > 1);
        },
    );
}
