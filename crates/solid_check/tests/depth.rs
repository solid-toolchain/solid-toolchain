//! The depth gate of the module-wide facts (`CheckCx::depth`, FACTS2 Z): above
//! `solid_check::depth::MAX_PLANNED_DEPTH` the render facts, the constants and the call graph
//! answer nothing and say why (`TooDeep`), on both hosts (the host's plans, plans built on first
//! use); below it they answer. And the scaling kit (`support::scaling`) on the facts through the
//! context and on every rule: linear on each shape of the catalog.

mod support;

use oxc_allocator::Allocator;
use oxc_ast::ast::JSXElement;
use solid_check::depth::MAX_PLANNED_DEPTH;
use solid_check::{Check, CheckCx, RuleSetting, TooDeep, Unrendered, Visits};
use solid_kernel::{Severity, SourceType};
use solid_semantic::{AnalysisOptions, Facts, Needs};
use solid_syntax::Module;
use support::scaling::{assert_linear, shapes};

/// Reports, once per module, what each gated fact answers; and asks the render facts again for
/// every element (built once: the cells are lazy).
struct Gated;

impl Check for Gated {
    fn rule(&self) -> &'static str {
        "solid/test-gated"
    }
    fn description(&self) -> &'static str {
        "test"
    }
    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let message = format!(
            "depth {:?}, render {:?}, values opaque {}, calls opaque {}",
            cx.depth(),
            cx.try_render().map(|_| ()),
            cx.values().opaque(),
            cx.calls().opaque(),
        );
        cx.report(cx.module.program.span, message, Vec::new());
    }
    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        if let Some(render) = cx.render() {
            std::hint::black_box(
                render.effective(element.node_id(), solid_plan::effective::Mode::Dom),
            );
        }
    }
}

static GATED: Gated = Gated;

/// A module parsed and analyzed once, for the life of the test (its allocator leaked): what a
/// check-only host holds before it runs the rules.
struct Analyzed {
    module: Module<'static>,
    facts: Facts,
    plans: Option<solid_plan::Plans>,
}

fn analyzed(source: String, plans: bool) -> Analyzed {
    let allocator: &'static Allocator = Box::leak(Box::default());
    let source: &'static str = Box::leak(source.into_boxed_str());
    let module = solid_syntax::parse_source(allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}", error.message));
    let options = AnalysisOptions::default();
    let needs = if plans {
        solid_check::NEEDS | Needs::STATIC_VALUES | Needs::SHOW
    } else {
        solid_check::NEEDS
    };
    let facts = solid_semantic::analyze(&module, needs, &options);
    let plans = plans.then(|| solid_plan::build(&module, &facts, &options).expect("planned"));
    Analyzed {
        module,
        facts,
        plans,
    }
}

impl Analyzed {
    fn run(&self, rules: &[RuleSetting]) -> Vec<solid_kernel::Diagnostic> {
        solid_check::run(
            &self.module,
            &self.facts,
            self.plans.as_ref(),
            &AnalysisOptions::default(),
            rules,
        )
    }
}

fn gated(source: String, plans: bool) -> String {
    let diagnostics = analyzed(source, plans).run(&[RuleSetting::new(&GATED, Severity::Warning)]);
    assert_eq!(diagnostics.len(), 1);
    diagnostics[0].message.clone()
}

/// Runs `run` on a thread with room for the planner on modules past the gate.
fn deep<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap()
}

/// `depth` nested elements.
fn nested(depth: usize) -> String {
    format!(
        "export const e = {}<p class={{x()}} />{};",
        "<div>".repeat(depth),
        "</div>".repeat(depth)
    )
}

#[test]
fn past_the_gate_every_gated_fact_answers_nothing_with_its_reason() {
    deep(|| {
        let too_deep = TooDeep {
            limit: MAX_PLANNED_DEPTH,
        };
        for plans in [false, true] {
            assert_eq!(
                gated(nested(40), plans),
                "depth Ok(()), render Ok(()), values opaque false, calls opaque false",
            );
            assert_eq!(
                gated(nested(MAX_PLANNED_DEPTH), plans),
                format!(
                    "depth Err({too_deep:?}), render Err({:?}), values opaque true, calls opaque true",
                    Unrendered::TooDeep(too_deep)
                ),
                "with the host's plans: {plans}"
            );
        }
        // A `+` chain nests along its left operands too: the planner and the call graph recurse
        // on it (the constants' walk does not, `solid_semantic::values`).
        let chain = |operands: usize| format!("export const q = 1{};", " + 1".repeat(operands));
        assert!(gated(chain(200), false).starts_with("depth Ok(())"));
        assert!(gated(chain(300), false).starts_with("depth Err"));
    });
}

#[test]
fn the_gate_is_measured_where_written_code_never_reaches() {
    // The deepest corpus module is 57 levels deep; a component nesting 30 elements is far
    // below the gate.
    assert!(gated(nested(30), false).starts_with("depth Ok(())"));
}

/// The facts through the context (the gate, the lazy plans, the render facts asked per element,
/// the constants, the call graph) and every rule, on each shape of the catalog: linear.
#[test]
fn the_gated_facts_and_every_rule_are_linear_on_every_shape() {
    deep(|| {
        let gated = [RuleSetting::new(&GATED, Severity::Warning)];
        let rules = solid_check::recommended();
        for (name, shape) in shapes::ALL {
            let n = std::env::var("SCALING_N").map_or(2_000, |n| n.parse().unwrap());
            assert_linear(
                &format!("gated facts, {name}"),
                n,
                |n| analyzed(shape(n), false),
                |module| module.run(&gated),
            );
            assert_linear(
                &format!("every rule, {name}"),
                n,
                |n| analyzed(shape(n), false),
                |module| module.run(&rules),
            );
        }
    });
}
