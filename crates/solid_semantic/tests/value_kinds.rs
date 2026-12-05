//! What a signal holds, by how the module builds each value (`Calls::kind`, fact C2): every
//! kind proven, every closed-world escape and every unsafe array answered `Unknown` with its
//! reason, the answers independent of the order of the questions, and the cost linear.

use oxc_allocator::Allocator;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host, Kinded, Unkinded, ValueKind};
use solid_semantic::{Imports, Scoping, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

const IMPORT: &str =
    "import { createSignal, createOptimistic, createStore, createMemo } from 'solid-js';\n";

struct Facts {
    scoping: Scoping,
    calls: Calls,
}

fn facts(source: &str) -> Facts {
    let source = format!("{IMPORT}{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    Facts { scoping, calls }
}

impl Facts {
    fn symbol(&self, name: &str) -> SymbolId {
        self.scoping
            .symbol_ids()
            .find(|&symbol| self.scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
    }

    fn kind(&self, name: &str) -> Kinded {
        self.calls.kind(self.symbol(name))
    }
}

/// The kind of the accessor `s` in `source`.
fn kind(source: &str) -> Kinded {
    facts(source).kind("s")
}

fn known(source: &str, expected: ValueKind) {
    assert_eq!(kind(source), Kinded::Known(expected), "{source}");
}

/// `Unknown`, for the reason `reason` names (its variant, the span aside).
fn unknown(source: &str, reason: &str) {
    match kind(source) {
        Kinded::Unknown(found) => {
            let found = format!("{found:?}");
            assert!(
                found.starts_with(reason),
                "{source}: expected Unknown({reason}), got Unknown({found})"
            );
        }
        found => panic!("{source}: expected Unknown({reason}), got {found:?}"),
    }
}

use ValueKind::{DenseArray, PlainObject, Primitive};

// ---- Proven ------------------------------------------------------------------------------------

#[test]
fn primitives() {
    known("const [s] = createSignal(0);", Primitive);
    known("const [s] = createSignal();", Primitive);
    known("const [s, set] = createSignal(0);", Primitive);
    known(
        "const [s, set] = createSignal(0); set(1); set(c => c + 1); set(s() * 2); set(`${s()}`);",
        Primitive,
    );
    known(
        "const [s, set] = createSignal<number | undefined>(undefined); set(-1); set(1n); set(!s()); set(typeof s()); set(void 0); set(null); set(NaN); set(Infinity);",
        Primitive,
    );
    known(
        "let n = 0; const [s, set] = createSignal(''); set(n++ ); set(a ? 'x' : b ? 'y' : 'z'); set((0, 'q')); set(s() || 'w');",
        Primitive,
    );
    // An updater: its body one expression or one `return`, its parameter the value held.
    known(
        "const [s, set] = createSignal(false); set(v => !v); set(() => { return true; }); set(() => { return; });",
        Primitive,
    );
    // A primitive cannot be changed in place: the accessor may go anywhere.
    known(
        "const [s, set] = createSignal(0); export { s }; foo(s); const t = s(); <C v={s} />;",
        Primitive,
    );
    // Options change no value a signal holds.
    known(
        "const [s, set] = createSignal(0, { equals: (a, b) => a === b, name: 'n' }); set(2);",
        Primitive,
    );
}

#[test]
fn dense_arrays() {
    known("const [s] = createSignal([]);", DenseArray);
    known(
        "const [s] = createSignal([1, 'a', {}, [], ...[]].length ? [1] : [2]);",
        DenseArray,
    );
    known(
        "const [s, set] = createSignal([1, 2]); set([3]); set(p => [...p, 4]); set(p => p); set(() => [...s(), 5]);\n\
         const view = () => s().map(x => x * 2); const n = s().length; const first = s()[0];",
        DenseArray,
    );
    known(
        "const [s, set] = createSignal([0]); set(p => { return [x, ...p]; }); set(s()); s().push(1); s().splice(0, 1); s().sort((a, b) => b - a);\n\
         s().reduce((a, x, i) => a + x, 0); s().filter((x, i) => i); s().forEach(x => x); [...s()]; g([...s()]);\n\
         g(...s()); ({ ...s() }); for (const x of s()) {} (s()?.push)(1); s()?.[0];",
        DenseArray,
    );
    // TypeScript's wrappers keep the value; no type is read.
    known(
        "const [s, set] = createSignal([1, 2] as const); set([3] satisfies number[]); set(p => [...p!] as number[]); (s() as number[]).length;",
        DenseArray,
    );
    known(
        "const [s, set] = createOptimistic([1]); set(p => [...p, 2]);",
        DenseArray,
    );
}

#[test]
fn plain_objects() {
    known("const [s] = createSignal({});", PlainObject);
    known(
        "const [s, set] = createSignal({ a: 1, 'b': 2, 3: 3, m() { return 1; } }); set({ a: 2 }); set(p => p); s().a; s()['b'];",
        PlainObject,
    );
}

/// A shadowed setter, aliases of the import and a namespace import: Solid's `createSignal`
/// alone, each binding by its own symbol.
#[test]
fn identity() {
    known(
        "import { createSignal as make } from 'solid-js'; const [s, set] = make([1]); function f(set) { set({}); } set([2]);",
        DenseArray,
    );
    known(
        "import * as S from 'solid-js'; const [s, set] = S.createSignal([1]); set(p => [...p]);",
        DenseArray,
    );
    unknown(
        "import { createSignal as make } from './local'; const [s, set] = make([1]);",
        "NotSignal",
    );
    unknown(
        "const make = createSignal; const [s] = make([1]);",
        "NotSignal",
    );
}

// ---- Unknown -----------------------------------------------------------------------------------

#[test]
fn not_signals() {
    unknown("const [s] = createStore([]);", "Store");
    unknown("const s = createMemo(() => [1]);", "NotSignal");
    unknown("const s = () => [1];", "NotSignal");
    unknown("const [s] = createSignal(() => [1]);", "Derived");
    unknown("const [s] = createOptimistic(() => 1);", "Derived");
    unknown("const [s] = createSignal(make);", "Initial");
    unknown("const [s] = createSignal(...args);", "Initial");
    unknown("const [s] = createSignal(1); eval('');", "Opaque");
}

/// What `DenseArray` must never hold.
#[test]
fn not_dense() {
    unknown("const [s] = createSignal([1, , 2]);", "Initial");
    unknown("const [s] = createSignal(Array(3));", "Initial");
    unknown("const [s] = createSignal(new Array(3));", "Initial");
    unknown("const [s] = createSignal(Array.from(x));", "Initial");
    unknown("const [s] = createSignal([...x]);", "Initial");
    unknown("const [s] = createSignal([...[1, 2]]);", "Initial");
    unknown(
        "const [s, set] = createSignal([1]); set(p => p.concat(2));",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(s().concat(2));",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set([1, , 2]);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(Array.of(1, 2));",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => [...other]);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => [...p.slice()]);",
        "Written",
    );
    unknown("const [s, set] = createSignal([1]); set(xs);", "Written");
    // The value spread is dense only when the value is a dense array.
    unknown(
        "const [s, set] = createSignal('ab'); set(p => [...p]);",
        "Written",
    );
    // Reassigned, the parameter is no longer the value held.
    unknown(
        "const [s, set] = createSignal([1]); set(p => (p = [1, , 2], p));",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set((p = [1, , 2]) => p);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(async p => [...p]);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(function (p) { return [...p]; });",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set((...p) => p);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => { const q = p; return q; });",
        "Written",
    );
}

/// The array or object changed in place, or handed to code that may.
#[test]
fn shared() {
    for local in [
        "s().length = 10;",
        "s().length += 1;",
        "s().length++;",
        "s()[5] = 1;",
        "s()![5] = 1;",
        "(s() as any)[5] = 1;",
        "(s()[5] as any) = 1;",
        "delete s()[0];",
        "delete (s() as any)[0];",
        "[s()[3]] = [1];",
        "({ x: s()[3] } = o);",
        "for (s()[9] of [1]) {}",
        "const a = s(); a.length = 9;",
        "mutate(s());",
        "Object.assign(s(), { 9: 1 });",
        "Reflect.set(s(), 9, 1);",
        "s().forEach((x, i, arr) => { arr.length = 9; });",
        "s().map(render);",
        "s().map(function (x) { return arguments[2]; });",
        "s().reduce((a, x, i, arr) => arr, 0);",
        "s().map((...rest) => rest[2]);",
        "s()[k]();",
        "s().unknownMethod();",
        "<C items={s()} />;",
        "<C items={s} />;",
        "export { s };",
        "const t = s;",
        "s.call(null);",
        "const o = { v: s() };",
        "set2(s());",
    ] {
        unknown(
            &format!(
                "const [s, set] = createSignal([1, 2]); const [s2, set2] = createSignal([3]);\n{local}"
            ),
            "Shared",
        );
    }
    // An updater's parameter changed or handed on.
    unknown(
        "const [s, set] = createSignal([1]); set(p => (p.length = 0, [...p]));",
        "Shared",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => [...p, () => p]);",
        "Shared",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => [...p, p]);",
        "Shared",
    );
    // An `equals` is handed the values.
    unknown(
        "const [s, set] = createSignal([1], { equals: (a, b) => (a.length = 0, false) });",
        "Shared",
    );
    unknown(
        "const [s, set] = createSignal([1], { equals: false });",
        "Shared",
    );
    // A plain object's own method may be handed the object.
    unknown(
        "const [s, set] = createSignal({ m() {} }); s().m();",
        "Shared",
    );
    unknown("const [s, set] = createSignal({}); s().a = 1;", "Shared");
}

/// The setter outside the module's sight: any use but a direct call given one argument.
#[test]
fn escapes() {
    for local in [
        "export { set };",
        "export default set;",
        "const alias = set; alias(1);",
        "set.call(null, [1]);",
        "set.apply(null, [[1]]);",
        "Reflect.apply(set, null, [[1]]);",
        "f(set);",
        "<C set={set} />;",
        "<button onClick={set} />;",
        "const o = { set };",
        "[set];",
        "set(...args);",
        "set([1], 2);",
        "set();",
        "new set([1]);",
        "set`x`;",
        "typeof set;",
    ] {
        unknown(
            &format!("const [s, set] = createSignal([1, 2]);\n{local}"),
            "Escapes",
        );
    }
}

#[test]
fn mixed_and_written() {
    unknown("const [s, set] = createSignal(0); set([1]);", "Mixed");
    unknown("const [s, set] = createSignal([1]); set({});", "Mixed");
    unknown("const [s] = createSignal(a ? [1] : {});", "Mixed");
    unknown(
        "const [s, set] = createSignal<number[] | null>(null); set([1]);",
        "Mixed",
    );
    // A function written directly is called (an updater): never written as a function.
    unknown(
        "const [s, set] = createSignal(0); set(a ? () => 1 : () => 2);",
        "Written",
    );
    unknown("const [s, set] = createSignal(0); set(f);", "Written");
    unknown("const [s, set] = createSignal(0); set(other());", "Written");
    unknown("const [s, set] = createSignal(0); set(p => q);", "Written");
    unknown("const [s, set] = createSignal(0); set(x = 1);", "Written");
    unknown(
        "function f(undefined) { const [s, set] = createSignal(undefined); }",
        "Initial",
    );
    // Objects that are not plain.
    unknown(
        "const [s] = createSignal({ get a() { return 1; } });",
        "Initial",
    );
    unknown("const [s] = createSignal({ set a(v) {} });", "Initial");
    unknown("const [s] = createSignal({ ...o });", "Initial");
    unknown("const [s] = createSignal({ __proto__: null });", "Initial");
    unknown("const [s] = createSignal({ '__proto__': p });", "Initial");
    unknown("const [s] = createSignal({ [k]: 1 });", "Initial");
    unknown("const [s] = createSignal(/a/);", "Initial");
    unknown("const [s] = createSignal(new Map());", "Initial");
    unknown("const [s] = createSignal(class {});", "Initial");
}

/// A setter use nothing runs is a use (#173), unless `Calls::never` proves the signal never
/// changes (`Never::Inert`): then its first argument's kind.
#[test]
fn dead_writes() {
    known(
        "const [s, set] = createSignal(false); function never() { set({}); }",
        Primitive,
    );
    unknown(
        "const [s, set] = createSignal(false); if (false) set({});",
        "Mixed",
    );
    // Inert or not, an array may still be changed in place.
    unknown(
        "const [s, set] = createSignal([1]); function never() { set(0); } s().length = 5;",
        "Shared",
    );
    known(
        "const [s, set] = createSignal([1]); function never() { set(0); } s().length;",
        DenseArray,
    );
}

/// The self-review's attempts: the smallest inputs that would make an array or an object
/// change behind the answer, or a write misread.
#[test]
fn self_review_attempts() {
    let shared = [
        // A computation's value is the accessor's result: handed to the effect's second half.
        "createEffect(() => s(), v => { v.length = 9; });",
        "const m = createMemo(() => s());",
        "Object.defineProperty(s(), 'x', { get() { return 1; } });",
        "s().__proto__ = null;",
        "[s()[0] = 1] = [];",
        "delete s()?.[0];",
        "s?.();",
        "s()();",
        "new (s() as any)();",
        "const [first] = s();",
        "const { length } = s();",
        "0 in s();",
        "<div {...s()} />;",
        "s().map.call(s(), (x, i, arr) => arr);",
        // Every assignment target form, not only `=`.
        "({ a: s()[0] } = { a: 1 });",
        "for (s()[0] of [1]) {}",
        "for (s()[0] in { a: 1 }) {}",
        "s()[0] ??= 1;",
        "s().length += 1;",
        "(s() as any)[9] = 1;",
        // A method given the array itself, or one whose name is not static.
        "s()['map']((x, i, arr) => arr);",
        "s().forEach(function (x, i, arr) {});",
        "s().reduce((a, x, i, arr) => arr, 0);",
        "s().push(s());",
    ];
    for local in shared {
        unknown(
            &format!(
                "import {{ createEffect }} from 'solid-js';\nconst [s, set] = createSignal([1]);\n{local}"
            ),
            "Shared",
        );
    }
    // An updater only when the argument itself is one.
    unknown(
        "const [s, set] = createSignal([1]); set(c ? (p => [...p]) : [1]);",
        "Mixed",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(([a, ...rest]) => rest);",
        "Written",
    );
    unknown(
        "const [s, set] = createSignal([1]); set(p => this.x);",
        "Written",
    );
    // What a sequence discards is not written.
    known(
        "let x; const [s, set] = createSignal([1]); set((x = [1, , 2], [1]));",
        DenseArray,
    );
    known(
        "const [s, set] = createSignal([1]); set(<T,>(p: T[]): T[] => [...p]); set(() => s());",
        DenseArray,
    );
    // A store's path is not followed.
    unknown(
        "const [s, set] = createStore({ list: [1] }); set('list', [1, , 2]);",
        "Store",
    );
}

/// A method that returns its receiver (`sort`, `reverse`, `fill`, `copyWithin`) hands the array
/// on: its result is confined as the array is, down the chain; discarded, it is nothing.
#[test]
fn receivers() {
    let shared = [
        "setTimeout(() => { s().sort()[10] = 1; });",
        "const a = s().reverse(); a.length = 5;",
        "Object.defineProperty(s().fill(0), '7', { value: 1 });",
        "delete s().copyWithin(0, 1)[0];",
        "const sorted = () => s().sort((a, b) => a - b); sorted()[5] = 1;",
        "delete s()?.sort()[0];",
        "delete s().sort?.()[0];",
        "(s().sort() as any)[9] = 1;",
        "s().sort().reverse()[9] = 1;",
        "s().sort().fill(0).length = 0;",
        "const r = s().sort().reverse();",
        "(s().sort(), s().reverse()).length = 0;",
        "s().sort() && 1;",
        "function f() { return s().reverse(); }",
        "for (s().sort()[0] of [1]) {}",
        "[s().sort()];",
        "({ a: s().sort() });",
        // An alias of the array by another road: none is confined.
        "(x ?? s()).length = 0;",
        "(c ? s() : x).length = 0;",
        "(0, s()).length = 0;",
        "const g = () => s(); g().length = 0;",
        "Array.prototype.sort.call(s());",
        "Reflect.apply(Array.prototype.fill, s(), [0]);",
        "s().sort.call(s());",
        "s()['sort']()[9] = 1;",
        // A tagged template calls its tag: a method's, on the array, too.
        "const a = s().reverse``; a[10] = 1;",
        "s().fill``.length = 5;",
        "(s().reverse)``[9] = 1;",
        "s().sort``;",
    ];
    for local in shared {
        unknown(
            &format!("let x, c; const [s, set] = createSignal([1, 2]);\n{local}"),
            "Shared",
        );
    }
    // An object's own method may return the object (`this`): called, by a tagged template too.
    for local in [
        "s().m``.__proto__ = null;",
        "s().m().__proto__ = null;",
        "s().m``;",
    ] {
        unknown(
            &format!("const [s, set] = createSignal({{ a: 1, m() {{ return this; }} }});\n{local}"),
            "Shared",
        );
    }
    // Another signal given the array: both are unknown.
    let source = "const [s, set] = createSignal([1, 2]); const [t, setT] = createSignal([0]);\n\
                  setT(s().reverse());";
    let f = facts(source);
    assert!(matches!(
        f.calls.kind(f.symbol("s")),
        Kinded::Unknown(Unkinded::Shared(_))
    ));
    assert!(matches!(
        f.calls.kind(f.symbol("t")),
        Kinded::Unknown(Unkinded::Written(_))
    ));
    // Discarded, read, iterated, or chained into one of those: the array is kept.
    for local in [
        "s().sort();",
        "s().sort((a, b) => b - a).reverse();",
        "void s().fill(0);",
        "(s().reverse(), 0);",
        "s().sort().length;",
        "const n = s().copyWithin(0, 1)[0];",
        "const xs = [...s().sort()];",
        "for (const x of s().reverse()) {}",
        "s()?.sort();",
        "s();",
    ] {
        known(
            &format!("const [s, set] = createSignal([1, 2]);\n{local}"),
            DenseArray,
        );
    }
}

// ---- Order and laziness ------------------------------------------------------------------------

/// Signals of every kind and reason, many of them: the answers asked in the walk's order, in
/// reverse and interleaved, each from fresh facts, are the same (no answer depends on the order
/// of the questions), and the same as asking every signal before any other question.
#[test]
fn answers_do_not_depend_on_the_order_of_questions() {
    let shapes = [
        "createSignal([1]); set{i}(p => [...p, {i}]); s{i}().map(x => x);",
        "createSignal(0); set{i}(c => c + 1);",
        "createSignal({{ a: {i} }}); set{i}({{ b: {i} }});",
        "createSignal([1]); s{i}().length = {i};",
        "createSignal(0); set{i}([{i}]);",
        "createSignal([1]); export {{ set{i} }};",
        "createSignal(false); function never{i}() {{ set{i}({{}}); }}",
        "createSignal([1]); set{i}(s{j}());",
    ];
    let mut source = String::new();
    let count = 400;
    for i in 0..count {
        let shape = shapes[i % shapes.len()]
            .replace("{i}", &i.to_string())
            .replace("{j}", &((i + 7) % count).to_string())
            .replace("{{", "{")
            .replace("}}", "}");
        source.push_str(&format!("const [s{i}, set{i}] = {shape}\n"));
    }
    let names: Vec<String> = (0..count).map(|i| format!("s{i}")).collect();
    let ask = |order: &[usize]| {
        let facts = facts(&source);
        let mut answers = vec![None; count];
        for &i in order {
            answers[i] = Some(facts.kind(&names[i]));
        }
        answers
    };
    let forward: Vec<usize> = (0..count).collect();
    let backward: Vec<usize> = (0..count).rev().collect();
    let interleaved: Vec<usize> = (0..count).map(|i| (i * 37) % count).collect();
    let first = ask(&forward);
    assert_eq!(first, ask(&backward));
    assert_eq!(first, ask(&interleaved));
    // Asked twice, the same (the cached answer).
    let twice = facts(&source);
    for name in &names {
        assert_eq!(twice.kind(name), twice.kind(name));
    }
    // Every shape answered as expected.
    let expected = |i: usize| match i % shapes.len() {
        0 => Some(DenseArray),
        1 => Some(Primitive),
        2 => Some(PlainObject),
        6 => Some(Primitive),
        _ => None,
    };
    for (i, answer) in first.iter().enumerate() {
        let answer = answer.unwrap();
        match expected(i) {
            Some(kind) => assert_eq!(answer, Kinded::Known(kind), "s{i}"),
            None => assert!(matches!(answer, Kinded::Unknown(_)), "s{i}: {answer:?}"),
        }
    }
    // Opaque everywhere, whatever was asked first.
    let opaque = facts(&format!("{source}\neval('');"));
    assert_eq!(opaque.kind("s0"), Kinded::Unknown(Unkinded::Opaque));
}

// ---- Cost --------------------------------------------------------------------------------------

/// One signal written `n` times (updaters, spreads, literals) and read `n` times, and `n`
/// signals each written and read: building the facts and asking every signal are linear.
#[test]
fn kinds_are_linear() {
    scaling::assert_linear(
        "Calls::kind, one signal written and read n times",
        500,
        |n| {
            let mut source = String::from("const [s, set] = createSignal([0]);\n");
            for i in 0..n {
                source.push_str(&format!(
                    "set(p => [...p, {i}]); set([...s(), {i}]); s().map(x => x + {i}); s()[{i}];\n"
                ));
            }
            source
        },
        |source| facts(source).kind("s"),
    );
    scaling::assert_linear(
        "Calls::kind, n signals",
        300,
        |n| {
            let mut source = String::new();
            for i in 0..n {
                source.push_str(&format!(
                    "const [s{i}, set{i}] = createSignal([{i}]); set{i}(p => [...p, ...s{i}()]); s{i}().length;\n"
                ));
            }
            source.push_str(&format!("const N = {n};\n"));
            source
        },
        |source| {
            let facts = facts(source);
            let n: usize = source
                .rsplit("const N = ")
                .next()
                .and_then(|rest| rest.trim_end_matches(";\n").parse().ok())
                .unwrap();
            (0..n)
                .map(|i| facts.kind(&format!("s{i}")))
                .filter(|kind| *kind == Kinded::Known(DenseArray))
                .count()
        },
    );
    // A written value whose parts nest: a worklist, never recursion on the nesting.
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            // Receiver-returning methods chained n long (the parser recurses on the chain):
            // each link followed once.
            scaling::assert_linear(
                "Calls::kind, a read chained into n methods that return the array",
                500,
                |n| {
                    let chain = ".sort()".repeat(n);
                    format!(
                        "const [s, set] = createSignal([0]);\ns(){chain}.length;\ns().reverse();\n"
                    )
                },
                |source| {
                    let found = facts(source).kind("s");
                    assert_eq!(found, Kinded::Known(DenseArray));
                    found
                },
            );
            scaling::assert_linear(
                "Calls::kind, a written value nested n deep",
                500,
                |n| {
                    let mut value = String::from("[...p]");
                    for i in 0..n {
                        value = format!("(c{i} ? {value} : [{i}])");
                    }
                    format!("const [s, set] = createSignal([0]);\nset(p => {value});\n")
                },
                |source| {
                    let found = facts(source).kind("s");
                    assert_eq!(found, Kinded::Known(DenseArray));
                    found
                },
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
