//! `check_lossless` for `.tsrx` (D7 for TSRX): the token table of every `.tsrx` input in the
//! repository (and the fetched corpus when it has any) spells its source, and a source the
//! scanner refuses is `Fatal`, never a partial table. Every authored node of the lowered module
//! starts and ends on its token boundaries: `tests/origin.rs`.

mod common;

use solid_syntax::tokens::{CommentKind, EntryKind, Kind, LexError};

#[test]
fn every_tsrx_input_is_lossless() {
    let (mut files, mut bytes, mut entries, mut fatal) = (0, 0, 0, Vec::new());
    let mut failures = Vec::new();
    for (name, source) in common::inputs() {
        match solid_tsrx::tokens::lex(&source) {
            Ok(tokens) => {
                files += 1;
                bytes += source.len();
                entries += tokens.len();
                if let Err(error) = tokens.check_lossless(&source) {
                    failures.push(format!("{name}: {error}"));
                }
            }
            Err(LexError::Fatal) => fatal.push(name),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    eprintln!(
        "tsrx tokens: {files} files, {bytes} bytes, {entries} entries; {} refused by the scanner: {fatal:?}",
        fatal.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(files >= 80, "{files} laid out");
}

fn layout(source: &str) -> Vec<(EntryKind, &str)> {
    let tokens = solid_tsrx::tokens::lex(source).expect("lays out");
    tokens.check_lossless(source).expect("lossless");
    tokens
        .entries()
        .map(|(kind, span)| (kind, span.source_text(source)))
        .collect()
}

#[test]
fn edge_cases() {
    // A byte order mark, a hashbang, CRLF line breaks, non-ASCII text in markup and strings.
    let entries = layout("\u{feff}export function V() @{ <p /> }");
    assert_eq!(entries[0], (EntryKind::Bom, "\u{feff}"));
    let source =
        "#!/usr/bin/env node\r\nexport function V(p) @{\r\n  <p title=\"é🚀\">{p.x} ü</p>\r\n}\r\n";
    let entries = layout(source);
    assert_eq!(
        entries[0],
        (
            EntryKind::Comment(CommentKind::Hashbang),
            "#!/usr/bin/env node"
        )
    );
    assert!(entries.contains(&(EntryKind::Newline, "\r\n")));
    assert!(entries.contains(&(EntryKind::Token(Kind::Str), "\"é🚀\"")));
    assert!(entries.contains(&(EntryKind::Token(Kind::JSXText), " ü")));

    // Every construct (`@{`, the control flow), with the TSRX words as oxc's kinds.
    let source = r#"export function V(p) @{
  @for (const item of p.items; index i; key item.id) {
    <li>{item.name}</li>
  } @empty { <p>none</p> }
  @switch (p.kind) {
    @case "a": { <b /> }
    @default: { <i /> }
  }
  @try { <Child /> } @pending { <p>…</p> } @catch (error, reset) { <p>{String(error)}</p> }
}"#;
    let entries = layout(source);
    let words = entries
        .windows(2)
        .filter(|pair| pair[0].0 == EntryKind::Token(Kind::At))
        .map(|pair| pair[1])
        .collect::<Vec<_>>();
    assert_eq!(
        words,
        [
            (EntryKind::Token(Kind::LCurly), "{"),
            (EntryKind::Token(Kind::For), "for"),
            (EntryKind::Token(Kind::Ident), "empty"),
            (EntryKind::Token(Kind::Switch), "switch"),
            (EntryKind::Token(Kind::Case), "case"),
            (EntryKind::Token(Kind::Default), "default"),
            (EntryKind::Token(Kind::Try), "try"),
            (EntryKind::Token(Kind::Ident), "pending"),
            (EntryKind::Token(Kind::Catch), "catch"),
        ],
        "{entries:?}"
    );
}
