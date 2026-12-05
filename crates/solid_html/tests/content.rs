//! The content oracle (`solid_html::content::same_tree`, C8): the answers that do not need a
//! runtime (the chunked parse, the bounds, the cost). Its agreement with jsdom, Chromium and
//! Solid 2.0.4 is `solid_equiv/tests/content_oracle.rs`.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use solid_html::content::{Context, MAX_CONTENT, MAX_DEPTH, Tree, Unsure, same_tree};
use solid_html::namespace::Namespace;

fn div(a: &str, b: &str) -> Tree {
    same_tree(Context::html("div"), a, b)
}

/// The text is fed to the parser in chunks: what a chunk boundary splits (a CRLF, a character
/// reference, a tag, a multi-byte character) parses as in one piece.
#[test]
fn a_chunk_boundary_splits_nothing() {
    for at in 50..140 {
        let pad = "x".repeat(at);
        for (a, b) in [
            (format!("{pad}\r\ny"), format!("{pad}\ny")),
            (format!("{pad}&amp;y"), format!("{pad}&y")),
            (format!("{pad}&notin;y"), format!("{pad}\u{2209}y")),
            (format!("{pad}<b >y</b>"), format!("{pad}<b>y</b>")),
            (format!("{pad}é<i>y</i>"), format!("{pad}é<I>y</I>")),
        ] {
            assert_eq!(div(&a, &b), Tree::Same, "{at}: {a:?}");
            assert_eq!(div(&a, &format!("{b}z")), Tree::Differs, "{at}: {a:?}");
        }
    }
}

/// Deep nesting is parsed with the tree builder's own stack and compared with a worklist: no
/// recursion on the input. Past the budget the answer is unknown, never a stack overflow.
#[test]
fn deep_nesting_is_bounded() {
    let nested = |tag: &str, depth: usize| format!("{}x", format!("<{tag}>").repeat(depth));
    // Shallow enough: answered (the text is one deeper than its elements).
    assert_eq!(
        div(
            &nested("span", MAX_DEPTH - 2),
            &nested("span", MAX_DEPTH - 1)
        ),
        Tree::Differs
    );
    // Deeper than Blink caps the parser at (512), less deep than a parse past the budget: the
    // browsers move the deepest elements up.
    assert_eq!(
        div(&nested("span", MAX_DEPTH - 1), &nested("span", MAX_DEPTH)),
        Tree::Unknown(Unsure::Deep)
    );
    assert_eq!(
        div(&nested("i", 600), &format!("{}y", nested("i", 600))),
        Tree::Unknown(Unsure::Deep)
    );
    // Through a template's content.
    let templates = format!("{}x", "<template><b>".repeat(MAX_DEPTH / 2));
    assert_eq!(
        div(&templates, &format!("{templates}y")),
        Tree::Unknown(Unsure::Deep)
    );
    // Deeper still: the parse stops at the bound.
    let deep = nested("div", 3000);
    assert_eq!(div(&deep, &format!("{deep}y")), Tree::Unknown(Unsure::Deep));
    // Within the bound, each `</p>` looks for a `<p>` through every open element: past the
    // budget.
    let searched = format!("{}{}", "<div>".repeat(250), "</p>".repeat(3000));
    assert_eq!(
        div(&searched, &format!("{searched}y")),
        Tree::Unknown(Unsure::Long)
    );
    // Many attributed formatting elements: the "Noah's Ark" bound.
    let marked: String = (0..1500).map(|i| format!("<b a={i}>")).collect();
    assert_eq!(
        div(&marked, &format!("{marked}y")),
        Tree::Unknown(Unsure::Long)
    );
    // Plain phrasing, however much of it: answered.
    let plain = "<b>x</b><i>y</i>".repeat(500);
    assert_eq!(div(&plain, &plain.replace("<i>", "<I>")), Tree::Same);
    assert_eq!(div(&plain, &format!("{plain} ")), Tree::Differs);
    // `<html a>` merges its attributes into the root, each against all the root has: not parsed.
    let merged: String = (0..1400).map(|i| format!("<html a{i}>")).collect();
    assert!(merged.len() <= MAX_CONTENT);
    assert_eq!(div(&merged, "x"), Tree::Unknown(Unsure::Element));
    // Longer than the bound.
    let long = "x".repeat(MAX_CONTENT + 1);
    assert_eq!(div(&long, "x"), Tree::Unknown(Unsure::Long));
}

/// The context decides the parse: one pair, three answers.
#[test]
fn the_context_decides() {
    let (a, b) = ("<b>x</b>", "&lt;b&gt;x&lt;/b&gt;");
    assert_eq!(same_tree(Context::html("div"), a, b), Tree::Differs);
    assert_eq!(same_tree(Context::html("textarea"), a, b), Tree::Same);
    assert_eq!(same_tree(Context::html("TEXTAREA"), a, b), Tree::Same);
    assert_eq!(
        same_tree(Context::html("template"), a, b),
        Tree::Unknown(Unsure::Context)
    );
    let svg = Context {
        namespace: Namespace::Svg,
        tag: "svg",
    };
    assert_eq!(
        same_tree(svg, "<rect viewbox=0 />", "<rect viewBox=0></rect>"),
        Tree::Same
    );
    assert_eq!(
        same_tree(Context::html(""), "a", "b"),
        Tree::Unknown(Unsure::Context)
    );
}

/// Linear work in the text's size, whatever its shape: the parse's budget stops deep nesting,
/// and the comparison walks each node once.
#[test]
fn the_oracle_stays_linear() {
    type Shape = (&'static str, fn(usize) -> String);
    let shapes: [Shape; 7] = [
        ("text", |n| "x ".repeat(n)),
        ("plain phrasing", |n| "<b>x</b>".repeat(n)),
        ("nested divs", |n| "<div>".repeat(n)),
        ("attributed formatting", |n| {
            (0..n).map(|i| format!("<b a={i}>")).collect()
        }),
        ("table rows", |n| "<tr><td>x</td></tr>".repeat(n)),
        ("adopted blocks", |n| {
            format!("<b>{}{}", "<p>x</p>".repeat(n), "<div>y</b>".repeat(n))
        }),
        ("reconstructed formatting", |n| {
            format!(
                "{}{}",
                "<div><b><i><u></div>".repeat(8),
                "<div>x</div>".repeat(n)
            )
        }),
    ];
    for (name, shape) in shapes {
        scaling::assert_linear(
            &format!("same_tree, {name}"),
            // Past the budget's constant (4096 steps), where deep nesting meets the budget.
            250,
            |size| {
                let text = shape(size);
                (text.clone(), format!("{text}y"))
            },
            |(a, b)| same_tree(Context::html("div"), a, b),
        );
    }
}
