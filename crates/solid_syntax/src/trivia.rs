//! The comments inside JSX expression containers, associated with their container once, when the
//! module is built: the only moment its spans are the source's by definition. Later readers ask
//! by node, so a tree whose spans were rewritten since (cleared, or carrying another file's
//! positions) gets the same answers.
//!
//! Only coverage pragmas (`{/* istanbul ignore next */}`) read them, so nothing is recorded in a
//! module that never spells `ignore`.

use oxc_ast::ast::{JSXExpression, JSXExpressionContainer, Program};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashMap;

/// The comments of each JSX expression container, by the container's identity (where the arena
/// holds it).
#[derive(Debug, Default)]
pub struct JsxTrivia {
    containers: FxHashMap<usize, ContainerTrivia>,
}

/// What one container holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainerTrivia {
    /// An empty container's block comments, in order (line comments never count).
    pub block_comments: Vec<Span>,
    /// A container with an expression: the first comment of the run right before it (comments
    /// separated only by whitespace and `(`).
    pub leading: Option<Span>,
}

impl JsxTrivia {
    pub(crate) fn of(program: &Program<'_>, source: &str) -> Self {
        if !source.contains("ignore") {
            return Self::default();
        }
        let mut collector = Collector {
            source,
            trivia: Self::default(),
        };
        collector.visit_program(program);
        collector.trivia
    }

    /// The comments of `container`, when the module was built with it and it holds any.
    pub fn container(&self, container: &JSXExpressionContainer<'_>) -> Option<&ContainerTrivia> {
        self.containers.get(&std::ptr::from_ref(container).addr())
    }
}

struct Collector<'s> {
    source: &'s str,
    trivia: JsxTrivia,
}

impl<'a> Visit<'a> for Collector<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        let trivia = match &container.expression {
            JSXExpression::EmptyExpression(_) => ContainerTrivia {
                block_comments: block_comments(self.source, container.span),
                leading: None,
            },
            expression => ContainerTrivia {
                block_comments: Vec::new(),
                leading: leading_comment(
                    self.source,
                    container.span.start,
                    expression.span().start,
                ),
            },
        };
        if trivia != ContainerTrivia::default() {
            self.trivia
                .containers
                .insert(std::ptr::from_ref(container).addr(), trivia);
        }
        walk::walk_jsx_expression_container(self, container);
    }
}

/// The block comments in `span` (an empty container, which holds nothing else).
fn block_comments(source: &str, span: Span) -> Vec<Span> {
    let mut comments = Vec::new();
    let Some(text) = source.get(span.start as usize..span.end as usize) else {
        return comments;
    };
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with("//") {
            index += rest
                .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                .unwrap_or(rest.len());
        } else if let Some(body) = rest.strip_prefix("/*") {
            let Some(end) = body.find("*/") else {
                break;
            };
            let start = span.start + index as u32;
            comments.push(Span::new(start, start + end as u32 + 4));
            index += end + 4;
        } else {
            index += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    comments
}

/// The first comment of the last run between `start` and `end` that only whitespace and `(`
/// follow.
fn leading_comment(source: &str, start: u32, end: u32) -> Option<Span> {
    let mut rest = source.get(start as usize..end as usize)?;
    let mut at = start;
    let mut first = None;
    while let Some(character) = rest.chars().next() {
        if let Some(length) = comment_length(rest) {
            first.get_or_insert(Span::new(at, at + length as u32));
            rest = &rest[length..];
            at += length as u32;
            continue;
        }
        if !crate::is_js_whitespace(character) && character != '(' {
            first = None;
        }
        rest = &rest[character.len_utf8()..];
        at += character.len_utf8() as u32;
    }
    first
}

/// The length of the comment `text` starts with.
fn comment_length(text: &str) -> Option<usize> {
    if let Some(body) = text.strip_prefix("/*") {
        return body.find("*/").map(|end| end + 4);
    }
    let body = text.strip_prefix("//")?;
    Some(
        2 + body
            .find(['\n', '\r', '\u{2028}', '\u{2029}'])
            .unwrap_or(body.len()),
    )
}
