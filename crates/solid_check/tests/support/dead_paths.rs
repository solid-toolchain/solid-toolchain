//! The dead-path mutation harness (research F1, `Needs::executes`): every string literal of a
//! flagged rule's tests that the rule reports on, with each reported statement moved where it
//! never runs, must leave the rule silent there.
//!
//! The mutants, for the innermost statement holding a diagnostic (each wrapped in a block, so
//! a statement position stays one statement):
//!
//! - `if (false) { … }`;
//! - `{ return; … }` (in a function only);
//! - `{ (() => { throw new Error("dead"); })(); … }`, after a throwing IIFE;
//! - `{ function __uncalled() { … } }`, in a function never called;
//!
//! the reported expression itself (the diagnostic's span, where it is an expression) as an
//! operand that never runs, parenthesized (the parser keeps no parentheses: review of #F1):
//!
//! - `(false && (…))`, `(true || (…))`, `(0 ?? (…))`, `(true ? 0 : (…))`, `undefined?.((…))`;
//!
//! and, for a diagnostic in a local component rendered by one element of the module, that
//! element under `<DeadShow when={false}>` (`Show`, imported under that name). A mutant that
//! does not parse is skipped (counted); a diagnostic of the mutant inside the moved text (or,
//! for `<Show>`, inside the component) fails.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use solid_kernel::SourceType;

/// What a run over one rule found.
#[derive(Default, Debug)]
pub struct Tally {
    /// Literals the rule reports on.
    pub reporting: usize,
    /// Mutants checked.
    pub mutants: usize,
    /// Mutants that did not parse.
    pub skipped: usize,
    /// Mutants the rule's own logic still reports in (the filter's work).
    pub live: usize,
    /// Mutants the rule still reports in: each mutant's source and what it reported there.
    pub failures: Vec<String>,
}

/// Runs the harness for `rule` over the string literals of the Rust source `tests` (each alone,
/// and after each literal that is a header of imports), with `check` running the rule as
/// shipped and `reference` running its own logic, unfiltered: a literal the reference reports
/// on, each mutant of each reported statement, must leave the shipped rule silent there.
///
/// The mutants are checked side by side ([`par_map`]); the tally and its failures are in the
/// order a serial run gives.
pub fn run(
    rule: &str,
    tests: &str,
    check: &(dyn Fn(&str, &str) -> Vec<solid_kernel::Diagnostic> + Sync),
    reference: &(dyn Fn(&str, &str) -> Vec<solid_kernel::Diagnostic> + Sync),
) -> Tally {
    let mut tally = Tally::default();
    let mut seen = std::collections::BTreeSet::new();
    let consts = consts(tests);
    let all: Vec<String> = literals(tests)
        .into_iter()
        .map(|literal| formatted(&literal, &consts).unwrap_or(literal))
        .collect();
    let headers: Vec<&String> = all
        .iter()
        .filter(|literal| literal.starts_with("import ") && literal.ends_with('\n'))
        .collect();
    let candidates = all.iter().flat_map(|literal| {
        std::iter::once(literal.clone()).chain(
            headers
                .iter()
                .filter(move |header| **header != literal)
                .map(move |header| format!("{header}{literal}")),
        )
    });
    // Each distinct literal once, in order; the reported ones' mutants, side by side.
    let sources: Vec<String> = candidates
        .filter(|source| seen.insert(source.clone()))
        .collect();
    let per_source = par_map(&sources, |source| {
        if !parses(source) {
            return None;
        }
        let diagnostics = reference(rule, source);
        if diagnostics.is_empty() {
            return None;
        }
        let mut mutants: Vec<(String, Span)> = Vec::new();
        for diagnostic in &diagnostics {
            mutants.extend(statement_mutants(source, diagnostic.span));
            mutants.extend(operand_mutants(source, diagnostic.span));
            mutants.extend(show_mutant(source, diagnostic.span));
        }
        mutants.sort_by_key(|(mutant, region)| (mutant.clone(), region.start, region.end));
        mutants.dedup();
        Some(mutants)
    });
    // Every reported literal's mutants, in order; then checked side by side below.
    let mut all_mutants: Vec<(String, Span)> = Vec::new();
    for mutants in per_source.into_iter().flatten() {
        tally.reporting += 1;
        all_mutants.extend(mutants);
    }
    /// One mutant's outcome.
    enum Outcome {
        Unparsed,
        Checked { live: bool, failure: Option<String> },
    }
    let outcomes = par_map(&all_mutants, |(mutant, region)| {
        if !parses(mutant) {
            return Outcome::Unparsed;
        }
        let inside = |diagnostic: &solid_kernel::Diagnostic| {
            region.start <= diagnostic.span.start && diagnostic.span.end <= region.end
        };
        let live = reference(rule, mutant).iter().any(inside);
        let found: Vec<String> = check(rule, mutant)
            .into_iter()
            .filter(inside)
            .map(|diagnostic| {
                format!(
                    "`{}` {}",
                    &mutant[diagnostic.span.start as usize..diagnostic.span.end as usize],
                    diagnostic.message
                )
            })
            .collect();
        let failure =
            (!found.is_empty()).then(|| format!("{mutant}\n  reported: {}", found.join("; ")));
        Outcome::Checked { live, failure }
    });
    for outcome in outcomes {
        match outcome {
            Outcome::Unparsed => tally.skipped += 1,
            Outcome::Checked { live, failure } => {
                tally.mutants += 1;
                tally.live += usize::from(live);
                tally.failures.extend(failure);
            }
        }
    }
    tally
}

/// `f` over `items` on as many threads as the machine has cores, the results in `items`' order.
/// The checks are independent (the shipped/unfiltered switch is thread-local): this spreads the
/// suite's slowest test, which otherwise checks one mutant after another on one core.
pub fn par_map<I: Sync, T: Send>(items: &[I], f: impl Fn(&I) -> T + Sync) -> Vec<T> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let slots: Vec<Mutex<Option<T>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(items.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            std::thread::Builder::new()
                // The test thread's stack, not a spawned thread's 2 MiB default.
                .stack_size(8 << 20)
                .spawn_scoped(scope, || {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        let result = f(item);
                        *slots[index].lock().unwrap() = Some(result);
                    }
                })
                .expect("a worker thread");
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.into_inner().unwrap().expect("every item ran"))
        .collect()
}

fn parses(source: &str) -> bool {
    let allocator = Allocator::default();
    solid_syntax::parse_source(&allocator, source, SourceType::tsx()).is_ok()
}

/// The innermost statement holding `span` written as a statement (not an arrow's expression
/// body), and whether a function holds it.
struct Innermost {
    span: Span,
    best: Option<(Span, bool)>,
    functions: u32,
    /// Each function the walk is in: whether its body is an expression.
    expression: Vec<bool>,
}

impl<'a> Visit<'a> for Innermost {
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let outer = statement.span();
        let written = !self.expression.last().copied().unwrap_or(false);
        if written
            && outer.start <= self.span.start
            && self.span.end <= outer.end
            && self
                .best
                .is_none_or(|(best, _)| best.size() >= outer.size())
            && !matches!(
                statement,
                Statement::ImportDeclaration(_)
                    | Statement::ExportNamedDeclaration(_)
                    | Statement::ExportDefaultDeclaration(_)
                    | Statement::ExportAllDeclaration(_)
                    | Statement::FunctionDeclaration(_)
                    | Statement::ClassDeclaration(_)
            )
        {
            self.best = Some((outer, self.functions > 0));
        }
        self.expression.push(false);
        walk::walk_statement(self, statement);
        self.expression.pop();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        self.expression.push(false);
        walk::walk_function(self, function, flags);
        self.expression.pop();
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        self.expression.push(arrow.is_expression());
        walk::walk_arrow_function_expression(self, arrow);
        self.expression.pop();
        self.functions -= 1;
    }
}

/// The statement mutants of the innermost statement holding `span`, each with the moved text's
/// range in the mutant.
fn statement_mutants(source: &str, span: Span) -> Vec<(String, Span)> {
    let allocator = Allocator::default();
    let Ok(module) = solid_syntax::parse_source(&allocator, source, SourceType::tsx()) else {
        return Vec::new();
    };
    let mut innermost = Innermost {
        span,
        best: None,
        functions: 0,
        expression: Vec::new(),
    };
    innermost.visit_program(&module.program);
    let Some((statement, in_function)) = innermost.best else {
        return Vec::new();
    };
    let (start, end) = (statement.start as usize, statement.end as usize);
    let text = &source[start..end];
    let mut wrappers = vec![
        ("if (false) { ", " }"),
        ("{ (() => { throw new Error(\"dead\"); })(); ", " }"),
        ("{ function __uncalled() { ", " } }"),
    ];
    if in_function {
        wrappers.push(("{ return; ", " }"));
    }
    wrappers
        .into_iter()
        .map(|(before, after)| {
            let mutant = format!(
                "{}{before}{text}{after}{}",
                &source[..start],
                &source[end..]
            );
            let region = Span::new(
                start as u32,
                (start + before.len() + text.len() + after.len()) as u32,
            );
            (mutant, region)
        })
        .collect()
}

/// The text at `span` as a short-circuited operand, parenthesized, each with the moved text's
/// range in the mutant (a span that is no expression gives mutants that do not parse: skipped).
fn operand_mutants(source: &str, span: Span) -> Vec<(String, Span)> {
    let (start, end) = (span.start as usize, span.end as usize);
    if start >= end || end > source.len() {
        return Vec::new();
    }
    let text = &source[start..end];
    [
        ("(false && (", "))"),
        ("(true || (", "))"),
        ("(0 ?? (", "))"),
        ("(true ? 0 : (", "))"),
        ("undefined?.((", "))"),
    ]
    .into_iter()
    .map(|(before, after)| {
        let mutant = format!(
            "{}{before}{text}{after}{}",
            &source[..start],
            &source[end..]
        );
        let region = Span::new(
            start as u32,
            (start + before.len() + text.len() + after.len()) as u32,
        );
        (mutant, region)
    })
    .collect()
}

/// The module's local components: a function declaration or a `const` holding a function, not
/// exported, by name, with its span.
struct Locals<'s> {
    source: &'s str,
    components: Vec<(String, Span)>,
    /// The elements whose tag is a capitalized identifier: name, element span.
    elements: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Locals<'_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        for statement in &program.body {
            match statement {
                Statement::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id {
                        self.components.push((id.name.to_string(), function.span));
                    }
                }
                Statement::VariableDeclaration(declaration) => {
                    for declarator in &declaration.declarations {
                        let function = matches!(
                            declarator.init,
                            Some(
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            )
                        );
                        if let (BindingPattern::BindingIdentifier(id), true) =
                            (&declarator.id, function)
                        {
                            self.components.push((id.name.to_string(), declarator.span));
                        }
                    }
                }
                _ => {}
            }
        }
        walk::walk_program(self, program);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let JSXElementName::IdentifierReference(name) = &element.opening_element.name
            && name.name.starts_with(|c: char| c.is_ascii_uppercase())
        {
            self.elements.push((name.name.to_string(), element.span));
        }
        walk::walk_jsx_element(self, element);
    }
}

/// The `<Show when={false}>` mutant: `span` in a local component (not exported, not
/// referenced but by one element of the module), that element under `<DeadShow
/// when={false}>`; the region is the component's.
fn show_mutant(source: &str, span: Span) -> Option<(String, Span)> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).ok()?;
    let mut locals = Locals {
        source,
        components: Vec::new(),
        elements: Vec::new(),
    };
    locals.visit_program(&module.program);
    let (name, component) = locals
        .components
        .iter()
        .find(|(_, component)| component.start <= span.start && span.end <= component.end)?;
    // Referenced once, by its element, and not exported.
    let uses = locals.source.matches(name.as_str()).count();
    let elements: Vec<&Span> = locals
        .elements
        .iter()
        .filter(|(tag, _)| tag == name)
        .map(|(_, element)| element)
        .collect();
    let declared = 1;
    if elements.len() != 1 || uses != declared + 1 + usize::from(closing(source, elements[0])) {
        return None;
    }
    let element = *elements[0];
    if component.start <= element.start && element.end <= component.end {
        return None;
    }
    let import = "import { Show as DeadShow } from \"solid-js\";\n";
    let (start, end) = (element.start as usize, element.end as usize);
    let mutant = format!(
        "{import}{}<DeadShow when={{false}}>{}</DeadShow>{}",
        &source[..start],
        &source[start..end],
        &source[end..]
    );
    let shift = |offset: u32| {
        let offset = offset as usize;
        let mut shifted = offset + import.len();
        if offset >= end {
            shifted += "<DeadShow when={false}>".len() + "</DeadShow>".len();
        } else if offset >= start {
            shifted += "<DeadShow when={false}>".len();
        }
        shifted as u32
    };
    Some((
        mutant,
        Span::new(shift(component.start), shift(component.end)),
    ))
}

/// Whether the element at `element` has a closing tag (its name written twice).
fn closing(source: &str, element: &Span) -> bool {
    !source[element.start as usize..element.end as usize]
        .trim_end()
        .ends_with("/>")
}

/// The `const NAME: &str = "…";` of Rust source `text`, decoded.
fn consts(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("const ") {
        let rest = &text[at + "const ".len()..];
        let Some(colon) = rest.find(": &str = ") else {
            continue;
        };
        let name = &rest[..colon];
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            continue;
        }
        let value = &rest[colon + ": &str = ".len()..];
        if let Some(literal) = literals(value).into_iter().next() {
            out.push((format!("{{{name}}}"), literal));
        }
    }
    out
}

/// A `format!` string's text with its `{NAME}` arguments (`consts`) in place and its braces
/// unescaped; `None` when it names nothing of `consts` or another argument is left.
fn formatted(literal: &str, consts: &[(String, String)]) -> Option<String> {
    let mut text = literal.to_owned();
    let mut any = false;
    for (placeholder, value) in consts {
        if text.contains(placeholder.as_str()) {
            text = text.replace(
                placeholder.as_str(),
                &value.replace('{', "{{").replace('}', "}}"),
            );
            any = true;
        }
    }
    if !any {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            // An argument this harness does not know.
            '{' | '}' => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

/// The string literals of Rust source `text`, escapes decoded (`"…"`, `r"…"`, `r#"…"#`, byte
/// strings alike); comments and character literals skipped.
pub fn literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/')
                {
                    index += 1;
                }
                index += 2;
            }
            b'\'' => {
                // A character literal ('x', '\n', '\u{…}'), or a lifetime.
                if bytes.get(index + 1) == Some(&b'\\') {
                    index += 2;
                    while index < bytes.len() && bytes[index] != b'\'' {
                        index += 1;
                    }
                    index += 1;
                } else if let Some(c) = text[index + 1..].chars().next()
                    && text[index + 1 + c.len_utf8()..].starts_with('\'')
                {
                    index += 2 + c.len_utf8();
                } else {
                    index += 1;
                }
            }
            b'r' | b'b'
                if !bytes
                    .get(index.wrapping_sub(1))
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    && raw_start(&bytes[index..]).is_some() =>
            {
                let (prefix, hashes) = raw_start(&bytes[index..]).unwrap();
                let open = index + prefix;
                let close: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let body = open;
                let end = text[body..]
                    .find(&close)
                    .map_or(bytes.len(), |at| body + at);
                out.push(text[body..end].to_owned());
                index = end + close.len();
            }
            b'"' => {
                let (literal, end) = decode(text, index + 1);
                out.push(literal);
                index = end;
            }
            _ => index += 1,
        }
    }
    out
}

/// At a raw string's start (`r"`, `r#"`, `br"`): the length of its prefix through the opening
/// quote, and its number of `#`.
fn raw_start(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut index = usize::from(bytes.first() == Some(&b'b'));
    if bytes.get(index) != Some(&b'r') {
        return None;
    }
    index += 1;
    let hashes = bytes[index..].iter().take_while(|c| **c == b'#').count();
    index += hashes;
    (bytes.get(index) == Some(&b'"')).then_some((index + 1, hashes))
}

/// A `"…"` literal's text from `start` (after the quote), decoded, and the offset after its
/// closing quote.
fn decode(text: &str, start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut chars = text[start..].char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return (out, start + at + 1),
            '\\' => match chars.next().map(|(_, c)| c) {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('\n') => {
                    while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
                        chars.next();
                    }
                }
                Some('u') => {
                    let mut hex = String::new();
                    for (_, c) in chars.by_ref() {
                        match c {
                            '{' => {}
                            '}' => break,
                            c => hex.push(c),
                        }
                    }
                    if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                    }
                }
                Some('x') => {
                    let hex: String = chars.by_ref().take(2).map(|(_, c)| c).collect();
                    if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                        out.push(char::from(byte));
                    }
                }
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    (out, text.len())
}
