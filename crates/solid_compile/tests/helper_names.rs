//! Issue #359: a module that already spells a helper's generated local (`_$insert`,
//! `_$template`, `_$ssr`, …) gets the helper under a fresh local (`_$insert2`), in every mode.
//! The official @solidjs/compiler 2.0.3 never renames a helper: it declares the name twice (a
//! user import or top-level binding, an early error), or calls the user's binding where one
//! shadows it (a nested binding or a parameter), or captures the global the user reads. Its
//! generated variables (`_tmpl$`, `_el$`, `_v$`, `_self$`) it already numbers past the module's
//! names, as this compiler does.
//!
//! Each case compiles a module using many helpers once as is, takes every helper local its
//! output imports, then compiles it again with all of them spelled in one collision class, and
//! checks the output: no early error, and every helper local names exactly one binding (its
//! import) with no unresolved read; the user's own names print as written.

use oxc_allocator::Allocator;
use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
use solid_compile::{
    DomOptions, DynamicOptions, Generate, SsrOptions, TransformOptions, UniversalOptions, transform,
};

fn dom(hydratable: bool) -> DomOptions<'static> {
    dom_with(hydratable, false)
}

fn dom_with(hydratable: bool, dev: bool) -> DomOptions<'static> {
    DomOptions {
        module_name: "@solidjs/web",
        hydratable,
        context_to_custom_elements: true,
        omit_quotes: true,
        omit_attribute_spacing: true,
        inline_styles: true,
        omit_nested_closing_tags: false,
        omit_last_closing_tag: true,
        validate: true,
        wrap_conditionals: true,
        effect_wrapper: Some("effect"),
        dev,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: dev,
        location_base: None,
        component_names: dev,
    }
}

fn ssr(hydratable: bool) -> SsrOptions<'static> {
    ssr_with(hydratable, false)
}

fn ssr_with(hydratable: bool, dev: bool) -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev,
    }
}

const ELEMENTS: &[&str] = &["mesh", "group"];

/// Every output mode, with `<Show>` lowered and not (the built-in then imported).
fn modes(elements: &[String]) -> Vec<(&'static str, Generate<'_>, bool)> {
    modes_with(elements, false)
}

/// [`modes`], development builds (`dev`, binding and component names) where `dev`.
fn modes_with(elements: &[String], dev: bool) -> Vec<(&'static str, Generate<'_>, bool)> {
    let (dom, ssr) = (
        |hydratable| dom_with(hydratable, dev),
        |hydratable| ssr_with(hydratable, dev),
    );
    let mut modes = Vec::new();
    for lower_show in [true, false] {
        modes.extend([
            ("dom", Generate::Dom(dom(false)), lower_show),
            ("dom-hydratable", Generate::Dom(dom(true)), lower_show),
            ("ssr", Generate::Ssr(ssr(false)), lower_show),
            ("ssr-hydratable", Generate::Ssr(ssr(true)), lower_show),
            (
                "universal",
                Generate::Universal(UniversalOptions {
                    module_name: "r-custom",
                    effect_wrapper: Some("effect"),
                    memo_wrapper: Some("memo"),
                    wrap_conditionals: true,
                }),
                lower_show,
            ),
            (
                "dynamic",
                Generate::Dynamic(DynamicOptions {
                    dom: dom(false),
                    module_name: "r-custom",
                    elements,
                }),
                lower_show,
            ),
        ]);
    }
    modes
}

fn options<'o>(
    generate: Generate<'o>,
    built_ins: &'o [String],
    lower_show: bool,
) -> TransformOptions<'o> {
    options_with(generate, built_ins, lower_show, Default::default())
}

fn options_with<'o>(
    generate: Generate<'o>,
    built_ins: &'o [String],
    lower_show: bool,
    passes: solid_compile::Passes<'o>,
) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show,
        generate,
        passes,
    }
}

/// JSX reaching many helpers in every mode: attributes, styles, events, refs, spreads, holes,
/// components, built-ins, conditionals, and (in dynamic mode) the universal renderer's
/// elements beside the DOM's.
const BODY: &str = r#"<div class={c()} style={{ color: c() }} title={t()} onClick={h} onInput={[h, d]} ref={r} {...rest}>
    {a()}
    <Comp x={y()} {...p} ref={r2}>{b()}</Comp>
    <For each={l()}>{(i) => <b>{i}</b>}</For>
    <Show when={a()} fallback={<i />}>{c() ? <u /> : <s />}</Show>
    <input value={v()} checked={k()} />
    <Comp><mesh scale={y()}>{a()}<group /></mesh></Comp>
  </div>"#;

/// The local names the output's runtime imports bind (`r-custom`, `@solidjs/web`).
fn helper_locals(code: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, code, oxc_span::SourceType::mjs()).parse();
    let mut locals = Vec::new();
    for statement in &parsed.program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if !matches!(
            import.source.value.as_str(),
            Some("@solidjs/web" | "r-custom" | "solid-refresh")
        ) {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier {
                locals.push(specifier.local.name.to_string());
            }
        }
    }
    locals
}

/// `code` has no early error and each helper local it imports names one binding and no
/// unresolved read.
fn assert_helpers_unique(code: &str, context: &str) {
    let allocator = Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, code, oxc_span::SourceType::mjs()).parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "{context}: {:?}\n{code}",
        parsed.diagnostics
    );
    let semantic = oxc_semantic::SemanticBuilder::new()
        .with_check_syntax_error(true)
        .build(&parsed.program);
    assert!(
        semantic.diagnostics.is_empty(),
        "{context}: {:?}\n{code}",
        semantic.diagnostics
    );
    let scoping = semantic.semantic.scoping();
    for local in helper_locals(code) {
        let bindings = scoping
            .symbol_names()
            .filter(|name| *name == local.as_str())
            .count();
        assert_eq!(
            bindings, 1,
            "{context}: `{local}` binds {bindings} names\n{code}"
        );
        assert!(
            !scoping
                .root_unresolved_references()
                .contains_key(local.as_str()),
            "{context}: `{local}` also reads a global\n{code}"
        );
    }
}

fn compile(source: &str, options: &TransformOptions<'_>, context: &str) -> String {
    transform(source, options)
        .unwrap_or_else(|error| panic!("{context}: {}\n{source}", error.message))
        .code
}

/// The collision classes, each a module spelling every one of `names`, around `body`.
fn collisions(names: &[String], body: &str) -> Vec<(&'static str, String)> {
    let list = names.join(", ");
    let uses = names
        .iter()
        .map(|name| format!("use({name});"))
        .collect::<String>();
    let declared = names
        .iter()
        .map(|name| format!("{name} = 0"))
        .collect::<Vec<_>>()
        .join(", ");
    let read = names.join(" + ");
    vec![
        (
            "import",
            format!("import {{ {list} }} from \"x\";\n{uses}\nexport const A = () => {body};\n"),
        ),
        (
            "top-level",
            format!("const {declared};\n{uses}\nexport const A = () => {body};\n"),
        ),
        (
            "export",
            format!("export const {declared};\nexport const A = () => {body};\n"),
        ),
        (
            "nested",
            format!(
                "export function A() {{\n  const {declared};\n  {uses}\n  return {body};\n}}\n"
            ),
        ),
        (
            "nested block",
            format!(
                "export function A() {{\n  {{ let {declared}; {uses} }}\n  return {body};\n}}\n"
            ),
        ),
        (
            "parameter",
            format!("export function A({list}) {{\n  return {body};\n}}\n"),
        ),
        (
            "global read",
            format!("export const A = () => <section>{{{read}}}{body}</section>;\n"),
        ),
    ]
}

#[test]
fn a_helper_local_the_module_spells_is_renamed_in_every_mode_and_class() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|&e| e.to_owned()).collect();
    for (mode, generate, lower_show) in modes(&elements) {
        let options = options(generate, &built_ins, lower_show);
        let context = format!("{mode}, lower_show {lower_show}");
        let clean = compile(
            &format!("export const A = () => {BODY};\n"),
            &options,
            &context,
        );
        let names = helper_locals(&clean);
        assert!(
            names.len() >= 4,
            "{context}: too few helpers to test\n{clean}"
        );
        for (class, source) in collisions(&names, BODY) {
            let context = format!("{context}, {class}");
            let code = compile(&source, &options, &context);
            assert_helpers_unique(&code, &context);
            // Every helper was renamed, and the user's names print as written.
            for name in &names {
                assert!(
                    !helper_locals(&code).contains(name),
                    "{context}: `{name}` still imported\n{code}"
                );
                assert!(
                    code.contains(name.as_str()),
                    "{context}: `{name}` lost\n{code}"
                );
            }
        }
    }
}

/// Review of #359: the same in development builds (dev-only helpers and labels, binding and
/// component names) and behind the passes `transform` runs first (source names, `lazy`, and
/// refresh, which imports `$$component`, `$$registry`, `$$refresh` and declares `_REGISTRY`):
/// the module also spells refresh's names, and every one is renamed.
#[test]
fn a_helper_local_is_renamed_in_development_and_behind_refresh() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|&e| e.to_owned()).collect();
    let passes = solid_compile::Passes {
        source_names: Some(Default::default()),
        lazy: true,
        refresh: Some(solid_compile::RefreshPass {
            bundler: solid_compile::Bundler::Vite,
            fix_render: true,
            granular: true,
            import_source: None,
            root: None,
        }),
    };
    for (mode, generate, lower_show) in modes_with(&elements, true) {
        let options = options_with(generate, &built_ins, lower_show, passes);
        let context = format!("{mode} dev + refresh, lower_show {lower_show}");
        let clean = compile(
            &format!("export const A = () => {BODY};\n"),
            &options,
            &context,
        );
        let mut names = helper_locals(&clean);
        assert!(
            names.iter().any(|name| name == "_$$component"),
            "{context}: refresh did not run\n{clean}"
        );
        names.push("_REGISTRY".to_owned());
        for (class, source) in collisions(&names, BODY) {
            let context = format!("{context}, {class}");
            let code = compile(&source, &options, &context);
            assert_helpers_unique(&code, &context);
            for name in &names {
                assert!(
                    !helper_locals(&code).contains(name),
                    "{context}: `{name}` still imported\n{code}"
                );
            }
            // A component refresh registers (not `A` of many parameters) gets a fresh registry.
            if code.contains("$$component as") {
                assert!(code.contains("const _REGISTRY2 ="), "{context}\n{code}");
            }
        }
    }
}

/// A component tag that spells a helper's local is the user's binding, not the helper.
#[test]
fn a_tag_spelling_a_helper_local_stays_the_users() {
    let built_ins = solid_compile::default_built_ins();
    let source = "const _$insert = (p) => p.children, _$createComponent = { X: (p) => p.children };\nexport const A = () => <div><_$insert>{a()}</_$insert><_$createComponent.X>{b()}</_$createComponent.X></div>;\n";
    let elements: Vec<String> = Vec::new();
    for (mode, generate, lower_show) in modes(&elements) {
        if !lower_show {
            continue;
        }
        let options = options(generate, &built_ins, lower_show);
        let code = compile(source, &options, mode);
        assert_helpers_unique(&code, mode);
        assert!(
            code.contains("_$createComponent(_$insert,")
                || code.contains("_$createComponent2(_$insert,")
                || code.contains("_$insert(new ")
                || code.contains("_$insert({"),
            "{mode}: the tag is not the user's `_$insert`\n{code}"
        );
        assert!(code.contains("_$createComponent.X"), "{mode}\n{code}");
    }
}

/// The fuzz gate's finding (#679): `import { _$insert } from 'solid-js'` beside the DOM output's
/// own `insert`.
#[test]
fn the_fuzz_finding_compiles_to_one_insert_binding() {
    let built_ins = solid_compile::default_built_ins();
    let source = "import { For } from 'solid-js'\nimport { _$insert } from 'solid-js'\nexport function Posts() {\n  return <ul><For each={posts()}>{(post) => <li>{post.title}</li>}</For><svg onClick={() => go()}>{fn() && <b />}</svg></ul>\n}\n";
    for (mode, generate) in [
        ("dom", Generate::Dom(dom(false))),
        ("dom-hydratable", Generate::Dom(dom(true))),
        ("ssr", Generate::Ssr(ssr(false))),
    ] {
        let options = options(generate, &built_ins, true);
        let code = compile(source, &options, mode);
        assert_helpers_unique(&code, mode);
        assert!(
            code.contains("import { _$insert } from \"solid-js\""),
            "{mode}\n{code}"
        );
        if mode.starts_with("dom") {
            assert!(
                code.contains("import { insert as _$insert2 }"),
                "{mode}\n{code}"
            );
        }
    }
}
