//! The effects oracle's slot (`CheckCx::effects`, research C5): an answer is kept for the
//! range's own nodes, so two statement slices with the same ends never share one (sol-c5 5),
//! whichever is asked first, and a body or expression is kept apart from a slice.

use oxc_allocator::{Allocator, CloneIn};
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::effects::{Ask, Builds, Effect};

const ASK: Ask = Ask {
    builds: Builds::Every,
    suspends: false,
};

/// Asks about the program's statements and about the slice of its first and last statements,
/// in one order or the other, and reports each answer's purity.
struct Slices {
    whole_first: bool,
}

impl Check for Slices {
    fn rule(&self) -> &'static str {
        "test/effects-slices"
    }
    fn description(&self) -> &'static str {
        "two statement slices with the same ends"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let allocator = Allocator::default();
        let statements = &cx.module.program.body;
        let ends = [
            statements[0].clone_in_with_semantic_ids(&allocator),
            statements[statements.len() - 1].clone_in_with_semantic_ids(&allocator),
        ];
        let effects = cx.effects();
        let (whole, ends) = if self.whole_first {
            let whole = effects.statements(ASK, statements);
            (whole, effects.statements(ASK, &ends))
        } else {
            let ends = effects.statements(ASK, &ends);
            (effects.statements(ASK, statements), ends)
        };
        let span = cx.module.program.span;
        cx.report(span, format!("whole {}", whole.is_pure()), Vec::new());
        cx.report(span, format!("ends {}", ends.is_pure()), Vec::new());
    }
}

static WHOLE_FIRST: Slices = Slices { whole_first: true };
static ENDS_FIRST: Slices = Slices { whole_first: false };

#[test]
fn slices_with_the_same_ends_are_kept_apart() {
    let source = "; g(); ;";
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    for check in [&WHOLE_FIRST, &ENDS_FIRST, &WHOLE_FIRST] {
        let messages: Vec<String> = solid_check::run(
            &module,
            &facts,
            None,
            &options,
            &[RuleSetting::new(check, Severity::Warning)],
        )
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect();
        assert_eq!(messages, ["whole false", "ends true"], "{messages:?}");
    }
}

/// The answer kept for a body is the body's, asked again from another rule.
#[test]
fn a_body_is_answered_once_whatever_asks() {
    struct Body;
    impl Check for Body {
        fn rule(&self) -> &'static str {
            "test/effects-body"
        }
        fn description(&self) -> &'static str {
            "the body of the first function"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let oxc_ast::ast::Statement::FunctionDeclaration(function) = &cx.module.program.body[0]
            else {
                return;
            };
            let body = function.body.as_deref().unwrap();
            let effects = cx.effects();
            let first = effects.body(ASK, body);
            let again = effects.body(ASK, body);
            let statements = effects.statements(ASK, &body.statements);
            assert_eq!(first, again);
            assert_eq!(first, statements);
            let span = body.span;
            cx.report(
                span,
                format!("{}", matches!(first, Effect::Pure)),
                Vec::new(),
            );
        }
    }
    static BODY: Body = Body;
    let source = "function f(a) { a; g(); }";
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&BODY, Severity::Warning)],
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].message, "false");
}
