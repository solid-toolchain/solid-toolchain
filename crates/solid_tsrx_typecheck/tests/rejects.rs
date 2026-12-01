//! A module the compile rejects reports the compile's error, never another: the engine's strict
//! parse, the semantic IR, the style plan and the lowering all run first. The projection is then
//! that of the engine's editor recovery, served with the error so an editor keeps the module's
//! types, or the error alone when the recovery fails. Both entry points, against
//! `solid_tsrx::lower_module`.

use oxc_allocator::Allocator;
use solid_tsrx_typecheck::{
    TsrxTypecheckProjectionOptions, project_tsrx_for_mapper, project_tsrx_for_typecheck,
};

/// The compile's error for `source`, whose message must be `expected`.
fn compile_error(source: &str, expected: &str) -> String {
    let allocator = Allocator::default();
    let compile = solid_tsrx::lower_module(
        &allocator,
        source,
        Some("input.tsrx"),
        solid_tsrx::DEFAULT_MODULE_NAME,
    )
    .err()
    .expect("the compile's frontend rejects it");
    assert_eq!(compile.message, expected, "{source}");
    compile.message
}

/// The compile rejects `source` with `expected`; both entry points serve the editor recovery's
/// projection (the mapper's text is `virtual_text`) with that error.
fn recovers(source: &str, expected: &str, virtual_text: &str) {
    let compile = compile_error(source, expected);
    let options = TsrxTypecheckProjectionOptions::default();
    let mapper = project_tsrx_for_mapper(source, &options).expect("the mapper's recovery");
    assert_eq!(
        mapper.error.map(|error| error.message),
        Some(compile.clone()),
        "{source}"
    );
    assert_eq!(mapper.code, virtual_text, "{source}");
    let typecheck = project_tsrx_for_typecheck(source, &options).expect("the typecheck recovery");
    assert_eq!(
        typecheck.error.map(|error| error.message),
        Some(compile),
        "{source}"
    );
}

/// The compile rejects `source` with `expected`, and so do both entry points: the recovery fails
/// too.
fn rejects(source: &str, expected: &str) {
    let compile = compile_error(source, expected);
    let options = TsrxTypecheckProjectionOptions::default();
    let mapper = project_tsrx_for_mapper(source, &options).expect_err("the mapper projection");
    let typecheck =
        project_tsrx_for_typecheck(source, &options).expect_err("the typecheck projection");
    assert_eq!(mapper.message, compile, "{source}");
    assert_eq!(typecheck.message, compile, "{source}");
    assert_eq!(mapper.kind, typecheck.kind);
}

/// Probe `tsrx-error-unclosed-if`: the compile stops at the end of the file; the recovery closes
/// the `@if`.
#[test]
fn an_unclosed_if_recovers_with_the_compile_error() {
    recovers(
        include_str!("../../solid_diff/probes/tsrx-error-unclosed-if.tsrx"),
        "Expected `}` but found `EOF` (6:0)",
        "// Parse error: an unclosed `@if`.\nimport { Show as __tsrx_Show0 } from \"solid-js\";\nexport function View({ a }) {\nreturn <__tsrx_Show0 when={a}><div /></__tsrx_Show0>;\n}",
    );
}

/// Probe `tsrx-error-unicode`: the recovery drops the malformed `@if`, the rest of the module
/// keeps its types.
#[test]
fn an_unclosed_test_after_non_ascii_recovers_with_the_compile_error() {
    recovers(
        include_str!("../../solid_diff/probes/tsrx-error-unicode.tsrx"),
        "malformed TSRX at byte 138: expected a matching delimiter (7:0)",
        "// Parse error after a non-ASCII prefix (the UTF-16 route).\nconst é = \"✓✓✓\";\nexport function View() {\nreturn null;\n}",
    );
}

/// The lowering's own checks run too: a block whose setup statements end without rendered
/// output is the compile's error, at the block; the recovery renders `null` after them.
#[test]
fn a_setup_only_block_recovers_with_the_compile_error() {
    recovers(
        "export function View({ a }) @{\n  <div>\n    @if (a) {\n      rturn;\n    }\n  </div>\n}\n",
        "A TSRX @if block with setup statements must end with rendered output (3:12)",
        "import { Show as __tsrx_Show0 } from \"solid-js\";\nexport function View({ a }) {\nreturn <div>\n    <__tsrx_Show0 when={a}>{(() => {\nrturn;\nreturn null;\n})()}</__tsrx_Show0>\n  </div>;\n}\n",
    );
    recovers(
        "export function View({ rows }) @{\n  @for (const row of rows) {\n    <p>{row}</p>\n  } @empty {\n    const x = 1;\n  }\n}\n",
        "A TSRX @empty block with setup statements must end with rendered output (4:11)",
        "import { For as __tsrx_For0 } from \"solid-js\";\nexport function View({ rows }) {\nreturn <__tsrx_For0 each={rows} fallback={(() => {\nconst x = 1;\nreturn null;\n})()}>{(row) => (<p>{row}</p>)}</__tsrx_For0>;\n}\n",
    );
    recovers(
        "export function View({ rows }) @{\n  @for (const row of rows) {\n    const x = row;\n  }\n}\n",
        "A TSRX @for block with setup statements must end with rendered output (2:27)",
        "import { For as __tsrx_For0 } from \"solid-js\";\nexport function View({ rows }) {\nreturn <__tsrx_For0 each={rows}>{(row) => {\nconst x = row;\nreturn null;\n}}</__tsrx_For0>;\n}\n",
    );
}

/// What the engine leniently accepts but the compile's scaffold parse rejects (a union without
/// `|`) is the scaffold parse's error. The engine parsed the module completely, so the mapper
/// serves its projection as it is, the authored syntax error included (the checker reports it
/// too, as in a `.tsx` file); the typecheck projection cannot print it and rejects the module.
#[test]
fn a_scaffold_parse_error_keeps_the_mapper_projection() {
    let source =
        "interface User {\n  role: \"admin\"  \"member\";\n}\nexport function P() @{\n  <p />\n}\n";
    let expected =
        "Expected a semicolon or an implicit semicolon after a statement, but found none";
    let compile = compile_error(source, expected);
    let options = TsrxTypecheckProjectionOptions::default();
    let mapper = project_tsrx_for_mapper(source, &options).expect("the mapper's projection");
    assert_eq!(
        mapper.error.map(|error| error.message),
        Some(compile.clone())
    );
    assert_eq!(
        mapper.code,
        "interface User {\n  role: \"admin\"  \"member\";\n}\nexport function P() {\nreturn <p />;\n}\n"
    );
    assert_eq!(
        project_tsrx_for_typecheck(source, &options)
            .expect_err("the typecheck projection")
            .message,
        compile
    );
}

/// What even the editor recovery cannot parse (an incomplete expression) is the compile's error
/// alone.
#[test]
fn an_unrecoverable_module_is_the_compile_error() {
    rejects(
        "export function App() @{\n  <div>{1 +}</div>\n}\n",
        "Unexpected token (2:11)",
    );
}
