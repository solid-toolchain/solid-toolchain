//! The public facts API (`solidjs_compiler::analyze`, ARCHITECTURE.md D4) against what the
//! compiler emits, over every in-repo JSX input (probes, Babel fixtures, pass fixtures, Solid's
//! own tests and examples).
//!
//! **Consistency.** Each expression fact is located in the DOM output through the source map
//! (every output node starting where the expression starts) and checked against the code
//! around it:
//!
//! - tracked (`effect`, `getter`, `memo`): some copy of it is re-read by the runtime: inside a
//!   function the compiler hands to `insert`, `effect`, `memo`, `spread` or `mergeProps`, inside
//!   a getter, or (a call passed as its callee, `insert(el, count)`) a direct argument of
//!   `insert` or `spread` that is not a call;
//! - `once`, `handler`, `ref`, `static`: no copy is in any of those places;
//! - `static` with a value: the value's text is in the output (the template holds it).
//!
//! **Golden.** One hash of the public answers per probe in `facts_api.golden`: a moved answer is
//! a change of what linters and editors see (`SOLID_DIFF_UPDATE_FACTS=1` rewrites it after an
//! intended change; within a major of `FACTS_API_VERSION`, answers only grow).

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::*};
use oxc_ast_visit::Visit;
use oxc_span::GetSpan;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_diff::{Input, InputKind};
use solidjs_compiler::facts::{
    Analysis, ElementKind, Evaluation, ExpressionFact, Layout, ReadKind, Value,
};
use solidjs_compiler::{AnalyzeOptions, CompileOptions, analyze, compile};

fn inputs() -> Vec<Input> {
    solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| !input.in_corpus() && input.kind == InputKind::Jsx)
        .collect()
}

fn options(input: &Input) -> AnalyzeOptions {
    AnalyzeOptions {
        compile: CompileOptions {
            filename: Some(input.filename.clone()),
            source_map: true,
            ..CompileOptions::default()
        },
        refresh: false,
        component_shapes: false,
    }
}

/// (line, UTF-16 column) of every byte offset that starts a character.
fn line_columns(text: &str) -> FxHashMap<(u32, u32), u32> {
    let mut at = FxHashMap::default();
    let (mut line, mut column) = (0u32, 0u32);
    for (offset, ch) in text.char_indices() {
        at.insert((line, column), offset as u32);
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += ch.len_utf16() as u32;
        }
    }
    at.insert((line, column), text.len() as u32);
    at
}

fn position(text: &str, offset: u32) -> (u32, u32) {
    let before = &text[..offset as usize];
    let line = before.matches('\n').count() as u32;
    let start = before.rfind('\n').map_or(0, |index| index + 1);
    (line, before[start..].encode_utf16().count() as u32)
}

/// How one output node is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    /// Inside a function the runtime re-reads (handed to a wrapper, or a getter): the function.
    Wrapped(oxc_span::Span),
    /// A direct argument of `insert` or `spread` that is not a call (a call's callee handed
    /// over, or a value passed as it is).
    Handed,
    /// Anywhere else.
    Untracked,
}

/// The runtime helpers that re-read a function the compiler hands them.
const WRAPPERS: [&str; 5] = ["_$insert", "_$effect", "_$memo", "_$spread", "_$mergeProps"];
/// The helpers a callee can be handed to directly (`insert(el, count)`).
const CALLEE_TAKERS: [&str; 4] = ["_$insert", "_$spread", "_$memo", "_$mergeProps"];

/// The helper a call calls, as its generated local (`_$insert`): the callee an identifier one of
/// the output's runtime imports binds, whatever local it binds (`_$insert2` where the module
/// spells `_$insert`, issue #359).
fn callee_name<'a>(helpers: &FxHashMap<&str, String>, call: &CallExpression<'a>) -> Option<String> {
    match &call.callee {
        Expression::Identifier(identifier) => helpers.get(identifier.name.as_str()).cloned(),
        _ => None,
    }
}

fn is_wrapper_call(
    helpers: &FxHashMap<&str, String>,
    kind: &AstKind<'_>,
    argument: oxc_span::Span,
) -> bool {
    matches!(kind, AstKind::CallExpression(call)
        if callee_name(helpers, call).is_some_and(|name| WRAPPERS.contains(&name.as_str()))
            && call.arguments.iter().any(|a| a.span() == argument))
}

/// The output's runtime imports (`@solidjs/web`, …: any module but the input's own imports'),
/// local name to the helper's generated local (`_$` + imported name).
fn runtime_helpers<'a>(program: &'a Program<'a>) -> FxHashMap<&'a str, String> {
    let mut helpers = FxHashMap::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if !matches!(
            import.source.value.as_str(),
            Some("@solidjs/web" | "solid-js/web" | "r-custom")
        ) {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier {
                helpers.insert(
                    specifier.local.name.as_str(),
                    format!("_${}", specifier.imported.name()),
                );
            }
        }
    }
    helpers
}

/// Every output node starting at one of `starts`, with where it sits.
struct Classify<'a> {
    starts: &'a FxHashSet<u32>,
    helpers: FxHashMap<&'a str, String>,
    stack: Vec<AstKind<'a>>,
    found: FxHashMap<u32, Vec<Site>>,
}

impl<'a> Visit<'a> for Classify<'a> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        let start = kind.span().start;
        // A hoisted template (`var _tmpl$ = template(...)`) is mapped from its element, but holds
        // markup, not code.
        let in_template = self.stack.iter().any(|kind| {
            matches!(kind, AstKind::VariableDeclarator(declarator)
                if declarator.id.get_identifier_name().is_some_and(|name| name.starts_with("_tmpl$")))
        });
        if self.starts.contains(&start)
            && !in_template
            && !matches!(kind, AstKind::ExpressionStatement(_))
        {
            let site = self.site(kind);
            self.found.entry(start).or_default().push(site);
        }
        self.stack.push(kind);
    }

    fn leave_node(&mut self, _: AstKind<'a>) {
        self.stack.pop();
    }
}

impl<'a> Classify<'a> {
    /// The index of the nearest ancestor below `index` that is not a parenthesis.
    fn holder(&self, index: usize) -> Option<usize> {
        (0..index)
            .rev()
            .find(|&i| !matches!(self.stack[i], AstKind::ParenthesizedExpression(_)))
    }

    /// Whether the function at `index` is re-read by the runtime: an argument of a wrapper, a
    /// getter, or the function an immediately invoked function returns as a wrapper's argument
    /// (`insert(el, (() => { const c = memo(..); return () => c() ? a : b; })())`).
    fn handed_over(&self, index: usize, span: oxc_span::Span) -> bool {
        let Some(holder) = self.holder(index) else {
            return false;
        };
        if is_wrapper_call(&self.helpers, &self.stack[holder], span) {
            return true;
        }
        // An element of an array a wrapper takes (`spread(el, [props, () => value])`).
        if let AstKind::ArrayExpression(array) = self.stack[holder]
            && let Some(above) = self.holder(holder)
            && is_wrapper_call(&self.helpers, &self.stack[above], array.span)
        {
            return true;
        }
        if let AstKind::ObjectMethodProperty(property) = self.stack[holder]
            && property.kind == ObjectMethodKind::Get
        {
            return true;
        }
        if let AstKind::MethodDefinition(method) = self.stack[holder]
            && method.kind == MethodDefinitionKind::Get
        {
            return true;
        }
        // Returned from an immediately invoked function that is a wrapper's argument.
        let mut at = holder;
        while matches!(
            self.stack[at],
            AstKind::ReturnStatement(_)
                | AstKind::ExpressionStatement(_)
                | AstKind::FunctionBody(_)
        ) {
            let Some(next) = self.holder(at) else {
                return false;
            };
            at = next;
        }
        if at == holder {
            return false;
        }
        let outer = match self.stack[at] {
            AstKind::Function(function) => function.span,
            AstKind::ArrowFunctionExpression(arrow) => arrow.span,
            _ => return false,
        };
        let Some(call) = self.holder(at) else {
            return false;
        };
        let AstKind::CallExpression(iife) = self.stack[call] else {
            return false;
        };
        if !iife.callee.span().contains_inclusive(outer) {
            return false;
        }
        self.holder(call)
            .is_some_and(|wrapper| is_wrapper_call(&self.helpers, &self.stack[wrapper], iife.span))
    }

    fn site(&self, node: AstKind<'a>) -> Site {
        // A direct argument (or an argument array's element) of a helper that takes a callee.
        let mut at = self.stack.len();
        let mut argument = node.span();
        if let Some(holder) = self.holder(at)
            && let AstKind::ArrayExpression(array) = self.stack[holder]
        {
            at = holder;
            argument = array.span;
        }
        if let Some(holder) = self.holder(at)
            && let AstKind::CallExpression(call) = self.stack[holder]
            && callee_name(&self.helpers, call)
                .is_some_and(|name| CALLEE_TAKERS.contains(&name.as_str()))
            && call.arguments.iter().any(|a| a.span() == argument)
            && !matches!(node, AstKind::CallExpression(_))
        {
            return Site::Handed;
        }
        for (index, kind) in self.stack.iter().enumerate().rev() {
            let (span, body) = match kind {
                AstKind::Function(function) => {
                    (function.span, function.body.as_ref().map(|body| body.span))
                }
                AstKind::ArrowFunctionExpression(arrow) => (arrow.span, Some(arrow.body.span())),
                _ => continue,
            };
            // A parameter belongs to the function's caller's side, not its body.
            if !body.is_some_and(|body| body.contains_inclusive(node.span())) {
                continue;
            }
            if self.handed_over(index, span) {
                return Site::Wrapped(span);
            }
            // An immediately invoked function runs where it is: look past it.
            if let Some(holder) = self.holder(index)
                && let AstKind::CallExpression(call) = self.stack[holder]
                && call.callee.span().contains_inclusive(span)
            {
                continue;
            }
            // Only the nearest function counts: one inside it runs when it is called.
            return Site::Untracked;
        }
        Site::Untracked
    }
}

/// The output offsets of the nearest element (from `element` outward, a lowered `<Show>`
/// skipped: it is the condition itself) that the map locates; `None` when that search crosses a
/// fragment the map does not locate (a fragment of one child is that child: where it is
/// created is not known).
fn owner_offsets(
    analysis: &Analysis,
    element: usize,
    mapped: &FxHashMap<(u32, u32), Vec<u32>>,
    source: &str,
) -> Option<Vec<u32>> {
    let mut at = Some(element);
    while let Some(index) = at {
        let fact = &analysis.elements[index];
        // A lowered `<Show>`'s branches are built again whenever its condition flips, and its
        // `when` is copied into its callback's body: the condition owns them.
        if fact.plan.layout == Some(Layout::Lowered) {
            return None;
        }
        {
            // Where the element is created: the first place its start maps to (later ones are
            // its parts, a closing call).
            if let Some(offsets) = mapped.get(&position(source, fact.range.start)) {
                return Some(offsets.iter().min().into_iter().copied().collect());
            }
            if fact.kind == ElementKind::Fragment {
                return None;
            }
        }
        at = fact.parent;
    }
    Some(Vec::new())
}

/// What disagrees between `analysis` and `code` (the DOM output), one line each.
/// Also counts the facts the map located in the output.
fn disagreements(
    input: &Input,
    analysis: &Analysis,
    code: &str,
    map: &str,
) -> (Vec<String>, usize) {
    let map = oxc_sourcemap::SourceMap::from_json_string(map).expect("a source map");
    let output_at = line_columns(code);
    // Source (line, column) -> the output offsets mapped from it.
    let mut mapped: FxHashMap<(u32, u32), Vec<u32>> = FxHashMap::default();
    for token in map.get_tokens() {
        if let Some(&offset) = output_at.get(&(token.get_dst_line(), token.get_dst_col())) {
            mapped
                .entry((token.get_src_line(), token.get_src_col()))
                .or_default()
                .push(offset);
        }
    }
    let locate = |start: u32| {
        mapped
            .get(&position(&input.source, start))
            .cloned()
            .unwrap_or_default()
    };
    // Each fact with where it starts in the output, and where its reads start (an object a
    // mode splits, `style={{ a: "x", b: c() }}`, writes its reactive parts in effects).
    let targets: Vec<(&ExpressionFact, Vec<u32>, Vec<u32>)> = analysis
        .expressions
        .iter()
        .map(|fact| {
            let reads = fact
                .reads
                .iter()
                .flat_map(|read| locate(read.range.start))
                .collect();
            (fact, locate(fact.range.start), reads)
        })
        .collect();
    let starts: FxHashSet<u32> = targets
        .iter()
        .flat_map(|(_, offsets, reads)| offsets.iter().chain(reads).copied())
        .collect();
    let allocator = Allocator::default();
    let parsed = oxc_parser::Parser::new(
        &allocator,
        code,
        oxc_span::SourceType::from_path(&input.filename)
            .unwrap_or_else(|_| oxc_span::SourceType::tsx()),
    )
    .parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "{}: the output does not parse: {:?}",
        input.key(),
        parsed.diagnostics
    );
    let mut classify = Classify {
        starts: &starts,
        helpers: runtime_helpers(&parsed.program),
        stack: Vec::new(),
        found: FxHashMap::default(),
    };
    classify.visit_program(&parsed.program);
    let mut out = Vec::new();
    let mut found = 0;
    for (fact, offsets, read_offsets) in targets {
        let text = &input.source[fact.range.start as usize..fact.range.end as usize];
        let sites: Vec<Site> = offsets
            .iter()
            .flat_map(|offset| classify.found.get(offset).into_iter().flatten().copied())
            .collect();
        // A call passed as its callee is tracked; a value passed as it is is read once.
        let callee_form = fact
            .reads
            .first()
            .is_some_and(|read| read.kind == ReadKind::Call && read.range == fact.range);
        // A wrapper that also creates the expression's element re-creates the element, not
        // the expression: what is tracked is the element's (a component in a reactive child).
        let owner = owner_offsets(analysis, fact.element, &mapped, &input.source);
        found += usize::from(!sites.is_empty());
        let tracked = sites.iter().any(|site| match site {
            Site::Handed => callee_form,
            Site::Wrapped(function) => !owner
                .iter()
                .flatten()
                .any(|&offset| function.start < offset && offset < function.end),
            Site::Untracked => false,
        });
        let read_tracked = read_offsets
            .iter()
            .flat_map(|offset| classify.found.get(offset).into_iter().flatten())
            .any(|site| match site {
                Site::Wrapped(function) => !owner
                    .iter()
                    .flatten()
                    .any(|&offset| function.start < offset && offset < function.end),
                Site::Handed | Site::Untracked => false,
            });
        // Where the element is created is not known (or a condition owns it): a tracked copy
        // says nothing of the expression.
        let copies = owner.is_none();
        let problem = match fact.evaluation {
            Evaluation::Effect | Evaluation::Getter | Evaluation::Memo => {
                (!sites.is_empty() && !tracked && !read_tracked)
                    .then_some("reported tracked, emitted untracked")
            }
            Evaluation::Once | Evaluation::Handler | Evaluation::Ref | Evaluation::Static => {
                (tracked && !copies).then_some("reported untracked, emitted tracked")
            }
            _ => None,
        };
        if std::env::var("FACTS_DEBUG").is_ok_and(|key| input.key().contains(&key)) {
            eprintln!(
                "{text:?} {:?} offsets {offsets:?} sites {sites:?} owner {owner:?}",
                fact.evaluation
            );
        }
        if let Some(problem) = problem {
            out.push(format!(
                "{} {}..{} `{}` {:?} {:?}: {problem}",
                input.key(),
                fact.range.start,
                fact.range.end,
                text.chars().take(60).collect::<String>(),
                fact.role,
                fact.evaluation,
            ));
        }
        if fact.evaluation == Evaluation::Static
            && let Some(Value::String(value)) = &fact.value
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ')
            && !value.contains("  ")
            && !value.trim().is_empty()
            && !code.contains(value.as_str())
        {
            out.push(format!(
                "{} `{text}`: folded to {value:?}, which the output does not hold",
                input.key()
            ));
        }
    }
    (out, found)
}

#[test]
fn the_facts_agree_with_the_emitted_code() {
    let inputs = inputs();
    assert!(inputs.len() >= 400, "only {} inputs", inputs.len());
    let (mut checked, mut located, mut total) = (0usize, 0usize, 0usize);
    let mut problems = Vec::new();
    for input in &inputs {
        let options = options(input);
        let analysis = analyze(&input.source, &options);
        let compiled = compile(&input.source, &options.compile);
        let (analysis, compiled) = match (analysis, compiled) {
            (Ok(analysis), Ok(compiled)) => (analysis, compiled),
            (Err(analyzed), Err(compiled)) => {
                // `analyze` refuses what `transform` refuses, with the same error.
                assert_eq!(
                    analyzed.message(),
                    compiled.message(),
                    "{}: different errors",
                    input.key()
                );
                continue;
            }
            (analysis, compiled) => {
                // `analyze` stops before the emit, whose own errors it cannot see.
                assert!(
                    analysis.is_ok(),
                    "{}: analyze failed where compile did not: {:?}",
                    input.key(),
                    analysis.err()
                );
                let _ = compiled;
                continue;
            }
        };
        if analysis.skipped {
            continue;
        }
        let Some(map) = compiled.source_map.as_deref() else {
            continue;
        };
        checked += 1;
        total += analysis.expressions.len();
        let (found, mapped) = disagreements(input, &analysis, &compiled.code, map);
        problems.extend(found);
        located += mapped;
    }
    assert!(checked >= 400, "only {checked} inputs compiled");
    assert!(total > 2000, "only {total} expressions");
    // Folded values are not in the output, and a few positions are not mapped: most are.
    assert!(
        located * 10 >= total * 8,
        "only {located} of {total} expressions located in the output"
    );
    eprintln!("{checked} inputs, {total} expressions, {located} located in the output");
    assert!(
        problems.is_empty(),
        "{} disagreements:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn golden_file() -> std::path::PathBuf {
    solid_diff::compiler_dir().join("crates/solid_diff/facts_api.golden")
}

#[test]
fn the_public_facts_on_the_probes_are_the_golden_ones() {
    let probes: Vec<Input> = inputs()
        .into_iter()
        .filter(|input| input.path.components().any(|c| c.as_os_str() == "probes"))
        .collect();
    assert!(probes.len() >= 250, "only {} probes", probes.len());
    let mut recorded = String::new();
    let mut texts = std::collections::HashMap::new();
    for probe in &probes {
        let mut options = options(probe);
        options.refresh = true;
        options.component_shapes = true;
        let text = match analyze(&probe.source, &options) {
            Ok(analysis) => format!("{analysis:#?}"),
            Err(error) => format!("error {:?} {}", error.code(), error.message()),
        };
        let hash = solid_diff::snapshot::fnv1a(&[&text]);
        let _ = writeln!(recorded, "{}\tfacts-api\t{hash:016x}", probe.filename);
        texts.insert(probe.filename.clone(), text);
    }
    let file = golden_file();
    if std::env::var_os("SOLID_DIFF_UPDATE_FACTS").is_some() {
        std::fs::write(&file, &recorded).expect("write the golden facts");
        return;
    }
    let golden = std::fs::read_to_string(&file).expect("the golden facts");
    let moved = solid_diff::snapshot::compare(&golden, &recorded);
    if let Some(first) = moved.first() {
        panic!(
            "the public facts moved on {} probes: {:?}\n{} now:\n{}",
            moved.len(),
            moved.iter().map(|m| m.task.clone()).collect::<Vec<_>>(),
            first.task,
            texts.get(&first.task).map_or("", String::as_str),
        );
    }
}
