//! The host the checker passes to `solid_semantic::Calls`: Solid 2 only (Solid 1.x is out of
//! scope), so `solid-js`, `@solidjs/signals` and `@solidjs/web` are Solid 2.0.4's by premise.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;

/// Reports every primitive call the checker's `Calls` proves.
struct Proven;

impl Check for Proven {
    fn rule(&self) -> &'static str {
        "test/proven"
    }
    fn description(&self) -> &'static str {
        "proven primitive calls"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let spans: Vec<_> = cx
            .calls()
            .primitive_calls()
            .filter(|(_, call)| call.proven && !call.callbacks.is_empty())
            .map(|(_, call)| call.span)
            .collect();
        for span in spans {
            cx.report(span, "proven", Vec::new());
        }
    }
}

static PROVEN: Proven = Proven;

#[test]
fn primitives_are_proven_by_default() {
    let source = "import { createMemo, untrack } from 'solid-js';\nimport { createComponent } from '@solidjs/web';\nexport function App() { const m = createMemo(() => 1); untrack(() => m()); return createComponent(App, {}); }";
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&PROVEN, Severity::Warning)],
    );
    assert_eq!(diagnostics.len(), 3, "{diagnostics:#?}");
}
