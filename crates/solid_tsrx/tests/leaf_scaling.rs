//! The leaf lookup's cost: each control-flow test, key, binding and setup statement the lowering
//! loads from the scaffold is found once, not by a walk of the whole program per leaf (which
//! cost leaves × nodes; #238, upstream solidjs/solid#5361).

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::fmt::Write as _;

use oxc_allocator::Allocator;

fn lower(source: &str) {
    let allocator = Allocator::default();
    solid_tsrx::lower_module(&allocator, source, Some("input.tsrx"), "solid-js").expect("lowers");
}

/// `n` sibling `@if`s with an `@else`, each with its own test and a child expression.
fn ifs(n: usize) -> String {
    let mut source = String::from("export function F(props) @{\n  <div>\n");
    for index in 0..n {
        writeln!(
            source,
            "    @if (props.a{index}) {{ <p>{{props.v{index}}}</p> }} @else {{ <i>{index}</i> }}"
        )
        .unwrap();
    }
    source.push_str("  </div>\n}\n");
    source
}

/// `n` pairs of sibling `@for`s: one with an index, a key and a setup statement, one with a
/// destructured item.
fn fors(n: usize) -> String {
    let mut source = String::from("export function F(props) @{\n  <ul>\n");
    for index in 0..n {
        writeln!(
            source,
            "    @for (const item of props.l{index}; index i; key (item.id)) {{ const t = item.label + i; <li>{{t}}</li> }}\n    @for (const {{ id, label }} of props.d{index}) {{ <li id={{id}}>{{label}}</li> }}"
        )
        .unwrap();
    }
    source.push_str("  </ul>\n}\n");
    source
}

#[test]
fn many_ifs_lower_in_linear_work() {
    scaling::assert_linear("tsrx: sibling @if/@else", 64, ifs, |source| lower(source));
}

#[test]
fn many_fors_lower_in_linear_work() {
    scaling::assert_linear(
        "tsrx: sibling @for with keys and setup",
        64,
        fors,
        |source| lower(source),
    );
}
