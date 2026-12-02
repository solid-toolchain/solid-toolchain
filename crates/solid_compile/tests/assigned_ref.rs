//! `solid_plan::assigned_ref` (what `solid/no-unassigned-vars` counts as an assignment) agrees
//! with what the DOM and universal transforms write: for each element kind and `ref`
//! value form, the output assigns the variable exactly when the fact names it.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttributeItem, JSXAttributeValue, Statement};
use solid_compile::{DomOptions, Generate, TransformOptions, UniversalOptions};
use solid_kernel::Document;

fn dom() -> DomOptions<'static> {
    DomOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        context_to_custom_elements: true,
        omit_quotes: true,
        omit_attribute_spacing: true,
        inline_styles: true,
        omit_nested_closing_tags: false,
        omit_last_closing_tag: true,
        validate: true,
        wrap_conditionals: true,
        effect_wrapper: Some("effect"),
        dev: false,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: false,
        location_base: None,
        component_names: false,
    }
}

/// The fact on the one `ref` of `source`'s `const a = <tag ref={...} />`.
fn fact(source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse(&allocator, &Document::new(source, "a.tsx")).unwrap();
    let Some(Statement::VariableDeclaration(declaration)) = module.program.body.last() else {
        panic!("{source}");
    };
    let Some(Expression::JSXElement(element)) = &declaration.declarations[0].init else {
        panic!("{source}");
    };
    let opening = &element.opening_element;
    opening.attributes.iter().any(|item| {
        matches!(item, JSXAttributeItem::Attribute(attribute)
        if attribute.is_identifier("ref")
            && matches!(&attribute.value, Some(JSXAttributeValue::ExpressionContainer(container))
                if container.expression.as_expression().is_some_and(|value| {
                    solid_plan::assigned_ref(&opening.name, value)
                        .is_some_and(|target| target.name == "el")
                })))
    })
}

fn compile(source: &str, generate: Generate<'_>) -> String {
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        filename: Some("a.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
        server_directive: Some("use server"),
    };
    solid_compile::transform(source, &options)
        .unwrap_or_else(|error| panic!("{source}: {}", error.message))
        .code
}

/// Whether `code` assigns `el` (`el = `, not `_el$ = ` or `x.el = `).
fn assigns_el(code: &str) -> bool {
    code.match_indices("el = ").any(|(at, _)| {
        !code[..at].chars().next_back().is_some_and(|before| {
            before.is_ascii_alphanumeric() || matches!(before, '_' | '$' | '.')
        })
    })
}

#[test]
fn agrees_with_the_transforms() {
    let mut assigned = 0;
    let mut cases = 0;
    for tag in ["div", "my-el", "Comp", "ui.Comp", "_comp", "Dynamic"] {
        for value in [
            "el",
            "(el)",
            "el!",
            "el as any",
            "(el as any)!",
            "el satisfies any",
            "(el satisfies any)!",
            "[el]",
            "[el, f]",
            "c ? el : f",
            "() => el",
            "el ?? f",
            "el.current",
        ] {
            let source =
                format!("let el: any; let f: any, c: any;\nconst a = <{tag} ref={{{value}}} />;");
            let expected = fact(&source);
            assigned += usize::from(expected);
            cases += 1;
            for (mode, generate) in [
                ("dom", Generate::Dom(dom())),
                (
                    "universal",
                    Generate::Universal(UniversalOptions {
                        module_name: "r-custom",
                        effect_wrapper: Some("effect"),
                        memo_wrapper: Some("memo"),
                        wrap_conditionals: true,
                    }),
                ),
            ] {
                let code = compile(&source, generate);
                assert_eq!(assigns_el(&code), expected, "{mode}: {source}\n{code}");
            }
        }
    }
    assert_eq!(cases, 78);
    assert!(assigned > 20, "{assigned}");
}
