//! The render facts' memory on a long tag with many removed attribute forms (sol-pr32 4): each
//! verdict once held its own copy of the element's tag, n × t bytes for n forms on a t-byte
//! tag (319 MiB for a 156 KB module), built for any rule that asks the facts, with
//! `solid/removed-api` off. Every count of that cost is linear (one allocation per verdict),
//! so the bytes are what is measured here: the global allocator's, around the check alone.
//!
//! A test binary of its own: the allocator counts every thread's bytes, so nothing else may
//! run beside it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

use oxc_allocator::Allocator;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig, TypeScope};

struct Counting;

static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call is forwarded to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's contract, forwarded.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, forwarded.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        BYTES.fetch_add(size as u64, Ordering::Relaxed);
        // SAFETY: the caller's contract, forwarded.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// One element: a tag of `n` bytes, `n` removed forms, and what makes `solid/no-innerhtml` ask
/// the render facts.
fn source(n: usize) -> String {
    let tag = format!("x{}", "y".repeat(n));
    format!(
        "// @ts-nocheck\nexport const x = <{tag} innerHTML={{html}}{}> child </{tag}>;\n",
        " attr:z=\"q\"".repeat(n)
    )
}

/// The bytes the checks allocate on `source` (parsing and the analysis aside), with `rules`.
fn bytes(source: &str, rules: &[&str]) -> u64 {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}", error.message));
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let settings: Vec<solid_check::RuleSetting> = rules
        .iter()
        .map(|rule| {
            solid_check::RuleSetting::new(solid_check::rule(rule).expect("a rule"), Severity::Error)
        })
        .collect();
    let before = BYTES.load(Ordering::Relaxed);
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &settings,
        &solid_check::Shared::default(),
    );
    let used = BYTES.load(Ordering::Relaxed) - before;
    assert!(
        !checked.diagnostics.is_empty() || !checked.pending.is_empty(),
        "the rules reached the element"
    );
    used
}

#[test]
fn the_render_facts_bytes_are_linear_in_a_long_tag_with_removed_forms() {
    // With the rule off (another rule builds the facts), and with it on (its reports each
    // name the tag, cut past `solid_plan::effective::MAX_MESSAGE_TAG`).
    for rules in [
        &["solid/no-innerhtml"][..],
        &["solid/no-innerhtml", "solid/removed-api"][..],
    ] {
        let [small, medium, large] = [1_000, 2_000, 4_000].map(|n| bytes(&source(n), rules));
        // Linear: each doubling doubles the bytes (a `Vec` that grows by doubling adds at most
        // as much again). Quadratic: each quadruples them (per verdict copies of the tag were
        // 2 MB, 8 MB and 32 MB a mode here).
        assert!(
            medium < small * 3 && large < medium * 3,
            "{rules:?}: {small} / {medium} / {large} bytes at n, 2n, 4n"
        );
    }
}
