//! Realistic edits for the equivalence fuzzer and the benchmark: typing inside a function body
//! or JSX, statements and elements added, attributes, renames, top-level declarations inserted,
//! deleted and moved, imports changed, the rules' own patterns introduced, and undo. Positions
//! come from the current text's anchors, so edits land where a person edits.

use crate::anchors::{Anchors, Kind, ROOT};

/// A small deterministic generator (xorshift64*).
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditKind {
    TypeInBody,
    InsertStatement,
    JsxText,
    JsxAttribute,
    JsxElement,
    Rename,
    InsertDeclaration,
    DeleteDeclaration,
    MoveDeclaration,
    ChangeImport,
    Destructure,
    MapChild,
    EmptyElement,
    Undo,
}

pub const KINDS: [EditKind; 14] = [
    EditKind::TypeInBody,
    EditKind::InsertStatement,
    EditKind::JsxText,
    EditKind::JsxAttribute,
    EditKind::JsxElement,
    EditKind::Rename,
    EditKind::InsertDeclaration,
    EditKind::DeleteDeclaration,
    EditKind::MoveDeclaration,
    EditKind::ChangeImport,
    EditKind::Destructure,
    EditKind::MapChild,
    EditKind::EmptyElement,
    EditKind::Undo,
];

/// The edit kinds of a typing session: mostly inside bodies and JSX (the benchmark's mix).
pub const TYPING: [EditKind; 6] = [
    EditKind::TypeInBody,
    EditKind::InsertStatement,
    EditKind::JsxText,
    EditKind::JsxAttribute,
    EditKind::JsxElement,
    EditKind::MapChild,
];

/// One edit: replace `start..end` with `text`.
#[derive(Clone, Debug)]
pub struct Edit {
    pub kind: EditKind,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub fn apply(&self, source: &str) -> String {
        let mut out = String::with_capacity(source.len() + self.text.len());
        out.push_str(&source[..self.start]);
        out.push_str(&self.text);
        out.push_str(&source[self.end..]);
        out
    }

    /// The edit that undoes this one on its result.
    pub fn inverse(&self, source: &str) -> Edit {
        Edit {
            kind: EditKind::Undo,
            start: self.start,
            end: self.start + self.text.len(),
            text: source[self.start..self.end].to_owned(),
        }
    }
}

fn boundary(source: &str, mut at: usize) -> usize {
    while at < source.len() && !source.is_char_boundary(at) {
        at += 1;
    }
    at.min(source.len())
}

/// An edit of `kind` on `source` (whose anchors are `anchors`), or `None` when the text has no
/// place for it.
pub fn make(
    kind: EditKind,
    source: &str,
    anchors: &Anchors,
    rng: &mut Rng,
    previous: Option<&Edit>,
) -> Option<Edit> {
    let pick = |rng: &mut Rng, want: Kind| -> Option<usize> {
        let candidates: Vec<usize> = anchors
            .list
            .iter()
            .enumerate()
            .filter(|(_, anchor)| anchor.kind == want)
            .map(|(index, _)| index)
            .collect();
        (!candidates.is_empty()).then(|| candidates[rng.below(candidates.len())])
    };
    let span_text = |index: usize| {
        let span = anchors.list[index].span;
        (span.start as usize, span.end as usize)
    };
    let tag = rng.next() % 1000;
    let insert = |kind, at: usize, text: String| {
        Some(Edit {
            kind,
            start: at,
            end: at,
            text,
        })
    };
    match kind {
        EditKind::TypeInBody => {
            let (start, end) = span_text(pick(rng, Kind::Function)?);
            // After an identifier character inside the function: extends a name.
            let bytes = source.as_bytes();
            for _ in 0..8 {
                let at = start + rng.below(end - start);
                if at > start && bytes[at - 1].is_ascii_alphanumeric() {
                    let letter = (b'a' + (rng.next() % 26) as u8) as char;
                    return insert(kind, boundary(source, at), letter.to_string());
                }
            }
            None
        }
        EditKind::InsertStatement => {
            let (start, end) = span_text(pick(rng, Kind::Function)?);
            let body = source[start..end].find("{\n").map(|at| start + at + 2)?;
            let statement = match rng.below(4) {
                0 => format!("  const local{tag} = {tag};\n"),
                1 => format!("  console.log(\"edit {tag}\");\n"),
                2 => format!("  let count{tag} = 0;\n  count{tag}++;\n"),
                _ => format!("  const [value{tag}, setValue{tag}] = createSignal({tag});\n"),
            };
            insert(kind, body, statement)
        }
        EditKind::JsxText | EditKind::JsxElement | EditKind::MapChild | EditKind::EmptyElement => {
            let index = pick(rng, Kind::Element)?;
            let (start, end) = span_text(index);
            let text = &source[start..end];
            // After the opening tag's `>` (not a self-closing one).
            let close = text.find('>')?;
            if text[..close].ends_with('/') || close + 1 >= text.len() {
                return None;
            }
            let at = start + close + 1;
            let content = match kind {
                EditKind::JsxText => format!("edited {tag} "),
                EditKind::JsxElement => format!("<span class=\"x{tag}\">new {tag}</span>"),
                EditKind::MapChild => format!("{{[1, 2, {tag}].map((item) => <li>{{item}}</li>)}}"),
                _ => "<div></div>".to_owned(),
            };
            insert(kind, at, content)
        }
        EditKind::JsxAttribute => {
            let index = pick(rng, Kind::Element)?;
            let (start, end) = span_text(index);
            let text = &source[start..end];
            if !text.starts_with('<') || text.starts_with("<>") {
                return None;
            }
            let name_end = text[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/')? + 1;
            insert(kind, start + name_end, format!(" data-edit=\"{tag}\""))
        }
        EditKind::Rename => {
            // A word of a function's text, renamed everywhere in the file (whole words).
            let (start, end) = span_text(pick(rng, Kind::Function)?);
            let candidates: Vec<(usize, usize)> = words(&source[start..end])
                .into_iter()
                .filter(|(a, b)| b - a >= 3)
                .collect();
            if candidates.is_empty() {
                return None;
            }
            let (a, b) = candidates[rng.below(candidates.len())];
            let word = &source[start + a..start + b];
            if KEYWORDS.contains(&word) {
                return None;
            }
            let renamed = format!("{word}R{tag}");
            let mut out = String::with_capacity(source.len() + 64);
            let mut cursor = 0;
            for (x, y) in words(source) {
                if &source[x..y] == word {
                    out.push_str(&source[cursor..x]);
                    out.push_str(&renamed);
                    cursor = y;
                }
            }
            out.push_str(&source[cursor..]);
            Some(Edit {
                kind,
                start: 0,
                end: source.len(),
                text: out,
            })
        }
        EditKind::InsertDeclaration => {
            let items: Vec<usize> = items(anchors);
            let at = if items.is_empty() {
                source.len()
            } else {
                anchors.list[items[rng.below(items.len())]].span.start as usize
            };
            let declaration = match rng.below(3) {
                0 => format!(
                    "function Extra{tag}(props) {{\n  return <div class=\"extra\">{{props.label}}</div>;\n}}\n\n"
                ),
                1 => format!("const helper{tag} = (value) => value * {tag};\n\n"),
                _ => format!(
                    "export const Card{tag} = ({{ title }}) => <section><h2>{{title}}</h2></section>;\n\n"
                ),
            };
            insert(kind, at, declaration)
        }
        EditKind::DeleteDeclaration | EditKind::MoveDeclaration => {
            let items: Vec<usize> = items(anchors)
                .into_iter()
                .filter(|&index| !source[span_text(index).0..].starts_with("import"))
                .collect();
            if items.len() < 2 {
                return None;
            }
            let index = items[rng.below(items.len())];
            let (start, end) = span_text(index);
            if kind == EditKind::DeleteDeclaration {
                return Some(Edit {
                    kind,
                    start,
                    end,
                    text: String::new(),
                });
            }
            let target = items[rng.below(items.len())];
            let (to, _) = span_text(target);
            if to >= start && to <= end {
                return None;
            }
            let moved = &source[start..end];
            let mut out = String::with_capacity(source.len() + 2);
            if to < start {
                out.push_str(&source[..to]);
                out.push_str(moved);
                out.push_str("\n\n");
                out.push_str(&source[to..start]);
                out.push_str(&source[end..]);
            } else {
                out.push_str(&source[..start]);
                out.push_str(&source[end..to]);
                out.push_str(moved);
                out.push_str("\n\n");
                out.push_str(&source[to..]);
            }
            Some(Edit {
                kind,
                start: 0,
                end: source.len(),
                text: out,
            })
        }
        EditKind::ChangeImport => {
            let imports: Vec<usize> = items(anchors)
                .into_iter()
                .filter(|&index| source[span_text(index).0..].starts_with("import"))
                .collect();
            match rng.below(3) {
                0 => insert(
                    kind,
                    0,
                    "import { For, Show, createSignal } from \"solid-js\";\n".to_owned(),
                ),
                1 if !imports.is_empty() => {
                    let (start, end) = span_text(imports[rng.below(imports.len())]);
                    Some(Edit {
                        kind,
                        start,
                        end,
                        text: String::new(),
                    })
                }
                _ if !imports.is_empty() => {
                    let (start, end) = span_text(imports[rng.below(imports.len())]);
                    let text = &source[start..end];
                    let brace = text.find('{')?;
                    insert(kind, start + brace + 1, format!(" extra{tag},"))
                }
                _ => None,
            }
        }
        EditKind::Destructure => {
            let (start, end) = span_text(pick(rng, Kind::Function)?);
            let text = &source[start..end];
            let at = text.find("(props)")?;
            Some(Edit {
                kind,
                start: start + at,
                end: start + at + 7,
                text: "({ label, value })".to_owned(),
            })
        }
        EditKind::Undo => previous.cloned(),
    }
}

fn items(anchors: &Anchors) -> Vec<usize> {
    anchors
        .list
        .iter()
        .enumerate()
        .filter(|(_, anchor)| anchor.parent == ROOT)
        .map(|(index, _)| index)
        .collect()
}

fn words(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let start = at;
            while at < bytes.len()
                && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_' || bytes[at] == b'$')
            {
                at += 1;
            }
            if start == 0 || !(bytes[start - 1].is_ascii_alphanumeric()) {
                out.push((start, at));
            }
        } else {
            at += 1;
        }
    }
    out
}

const KEYWORDS: [&str; 30] = [
    "const",
    "let",
    "var",
    "function",
    "return",
    "import",
    "export",
    "from",
    "default",
    "class",
    "new",
    "this",
    "true",
    "false",
    "null",
    "undefined",
    "typeof",
    "async",
    "await",
    "for",
    "while",
    "else",
    "props",
    "type",
    "interface",
    "extends",
    "string",
    "number",
    "boolean",
    "void",
];
