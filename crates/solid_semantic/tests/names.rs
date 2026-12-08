use oxc_allocator::Allocator;
use oxc_ast::ast::JSXElementName;
use oxc_ast_visit::Visit;
use solid_kernel::Document;
use solid_semantic::{AnalysisOptions, Needs, Shadowing, analyze};

#[test]
fn taken_names_are_bindings_and_references_only() {
    let allocator = Allocator::default();
    // Generated names start with `_`, so only those are recorded.
    let source = "import { _a } from 'm'; const _b = _c._d; _label: for (;;) break _label; <div _e={_f} />; type _T = _U; const g = h;";
    let module = solid_syntax::parse(&allocator, &Document::new(source, "t.tsx")).unwrap();
    let facts = analyze(&module, Needs::TAKEN_NAMES, &AnalysisOptions::default());
    let taken = facts.taken_names();
    for name in ["_a", "_b", "_c", "_f", "_T", "_U"] {
        assert!(taken.contains(name), "{name}");
    }
    for name in ["_d", "_label", "_e", "_m"] {
        assert!(!taken.contains(name), "{name}");
    }
}

#[test]
fn the_plain_generated_bases_are_recorded_with_their_numbers() {
    let allocator = Allocator::default();
    // `r$` and `e` are the bases the transform writes without `_` (#362): a binding or a
    // reference of one, bare or numbered, is taken; a property or another suffix is not.
    let source = "const r$ = 1; function f(e) { return r$3 + e12; } o.e2; ({ r$2: 1 });";
    let module = solid_syntax::parse(&allocator, &Document::new(source, "t.tsx")).unwrap();
    let facts = analyze(&module, Needs::TAKEN_NAMES, &AnalysisOptions::default());
    let taken = facts.taken_names();
    for name in ["r$", "r$3", "e", "e12"] {
        assert!(taken.contains(name), "{name}");
    }
    for name in ["r$2", "e2", "e3"] {
        assert!(!taken.contains(name), "{name}");
    }
}

#[test]
fn built_in_tags_are_shadowed_by_bindings_in_scope() {
    let allocator = Allocator::default();
    let source = "const a = <Show />; function f(For) { return <For />; } function g() { return <For />; } const later = <Show />; enum Switch {} const s = <Switch />; import type { Match } from 'm'; const m = <Match />; interface Index {} const i = <Index />; namespace Dynamic { export const x = 1; } const d = <Dynamic />;";
    let module = solid_syntax::parse(&allocator, &Document::new(source, "t.tsx")).unwrap();
    let options = AnalysisOptions {
        built_ins: &["For", "Show", "Switch", "Match", "Index", "Dynamic"].map(String::from),
        ..AnalysisOptions::default()
    };
    let facts = analyze(&module, Needs::BUILTIN_SHADOWING, &options);
    struct Tags<'f>(&'f solid_semantic::BuiltinShadowing, Vec<Shadowing>);
    impl<'a> Visit<'a> for Tags<'_> {
        fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
            if let JSXElementName::IdentifierReference(identifier) = name {
                self.1.push(self.0.get(identifier.node_id()).unwrap());
            }
        }
    }
    let mut tags = Tags(facts.builtin_shadowing(), Vec::new());
    tags.visit_program(&module.program);
    use Shadowing::*;
    // Values shadow (an enum and a namespace too); a type-only import or an interface does not.
    assert_eq!(
        tags.1,
        [
            Unshadowed, Shadowed, Unshadowed, Unshadowed, Shadowed, Unshadowed, Unshadowed,
            Shadowed
        ]
    );
}
