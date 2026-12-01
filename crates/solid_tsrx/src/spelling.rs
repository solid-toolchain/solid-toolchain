//! TSRX's own spelling for a fix written against the lowered tree (ARCHITECTURE.md D11, "what's
//! left"). The rules read the lowered module, where TSRX's shorthand attribute `{value}` is the
//! attribute `value={value}` and a dynamic tag `<{as}>...</{as}>` is `<Dynamic component={as}>`,
//! and they write the edits a TSX file would take. Two of those edits have no TSRX reading on
//! their own, and each has an exact TSRX one:
//!
//! - **A shorthand attribute's value replaced** (`value` by `props.value`): `<Input
//!   {props.value} />` is not TSRX. The edit becomes one of the whole `{value}`, spelled as the
//!   attribute the lowering made of it: `value={props.value}`.
//! - **A dynamic tag's expression edited** (`as` by `props.as` in `<{as}>`): the closing tag
//!   `</{as}>` is not in the lowered tree (the `Dynamic` element's closing name is generated), so
//!   the edit leaves `<{props.as}>...</{as}>`, which TSRX refuses (the closing tag must match).
//!   The same edit is made in the closing tag, when it spells the expression as the opening
//!   does.
//!
//! Every other edit is kept as it is. The front end still checks the result
//! (`solid_frontend::FrontEnd::admits_suggestion`: authored text, token boundaries, and the
//! edited file lowering again), so a fix this cannot spell stays dropped.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use solid_kernel::Edit;
use solid_syntax::tokens::Tokens;

/// The TSRX constructs of a lowered module that a fix may need respelled: found once per file,
/// on the tree `lower_module_with_origin` built (or the analysis left: it edits no JSX).
#[derive(Debug, Default)]
pub struct Spelling {
    /// Shorthand attributes: the authored identifier's span, the `{...}` around it, the name.
    shorthands: Vec<Shorthand>,
    /// Dynamic tags with a closing tag: the opening's expression span and the closing's.
    dynamic_tags: Vec<(Span, Span)>,
}

#[derive(Debug)]
struct Shorthand {
    value: Span,
    braces: Span,
    name: String,
}

impl Spelling {
    /// The shorthand attributes and dynamic tags of `program`, the lowered tree of `source`, whose
    /// TSRX token table is `tokens`.
    pub fn of(program: &Program<'_>, source: &str, tokens: &Tokens) -> Self {
        let mut finder = Finder {
            source,
            tokens,
            shorthands: Vec::new(),
            openings: Vec::new(),
        };
        finder.visit_program(program);
        let dynamic_tags = closing_tags(source, tokens, &finder.openings);
        Spelling {
            shorthands: finder.shorthands,
            dynamic_tags,
        }
    }

    /// Whether no edit can need respelling (no shorthand attribute, no dynamic tag with a
    /// closing tag).
    pub fn is_empty(&self) -> bool {
        self.shorthands.is_empty() && self.dynamic_tags.is_empty()
    }

    /// `edits` in TSRX's spelling, in source order: a shorthand attribute's value replaced
    /// becomes the attribute written out, and an edit inside a dynamic tag's expression is made
    /// in its closing tag too. `None` when no edit needs it.
    pub fn respell(&self, edits: &[Edit]) -> Option<Vec<Edit>> {
        if self.is_empty() {
            return None;
        }
        let mut changed = false;
        let mut out = Vec::with_capacity(edits.len());
        for edit in edits {
            if let Some(shorthand) = self.shorthands.iter().find(|s| s.value == edit.span) {
                out.push(Edit::new(
                    shorthand.braces,
                    format!("{}={{{}}}", shorthand.name, edit.replacement),
                ));
                changed = true;
                continue;
            }
            out.push(edit.clone());
            let inside = |expression: Span| {
                expression.start <= edit.span.start && edit.span.end <= expression.end
            };
            if let Some(&(opening, closing)) = self
                .dynamic_tags
                .iter()
                .find(|(opening, _)| inside(*opening))
            {
                let offset = closing.start - opening.start;
                let mirrored = Span::new(edit.span.start + offset, edit.span.end + offset);
                // The same edit, once: two copies of a rule's edit already made in both tags.
                if !edits.iter().any(|other| other.span == mirrored) {
                    out.push(Edit::new(mirrored, edit.replacement.clone()));
                    changed = true;
                }
            }
        }
        if !changed {
            return None;
        }
        out.sort_by_key(|edit| (edit.span.start, edit.span.end));
        out.dedup();
        Some(out)
    }
}

/// A non-self-closing dynamic tag's opening: where its `<` is, and its expression.
struct Opening {
    start: u32,
    expression: Span,
}

struct Finder<'s> {
    source: &'s str,
    tokens: &'s Tokens,
    shorthands: Vec<Shorthand>,
    openings: Vec<Opening>,
}

impl Finder<'_> {
    /// The offset of the first non-whitespace byte before `offset`, and that byte.
    fn before(&self, offset: u32) -> Option<(u32, u8)> {
        let text = self.source.get(..offset as usize)?;
        let trimmed = text.trim_end();
        let at = trimmed.len().checked_sub(1)?;
        Some((at as u32, trimmed.as_bytes()[at]))
    }

    /// The offset of the first non-whitespace byte at or after `offset`, and that byte.
    fn after(&self, offset: u32) -> Option<(u32, u8)> {
        let text = self.source.get(offset as usize..)?;
        let skipped = text.len() - text.trim_start().len();
        let byte = *text.as_bytes().get(skipped)?;
        Some((offset + skipped as u32, byte))
    }

    /// Whether `offset` starts an entry of the token table (a real `{`, `<`: not one inside a
    /// string or a comment).
    fn token(&self, offset: u32) -> bool {
        self.tokens.entry_starting_at(offset).is_some()
    }

    /// `{` and `}` around `span`, with only whitespace between: the braces' extent.
    fn braces(&self, span: Span) -> Option<(Span, u32)> {
        let (open, b'{') = self.before(span.start)? else {
            return None;
        };
        let (close, b'}') = self.after(span.end)? else {
            return None;
        };
        (self.token(open) && self.token(close)).then_some((Span::new(open, close + 1), open))
    }
}

/// An attribute whose name the lowering generated (empty span), with an expression container.
fn generated_attribute<'b, 'a>(
    attribute: &'b JSXAttributeItem<'a>,
) -> Option<(&'b str, &'b Expression<'a>)> {
    let JSXAttributeItem::Attribute(attribute) = attribute else {
        return None;
    };
    let JSXAttributeName::Identifier(name) = &attribute.name else {
        return None;
    };
    if !name.span.is_empty() {
        return None;
    }
    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
        return None;
    };
    Some((name.name.as_str(), container.expression.as_expression()?))
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let opening = &element.opening_element;
        // A dynamic tag: a generated element name, its expression a generated attribute's value
        // written `<{...}` (the element's own span is generated).
        let dynamic = matches!(&opening.name, JSXElementName::IdentifierReference(name) if name.span.is_empty());
        for attribute in &opening.attributes {
            let Some((name, expression)) = generated_attribute(attribute) else {
                continue;
            };
            let span = expression.span();
            if span.is_empty() {
                continue;
            }
            let Some((braces, open)) = self.braces(span) else {
                continue;
            };
            // The dynamic tag's own expression: `<` (whitespace) `{`.
            if let Some((start, b'<')) = self.before(open) {
                if dynamic && element.closing_element.is_some() && self.token(start) {
                    self.openings.push(Opening {
                        start,
                        expression: span,
                    });
                }
                continue;
            }
            // A shorthand: `{name}`, the attribute `name={name}`.
            if let Expression::Identifier(identifier) = expression
                && identifier.name == name
            {
                self.shorthands.push(Shorthand {
                    value: span,
                    braces,
                    name: name.to_owned(),
                });
            }
        }
        walk::walk_jsx_element(self, element);
    }
}

/// Each opening's closing tag: the `</{ expression }>` spelled as the opening spells it, matched
/// by nesting among the tags with the same spelling, each on token boundaries. An opening whose
/// closing tag is not found that way gets none (its edits stay as the rule wrote them).
fn closing_tags(source: &str, tokens: &Tokens, openings: &[Opening]) -> Vec<(Span, Span)> {
    let text = |span: Span| &source[span.start as usize..span.end as usize];
    let mut tags = Vec::new();
    let mut done: Vec<&str> = Vec::new();
    for opening in openings {
        let spelling = text(opening.expression);
        if done.contains(&spelling) {
            continue;
        }
        done.push(spelling);
        // Events in source order: an opening with this spelling (+), or a closing (-).
        let mut events: Vec<(u32, Option<Span>)> = openings
            .iter()
            .filter(|other| text(other.expression) == spelling)
            .map(|other| (other.start, None))
            .collect();
        let mut from = 0;
        while let Some(found) = source[from..].find("</") {
            let start = from + found;
            from = start + 2;
            if tokens.entry_starting_at(start as u32).is_none() {
                continue;
            }
            let rest = &source[start + 2..];
            let open = rest.len() - rest.trim_start().len();
            if !rest[open..].starts_with('{') {
                continue;
            }
            let inner_start = start + 2 + open + 1;
            let inner = &source[inner_start..];
            let lead = inner.len() - inner.trim_start().len();
            let Some(tail) = inner[lead..].strip_prefix(spelling) else {
                continue;
            };
            let close = tail.trim_start();
            if close.starts_with('}') && close[1..].trim_start().starts_with('>') {
                let expression_start = (inner_start + lead) as u32;
                events.push((
                    start as u32,
                    Some(Span::new(
                        expression_start,
                        expression_start + spelling.len() as u32,
                    )),
                ));
            }
        }
        events.sort_by_key(|(at, _)| *at);
        let mut stack: Vec<u32> = Vec::new();
        for (at, closing) in events {
            match closing {
                None => stack.push(at),
                Some(closing) => {
                    let Some(start) = stack.pop() else {
                        continue;
                    };
                    if let Some(opening) = openings.iter().find(|opening| {
                        opening.start == start && text(opening.expression) == spelling
                    }) {
                        tags.push((opening.expression, closing));
                    }
                }
            }
        }
    }
    tags
}
