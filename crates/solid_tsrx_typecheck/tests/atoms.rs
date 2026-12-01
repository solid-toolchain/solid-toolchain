//! What each generated construct stands for: [`project_tsrx_for_mapper`]'s atoms point the
//! generated `<__tsrx_*>` tags at their `@` keywords (the alias is the head atom, the `<` a plain
//! one), the generated attributes at the authored
//! expressions they carry, the code-block scaffolding at `@{`, and the helper imports at each
//! helper's first use. Verbatim runs are equal text on both sides.

use solid_tsrx_typecheck::{
    SpanKind, TsrxMapperProjection, TsrxTypecheckProjectionOptions, project_tsrx_for_mapper,
    project_tsrx_for_typecheck,
};

fn project(source: &str) -> TsrxMapperProjection {
    project_tsrx_for_mapper(source, &TsrxTypecheckProjectionOptions::default())
        .unwrap_or_else(|error| panic!("{}", error.message))
}

/// `(generated text, authored text, head)` of every atom, in virtual order.
fn atoms<'s>(
    projection: &'s TsrxMapperProjection,
    source: &'s str,
) -> Vec<(&'s str, &'s str, bool)> {
    projection
        .segments
        .iter()
        .filter_map(|segment| match segment.kind {
            SpanKind::Atom { head } => Some((
                &projection.code[segment.generated_start as usize..segment.generated_end as usize],
                &source[segment.source_start as usize..segment.source_end as usize],
                head,
            )),
            SpanKind::Verbatim | SpanKind::Alias => None,
        })
        .collect()
}

/// The authored text of the atom whose generated text is exactly `generated` (the first one).
fn target<'s>(atoms: &[(&str, &'s str, bool)], generated: &str) -> &'s str {
    atoms
        .iter()
        .find(|(text, _, _)| *text == generated)
        .map(|(_, authored, _)| *authored)
        .unwrap_or_else(|| panic!("no atom {generated:?} in {atoms:#?}"))
}

fn check_segments(projection: &TsrxMapperProjection, source: &str) {
    let mut end = 0;
    for segment in &projection.segments {
        assert!(segment.generated_start >= end, "{segment:?} overlaps");
        end = segment.generated_end;
        // An alias is the authored text too, in another role.
        if matches!(segment.kind, SpanKind::Verbatim | SpanKind::Alias) {
            assert_eq!(
                &projection.code[segment.generated_start as usize..segment.generated_end as usize],
                &source[segment.source_start as usize..segment.source_end as usize]
            );
        }
    }
}

#[test]
fn for_loops() {
    let source = "export function L(props: any) @{\n  <ul>\n    @for (const row of props.rows; index i; key row().id) {\n      <li>{i()}</li>\n    } @empty {\n      <p>none</p>\n    }\n  </ul>\n}\n";
    let projection = project(source);
    check_segments(&projection, source);
    let atoms = atoms(&projection, source);
    assert!(atoms.contains(&("__tsrx_For0", "@for", true)), "{atoms:#?}");
    assert!(atoms.contains(&("<", "@for", false)), "{atoms:#?}");
    assert_eq!(target(&atoms, " each={"), "props.rows");
    assert_eq!(target(&atoms, " keyed={("), "row().id");
    assert_eq!(target(&atoms, " fallback={"), "@empty");
    assert_eq!(target(&atoms, ", "), "i");
    assert_eq!(
        target(&atoms, "import { For as __tsrx_For0 } from \"solid-js\";"),
        "@for"
    );
    // The closing tag stands for the construct's last `}` (after `@empty`).
    let closing = atoms
        .iter()
        .find(|(text, _, _)| text.ends_with("</__tsrx_For0>"))
        .unwrap();
    assert_eq!(closing.1, "}");
}

#[test]
fn if_chains() {
    let source = "export function I(props: any) @{\n  <div>\n    @if (props.a) {\n      <p />\n    } @else if (props.b) {\n      <i />\n    } @else {\n      <b />\n    }\n  </div>\n}\nexport const S = (props: any) => @if (props.c) { <p /> };\n";
    let projection = project(source);
    check_segments(&projection, source);
    let atoms = atoms(&projection, source);
    assert!(
        atoms.contains(&("__tsrx_Switch0", "@if", true)),
        "{atoms:#?}"
    );
    assert!(atoms.contains(&("__tsrx_Match0", "@if", true)));
    assert!(atoms.contains(&("__tsrx_Match0", "@else if", true)));
    assert!(atoms.contains(&("__tsrx_Show0", "@if", true)));
    assert_eq!(target(&atoms, " fallback={"), "@else");
    let tests = atoms
        .iter()
        .filter(|(text, _, _)| *text == " when={")
        .map(|(_, authored, _)| *authored)
        .collect::<Vec<_>>();
    assert_eq!(tests, ["props.a", "props.b", "props.c"]);
}

#[test]
fn switches() {
    let source = "export function W(props: any) @{\n  <div>\n    @switch (props.k) {\n      @case 1: { <p /> }\n      @default: { <i /> }\n    }\n  </div>\n}\n";
    let projection = project(source);
    check_segments(&projection, source);
    let atoms = atoms(&projection, source);
    assert!(
        atoms.contains(&("__tsrx_Switch0", "@switch", true)),
        "{atoms:#?}"
    );
    assert!(atoms.contains(&("__tsrx_Match0", "@case", true)));
    assert_eq!(target(&atoms, " fallback={"), "@default");
    // The comparison's scaffolding stands for the case head.
    assert_eq!(target(&atoms, " when={("), "@case 1:");
    assert_eq!(target(&atoms, ") === ("), "@case 1:");
    assert_eq!(target(&atoms, ")}>"), "@case 1:");
}

#[test]
fn try_blocks() {
    let source = "export function T(props: any) @{\n  <div>\n    @try {\n      <p />\n    } @pending {\n      <i />\n    } @catch (err, reset) {\n      <b>{err().message}</b>\n    }\n  </div>\n}\n";
    let projection = project(source);
    check_segments(&projection, source);
    let atoms = atoms(&projection, source);
    assert!(
        atoms.contains(&("__tsrx_Errored0", "@try", true)),
        "{atoms:#?}"
    );
    assert!(atoms.contains(&("__tsrx_Loading0", "@pending", true)));
    assert_eq!(target(&atoms, " fallback={("), "@catch");
    // The error binding is authored text, copied verbatim.
    let binding = projection
        .segments
        .iter()
        .find(|segment| {
            segment.kind == SpanKind::Verbatim
                && &projection.code
                    [segment.generated_start as usize..segment.generated_end as usize]
                    == "err"
        })
        .expect("the binding is verbatim");
    assert_eq!(
        &source[binding.source_start as usize..binding.source_end as usize],
        "err"
    );
}

#[test]
fn code_blocks() {
    let source = "export function B(props: any) @{\n  const n = 1;\n  <p>{n}</p>\n}\nexport const E = () => <div>{@{ const s = 1; <b>{s}</b> }}</div>;\n";
    let projection = project(source);
    check_segments(&projection, source);
    let atoms = atoms(&projection, source);
    assert_eq!(target(&atoms, "{\n"), "@{");
    assert_eq!(target(&atoms, "(() => {\n"), "@{");
    assert_eq!(target(&atoms, ";\n})()"), "}");
    assert_eq!(target(&atoms, "return "), "<p>{n}</p>");
}

#[test]
fn dynamic_tags_and_shorthand_props() {
    let source = "export function D(props: any) @{\n  const title = 1;\n  <div>\n    <{props.as} />\n    <input {title} />\n  </div>\n}\n";
    let projection = project(source);
    check_segments(&projection, source);
    assert!(
        projection
            .code
            .contains("<__tsrx_Dynamic0 component={props.as}/>"),
        "{}",
        projection.code
    );
    assert!(
        projection.code.contains("<input title={title} />"),
        "{}",
        projection.code
    );
    let atoms = atoms(&projection, source);
    assert!(
        atoms.contains(&("__tsrx_Dynamic0", "{props.as}", true)),
        "{atoms:#?}"
    );
    assert_eq!(target(&atoms, " component={"), "props.as");
    assert_eq!(target(&atoms, "="), "{title}");
    // The attribute name is an alias of the authored identifier, the value its verbatim copy:
    // an edit (a rename) can only go through the value.
    let title = source.find("{title}").unwrap() as u32 + 1;
    let copies: Vec<_> = projection
        .segments
        .iter()
        .filter(|segment| segment.source_start <= title && title + 5 <= segment.source_end)
        .map(|segment| segment.kind)
        .filter(|kind| matches!(kind, SpanKind::Verbatim | SpanKind::Alias))
        .collect();
    assert_eq!(copies, [SpanKind::Alias, SpanKind::Verbatim]);
    // `Dynamic` is deprecated: the helper is declared over `dynamic` and the non-deprecated
    // types, and stands for the tag's first use like an import.
    let header = "import { dynamic as __tsrx_dynamic0, type ComponentProps as __tsrx_ComponentProps0, type ValidComponent as __tsrx_ValidComponent0 } from \"@solidjs/web\";\n\
        declare function __tsrx_Dynamic0<T extends __tsrx_ValidComponent0>(props: { [K in keyof __tsrx_ComponentProps0<T>]: __tsrx_ComponentProps0<T>[K] } & { component: T | null | undefined | false; __tsrx_closing?: unknown }): ReturnType<ReturnType<typeof __tsrx_dynamic0>>;\n";
    assert!(projection.code.starts_with(header), "{}", projection.code);
    assert!(
        !projection.code.contains("Dynamic as"),
        "{}",
        projection.code
    );
    for line in header.lines() {
        assert_eq!(target(&atoms, line), "{props.as}");
    }
}

#[test]
fn a_dynamic_tags_closing_expression_is_a_second_copy() {
    let source = "export function D(props: any) @{\n  <div>\n    <{props.as} class=\"a\">text</{props.as}>\n  </div>\n}\n";
    let projection = project(source);
    check_segments(&projection, source);
    assert!(
        projection.code.contains(
            "<__tsrx_Dynamic0 component={props.as} __tsrx_closing={props.as} class=\"a\">text</__tsrx_Dynamic0>"
        ),
        "{}",
        projection.code
    );
    // Each `props.as` is copied verbatim from its own tag, the closing one after `</{`.
    let closing = source.rfind("props.as").unwrap() as u32;
    let copies: Vec<_> = projection
        .segments
        .iter()
        .filter(|segment| {
            segment.kind == SpanKind::Verbatim
                && &projection.code
                    [segment.generated_start as usize..segment.generated_end as usize]
                    == "props.as"
        })
        .map(|segment| segment.source_start)
        .collect();
    assert_eq!(copies, [source.find("props.as").unwrap() as u32, closing]);
    let atoms = atoms(&projection, source);
    assert_eq!(target(&atoms, " __tsrx_closing={"), "props.as");
}

#[test]
fn helper_imports_keep_the_prologue_and_leading_comments_first() {
    let source = "#!/usr/bin/env node\n/** @jsxImportSource solid-js */\n\"use client\";\nexport const A = (p: any) => @if (p.a) { <p /> };\n";
    let projection = project(source);
    check_segments(&projection, source);
    assert!(
        projection.code.starts_with("#!/usr/bin/env node\n/** @jsxImportSource solid-js */\n\"use client\";\nimport { Show as __tsrx_Show0 } from \"solid-js\";\n"),
        "{}",
        projection.code
    );
    // The same text is what the source-map path parses and prints.
    let printed = project_tsrx_for_typecheck(source, &TsrxTypecheckProjectionOptions::default())
        .unwrap()
        .code;
    assert!(
        printed.contains("\"use client\";\nimport { Show as __tsrx_Show0 }"),
        "{printed}"
    );
}

#[test]
fn aliases_avoid_authored_names() {
    let source = "const __tsrx_For0 = 1; const s = \"__tsrx_For1\"; const __tsrx_For10 = 2;\nexport const A = (p: any) => <ul>@for (const x of p.xs) { <li>{x}</li> }</ul>;\n";
    let projection = project(source);
    check_segments(&projection, source);
    assert!(
        projection.code.contains("For as __tsrx_For2 }"),
        "{}",
        projection.code
    );
}

/// A bare `@catch` binds the compile's generated name, which no authored word takes: the block's
/// `_e` is the user's binding, not the error accessor.
#[test]
fn a_bare_catch_binds_the_compile_s_name() {
    let source = "export function Bare() @{\n  const _e = \"user\";\n  @try {\n    <p />\n  } @catch {\n    <p>{_e}</p>\n  }\n}";
    let projection = project(source);
    assert!(
        projection.code.contains("fallback={(_e2) => ("),
        "{}",
        projection.code
    );
    let projection = project("export const View = () => @try { <p /> } @catch { <p>x</p> };");
    assert!(
        projection.code.contains("fallback={(_e) => ("),
        "{}",
        projection.code
    );
}
