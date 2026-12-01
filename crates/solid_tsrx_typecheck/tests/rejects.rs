//! The projection rejects what the compile rejects, with the compile's error: the engine's
//! strict parse (not its editor recovery), the semantic IR, the style plan and the lowering all
//! run before anything is projected. Both entry points, and against `solid_tsrx::lower_module`.

use oxc_allocator::Allocator;
use solid_tsrx_typecheck::{
    TsrxTypecheckProjectionOptions, project_tsrx_for_mapper, project_tsrx_for_typecheck,
};

fn rejects(source: &str, expected: &str) {
    let options = TsrxTypecheckProjectionOptions::default();
    let mapper = project_tsrx_for_mapper(source, &options).expect_err("the mapper projection");
    let typecheck =
        project_tsrx_for_typecheck(source, &options).expect_err("the typecheck projection");
    let allocator = Allocator::default();
    let compile = solid_tsrx::lower_module(
        &allocator,
        source,
        Some("input.tsrx"),
        solid_tsrx::DEFAULT_MODULE_NAME,
    )
    .err()
    .expect("the compile's frontend");
    assert_eq!(compile.message, expected, "{source}");
    assert_eq!(mapper.message, expected, "{source}");
    assert_eq!(typecheck.message, expected, "{source}");
    assert_eq!(mapper.kind, typecheck.kind);
}

/// Probe `tsrx-error-unclosed-if`: the editor recovery used to project it (the mapper reported
/// only an implicit-any), the compile stops at the end of the file.
#[test]
fn an_unclosed_if_is_the_compile_error() {
    rejects(
        include_str!("../../solid_diff/probes/tsrx-error-unclosed-if.tsrx"),
        "Expected `}` but found `EOF` (6:0)",
    );
}

/// Probe `tsrx-error-unicode`: the editor recovery used to project the body as `return null`.
#[test]
fn an_unclosed_test_after_non_ascii_is_the_compile_error() {
    rejects(
        include_str!("../../solid_diff/probes/tsrx-error-unicode.tsrx"),
        "malformed TSRX at byte 138: expected a matching delimiter (7:0)",
    );
}

/// The lowering's own checks run too: a block whose setup statements end without rendered
/// output is the compile's error, at the block.
#[test]
fn a_setup_only_block_is_the_compile_error() {
    rejects(
        "export function View({ a }) @{\n  <div>\n    @if (a) {\n      rturn;\n    }\n  </div>\n}\n",
        "A TSRX @if block with setup statements must end with rendered output (3:12)",
    );
    rejects(
        "export function View({ rows }) @{\n  @for (const row of rows) {\n    <p>{row}</p>\n  } @empty {\n    const x = 1;\n  }\n}\n",
        "A TSRX @empty block with setup statements must end with rendered output (4:11)",
    );
}

/// What the engine leniently accepts but the scaffold parse rejects (a union without `|`) is
/// rejected too, with the scaffold parse's error.
#[test]
fn a_scaffold_parse_error_is_the_compile_error() {
    rejects(
        "interface User {\n  role: \"admin\"  \"member\";\n}\nexport function P() @{\n  <p />\n}\n",
        "Expected a semicolon or an implicit semicolon after a statement, but found none",
    );
}
