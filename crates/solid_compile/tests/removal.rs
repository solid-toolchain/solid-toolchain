//! `solid_check::fix`'s removals, as a property (FACTS2 K): on generated attribute layouts and
//! statement lists, with every comment kind before, inside and after the removed node, under LF,
//! CRLF, CR, U+2028 and U+2029, each edit
//!
//! - parses again;
//! - keeps every comment outside the removed node, in order, and deletes no meaningful one (it
//!   refuses instead: exactly when the node holds one, or when a comment of the run right
//!   before it applies to the next node, which would then be another: fable-pr50 K2, K2b);
//! - compiles to the same code as the source written without the node, in DOM and SSR, with
//!   `requireImportSource` set and the refresh pass on: the two options whose pragmas live in
//!   comments (what #28's own proof lacked).
//!
//! The comparison is the compiler's output as is: no mask, no normalization (sol-pr40 2: masks
//! erased user data), except that the printed comments are compared as a sequence, apart from
//! where the printer puts them (`without_comments`).

use oxc_allocator::Allocator;
use oxc_ast::ast::{JSXOpeningElement, Statement};
use oxc_ast_visit::{Visit, walk};
use solid_check::fix::{self, PlainComments, Refusal, Removal};
use solid_compile::{
    Bundler, DomOptions, Generate, Passes, RefreshPass, SsrOptions, TransformOptions, transform,
};
use solid_kernel::{Edit, SourceType};
use solid_syntax::comments::{Kinds, classify};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

const BREAKS: [&str; 5] = ["\n", "\r\n", "\r", "\u{2028}", "\u{2029}"];

/// Block comments of every kind (a line comment is spelled from the same texts).
const COMMENTS: [&str; 16] = [
    " c ",
    " keep identity ",
    "*",
    " @jsxImportSource @solidjs/web ",
    " @refresh skip ",
    " @refresh reload ",
    "@once",
    " @ts-ignore ",
    " #__PURE__ ",
    " webpackChunkName: \"x\" ",
    "* @type {number} ",
    " istanbul ignore next ",
    "! legal ",
    " eslint-disable-line ",
    " @custom ",
    " globally unique ",
];

fn comment(rng: &mut Rng, nl: &str) -> String {
    let body = rng.pick(&COMMENTS);
    if rng.below(3) == 0 && !body.contains('\n') {
        format!("//{body}{nl}")
    } else {
        format!("/*{body}*/")
    }
}

/// Whitespace and comments between two attributes (or statements); `required` when the pieces
/// around it would otherwise join.
fn separator(rng: &mut Rng, nl: &str, required: bool) -> String {
    let mut out = String::new();
    for _ in 0..rng.below(4) {
        match rng.below(6) {
            0 => out.push(' '),
            1 => out.push_str("  "),
            2 => out.push_str(nl),
            3 => {
                out.push_str(nl);
                out.push_str("    ");
            }
            4 => out.push('\t'),
            _ => out.push_str(&comment(rng, nl)),
        }
    }
    if required && (out.is_empty() || rng.below(2) == 0) {
        out.push(' ');
    }
    out
}

const ATTRIBUTES: [&str; 10] = [
    "title=\"t\"",
    "id={x}",
    "disabled",
    "{...p}",
    "class={p.c}",
    "onClick={() => x}",
    "data-a=\"1\"",
    "aria-label={`a${x}`}",
    "tabIndex={1}",
    "style={{ color: \"red\" }}",
];

fn apply(source: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for edit in edits {
        out.push_str(&source[at..edit.span.start as usize]);
        out.push_str(&edit.replacement);
        at = edit.span.end as usize;
    }
    out.push_str(&source[at..]);
    out
}

fn dom() -> DomOptions<'static> {
    DomOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        context_to_custom_elements: true,
        omit_quotes: true,
        omit_attribute_spacing: true,
        inline_styles: true,
        omit_nested_closing_tags: false,
        omit_last_closing_tag: true,
        validate: true,
        wrap_conditionals: true,
        effect_wrapper: Some("effect"),
        dev: false,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: false,
        location_base: None,
        component_names: false,
    }
}

fn ssr() -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    }
}

/// The configurations compared: DOM and SSR, plain; with `requireImportSource`; with the refresh
/// pass.
fn configurations(built_ins: &[String]) -> Vec<TransformOptions<'_>> {
    let base = |generate| TransformOptions {
        host: Default::default(),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@once",
        built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
        server_directive: Some("use server"),
    };
    let refresh = Passes {
        refresh: Some(RefreshPass {
            bundler: Bundler::Vite,
            fix_render: true,
            granular: true,
            import_source: None,
            root: None,
        }),
        ..Passes::default()
    };
    vec![
        base(Generate::Dom(dom())),
        base(Generate::Ssr(ssr())),
        TransformOptions {
            require_import_source: Some("@solidjs/web"),
            ..base(Generate::Dom(dom()))
        },
        TransformOptions {
            passes: refresh,
            ..base(Generate::Dom(dom()))
        },
        TransformOptions {
            require_import_source: Some("@solidjs/web"),
            passes: refresh,
            ..base(Generate::Ssr(ssr()))
        },
    ]
}

/// The texts of `source`'s comments, in order.
fn comments(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source:?}", error.message));
    module
        .comments()
        .iter()
        .map(|c| c.span.source_text(source).to_owned())
        .collect()
}

fn without_comments(code: &str) -> String {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, code, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {code}", error.message));
    let mut text = String::new();
    let mut at = 0;
    for comment in &module.program.comments {
        text.push_str(&code[at..comment.span.start as usize]);
        at = comment.span.end as usize;
    }
    text.push_str(&code[at..]);
    text.retain(|ch| !ch.is_whitespace());
    text
}

/// What one compile gives: the code without its comments, and its comments in order.
fn compiled(source: &str, options: &TransformOptions<'_>) -> Result<(String, Vec<String>), String> {
    let output = transform(source, options).map_err(|error| error.message)?;
    if let Some(error) = output
        .diagnostics
        .iter()
        .find(|d| d.severity == solid_kernel::Severity::Error)
    {
        return Err(error.message.clone());
    }
    Ok((without_comments(&output.code), comments(&output.code)))
}

/// Compiles `fixed` and `reference` alike in every configuration.
fn same_output(fixed: &str, reference: &str, built_ins: &[String], context: &str) {
    for options in configurations(built_ins) {
        let expected = compiled(reference, &options);
        let actual = compiled(fixed, &options);
        assert_eq!(
            actual, expected,
            "{context}\nfixed:     {fixed:?}\nreference: {reference:?}"
        );
    }
}

/// The kinds of the first comment, in the run of comments right before `span` (only whitespace
/// between them), that applies to the next node (fable-pr50 K2, K2b), classified here, not
/// through the table under test; plain when none does.
fn next_node_kinds(parsed: &solid_syntax::Module<'_>, source: &str, span: oxc_span::Span) -> Kinds {
    let next = Kinds::PURE
        | Kinds::COVERAGE
        | Kinds::JSDOC
        | Kinds::LINT_DIRECTIVE
        | Kinds::REFRESH
        | Kinds::ANNOTATION;
    let mut end = span.start;
    for comment in parsed
        .comments()
        .iter()
        .rev()
        .filter(|c| c.span.end <= span.start)
    {
        if !source[comment.span.end as usize..end as usize]
            .chars()
            .all(char::is_whitespace)
        {
            break;
        }
        let text = comment.span.source_text(source);
        let kinds = classify(text, comment.is_line(), comment.content);
        let pragma = comment.is_line()
            && solid_syntax::comments::ts_check_pragma(solid_syntax::comments::body(text, true))
                .is_some();
        if kinds.intersects(next) || (kinds.contains(Kinds::TS_DIRECTIVE) && !pragma) {
            return kinds;
        }
        end = comment.span.start;
    }
    Kinds::PLAIN
}

#[derive(Default, Debug)]
struct Tally {
    edits: usize,
    refused: usize,
    skipped: usize,
    asi: usize,
}

#[test]
fn attribute_removals_compile_like_the_source_without_the_attribute() {
    let built_ins = solid_compile::default_built_ins();
    let mut tally = Tally::default();
    let cases = std::env::var("REMOVAL_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1500);
    for seed in 0..cases {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (seed + 1));
        let nl = *rng.pick(&BREAKS);
        let header = if rng.below(2) == 0 {
            format!("/** @jsxImportSource @solidjs/web */{nl}")
        } else {
            String::new()
        };
        let tag = *rng.pick(&["div", "Comp", "For"]);
        let count = 1 + rng.below(4);
        // Each attribute, and whether a comment sits inside its value.
        let mut attributes = Vec::new();
        for _ in 0..count {
            let mut text = rng.pick(&ATTRIBUTES).to_string();
            if rng.below(4) == 0 {
                text = format!("title={{{} \"v\"}}", comment(&mut rng, nl));
            }
            attributes.push(text);
        }
        let mut separators = Vec::new();
        for index in 0..=count {
            // Before an attribute: required after the tag name or a bare name.
            let required = index == 0
                || (index < count
                    && !attributes[index - 1].ends_with(['}', '"'])
                    && !attributes[index].starts_with('{'));
            separators.push(separator(&mut rng, nl, required));
        }
        let close = if rng.below(2) == 0 {
            "/>".to_owned()
        } else {
            format!(">{{x}}</{tag}>")
        };
        let element = |skip: Option<usize>| {
            let mut out = format!("<{tag}");
            let push = |out: &mut String, piece: &str| {
                // What one writes without the attribute: two names never run together.
                if out.ends_with(|c: char| c.is_alphanumeric())
                    && piece.starts_with(|c: char| c.is_alphanumeric())
                {
                    out.push(' ');
                }
                out.push_str(piece);
            };
            for index in 0..count {
                push(&mut out, &separators[index]);
                if Some(index) != skip {
                    push(&mut out, &attributes[index]);
                }
            }
            push(&mut out, &separators[count]);
            out.push_str(&close);
            out
        };
        let module = |element: String| {
            format!(
                "{header}import {{ For }} from \"solid-js\";{nl}const Comp = (p: any) => p.children;{nl}declare const x: number;{nl}export const App = (p: any) => ({nl}  {element}{nl});{nl}"
            )
        };
        let source = module(element(None));
        let target = rng.below(count);
        let reference = module(element(Some(target)));
        let allocator = Allocator::default();
        let Ok(parsed) = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()) else {
            tally.skipped += 1;
            continue;
        };
        if configurations(&built_ins)
            .iter()
            .any(|options| compiled(&source, options).is_err())
        {
            tally.skipped += 1;
            continue;
        }
        struct First<'m, 'a> {
            module: &'m solid_syntax::Module<'a>,
            index: usize,
            removal: Option<Removal>,
            inside: Option<oxc_span::Span>,
        }
        impl<'a> Visit<'a> for First<'_, 'a> {
            fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
                if self.removal.is_none() {
                    self.inside = Some(oxc_span::GetSpan::span(&element.attributes[self.index]));
                    self.removal = Some(fix::remove_attribute(
                        self.module,
                        &element.attributes,
                        self.index,
                        PlainComments::Drop,
                    ));
                }
                walk::walk_jsx_opening_element(self, element);
            }
        }
        let mut first = First {
            module: &parsed,
            index: target,
            removal: None,
            inside: None,
        };
        first.visit_program(&parsed.program);
        let span = first.inside.expect("the element");
        // Classified here, comment by comment, not through the table under test.
        let meaningful = parsed
            .comments()
            .iter()
            .filter(|c| span.start <= c.span.start && c.span.end <= span.end)
            .fold(Kinds::PLAIN, |kinds, c| {
                kinds | classify(c.span.source_text(&source), c.is_line(), c.content)
            });
        let meaningful = if meaningful.is_plain() {
            next_node_kinds(&parsed, &source, span)
        } else {
            meaningful
        };
        let context = format!("seed {seed}: attribute {target} of {source:?}");
        match first.removal.expect("a removal") {
            Removal::Refused(Refusal::Meaningful(kinds)) => {
                assert_eq!(kinds, meaningful, "{context}");
                tally.refused += 1;
            }
            Removal::Refused(refusal) => panic!("{context}: refused {refusal:?}"),
            Removal::Edits(edits) => {
                assert!(meaningful.is_plain(), "{context}: deleted {meaningful:?}");
                let fixed = apply(&source, &edits);
                assert_eq!(
                    comments(&fixed),
                    comments(&reference),
                    "{context}\n{fixed:?}"
                );
                same_output(&fixed, &reference, &built_ins, &context);
                tally.edits += 1;
            }
        }
    }
    eprintln!("attributes: {tally:?}");
    assert!(tally.edits > cases as usize / 2, "{tally:?}");
    assert!(tally.refused > 0, "{tally:?}");
}

/// Statements of a function body, some ending by ASI, the next one sometimes starting with a
/// token that would continue the one before.
const STATEMENTS: [&str; 11] = [
    "f()",
    "f(/* c */ 1, /* @__PURE__ */ g())",
    "let a{i} = g()",
    "(h)()",
    "[1].map(f)",
    "`t${x}`",
    "+x",
    "\"use server\"",
    "x = function () {}",
    "if (x) f()",
    "/re/.test(\"s\")",
];

#[test]
fn statement_removals_compile_like_the_source_without_the_statement() {
    let built_ins = solid_compile::default_built_ins();
    let mut tally = Tally::default();
    let cases = std::env::var("REMOVAL_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1500);
    for seed in 0..cases {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ (seed + 1));
        let nl = *rng.pick(&BREAKS);
        let count = 2 + rng.below(4);
        let texts: Vec<String> = (0..count)
            .map(|i| rng.pick(&STATEMENTS).replace("{i}", &i.to_string()))
            .collect();
        // A statement without `;` only before one that cannot continue it: the source holds
        // `count` statements, and removing one between such a pair leaves the pair to ASI.
        let statements: Vec<(String, bool)> = (0..count)
            .map(|i| {
                let next_continues = texts
                    .get(i + 1)
                    .is_some_and(|next| next.starts_with(['(', '[', '`', '+', '/']));
                (texts[i].clone(), next_continues || rng.below(2) == 0)
            })
            .collect();
        let separators: Vec<String> = (0..count)
            .map(|_| {
                let mut out = separator(&mut rng, nl, false);
                // A statement after one without `;` needs a line break between them.
                out.push_str(nl);
                out.push_str("  ");
                out
            })
            .collect();
        let body = |skip: Option<usize>| {
            let mut out = String::new();
            for (index, (text, semicolon)) in statements.iter().enumerate() {
                out.push_str(&separators[index]);
                if Some(index) != skip {
                    out.push_str(text);
                    // What one writes without the removed statement: the `;` before a
                    // statement that would continue this one.
                    let continued = skip == Some(index + 1)
                        && statements
                            .get(index + 2)
                            .is_some_and(|(next, _)| next.starts_with(['(', '[', '`', '+', '/']));
                    if *semicolon || continued {
                        out.push(';');
                    }
                }
            }
            out
        };
        let module = |body: String| {
            format!(
                "declare const f: any, g: any, h: any;{nl}declare let x: any;{nl}export function run() {{{body}{nl}}}{nl}"
            )
        };
        let source = module(body(None));
        let target = rng.below(count);
        let reference = module(body(Some(target)));
        let allocator = Allocator::default();
        let Ok(parsed) = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()) else {
            tally.skipped += 1;
            continue;
        };
        let Some(Statement::ExportDeclaration(export)) = parsed.program.body.last() else {
            unreachable!()
        };
        let oxc_ast::ast::Declaration::FunctionDeclaration(function) = &export.declaration else {
            unreachable!()
        };
        let function_body = function.body.as_ref().unwrap();
        // The generator's pieces must be the parse's statements (no two merged by a missing
        // `;`, no string in the prologue), and the source must compile.
        let directives = function_body.directives.len();
        if function_body.statements.len() + directives != count
            || directives > 0
            || configurations(&built_ins)
                .iter()
                .any(|options| compiled(&source, options).is_err())
        {
            tally.skipped += 1;
            continue;
        }
        let span = oxc_span::GetSpan::span(&function_body.statements[target]);
        // Classified here, comment by comment, not through the table under test.
        let meaningful = parsed
            .comments()
            .iter()
            .filter(|c| span.start <= c.span.start && c.span.end <= span.end)
            .fold(Kinds::PLAIN, |kinds, c| {
                kinds | classify(c.span.source_text(&source), c.is_line(), c.content)
            });
        let meaningful = if meaningful.is_plain() {
            next_node_kinds(&parsed, &source, span)
        } else {
            meaningful
        };
        let context = format!("seed {seed}: statement {target} of {source:?}");
        let removal = fix::remove_statement(
            &parsed,
            Some(&function_body.directives),
            &function_body.statements,
            target,
            PlainComments::Drop,
        );
        match removal {
            Removal::Refused(Refusal::Directive) => {
                assert!(
                    target == 0 && statements[1].0.starts_with('"'),
                    "{context}: refused as a directive"
                );
                tally.refused += 1;
            }
            Removal::Refused(Refusal::Meaningful(kinds)) => {
                assert_eq!(kinds, meaningful, "{context}");
                tally.refused += 1;
            }
            Removal::Refused(refusal) => panic!("{context}: refused {refusal:?}"),
            Removal::Edits(edits) => {
                assert!(meaningful.is_plain(), "{context}: deleted {meaningful:?}");
                if edits.len() > 1 {
                    tally.asi += 1;
                }
                let fixed = apply(&source, &edits);
                assert_eq!(
                    comments(&fixed),
                    comments(&reference),
                    "{context}\n{fixed:?}"
                );
                same_output(&fixed, &reference, &built_ins, &context);
                tally.edits += 1;
            }
        }
    }
    eprintln!("statements: {tally:?}");
    assert!(tally.edits > cases as usize / 4, "{tally:?}");
    assert!(tally.asi > 0, "{tally:?}");
}

/// Arguments of a call in a JSX attribute: plain, parenthesized (whose span the parse keeps
/// inside the parentheses: fable-pr50 K1), a sequence, a spread, one after a `@__PURE__`.
const ARGUMENTS: [&str; 9] = [
    "a",
    "(b)",
    "((c))",
    "(a, b)",
    "g()",
    "...p",
    "[1]",
    "`t${a}`",
    "/* @__PURE__ */ g()",
];

/// `solid_check::fix::remove_argument` on generated argument lists: every edit parses, keeps
/// the other arguments' comments and compiles like the call written without the argument; a
/// parenthesized argument is refused ([`Refusal::Layout`]), and one after `@__PURE__`
/// ([`Refusal::Meaningful`]: the comment is inside a last argument's deleted text, or would
/// apply to the next argument).
#[test]
fn argument_removals_compile_like_the_call_without_the_argument() {
    let built_ins = solid_compile::default_built_ins();
    let mut tally = Tally::default();
    let cases = std::env::var("REMOVAL_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1500);
    for seed in 0..cases {
        let mut rng = Rng(0x5851_f42d_4c95_7f2d ^ (seed + 1));
        let nl = *rng.pick(&BREAKS);
        let count = 1 + rng.below(4);
        let arguments: Vec<&str> = (0..count).map(|_| *rng.pick(&ARGUMENTS)).collect();
        let trailing = rng.below(3) == 0;
        // Whitespace around each argument (comments: the attribute and statement properties).
        let mut space = || match rng.below(4) {
            0 => String::new(),
            1 => " ".to_owned(),
            2 => format!("{nl}  "),
            _ => "\t".to_owned(),
        };
        let spaces: Vec<(String, String)> = (0..count).map(|_| (space(), space())).collect();
        let call = |skip: Option<usize>| {
            let kept: Vec<usize> = (0..count).filter(|&i| Some(i) != skip).collect();
            let mut out = "f(".to_owned();
            for (position, &index) in kept.iter().enumerate() {
                out.push_str(&spaces[index].0);
                out.push_str(arguments[index]);
                out.push_str(&spaces[index].1);
                if position + 1 < kept.len() || trailing {
                    out.push(',');
                }
            }
            out.push(')');
            out
        };
        let module = |call: String| {
            format!(
                "declare const f: any, g: any, a: any, b: any, c: any, p: any[];{nl}export const App = () => <div title={{{call}}} />;{nl}"
            )
        };
        let source = module(call(None));
        let target = rng.below(count);
        let reference = module(call(Some(target)));
        let allocator = Allocator::default();
        let Ok(parsed) = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()) else {
            tally.skipped += 1;
            continue;
        };
        struct First<'m, 'a> {
            module: &'m solid_syntax::Module<'a>,
            index: usize,
            removal: Option<Removal>,
        }
        impl<'a> Visit<'a> for First<'_, 'a> {
            fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
                if self.removal.is_none() {
                    self.removal = Some(fix::remove_argument(
                        self.module,
                        &call.arguments,
                        self.index,
                        PlainComments::Drop,
                    ));
                }
                walk::walk_call_expression(self, call);
            }
        }
        let mut first = First {
            module: &parsed,
            index: target,
            removal: None,
        };
        first.visit_program(&parsed.program);
        let context = format!("seed {seed}: argument {target} of {source:?}");
        let argument = arguments[target];
        match first.removal.expect("a call") {
            Removal::Refused(Refusal::Layout) => {
                assert!(argument.starts_with('('), "{context}: refused as a layout");
                tally.refused += 1;
            }
            Removal::Refused(Refusal::Meaningful(kinds)) => {
                assert!(
                    argument.contains("@__PURE__") && kinds == Kinds::PURE,
                    "{context}: refused {kinds:?}"
                );
                tally.refused += 1;
            }
            Removal::Refused(refusal) => panic!("{context}: refused {refusal:?}"),
            Removal::Edits(edits) => {
                assert!(
                    !argument.starts_with('(') && !argument.contains("@__PURE__"),
                    "{context}: removed"
                );
                let fixed = apply(&source, &edits);
                assert!(
                    solid_syntax::parse_source(&allocator, &fixed, SourceType::tsx()).is_ok(),
                    "{context}: {fixed:?} does not parse"
                );
                assert_eq!(
                    comments(&fixed),
                    comments(&reference),
                    "{context}\n{fixed:?}"
                );
                same_output(&fixed, &reference, &built_ins, &context);
                tally.edits += 1;
            }
        }
    }
    eprintln!("arguments: {tally:?}");
    assert!(tally.edits > cases as usize / 4, "{tally:?}");
    assert!(tally.refused > cases as usize / 10, "{tally:?}");
}
