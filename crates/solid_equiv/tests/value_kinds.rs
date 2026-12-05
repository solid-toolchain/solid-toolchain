//! What a signal holds (`solid_semantic::Calls::kind`, fact C2) against Solid 2.0.4.
//!
//! Each probe is a module whose `App` renders, on side A, the kinds every value its signal `s`
//! takes has at run time (`kindOf`, accumulated over every render: a primitive, a dense array
//! with an own element at every index below its length, a plain object of data properties, a
//! function, `sparse`, `other`), and on side B a claim, as a constant. A tick written from a
//! late timer re-renders both after every other timer the module schedules, so a change in
//! place (no write) shows too. Run by this compiler in the fresh client (DOM), the server (SSR,
//! hydratable SSR) and the client hydrating its own server's HTML, against Solid's production
//! and development builds.
//!
//! - **Known** rows: the fact proves the kind, and side B claims it: no difference anywhere.
//! - **Unknown** rows: the fact answers `Unknown` for the reason named, and the claim is what
//!   a looser answer would have said (`DenseArray` of a sparse array, of a non-array): side A
//!   differs, where `differs` says so (the rest are conservative: the fact stays `Unknown` though
//!   nothing at run time breaks the claim).
//!
//! The fact is asked of the module without side A's observer (`kindOf(s())` hands the value
//! to a function: a use the fact rightly refuses for an array or an object): the observer
//! reads the value and changes nothing.
//!
//! The premise row (`premise-*`): the realm's built-ins are intact (as `Origins::dense_array`
//! and `solid/prefer-for`'s fix): a module replacing `Array.prototype.push` with code that
//! leaves a hole breaks a dense array behind the fact's back. A replaced iterator does not: an
//! array literal stores what its spreads yield at every index (`realm-*`). Each replacement is
//! undone in the same synchronous block (the harness's own code shares the realm).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, run_in};
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host, Kinded, ValueKind};
use solid_semantic::{Imports, build_scoping};

use ValueKind::{DenseArray, PlainObject, Primitive};

#[derive(Clone, Copy, Debug)]
enum Fact {
    Known(ValueKind),
    /// `Unknown`, its reason's variant name.
    Unknown(&'static str),
}

struct Probe {
    name: &'static str,
    /// Module code before `App` (the signal `s`, its setter, helpers).
    declarations: &'static str,
    /// `App`'s own code, before the tick and the render.
    local: &'static str,
    /// Side B's claim.
    claim: &'static str,
    fact: Fact,
    /// Side A differs from the claim at run time.
    differs: bool,
}

const fn known(
    name: &'static str,
    declarations: &'static str,
    local: &'static str,
    kind: ValueKind,
) -> Probe {
    Probe {
        name,
        declarations,
        local,
        claim: match kind {
            Primitive => "Primitive",
            DenseArray => "DenseArray",
            PlainObject => "PlainObject",
            ValueKind::Function => "Function",
        },
        fact: Fact::Known(kind),
        differs: false,
    }
}

const fn unknown(
    name: &'static str,
    declarations: &'static str,
    local: &'static str,
    reason: &'static str,
    claim: &'static str,
    differs: bool,
) -> Probe {
    Probe {
        name,
        declarations,
        local,
        claim,
        fact: Fact::Unknown(reason),
        differs,
    }
}

const IMPORTS: &str = "import { createSignal, createOptimistic } from \"solid-js\";\nimport * as S from \"solid-js\";\n";

const KIND_OF: &str = r#"function kindOf(v) {
  if (v === null || (typeof v !== "object" && typeof v !== "function")) return "Primitive";
  if (typeof v === "function") return "Function";
  if (Array.isArray(v)) {
    for (let i = 0; i < v.length; i++) if (!Object.prototype.hasOwnProperty.call(v, i)) return "sparse";
    return "DenseArray";
  }
  if (Object.getPrototypeOf(v) === Object.prototype &&
      Object.values(Object.getOwnPropertyDescriptors(v)).every(d => "value" in d)) return "PlainObject";
  return "other";
}
"#;

const D: &str = "DenseArray";

const PROBES: &[Probe] = &[
    // ---- Known: proven, and true at run time -------------------------------------------------
    known(
        "dense-updaters",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => set(p => [...p, 3]));\nsetTimeout(() => set([4]));\nsetTimeout(() => set(p => { return [0, ...p]; }));",
        DenseArray,
    ),
    known(
        "dense-own-read",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set([...s(), 9]));\nsetTimeout(() => set(s()));",
        DenseArray,
    ),
    known(
        "dense-methods-in-place",
        "const [s, set] = createSignal([1, 2, 3]);",
        "setTimeout(() => { s().push(4); s().splice(0, 1); s().sort((a, b) => b - a); s().fill(0); s().reverse(); s().unshift(7); s().pop(); });\nconst n = () => s().map((x, i) => x + i).length + s().length + (s()[0] ?? 0);\nsetTimeout(() => n());",
        DenseArray,
    ),
    known(
        "dense-iterated",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { const copy = [...s()]; for (const x of s()) copy.push(x); Math.max(...s()); return { ...s() }; });",
        DenseArray,
    ),
    known(
        "dense-optimistic",
        "const [s, set] = createOptimistic([1]);",
        "setTimeout(() => set(p => [...p, 2]));",
        DenseArray,
    ),
    known(
        "dense-namespace-and-alias",
        "import { createSignal as make } from \"solid-js\";\nconst [s, set] = make([1]);\nconst [t, setT] = S.createSignal([2]);",
        "setTimeout(() => set(p => [...p, ...p]));",
        DenseArray,
    ),
    known(
        "dense-shadowed-setter",
        "const [s, set] = createSignal([1]);\nfunction other(set) { set([1, , 2]); }",
        "setTimeout(() => other(() => {}));\nsetTimeout(() => set([5]));",
        DenseArray,
    ),
    known(
        "dense-types-are-no-proof-but-keep-the-value",
        "const [s, set] = createSignal([1, 2] as number[]);",
        "setTimeout(() => set(p => [...p!] as any));",
        DenseArray,
    ),
    known(
        "plain-object",
        "const [s, set] = createSignal({ a: 1, m() { return 1; } });",
        "setTimeout(() => set({ b: 2 }));\nsetTimeout(() => set(p => p));\nsetTimeout(() => s().b);",
        PlainObject,
    ),
    known(
        "primitive-updates",
        "const [s, set] = createSignal(0);",
        "setTimeout(() => set(c => c + 1));\nsetTimeout(() => set(`${s()}`));\nsetTimeout(() => set(!s()));\nsetTimeout(() => set(s() ?? null));",
        Primitive,
    ),
    known(
        "primitive-coercion-runs-user-code",
        "const [s, set] = createSignal('');",
        "setTimeout(() => set(`${{ toString() { return 'x'; } }}`));\nsetTimeout(() => set({ valueOf() { return 2; } } * 2));",
        Primitive,
    ),
    known(
        "primitive-accessor-handed-on",
        "const [s, set] = createSignal(0);\nfunction Child(props) { return <i>{props.v()}</i>; }",
        "setTimeout(() => set(2));\nconst seenBy = <Child v={s} />;",
        Primitive,
    ),
    known(
        "primitive-inert-dead-object",
        "const [s, set] = createSignal(false);\nfunction never() { set({}); }",
        "",
        Primitive,
    ),
    known(
        "realm-replaced-iterator-literal-stays-dense",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => {\n  const iterator = Array.prototype[Symbol.iterator];\n  Array.prototype[Symbol.iterator] = function* () { yield 'x'; };\n  try { set(p => [...p, 3]); } finally { Array.prototype[Symbol.iterator] = iterator; }\n});",
        DenseArray,
    ),
    // ---- Unknown: what a looser answer would get wrong ----------------------------------------
    unknown(
        "hole-initial",
        "const [s, set] = createSignal([1, , 2]);",
        "",
        "Initial",
        D,
        true,
    ),
    unknown(
        "hole-written",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set([1, , 2]));",
        "Written",
        D,
        true,
    ),
    unknown(
        "array-of-length",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set(Array(3)));",
        "Written",
        D,
        true,
    ),
    unknown(
        "array-from-unknown",
        "const [s, set] = createSignal([1]);\nconst input = { length: 2, 0: 'a' };",
        "setTimeout(() => set(Array.from(input)));",
        "Written",
        D,
        false,
    ),
    unknown(
        "concat-keeps-holes",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set(p => p.concat([1, , 2])));",
        "Written",
        D,
        true,
    ),
    unknown(
        "spread-of-unknown",
        "const [s, set] = createSignal([1]);\nconst other = 'ab';",
        "setTimeout(() => set(p => [...other]));",
        "Written",
        D,
        false,
    ),
    unknown(
        "spread-of-a-string-value",
        "const [s, set] = createSignal('ab');",
        "setTimeout(() => set(p => [...p]));",
        "Written",
        "Primitive",
        true,
    ),
    unknown(
        "length-write",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { s().length = 5; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "index-past-end",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { s()[5] = 1; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "delete-index",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { delete s()[0]; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "alias-length-write",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { const a = s(); a.length = 4; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "callback-given-the-array",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => s().forEach((x, i, arr) => { arr.length = 6; }));",
        "Shared",
        D,
        true,
    ),
    unknown(
        "value-to-a-component",
        "const [s, set] = createSignal([1, 2]);\nfunction Child(props) { setTimeout(() => { props.items.length = 8; }); return null; }",
        "const child = <Child items={s()} />;",
        "Shared",
        D,
        true,
    ),
    unknown(
        "equals-given-the-values",
        "const [s, set] = createSignal([1], { equals: (a, b) => { b.length = 3; return false; } });",
        "setTimeout(() => set([2]));",
        "Shared",
        D,
        true,
    ),
    unknown(
        "updater-parameter-kept",
        "const [s, set] = createSignal([1]);\nlet kept;",
        "setTimeout(() => set(p => (kept = p, p)));\nsetTimeout(() => { kept.length = 7; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "setter-to-a-component",
        "const [s, set] = createSignal([1]);\nfunction Child(props) { setTimeout(() => props.set([1, , 2])); return null; }",
        "const child = <Child set={set} />;",
        "Escapes",
        D,
        true,
    ),
    unknown(
        "setter-aliased",
        "const [s, set] = createSignal([1]);\nconst w = set;",
        "setTimeout(() => w([, 1]));",
        "Escapes",
        D,
        true,
    ),
    unknown(
        "setter-call",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set.call(null, [1, , 2]));",
        "Escapes",
        D,
        true,
    ),
    unknown(
        "setter-reflect",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => Reflect.apply(set, null, [Array(2)]));",
        "Escapes",
        D,
        true,
    ),
    unknown(
        "setter-spread-arguments",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set(...[[1, , 2]]));",
        "Escapes",
        D,
        true,
    ),
    unknown(
        "setter-exported",
        "const [s, set] = createSignal([1]);\nexport { set };",
        "",
        "Escapes",
        D,
        false,
    ),
    unknown(
        "mixed",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set('x'));",
        "Mixed",
        D,
        true,
    ),
    unknown(
        "short-circuit",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => set(s().length > 5 || [2]));",
        "Mixed",
        D,
        false,
    ),
    unknown(
        "derived",
        "const [s, set] = createSignal(() => [1, , 2]);",
        "",
        "Derived",
        D,
        true,
    ),
    unknown(
        "not-solid-create-signal",
        "function createLocal(v) { return [() => [1, , 2], () => {}]; }\nconst [s, set] = createLocal([1]);",
        "",
        "NotSignal",
        D,
        true,
    ),
    unknown(
        "types-are-no-proof",
        "const [s, set] = createSignal([1]);\nconst x: any = 'str';",
        "setTimeout(() => set(x as number[]));\nsetTimeout(() => set(x!));",
        "Written",
        D,
        true,
    ),
    unknown(
        "getter-in-object-literal",
        "const [s, set] = createSignal({ get a() { return 1; } });",
        "",
        "Initial",
        "PlainObject",
        true,
    ),
    unknown(
        "proto-in-object-literal",
        "const [s, set] = createSignal({ __proto__: Array.prototype });",
        "",
        "Initial",
        "PlainObject",
        true,
    ),
    unknown(
        "spread-copies-data",
        "const [s, set] = createSignal({ ...{ get a() { return 1; } } });",
        "",
        "Initial",
        "PlainObject",
        false,
    ),
    unknown(
        "computed-key",
        "const [s, set] = createSignal({ [String(1)]: 1 });",
        "",
        "Initial",
        "PlainObject",
        false,
    ),
    // ---- Control flow: every setter use counts, run or not ------------------------------------
    unknown(
        "switch-fallthrough",
        "const [s, set] = createSignal([1]);\nconst k = 1;",
        "setTimeout(() => { switch (k) { case 0: case 1: set([1, , 2]); } });",
        "Written",
        D,
        true,
    ),
    unknown(
        "finally-after-return",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => { try { return; } finally { set(Array(2)); } });",
        "Written",
        D,
        true,
    ),
    unknown(
        "hoisted-past-return",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => late());\nfunction late() { return run(); function run() { set([, 1]); } }",
        "Written",
        D,
        true,
    ),
    unknown(
        "labelled-dead-code",
        "const [s, set] = createSignal([1]);",
        "setTimeout(() => { out: { break out; set([, 1]); } });",
        "Written",
        D,
        false,
    ),
    unknown(
        "dead-branch",
        "const [s, set] = createSignal(false);",
        "if (false) set({});",
        "Mixed",
        "Primitive",
        false,
    ),
    // ---- A method that returns its receiver hands the array on (review of d3e244ee) ----------
    unknown(
        "sort-returns-the-array",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { s().sort()[10] = 1; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "reverse-aliased",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { const a = s().reverse(); a.length = 5; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "fill-given-a-property",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { Object.defineProperty(s().fill(0), \"7\", { value: 1, writable: true, enumerable: true, configurable: true }); });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "copy-within-deleted",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { delete s().copyWithin(0, 1)[0]; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "reverse-given-another-signal",
        "const [s, set] = createSignal([1, 2]);\nconst [t, setT] = createSignal([0]);",
        "setTimeout(() => setT(s().reverse()));\nsetTimeout(() => { t().length = 5; }, 10);",
        "Shared",
        D,
        true,
    ),
    unknown(
        "sort-returned-by-an-arrow",
        "const [s, set] = createSignal([1, 2]);\nconst sorted = () => s().sort((a, b) => b - a);",
        "setTimeout(() => { sorted()[10] = 1; });",
        "Shared",
        D,
        true,
    ),
    known(
        "sort-discarded-stays-dense",
        "const [s, set] = createSignal([2, 1]);",
        "setTimeout(() => { s().sort(); s().reverse().length; });",
        DenseArray,
    ),
    // ---- A tagged template calls its tag; chains; iterators (review of f7867d37) ------------
    unknown(
        "reverse-tagged",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { const a = s().reverse``; a[10] = 1; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "fill-tagged-length",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { s().fill``.length = 5; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "sort-reverse-chain",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { s().sort().reverse()[9] = 1; });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "for-of-sorted-mutates",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { for (const x of s().sort()) { s().length = 5; break; } });",
        "Shared",
        D,
        true,
    ),
    unknown(
        "object-method-tagged",
        "const [s, set] = createSignal({ a: 1, m() { return this; } });",
        "setTimeout(() => { Object.defineProperty(s().m``, \"g\", { get() { return 1; }, enumerable: true, configurable: true }); });",
        "Shared",
        "PlainObject",
        true,
    ),
    known(
        "values-entries-stay-dense",
        "const [s, set] = createSignal([1, 2]);",
        "setTimeout(() => { const it = s().values(); const e = s().entries(); it.next(); e.next(); s().sort().push(3); });",
        DenseArray,
    ),
    // ---- The premise ----------------------------------------------------------------------------
    Probe {
        name: "premise-replaced-array-method",
        declarations: "const [s, set] = createSignal([1]);",
        local: "setTimeout(() => {\n  const push = Array.prototype.push;\n  Array.prototype.push = function (...v) { push.apply(this, v); this.length += 2; return this.length; };\n  try { s().push(2); } finally { Array.prototype.push = push; }\n});",
        claim: D,
        fact: Fact::Known(DenseArray),
        differs: true,
    },
];

/// The module with `render` as `App`'s returned JSX.
fn module(probe: &Probe, render: &str) -> String {
    format!(
        "{IMPORTS}{declarations}\n{KIND_OF}export function App() {{\n  const [tick, setTick] = createSignal(0);\n  const seen = new Set();\n{local}\n  setTimeout(() => setTick(1), 1000);\n  return {render};\n}}\n",
        declarations = probe.declarations,
        local = probe.local,
    )
}

fn sides(probe: &Probe) -> (String, String, String) {
    (
        module(
            probe,
            "<p>{(tick(), seen.add(kindOf(s())), [...seen].join(\",\"))}</p>",
        ),
        module(probe, &format!("<p>{{(tick(), \"{}\")}}</p>", probe.claim)),
        module(probe, "<p>{tick()}</p>"),
    )
}

/// `Calls::kind` of `s` in `source`, a TSX module under Solid 2.0.4.
fn fact(source: &str) -> Kinded {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let s = scoping
        .symbol_ids()
        .find(|&symbol| scoping.symbol_name(symbol) == "s")
        .expect("the probe's signal `s`");
    calls.kind(s)
}

fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("value-kinds/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_signal_holds_what_its_kind_says() {
    let mut failures = Vec::new();
    let sides: Vec<_> = PROBES.iter().map(sides).collect();
    let mut names = std::collections::HashSet::new();
    for (probe, (_, _, bare)) in PROBES.iter().zip(&sides) {
        assert!(names.insert(probe.name), "{}: two probes", probe.name);
        let found = fact(bare);
        let agrees = match (probe.fact, found) {
            (Fact::Known(kind), Kinded::Known(found)) => kind == found,
            (Fact::Unknown(reason), Kinded::Unknown(found)) => {
                format!("{found:?}").starts_with(reason)
            }
            _ => false,
        };
        if !agrees {
            failures.push(format!(
                "{}: expected {:?}, the fact says {found:?}",
                probe.name, probe.fact
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let cases: Vec<CaseInput> = PROBES
        .iter()
        .zip(&sides)
        .map(|(probe, (observed, claimed, _))| pair(probe.name, observed, claimed))
        .collect();
    for build in [Build::Production, Build::Development] {
        for (probe, result) in PROBES.iter().zip(run_in(&cases, &config, build)) {
            if result.crash.is_some() {
                failures.push(format!(
                    "{} ({build:?}): crashed: {:?}",
                    probe.name, result.crash
                ));
                continue;
            }
            if result.stats["rendered"].as_bool() != Some(true) {
                failures.push(format!(
                    "{} ({build:?}): nothing rendered: {}",
                    probe.name, result.stats
                ));
            }
            let differs = !result.differences.is_empty();
            eprintln!(
                "{} ({build:?}): {:?}",
                probe.name,
                result
                    .differences
                    .iter()
                    .map(|difference| (&difference.scenario, &difference.category))
                    .collect::<Vec<_>>()
            );
            if differs != probe.differs {
                failures.push(format!(
                    "{} ({build:?}): expected {}, got {:#?}",
                    probe.name,
                    if probe.differs {
                        "a difference"
                    } else {
                        "none"
                    },
                    result.differences
                ));
            }
        }
    }
    eprintln!("value-kinds: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
