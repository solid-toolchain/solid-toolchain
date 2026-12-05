//! The walks that must not overflow on a deep module (rev3-facts-pr33 N2): the depth measure
//! (`depth::within`) and the constants' walk (`Values::find`) descend at most about their limit,
//! whatever the module. Each is run with only a little stack left, below what a walk of the
//! whole tree needs (the parser and the scoping, which recurse on it, run first with room).

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::values::{MAX_DEPTH, Value, Values};
use solid_semantic::{Imports, build_scoping};

/// How deep each shape nests: far deeper than either limit, so a walk of the whole tree needs
/// several megabytes of stack (in a release build too).
const DEEP: usize = 20_000;

/// The stack of the thread the shapes are parsed on.
const STACK: usize = 512 << 20;

/// Modules nesting `DEEP` levels through each node on which oxc's walk can nest without bound
/// (`depth::pruned!`), and through a few other common shapes.
fn shapes() -> Vec<(&'static str, String)> {
    let n = DEEP;
    vec![
        (
            "member chain",
            format!("export const qd = o{};", ".a".repeat(n)),
        ),
        (
            "right-nested +",
            format!("export const qd = {}1{};", "1 + (".repeat(n), ")".repeat(n)),
        ),
        (
            "conditionals",
            format!("export const qd = {}0;", "u ? 1 : ".repeat(n)),
        ),
        (
            "calls",
            format!("export const qd = {}0{};", "f(".repeat(n), ")".repeat(n)),
        ),
        (
            "arrows",
            format!("export const qd = {}0;", "() => ".repeat(n)),
        ),
        (
            "arrays",
            format!("export const qd = {}0{};", "[".repeat(n), "]".repeat(n)),
        ),
        (
            "blocks",
            format!("export {{}}; {}{}", "{".repeat(n), "}".repeat(n)),
        ),
        ("ifs", format!("export {{}}; {}0;", "if (u) ".repeat(n))),
        (
            "elements",
            format!(
                "export const qd = {}{};",
                "<div>".repeat(n),
                "</div>".repeat(n)
            ),
        ),
        (
            "fragments",
            format!("export const qd = {}{};", "<>".repeat(n), "</>".repeat(n)),
        ),
        (
            "JSX names",
            format!("export const qd = <a{} />;", ".b".repeat(n)),
        ),
        (
            "patterns",
            format!("export const {}a{} = u;", "[".repeat(n), "]".repeat(n)),
        ),
        (
            "assignment targets",
            format!(
                "export {{}}; let a; {}a{} = u;",
                "[".repeat(n),
                "]".repeat(n)
            ),
        ),
        (
            "types",
            format!(
                "export type T = {}string{};",
                "Array<".repeat(n),
                ">".repeat(n)
            ),
        ),
        (
            "type names",
            format!("export type T = a{};", ".b".repeat(n)),
        ),
        (
            "import type names",
            format!("export type T = import(\"x\"){};", ".b".repeat(n)),
        ),
        (
            "namespaces",
            format!("export {{}}; namespace a{} {{}}", ".b".repeat(n)),
        ),
    ]
}

/// Runs `run` with about `left` bytes of the current thread's stack left, the thread's stack
/// being `size` bytes from `top` (the address of a local where it started).
#[inline(never)]
fn with_stack_left<R>(top: usize, size: usize, left: usize, run: impl FnOnce() -> R) -> R {
    let pad = std::hint::black_box([0u8; 16 << 10]);
    let here = std::hint::black_box(&pad) as *const _ as usize;
    if top - here + left < size {
        let result = with_stack_left(top, size, left, run);
        std::hint::black_box(&pad);
        result
    } else {
        run()
    }
}

/// Parses each shape on a thread with room, then runs `measure` on it with `left` bytes of
/// stack: its answers, by shape.
fn each_shape<T: Send + 'static>(
    left: usize,
    measure: fn(&oxc_ast::ast::Program<'_>, &solid_semantic::Scoping) -> T,
) -> Vec<(&'static str, T)> {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let top = std::hint::black_box(0u8);
            let top = &top as *const u8 as usize;
            let mut answers = Vec::new();
            for (name, source) in shapes() {
                let allocator = Allocator::default();
                let document = Document::new(&source, "test.tsx");
                let module = solid_syntax::parse(&allocator, &document)
                    .unwrap_or_else(|error| panic!("{name}: {error:?}"));
                let scoping = build_scoping(&module);
                let answer =
                    with_stack_left(top, STACK, left, || measure(&module.program, &scoping));
                answers.push((name, answer));
            }
            answers
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn the_depth_measure_stops_descending_past_its_limit() {
    // 256 levels (the planner's gate in `solid_check`) with 1 MB of stack left.
    for (name, within) in each_shape(1 << 20, |program, _| {
        solid_semantic::depth::within(program, 256)
    }) {
        assert!(!within, "{name}");
    }
}

#[test]
fn the_depth_measure_counts_every_level() {
    let within = |source: &str, limit: usize| {
        let allocator = Allocator::default();
        let document = Document::new(source, "test.tsx");
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        solid_semantic::depth::within(&module.program, limit)
    };
    // `Program`, the declaration, the declarator, the call, the member, the identifier.
    let source = "o.f(u);";
    assert!(within(source, 5));
    assert!(!within(source, 4));
    let nested = |depth: usize| {
        format!(
            "export const x = {}<p />{};",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        )
    };
    assert!(within(&nested(40), 256));
    assert!(!within(&nested(300), 256));
}

#[test]
fn a_module_deeper_than_the_constants_walk_is_opaque() {
    // `MAX_DEPTH` levels with 4 MB of stack left (about 1.5 MB in a debug build).
    for (name, (opaque, answer)) in each_shape(4 << 20, |program, scoping| {
        let values = Values::find(program, scoping, &Imports::find(program), None, false);
        let answer = scoping
            .get_root_binding("qd".into())
            .map(|symbol| values.binding(symbol));
        (values.opaque(), answer)
    }) {
        assert!(opaque, "{name}");
        assert!(matches!(answer, None | Some(None)), "{name}: {answer:?}");
    }
}

#[test]
fn a_long_chain_is_walked_without_counting_its_length() {
    // A chain of operators is walked along its left operands: one level, however long. Under
    // the limit, a nest still folds.
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| {
            let chain = format!("export const qd = 1{};", " + 1".repeat(DEEP));
            let nested = format!(
                "export const qd = {}1{};",
                "1 + (".repeat(MAX_DEPTH - 16),
                ")".repeat(MAX_DEPTH - 16)
            );
            for (source, sum) in [(chain, DEEP + 1), (nested, MAX_DEPTH - 15)] {
                let allocator = Allocator::default();
                let document = Document::new(&source, "test.tsx");
                let module = solid_syntax::parse(&allocator, &document).unwrap();
                let scoping = build_scoping(&module);
                let values = Values::find(
                    &module.program,
                    &scoping,
                    &Imports::find(&module.program),
                    None,
                    false,
                );
                assert!(!values.opaque());
                let symbol = scoping.get_root_binding("qd".into()).unwrap();
                assert_eq!(
                    values.binding(symbol),
                    Some(Value::Known(solid_semantic::Const::Number(sum as f64)))
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
