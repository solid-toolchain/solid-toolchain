//! The memory the constants fact holds (`solid_semantic::values`, module documentation, Cost):
//! bounded by the module's size, whatever the values are and whatever is asked, in any order.
//! Its own test binary: it counts every allocation with a global allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use oxc_allocator::Allocator;
use oxc_ast::ast::Expression;
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::values::{MAX_TEXT, Value, Values};
use solid_semantic::{Imports, build_scoping};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size >= layout.size() {
            let live =
                LIVE.fetch_add(size - layout.size(), Ordering::Relaxed) + size - layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        } else {
            LIVE.fetch_sub(layout.size() - size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// The order the parts of every expression are asked in.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    Nothing,
    OuterFirst,
    InnerFirst,
}

/// Bytes held by the facts of `source` once found and asked (`order`), and the peak while
/// finding and asking, both beyond what the parsed module holds. The answers handed out are
/// dropped at once (a caller that keeps them pays for them); `check` sees each one.
fn held(source: &str, order: Order, check: &mut dyn FnMut(&Value)) -> (usize, usize) {
    struct All<'v, 'c> {
        values: &'v Values,
        scoping: &'v solid_semantic::Scoping,
        order: Order,
        check: &'c mut dyn FnMut(&Value),
    }
    impl<'a> Visit<'a> for All<'_, '_> {
        fn visit_expression(&mut self, expression: &Expression<'a>) {
            if self.order == Order::OuterFirst {
                (self.check)(&self.values.of(self.scoping, expression));
            }
            walk::walk_expression(self, expression);
            if self.order == Order::InnerFirst {
                (self.check)(&self.values.of(self.scoping, expression));
            }
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    if order != Order::Nothing {
        let mut all = All {
            values: &values,
            scoping: &scoping,
            order,
            check,
        };
        all.visit_program(&module.program);
    }
    let after = LIVE.load(Ordering::Relaxed);
    let peak = PEAK.load(Ordering::Relaxed);
    drop(values);
    (after.saturating_sub(before), peak.saturating_sub(before))
}

/// `const b` is one of four strings just under [`MAX_TEXT`] (the review's shape, with room for a
/// few more characters).
fn wide_one_of() -> String {
    let filler = "x".repeat(MAX_TEXT - 16);
    format!(
        "declare const u: () => boolean;\n\
         const b = u() ? \"{filler}a\" : u() ? \"{filler}b\" : u() ? \"{filler}c\" : \"{filler}d\";\n"
    )
}

/// The facts hold at most this many bytes per byte of source, kept and at the peak of a
/// question (a node's answer, a `const`'s answer, the maps that keep them and a question's
/// translation; never a copy of a computed string). The chain over numbers, with no text at
/// all, peaks at about 105; the four-way chain of single characters (small pieces merged as
/// they meet), at about 150.
const PER_SOURCE_BYTE: usize = 160;

#[test]
fn memory_is_bounded_by_the_source() {
    // The parser recurses on nesting depth.
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

fn run() {
    let count = 20_000;
    let mut shapes: Vec<(&str, String, Order)> = Vec::new();
    // Every `const` derived from one wide value: the identity, and distinct strings.
    let mut source = wide_one_of();
    for index in 0..count {
        source.push_str(&format!("const k{index} = b + \"\";\n"));
    }
    shapes.push((
        "b + \"\" per const, nothing asked",
        source.clone(),
        Order::Nothing,
    ));
    shapes.push(("b + \"\" per const, outer first", source, Order::OuterFirst));
    let mut source = wide_one_of();
    for index in 0..count {
        source.push_str(&format!("const k{index} = b + \"{index}\";\n"));
    }
    shapes.push((
        "b + \"i\" per const, nothing asked",
        source.clone(),
        Order::Nothing,
    ));
    shapes.push((
        "b + \"i\" per const, inner first",
        source,
        Order::InnerFirst,
    ));
    let mut source = wide_one_of();
    for index in 0..count {
        source.push_str(&format!("const k{index} = `${{b}}{index}`;\n"));
    }
    shapes.push(("template per const, inner first", source, Order::InnerFirst));
    // One chain, every part asked: every node's answer is a distinct string.
    let filler = "x".repeat(MAX_TEXT / 2);
    let mut source = format!("const b = \"{filler}\";\nconst r = b");
    for _ in 0..count {
        source.push_str(" + \"y\"");
    }
    source.push_str(";\n");
    shapes.push((
        "b + \"y\" + \"y\" ..., outer first",
        source.clone(),
        Order::OuterFirst,
    ));
    shapes.push((
        "b + \"y\" + \"y\" ..., inner first",
        source,
        Order::InnerFirst,
    ));

    // The review's chain over a four-way value, many single characters joined one at a time.
    let filler = "x".repeat(MAX_TEXT / 2);
    let mut source = format!(
        "declare const u: () => boolean;\n\
         const b = u() ? \"{filler}a\" : u() ? \"{filler}b\" : u() ? \"{filler}c\" : \"{filler}d\";\n"
    );
    for index in 0..10 {
        source.push_str(&format!("const r{index} = b"));
        for _ in 0..4_100 {
            source.push_str(" + \"y\"");
        }
        source.push_str(";\n");
    }
    shapes.push((
        "4-way b + \"y\" + \"y\" ... x10, inner first",
        source.clone(),
        Order::InnerFirst,
    ));
    shapes.push((
        "4-way b + \"y\" + \"y\" ... x10, outer first",
        source,
        Order::OuterFirst,
    ));

    // The same chain over numbers (no text at all): the structural cost text must not exceed.
    let mut source = "const r = 1".to_owned();
    for _ in 0..count {
        source.push_str(" + 1");
    }
    source.push_str(";\n");
    shapes.push(("1 + 1 + ..., outer first", source, Order::OuterFirst));

    let mut failures = Vec::new();
    for (name, source, order) in &shapes {
        let source = format!("{source}export {{}};\n");
        let mut known = 0usize;
        let (kept, peak) = held(&source, *order, &mut |value| {
            if matches!(value, Value::Known(_) | Value::OneOf(_)) {
                known += 1;
            }
        });
        let bound = PER_SOURCE_BYTE * source.len();
        eprintln!(
            "{name}: source {} B, kept {kept} B, peak {peak} B ({} B/source byte), {known} known",
            source.len(),
            peak / source.len()
        );
        if kept > bound || peak > bound {
            failures.push(format!("{name}: kept {kept} B, peak {peak} B > {bound} B"));
        }
        if *order != Order::Nothing && known == 0 {
            failures.push(format!("{name}: nothing folded"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
