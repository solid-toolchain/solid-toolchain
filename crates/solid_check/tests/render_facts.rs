//! The render facts through the check context ([`solid_check::CheckCx::render`]): a rule reads,
//! per element and mode, what the compiler writes; over the host's plans when a rule declares
//! `Needs::PLANS`, otherwise over plans the context builds on first use (the same answers).

use oxc_allocator::Allocator;
use oxc_ast::ast::JSXElement;
use oxc_ast::ast::JSXElementName;
use solid_check::{Check, CheckCx, Needs, RuleSetting, Visits};
use solid_kernel::{Severity, SourceType};
use solid_plan::effective::{Mode, WritePath};
use solid_semantic::AnalysisOptions;

/// Reports each `<a>` attribute some mode drops, naming the modes; and, at the element, when
/// the server does not render it.
/// `declares`: whether it declares `Needs::PLANS` (the host then passes its plans).
struct DroppedAttributes {
    declares: bool,
}

impl Check for DroppedAttributes {
    fn rule(&self) -> &'static str {
        "solid/test-dropped-attributes"
    }
    fn description(&self) -> &'static str {
        "test"
    }
    fn needs(&self) -> Needs {
        if self.declares {
            Needs::JSX | Needs::PLANS
        } else {
            Needs::JSX
        }
    }
    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }
    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let JSXElementName::Identifier(tag) = &element.opening_element.name else {
            return;
        };
        if tag.name != "a" {
            return;
        }
        let render = cx
            .render()
            .expect("the host's plans, or planned on first use");
        let node = element.node_id();
        if render.in_root_tree(node, Mode::Ssr) == Some(false) {
            cx.report(element.span, "not rendered on the server", Vec::new());
        }
        let mut reports = Vec::new();
        for mode in [Mode::Dom, Mode::Ssr] {
            let effective = render.effective(node, mode).expect("a planned element");
            for attribute in &effective.attributes {
                if !attribute.is_final() {
                    reports.push((attribute.span, format!("{mode:?} {:?}", attribute.fate)));
                } else if mode == Mode::Dom
                    && attribute
                        .writes
                        .iter()
                        .all(|write| write.path == WritePath::Template)
                {
                    reports.push((attribute.span, "final in the template".to_owned()));
                }
            }
        }
        for (span, message) in reports {
            cx.report(span, message, Vec::new());
        }
    }
}

static DECLARED: DroppedAttributes = DroppedAttributes { declares: true };
static UNDECLARED: DroppedAttributes = DroppedAttributes { declares: false };

fn messages(source: &str, plans: bool) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    // A check-only host computes what the rules read, and the planning's facts only to plan.
    let needs = if plans {
        solid_check::NEEDS | Needs::STATIC_VALUES | Needs::SHOW
    } else {
        solid_check::NEEDS
    };
    let facts = solid_semantic::analyze(&module, needs, &options);
    let rule: &'static DroppedAttributes = if plans { &DECLARED } else { &UNDECLARED };
    let built = plans.then(|| solid_plan::build(&module, &facts, &options).unwrap());
    solid_check::run(
        &module,
        &facts,
        built.as_ref(),
        &options,
        &[RuleSetting::new(rule, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| {
        let text = &source[diagnostic.span.start as usize..diagnostic.span.end as usize];
        format!("{text}: {}", diagnostic.message)
    })
    .collect()
}

#[test]
fn a_rule_reads_the_render_facts_per_mode() {
    let source = r#"const v = <div onClick={() => go(<a href="/x" />)}>
        <a href="/a" href={b()} onClick={f} prop:title="t" id="i" />
    </div>;"#;
    assert_eq!(
        messages(source, true),
        [
            r#"<a href="/x" />: not rendered on the server"#,
            r#"href="/x": final in the template"#,
            r#"href="/x": Ssr Unknown { evaluated: Some(false) }"#,
            r#"href="/a": Dom Unknown { evaluated: Some(false) }"#,
            r#"href="/a": Ssr Unknown { evaluated: Some(false) }"#,
            r#"href={b()}: Dom Unknown { evaluated: Some(true) }"#,
            r#"href={b()}: Ssr Unknown { evaluated: Some(true) }"#,
            r#"onClick={f}: Dom Unknown { evaluated: Some(true) }"#,
            r#"onClick={f}: Ssr Unknown { evaluated: Some(false) }"#,
            r#"prop:title="t": Dom Unknown { evaluated: Some(true) }"#,
            r#"prop:title="t": Ssr Omitted(ClientProperty)"#,
            r#"id="i": final in the template"#,
        ]
    );
    // Without the host's plans (a run where no rule declares them) the context plans the
    // module on first use, as the compile does: the same answers.
    assert_eq!(messages(source, false), messages(source, true));
}
