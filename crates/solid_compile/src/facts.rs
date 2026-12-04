//! Facts as a public, versioned query API (ARCHITECTURE.md D4).
//!
//! [`analyze`] runs the JSX transform's analysis (parse, scoping, facts, render plans: no pass,
//! no emit, no print) and answers in owned tables keyed by source range, so a linter, an editor
//! or a devtools overlay reads what the compiler itself decided instead of re-deriving it:
//!
//! - [`ExpressionFact`]: each expression a JSX element, component or fragment holds (attribute
//!   and prop values, children, spreads, handlers, refs): whether it reads something reactive and
//!   which [`Read`]s make it so, how the compiled code evaluates it ([`Evaluation`]: folded into
//!   the markup, once, in an effect, behind a getter or a memo, as a handler, as a ref), and its
//!   compile-time value when it folds.
//! - [`ElementFact`]: each JSX element and fragment: native element, component, built-in or
//!   fragment, whether it shadows a built-in, and a summary of its render plan ([`ElementPlan`]).
//! - [`IdentifierFact`]: each identifier the transform evaluates in a JSX expression: the
//!   binding it sees ([`Binding`]) and the value that binding is known to hold.
//! - [`ComponentFact`]: with [`AnalyzeOptions::refresh`], each component the refresh pass
//!   registers, with its hot-reload signature and dependencies.
//! - [`ComponentShape`] (1.1): each function shaped like a component, the lint rules' definition
//!   (`solid_semantic::components`, eslint-plugin-solid's rule) with
//!   [`AnalyzeOptions::component_shapes`]: not the refresh pass's registered components.
//!
//! Nothing here names an internal type: facts and plans refer to the tree by `NodeId`, which
//! means nothing outside one analysis; these tables use byte ranges of the source instead, and
//! own their data.
//!
//! # Versioning
//!
//! [`FACTS_API_VERSION`] is `major.minor`. Within a major, changes are additive only: a new
//! table, a new field, a new enum variant (every public struct and enum is `#[non_exhaustive]`,
//! so a match needs a wildcard arm and a consumer never constructs them), a fact reported where
//! none was before. Each addition bumps the minor. Removing or renaming anything, or changing
//! what an existing field means for the same input, bumps the major. A change of the compiler's
//! own decisions (an expression it now folds, an attribute it now writes once) is not an API
//! change: the facts always describe what this compiler does, and `solid_diff`'s snapshot
//! records every such change.

use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::*};
use oxc_ast_visit::Visit;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_kernel::{Diagnostic, Span};
use solid_passes::Jsx;
use solid_plan::{
    AttrSlot, Callee, ComponentChild, Confident, ExprRef, FragmentChild, Hole, InlineValue,
    InsertKind, PlanExpr, PlanNode, Plans, PropEntry, PropForm, RootKey, ShowTernary, SpreadEntry,
    SpreadForm, SpreadValue,
};
use solid_semantic::{Facts, Needs, RefreshMode, Registration, Signature, Visible};

use crate::{Session, TransformOptions};

/// The version of this API, `major.minor` (see the module documentation for the rules).
pub const FACTS_API_VERSION: &str = "1.1";

/// What [`analyze`] analyzes with.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct AnalyzeOptions<'t, 'o> {
    /// The options the module is compiled with: the analysis reads what its facts and plans
    /// depend on (`TransformOptions::analysis`: built-ins, static marker, `lowerShow`,
    /// conditional memoization, universal and dynamic planning, `requireImportSource`, the
    /// dialect from `filename`, TSRX), never a printing option. `passes` are ignored: the facts
    /// describe the module as written.
    pub transform: &'t TransformOptions<'o>,
    /// Compute [`Analysis::components`] and [`Analysis::refresh`] (the refresh pass's
    /// registrations and signatures): costs a print of each component.
    pub refresh: bool,
    /// Compute [`Analysis::component_shapes`] (1.1): costs the shape rule on the table walk.
    pub component_shapes: bool,
}

impl<'t, 'o> AnalyzeOptions<'t, 'o> {
    pub fn new(transform: &'t TransformOptions<'o>) -> Self {
        Self {
            transform,
            refresh: false,
            component_shapes: false,
        }
    }

    #[must_use]
    pub fn with_component_shapes(self, component_shapes: bool) -> Self {
        Self {
            component_shapes,
            ..self
        }
    }

    #[must_use]
    pub fn with_refresh(self, refresh: bool) -> Self {
        Self { refresh, ..self }
    }
}

/// A byte range of the analyzed source (UTF-8 offsets; the napi layer reports UTF-16).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Range {
    pub start: u32,
    pub end: u32,
}

impl Range {
    pub fn contains(self, offset: u32) -> bool {
        self.start <= offset && offset < self.end.max(self.start + 1)
    }

    /// Whether `self` holds `other` (equal ranges included).
    pub fn holds(self, other: Range) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    pub fn len(self) -> u32 {
        self.end - self.start
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }

    fn of(span: Span) -> Self {
        Self {
            start: span.start,
            end: span.end,
        }
    }
}

/// A value known at compile time.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    String(String),
    Number(f64),
    Boolean(bool),
}

/// Where an expression sits in its element, component or fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExpressionRole {
    /// An attribute's value on a native element (`class={x}`), or a prop's on a component
    /// (`when={x}`): the name as written.
    Attribute(String),
    /// A child expression container (`{x}`), or a `children` attribute's value.
    Child,
    /// `{...value}` as an attribute or a child.
    Spread,
    /// An event handler (`onClick={x}`), or the bound data of `onClick={[handler, data]}`.
    Event(String),
    /// A `ref`'s value.
    Ref,
}

/// How the compiled code evaluates an expression: what Solid's reactivity sees of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Evaluation {
    /// Folded at compile time into the markup or the call: never evaluated at runtime.
    Static,
    /// Evaluated once, untracked: a later change of what it reads is not seen there.
    Once,
    /// Re-evaluated in a render effect (an attribute write, an inserted child, a spread).
    Effect,
    /// Passed as a getter (a component prop, children, a spread prop): tracked wherever the
    /// receiver reads it.
    Getter,
    /// Behind a memo (a fragment's child, a lowered `<Show>`'s memoized condition).
    Memo,
    /// An event handler: called on events, never tracked.
    Handler,
    /// A ref: applied once to the element or component.
    Ref,
}

impl Evaluation {
    /// Whether a change of what it reads is seen: an effect, a getter or a memo re-reads it.
    pub fn is_tracked(self) -> bool {
        matches!(
            self,
            Evaluation::Effect | Evaluation::Getter | Evaluation::Memo
        )
    }
}

/// Why an expression is reactive: one sub-expression that can read a signal, a prop or a store.
///
/// The compiler's rule is syntactic: it cannot know that `count` is a signal, so every call
/// may read one, and every member access may read a prop or a store path. A chain is one read
/// (`store.user.name`, `props.onSelect()`); a call's arguments are reads of their own
/// (`format(props.date)` is the call and `props.date`). Nothing inside a function or a nested
/// JSX element is a read of the expression: a function runs later, and nested JSX has its own
/// facts. A member of an `import * as ns` namespace is not a read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Read {
    pub range: Range,
    pub kind: ReadKind,
    /// The identifier the chain starts at (`count` in `count()`, `props` in `props.a.b`,
    /// `this` for `this.x`), when it starts at one.
    pub root: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadKind {
    /// A call (`count()`, `props.format(x)`): a signal or memo read, or any function that may
    /// read one.
    Call,
    /// A member access (`props.name`, `store.items[0]`): a prop or a store path.
    Member,
    /// A tagged template (`` css`...` ``).
    TaggedTemplate,
    /// A dynamic `import()`.
    Import,
    /// A spread element (`[...items]`), which iterates its argument.
    Spread,
    /// An `in` test (`"key" in props`).
    In,
}

/// One expression a JSX element, component or fragment holds.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ExpressionFact {
    pub range: Range,
    pub role: ExpressionRole,
    /// The index in [`Analysis::elements`] of the element, component or fragment that holds it.
    pub element: usize,
    /// It reads something that can change ([`ExpressionFact::reads`] says what), the static
    /// marker aside.
    pub reactive: bool,
    /// A static-marker comment (`/*@static*/`) precedes it: the compiler reads it once.
    pub marked: bool,
    /// It is JSX or holds JSX (inside functions too).
    pub has_jsx: bool,
    pub evaluation: Evaluation,
    /// What it folds to at compile time, when it does.
    pub value: Option<Value>,
    /// What makes it reactive, in source order.
    pub reads: Vec<Read>,
}

impl ExpressionFact {
    /// Whether the compiled code re-reads it when what it reads changes.
    pub fn is_tracked(&self) -> bool {
        self.evaluation.is_tracked()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ElementKind {
    /// A native element (`<div>`, `<my-element>`).
    Native,
    /// A component (`<Counter>`, `<Ui.Button>`), a built-in name a binding shadows included.
    Component,
    /// A built-in imported from the runtime (`<For>`, `<Show>`), unshadowed.
    BuiltIn,
    /// A fragment (`<>...</>`).
    Fragment,
}

/// How an element is rendered, at a high level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layout {
    /// Part of a cloned HTML template (the DOM and SSR markup).
    Template,
    /// Created through the universal renderer, node by node.
    Universal,
    /// A component call (`createComponent`).
    Component,
    /// A fragment: an array of its children.
    Fragment,
    /// A built-in compiled away: a `<Show>` lowered to the conditional it renders (`lowerShow`).
    Lowered,
}

/// What the render plan decided for an element: counts of its parts by how they are
/// evaluated. Attributes are a component's props; children are a fragment's or component's
/// children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ElementPlan {
    pub layout: Option<Layout>,
    /// Attributes known at compile time: written into the template, or a static prop.
    pub static_attributes: u32,
    /// Attributes evaluated once.
    pub once_attributes: u32,
    /// Attributes re-read reactively (an effect, a getter).
    pub tracked_attributes: u32,
    pub events: u32,
    pub refs: u32,
    pub spreads: u32,
    /// Children known at compile time: text, and expressions folded into the markup.
    pub static_children: u32,
    /// Child expressions inserted at runtime ("holes").
    pub child_expressions: u32,
    /// Of `child_expressions`, the ones re-read reactively.
    pub tracked_children: u32,
}

/// One JSX element or fragment.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ElementFact {
    pub range: Range,
    /// The tag as written (`div`, `Counter`, `Ui.Button`); empty for a fragment.
    pub tag: String,
    /// The tag name's range; `None` for a fragment.
    pub tag_range: Option<Range>,
    pub kind: ElementKind,
    /// A component tag spelled like a built-in (`builtIns`) that names a binding of the
    /// module, so the built-in is not imported.
    pub shadows_built_in: bool,
    /// A JSX root: an element or fragment not inside another one's markup (one per template).
    pub root: bool,
    /// The index in [`Analysis::elements`] of the innermost element whose range holds it.
    pub parent: Option<usize>,
    pub plan: ElementPlan,
}

/// The binding an identifier sees where the transform evaluates it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Binding {
    /// A declaration initialized there: `const` or an import (`constant`), a function
    /// declaration or a binding initialized with a function (`function`).
    Declared { constant: bool, function: bool },
    /// Nothing known: a global, a parameter, or a declaration not initialized there.
    Unknown,
}

/// An identifier the transform evaluates in a JSX expression (through the operators static
/// evaluation looks through: not inside calls, functions or nested JSX).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct IdentifierFact {
    pub range: Range,
    pub name: String,
    pub binding: Binding,
    /// The string, number or boolean the binding is known to hold there.
    pub value: Option<Value>,
}

/// How the refresh pass treats the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refresh {
    /// `@refresh skip`: left alone.
    Skip,
    /// `@refresh reload` or a document shell: hot updates reload, nothing is registered.
    Reload,
    /// Components are registered and hot updates accepted.
    Register,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComponentDeclaration {
    /// A top-level `function` declaration.
    Function,
    /// A `const`/`let` declarator whose initializer is the component.
    Declarator,
    /// A `createContext()` declarator, registered without a signature.
    Context,
}

/// A component's hot-reload signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefreshSignature {
    /// The xxHash32 of the component as printed (`solid-refresh` compares it, as hex).
    Hash(u32),
    /// The component holds render calls the pass rewrites first: the signature is of the
    /// rewritten code, known only to the pass.
    AfterRenderFix,
}

/// A function shaped like a component (1.1): what the lint rules treat as one
/// (`solid_semantic::components::ComponentShapes`, eslint-plugin-solid's rule: it holds JSX of
/// its own and is not lowercase-named, a render prop, a callback of a non-PascalCase call, an
/// IIFE, a method or a class field's value; a lowercase-named one a proven Solid render site
/// renders is one: `solid_semantic::calls::FunctionUse::rendered`). Not the refresh pass's [`ComponentFact`]s (top-level,
/// a capitalized binding name, at most one parameter, JSX or not): neither set holds the other.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ComponentShape {
    /// The function's range (`function` to its closing brace, or the arrow's).
    pub range: Range,
}

/// A component the refresh pass registers.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ComponentFact {
    pub name: String,
    /// The function's or the declarator's range.
    pub range: Range,
    pub declaration: ComponentDeclaration,
    /// `None` for a context, or without signatures.
    pub signature: Option<RefreshSignature>,
    /// The module-scope and global names it reads, in first-seen order.
    pub dependencies: Vec<String>,
}

/// The facts of one module ([`analyze`]). Every table is sorted by range start (outer before
/// inner at equal starts); facts of generated nodes (a TSRX lowering's, with no source range)
/// are left out.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Analysis {
    /// `requireImportSource` skips the module: every table is empty.
    pub skipped: bool,
    pub expressions: Vec<ExpressionFact>,
    pub elements: Vec<ElementFact>,
    pub identifiers: Vec<IdentifierFact>,
    /// With [`AnalyzeOptions::refresh`]: the registered components; empty otherwise.
    pub components: Vec<ComponentFact>,
    /// With [`AnalyzeOptions::refresh`]: how the refresh pass treats the module.
    pub refresh: Option<Refresh>,
    /// With [`AnalyzeOptions::component_shapes`]: the functions shaped like components (1.1;
    /// outer before inner at equal starts); empty otherwise.
    pub component_shapes: Vec<ComponentShape>,
    /// Warnings the analysis reported (a compile error is [`analyze`]'s error instead).
    pub diagnostics: Vec<Diagnostic>,
}

impl Analysis {
    /// The expression whose range is exactly `range`.
    pub fn expression(&self, range: Range) -> Option<&ExpressionFact> {
        let index = self
            .expressions
            .partition_point(|fact| fact.range.start < range.start);
        self.expressions[index..]
            .iter()
            .take_while(|fact| fact.range.start == range.start)
            .find(|fact| fact.range == range)
    }

    /// The innermost expression whose range holds `offset`.
    pub fn expression_at(&self, offset: u32) -> Option<&ExpressionFact> {
        innermost(&self.expressions, offset, |fact| fact.range)
    }

    /// The innermost element or fragment whose range holds `offset`.
    pub fn element_at(&self, offset: u32) -> Option<&ElementFact> {
        innermost(&self.elements, offset, |fact| fact.range)
    }

    /// The identifier whose range holds `offset`.
    pub fn identifier_at(&self, offset: u32) -> Option<&IdentifierFact> {
        innermost(&self.identifiers, offset, |fact| fact.range)
    }

    /// The registered component named `name`.
    pub fn component(&self, name: &str) -> Option<&ComponentFact> {
        self.components.iter().find(|fact| fact.name == name)
    }

    /// The registered component whose range holds `offset`.
    pub fn component_at(&self, offset: u32) -> Option<&ComponentFact> {
        innermost(&self.components, offset, |fact| fact.range)
    }

    /// The innermost component-shaped function whose range holds `offset`.
    pub fn component_shape_at(&self, offset: u32) -> Option<&ComponentShape> {
        innermost(&self.component_shapes, offset, |fact| fact.range)
    }

    /// The expressions `range` holds, in source order.
    pub fn expressions_in(&self, range: Range) -> impl Iterator<Item = &ExpressionFact> {
        let index = self
            .expressions
            .partition_point(|fact| fact.range.start < range.start);
        self.expressions[index..]
            .iter()
            .take_while(move |fact| fact.range.start < range.end)
            .filter(move |fact| range.holds(fact.range))
    }

    /// The reads of the expressions `range` holds that lie in `range`, for a consumer that holds
    /// a range rather than an expression (a linter's node).
    pub fn reads_in(&self, range: Range) -> impl Iterator<Item = &Read> {
        self.expressions_in(range)
            .flat_map(|fact| fact.reads.iter())
            .filter(move |read| range.holds(read.range))
    }

    /// Every read the compiler tracks: the reads of the expressions it re-reads reactively.
    pub fn tracked_reads(&self) -> impl Iterator<Item = &Read> {
        self.expressions
            .iter()
            .filter(|fact| fact.is_tracked())
            .flat_map(|fact| fact.reads.iter())
    }
}

/// The last fact (in start order) whose range holds `offset`, among those starting at or
/// before it: the innermost one, since tables put the outer of two nested facts first.
fn innermost<T>(facts: &[T], offset: u32, range: impl Fn(&T) -> Range) -> Option<&T> {
    let end = facts.partition_point(|fact| range(fact).start <= offset);
    facts[..end]
        .iter()
        .rev()
        .find(|fact| range(fact).contains(offset))
}

/// Analyzes `source` as the JSX transform would compile it under `options.transform`: the
/// parse, the facts and the render plans, with no pass, no emit and no print. A module that
/// does not parse, or that the transform refuses, is the compile error `transform` reports.
pub fn analyze(source: &str, options: &AnalyzeOptions<'_, '_>) -> Result<Analysis, Diagnostic> {
    solid_kernel::stack::for_source(source, move || analyze_on_stack(source, options))
}

fn analyze_on_stack(
    source: &str,
    options: &AnalyzeOptions<'_, '_>,
) -> Result<Analysis, Diagnostic> {
    let transform = options.transform;
    let allocator = Allocator::default();
    let path = transform.filename.unwrap_or("");
    let session = if transform.tsrx {
        tsrx_session(&allocator, source, transform)?
    } else {
        let source_type = solid_syntax::source_type(path)?;
        Session::parse(&allocator, source, path, source_type, transform.analysis())?
    };
    analyze_in(&mut { session }, options)
}

/// [`analyze`] on a module a front end built (`solid_frontend::load`: a script parsed, a
/// `.tsrx` file lowered) in `allocator`: the same facts and plans as [`analyze`] of its source
/// under `options.transform` (whose `tsrx` and `filename` are not read; `path` names the file).
pub fn analyze_module<'a>(
    allocator: &'a Allocator,
    module: solid_syntax::Module<'a>,
    path: &str,
    options: &AnalyzeOptions<'_, '_>,
) -> Result<Analysis, Diagnostic> {
    solid_kernel::stack::for_source(module.source(), move || {
        analyze_module_on_stack(allocator, module, path, options)
    })
}

fn analyze_module_on_stack<'a>(
    allocator: &'a Allocator,
    module: solid_syntax::Module<'a>,
    path: &str,
    options: &AnalyzeOptions<'_, '_>,
) -> Result<Analysis, Diagnostic> {
    let session = Session::new(allocator, module, path, options.transform.analysis());
    analyze_in(&mut { session }, options)
}

#[cfg(feature = "tsrx")]
pub(crate) fn tsrx_session<'a, 'o>(
    allocator: &'a Allocator,
    source: &str,
    transform: &'o TransformOptions<'o>,
) -> Result<Session<'a, 'o>, Diagnostic> {
    let lowered = solid_tsrx::lower_module(
        allocator,
        source,
        transform.filename,
        transform.built_in_module(),
    )?;
    Ok(Session::new(
        allocator,
        lowered.module,
        transform.filename.unwrap_or(""),
        transform.analysis(),
    ))
}

#[cfg(not(feature = "tsrx"))]
pub(crate) fn tsrx_session<'a, 'o>(
    _: &'a Allocator,
    _: &str,
    _: &'o TransformOptions<'o>,
) -> Result<Session<'a, 'o>, Diagnostic> {
    Err(Diagnostic::error(
        "solid/configuration",
        Span::default(),
        "TSRX sources require a @solidjs/compiler build with the `tsrx` feature",
    ))
}

/// [`analyze`] on a session the caller made (a host that parses a file once for several
/// readers: its import scan, its summary, the checks): what the transform's preparation does to
/// a module before its analysis when it runs no pass (`prepare` in `lib.rs`), the
/// `requireImportSource` skip, then the attribute-value normalization; the facts and plans of
/// the tree it leaves. The session must be fresh (nothing analyzed, no diagnostics) and made
/// with `options.transform.analysis()`. It keeps the analyzed tree, so the caller can then run
/// [`Session::run_checks`] on the same facts, as [`crate::check`] does: the rules'
/// diagnostics follow [`Analysis::diagnostics`] in [`Session::diagnostics`].
pub fn analyze_in(
    session: &mut Session<'_, '_>,
    options: &AnalyzeOptions<'_, '_>,
) -> Result<Analysis, Diagnostic> {
    let transform = options.transform;
    if transform.require_import_source.is_some_and(|required| {
        !session
            .module()
            .comment_table()
            .declares_jsx_import_source(required)
    }) {
        return Ok(Analysis {
            skipped: true,
            ..Analysis::default()
        });
    }
    // What the JSX pass reads, less the names only its output avoids.
    let needs =
        Needs::JSX | Needs::STATIC_VALUES | Needs::BUILTIN_SHADOWING | Needs::SHOW | Needs::PLANS;
    debug_assert!(Jsx::NEEDS.contains(needs));
    let normalizes = attribute_value_candidate(session.source());
    let mut refresh = None;
    if options.refresh {
        // Refresh reads the module as written; the normalization below rewrites `a=<b />`,
        // which changes a component's printed signature. Without it, one analysis serves both.
        session.facts(if normalizes {
            Needs::REFRESH
        } else {
            needs | Needs::REFRESH
        });
        let facts = session.computed_facts().expect("just computed");
        refresh = Some(components(session.module(), facts));
    }
    if normalizes {
        session.edit(|allocator, module| {
            solid_syntax::normalize_jsx_attribute_values(allocator, &mut module.program)
        });
    }
    session.analyze_jsx(needs)?;
    let (Some(facts), Some(plans)) = (session.computed_facts(), session.computed_plans()) else {
        unreachable!("the session was analyzed");
    };
    let mut tables = Tables::build(plans, facts, transform.built_ins);
    let mut visit = Locate {
        tables: &mut tables,
        facts,
        active: Vec::new(),
        chain: Vec::new(),
        shapes: options
            .component_shapes
            .then(solid_semantic::components::Finder::default),
        program: &session.module().program,
        calls: std::cell::OnceCell::new(),
        component_shapes: Vec::new(),
    };
    visit.visit_program(&session.module().program);
    let component_shapes = located_shapes(visit.component_shapes);
    let mut out = tables.finish();
    out.component_shapes = component_shapes;
    if let Some((mode, components)) = refresh {
        out.refresh = Some(mode);
        out.components = components;
    }
    out.diagnostics = session.all_diagnostics();
    Ok(out)
}

/// Whether `normalize_jsx_attribute_values` can change the tree: an `=` followed by `<`
/// (whitespace between), its own prefilter.
pub(crate) fn attribute_value_candidate(source: &str) -> bool {
    let bytes = source.as_bytes();
    bytes.iter().enumerate().any(|(index, &byte)| {
        byte == b'='
            && bytes[index + 1..]
                .iter()
                .find(|byte| !byte.is_ascii_whitespace())
                == Some(&b'<')
    })
}

/// The component-shaped functions [`Locate`] found, in table order (generated ones, with no
/// source range, left out).
fn located_shapes(mut shapes: Vec<ComponentShape>) -> Vec<ComponentShape> {
    shapes.retain(|shape| !shape.range.is_empty());
    shapes.sort_by_key(|shape| (shape.range.start, std::cmp::Reverse(shape.range.end)));
    shapes
}

/// The refresh facts, located.
pub(crate) fn components(
    module: &solid_syntax::Module<'_>,
    facts: &Facts,
) -> (Refresh, Vec<ComponentFact>) {
    let refresh = facts.refresh();
    let mode = match refresh.mode {
        RefreshMode::Skip => Refresh::Skip,
        RefreshMode::Reload => Refresh::Reload,
        RefreshMode::Register => Refresh::Register,
    };
    struct Find<'f> {
        registrations: &'f FxHashMap<NodeId, Registration>,
        found: Vec<ComponentFact>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn enter_node(&mut self, kind: AstKind<'a>) {
            solid_kernel::work::tick();
            let Some(registration) = self.registrations.get(&kind.node_id()) else {
                return;
            };
            let name = match kind {
                AstKind::Function(function) => function.id.as_ref().map(|id| id.name.to_string()),
                AstKind::VariableDeclarator(declarator) => declarator
                    .id
                    .get_binding_identifier()
                    .map(|id| id.name.to_string()),
                _ => None,
            };
            let (declaration, component) = match registration {
                Registration::Function(component) => {
                    (ComponentDeclaration::Function, Some(component))
                }
                Registration::Declarator(component) => {
                    (ComponentDeclaration::Declarator, Some(component))
                }
                Registration::Context => (ComponentDeclaration::Context, None),
            };
            self.found.push(ComponentFact {
                name: name.unwrap_or_default(),
                range: Range::of(kind.span()),
                declaration,
                signature: component.and_then(|component| {
                    component.signature.map(|signature| match signature {
                        Signature::Hash(hash) => RefreshSignature::Hash(hash),
                        Signature::AfterRenderFix => RefreshSignature::AfterRenderFix,
                    })
                }),
                dependencies: component
                    .map(|component| component.dependencies.clone())
                    .unwrap_or_default(),
            });
        }
    }
    let mut find = Find {
        registrations: &refresh.registrations,
        found: Vec::new(),
    };
    if !refresh.registrations.is_empty() {
        find.visit_program(&module.program);
    }
    let mut found = find.found;
    found.retain(|fact| !fact.range.is_empty());
    found.sort_by_key(|fact| (fact.range.start, std::cmp::Reverse(fact.range.end)));
    (mode, found)
}

/// An expression found in the plans, before its range and reads are located in the tree.
struct Pending {
    node: NodeId,
    role: ExpressionRole,
    element: usize,
    evaluation: Evaluation,
    value: Option<Value>,
    range: Option<Range>,
    reads: Vec<Read>,
}

/// An element found in the plans.
struct PendingElement {
    fact: ElementFact,
}

/// The tables as the plans give them; [`Locate`] fills in what only the tree knows.
struct Tables<'f> {
    facts: &'f Facts,
    built_ins: &'f [String],
    expressions: Vec<Pending>,
    by_node: FxHashMap<NodeId, usize>,
    elements: Vec<PendingElement>,
    element_by_node: FxHashMap<NodeId, usize>,
    identifiers: Vec<IdentifierFact>,
}

impl<'f> Tables<'f> {
    fn build(plans: &Plans, facts: &'f Facts, built_ins: &'f [String]) -> Self {
        let mut tables = Self {
            facts,
            built_ins,
            expressions: Vec::new(),
            by_node: FxHashMap::default(),
            elements: Vec::new(),
            element_by_node: FxHashMap::default(),
            identifiers: Vec::new(),
        };
        // A lowered `<Show>`'s body is a root of its own, made after the root that holds the
        // `<Show>`: its children belong to the `<Show>`'s element.
        let mut bodies = Vec::new();
        for key in &plans.order {
            let root = plans.root(*key);
            match key {
                RootKey::Jsx(_) => tables.node(&root.node, None, true),
                RootKey::ShowBody { show } | RootKey::ShowCallbackBody { show } => {
                    bodies.push((*show, root))
                }
            }
        }
        for (show, root) in bodies {
            let parent = tables.element_by_node.get(&show).copied();
            match (&root.node, parent) {
                (PlanNode::Fragment(fragment), Some(parent)) => {
                    tables.fragment_children(&fragment.children, parent)
                }
                (node, parent) => tables.node(node, parent, false),
            }
        }
        tables
    }

    fn element(
        &mut self,
        node: Option<NodeId>,
        span: Span,
        tag: String,
        kind: ElementKind,
        layout: Layout,
        root: bool,
    ) -> usize {
        let index = self.elements.len();
        if let Some(node) = node {
            self.element_by_node.insert(node, index);
        }
        self.elements.push(PendingElement {
            fact: ElementFact {
                range: Range::of(span),
                tag,
                tag_range: None,
                kind,
                shadows_built_in: false,
                root,
                parent: None,
                plan: ElementPlan {
                    layout: Some(layout),
                    ..ElementPlan::default()
                },
            },
        });
        index
    }

    fn plan(&mut self, element: usize) -> &mut ElementPlan {
        &mut self.elements[element].fact.plan
    }

    fn expression(
        &mut self,
        value: ExprRef,
        role: ExpressionRole,
        element: usize,
        evaluation: Evaluation,
        value_known: Option<Value>,
    ) {
        let node = value.0;
        if self.by_node.contains_key(&node) {
            return;
        }
        self.by_node.insert(node, self.expressions.len());
        self.expressions.push(Pending {
            node,
            role,
            element,
            evaluation,
            value: value_known,
            range: None,
            reads: Vec::new(),
        });
    }

    fn node(&mut self, node: &PlanNode, parent: Option<usize>, root: bool) {
        match node {
            PlanNode::Element(element) => {
                let layout = if element.universal {
                    Layout::Universal
                } else {
                    Layout::Template
                };
                let index = self.element(
                    Some(element.node),
                    element.span,
                    element.tag.clone(),
                    ElementKind::Native,
                    layout,
                    root,
                );
                for slot in &element.attrs {
                    self.attribute(slot, index);
                }
                if let Some(spread) = &element.spread {
                    for entry in &spread.entries {
                        self.spread_entry(entry, index);
                    }
                }
                for child in &element.children {
                    self.element_child(child, index);
                }
            }
            PlanNode::Component(component) => {
                let (kind, layout) = match &component.callee {
                    Callee::BuiltIn(_) => (ElementKind::BuiltIn, Layout::Component),
                    _ => (ElementKind::Component, Layout::Component),
                };
                let index = self.element(
                    Some(component.node),
                    component.span,
                    component.label.clone(),
                    kind,
                    layout,
                    root,
                );
                // An identifier tag spelled like a built-in is the built-in unless a binding
                // shadows it (the plan's `Callee::BuiltIn`).
                self.elements[index].fact.shadows_built_in = matches!(
                    &component.callee,
                    Callee::Identifier(name) if self.built_ins.iter().any(|b| b == name)
                );
                for prop in &component.props {
                    self.prop(prop, index);
                }
                // Several children are one getter returning an array, their reactive ones
                // behind memos; one child is a getter when it is reactive.
                let several = component.children.len() > 1;
                for child in &component.children {
                    self.component_child(child, index, several);
                }
            }
            PlanNode::Fragment(fragment) => {
                let index = self.element(
                    None,
                    fragment.span,
                    String::new(),
                    ElementKind::Fragment,
                    Layout::Fragment,
                    root,
                );
                self.fragment_children(&fragment.children, index);
            }
            PlanNode::Text { .. } => {
                if let Some(parent) = parent {
                    self.plan(parent).static_children += 1;
                }
            }
            PlanNode::Insert(insert) => {
                if let Some(parent) = parent {
                    self.insert(insert, parent);
                }
            }
            // Another renderer's element: a root of its own, walked as one.
            PlanNode::Foreign(_) => {}
        }
    }

    fn attribute(&mut self, slot: &AttrSlot, element: usize) {
        match slot {
            AttrSlot::Inline {
                name,
                value,
                expression,
                ..
            } => {
                self.plan(element).static_attributes += 1;
                if let Some((expression, _)) = expression {
                    let value = match value {
                        InlineValue::Folded(confident) => Some(confident_value(confident)),
                        InlineValue::Text(text) => Some(Value::String(text.clone())),
                        InlineValue::Bare => None,
                    };
                    self.expression(
                        *expression,
                        ExpressionRole::Attribute(name.clone()),
                        element,
                        Evaluation::Static,
                        value,
                    );
                }
            }
            AttrSlot::Write {
                name,
                value,
                dynamic,
                marked,
                confident,
                ..
            } => {
                // As the DOM emitter decides: a `class` or `style` value not known at compile
                // time is diffed in an effect even when it reads nothing reactive (it may be a
                // store).
                let class_or_style = name == "class" || name == "style";
                let tracked = !marked && (*dynamic || (class_or_style && !confident));
                let evaluation = if tracked {
                    self.plan(element).tracked_attributes += 1;
                    Evaluation::Effect
                } else {
                    self.plan(element).once_attributes += 1;
                    Evaluation::Once
                };
                if let PlanExpr::Source(value) = value {
                    self.expression(
                        *value,
                        ExpressionRole::Attribute(name.clone()),
                        element,
                        evaluation,
                        None,
                    );
                }
            }
            AttrSlot::Children(children) => {
                if let Some(insert) = &children.child {
                    self.insert(insert, element);
                } else if children.folded.is_some() {
                    self.plan(element).static_children += 1;
                }
            }
            AttrSlot::Event { name, handler, .. } => {
                self.plan(element).events += 1;
                for value in [Some(&handler.value), handler.data.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    if let PlanExpr::Source(value) = value {
                        self.expression(
                            *value,
                            ExpressionRole::Event(name.clone()),
                            element,
                            Evaluation::Handler,
                            None,
                        );
                    }
                }
            }
            AttrSlot::Ref(shape) => {
                self.plan(element).refs += 1;
                if let PlanExpr::Source(value) = &shape.value {
                    self.expression(*value, ExpressionRole::Ref, element, Evaluation::Ref, None);
                }
            }
        }
    }

    fn spread_entry(&mut self, entry: &SpreadEntry, element: usize) {
        match entry {
            SpreadEntry::Source { value, form, .. } => {
                self.plan(element).spreads += 1;
                let evaluation = match form {
                    SpreadForm::Thunk | SpreadForm::Callee => Evaluation::Effect,
                    SpreadForm::Raw | SpreadForm::Marked => Evaluation::Once,
                };
                self.expression(*value, ExpressionRole::Spread, element, evaluation, None);
            }
            SpreadEntry::Prop { name, value, .. } => {
                self.spread_value(value, ExpressionRole::Attribute(name.clone()), element)
            }
            SpreadEntry::Key { value, .. } => {
                self.spread_value(value, ExpressionRole::Attribute("$key".into()), element)
            }
        }
    }

    /// An attribute of an element with a spread: a prop of the object the spread applies.
    fn spread_value(&mut self, value: &SpreadValue, role: ExpressionRole, element: usize) {
        match value {
            SpreadValue::Bare | SpreadValue::Text(_) => self.plan(element).static_attributes += 1,
            SpreadValue::Expression {
                value,
                dynamic,
                literal,
                ..
            } => {
                let evaluation = if *dynamic {
                    self.plan(element).tracked_attributes += 1;
                    Evaluation::Getter
                } else {
                    self.plan(element).once_attributes += 1;
                    Evaluation::Once
                };
                let known = literal.as_ref().map(confident_value);
                self.expression(*value, role, element, evaluation, known);
            }
        }
    }

    fn element_child(&mut self, child: &PlanNode, element: usize) {
        self.node(child, Some(element), false);
    }

    fn insert(&mut self, insert: &solid_plan::Insert, element: usize) {
        let evaluation = match insert.kind {
            InsertKind::Static => Evaluation::Static,
            InsertKind::Once => Evaluation::Once,
            InsertKind::Dynamic => Evaluation::Effect,
        };
        let plan = self.plan(element);
        if evaluation == Evaluation::Static {
            plan.static_children += 1;
        } else {
            plan.child_expressions += 1;
            if evaluation.is_tracked() {
                plan.tracked_children += 1;
            }
        }
        let role = if insert.spread {
            ExpressionRole::Spread
        } else {
            ExpressionRole::Child
        };
        match &insert.value {
            PlanExpr::Source(value) => {
                let known = insert.folded.clone().map(static_value);
                self.expression(*value, role, element, evaluation, known);
            }
            PlanExpr::Show(ternary) => {
                let condition = match &insert.hole {
                    Hole::Condition(condition) if condition.memoizes() => Evaluation::Memo,
                    _ => evaluation,
                };
                self.show(ternary, condition, evaluation);
            }
            PlanExpr::Folded(_) | PlanExpr::Synth(_) => {}
        }
    }

    /// A `<Show>` lowered to `when ? children : fallback`: `when` evaluated as `condition`,
    /// `fallback` as the rest of the hole.
    fn show(&mut self, ternary: &ShowTernary, condition: Evaluation, branches: Evaluation) {
        let index = self.element(
            Some(ternary.show),
            ternary.span,
            "Show".into(),
            ElementKind::BuiltIn,
            Layout::Lowered,
            false,
        );
        let tracked = |plan: &mut ElementPlan, evaluation: Evaluation| {
            if evaluation.is_tracked() {
                plan.tracked_attributes += 1;
            } else {
                plan.once_attributes += 1;
            }
        };
        tracked(self.plan(index), condition);
        self.expression(
            ternary.when,
            ExpressionRole::Attribute("when".into()),
            index,
            condition,
            None,
        );
        if let Some(fallback) = ternary.fallback {
            tracked(self.plan(index), branches);
            self.expression(
                fallback,
                ExpressionRole::Attribute("fallback".into()),
                index,
                branches,
                None,
            );
        }
    }

    fn prop(&mut self, prop: &PropEntry, element: usize) {
        match prop {
            PropEntry::Bare { .. } | PropEntry::Text { .. } => {
                self.plan(element).static_attributes += 1;
            }
            PropEntry::Value {
                name, value, form, ..
            } => {
                let evaluation = match form {
                    PropForm::Static => {
                        self.plan(element).once_attributes += 1;
                        Evaluation::Once
                    }
                    PropForm::Getter | PropForm::Condition(_) | PropForm::InlinedCall => {
                        self.plan(element).tracked_attributes += 1;
                        Evaluation::Getter
                    }
                };
                self.expression(
                    *value,
                    ExpressionRole::Attribute(name.clone()),
                    element,
                    evaluation,
                    None,
                );
            }
            PropEntry::Spread { value, dynamic, .. } => {
                self.plan(element).spreads += 1;
                let evaluation = if *dynamic {
                    Evaluation::Getter
                } else {
                    Evaluation::Once
                };
                self.expression(*value, ExpressionRole::Spread, element, evaluation, None);
            }
            PropEntry::Ref { value, .. } => {
                self.plan(element).refs += 1;
                self.expression(*value, ExpressionRole::Ref, element, Evaluation::Ref, None);
            }
        }
    }

    fn component_child(&mut self, child: &ComponentChild, element: usize, several: bool) {
        match child {
            ComponentChild::Text { .. } => self.plan(element).static_children += 1,
            ComponentChild::Expression { value, dynamic, .. }
            | ComponentChild::Spread { value, dynamic, .. } => {
                let evaluation = match (several, *dynamic) {
                    (true, true) => Evaluation::Memo,
                    (true, false) | (false, true) => Evaluation::Getter,
                    (false, false) => Evaluation::Once,
                };
                let plan = self.plan(element);
                plan.child_expressions += 1;
                if *dynamic {
                    plan.tracked_children += 1;
                }
                let role = if matches!(child, ComponentChild::Spread { .. }) {
                    ExpressionRole::Spread
                } else {
                    ExpressionRole::Child
                };
                self.expression(*value, role, element, evaluation, None);
            }
            ComponentChild::Node(node) => self.node(node, Some(element), false),
        }
    }

    fn fragment_children(&mut self, children: &[FragmentChild], element: usize) {
        for child in children {
            match child {
                FragmentChild::Text { .. } => self.plan(element).static_children += 1,
                FragmentChild::Expression { value, hole, .. } => {
                    let evaluation = if hole.is_some() {
                        Evaluation::Memo
                    } else {
                        Evaluation::Once
                    };
                    let plan = self.plan(element);
                    plan.child_expressions += 1;
                    if hole.is_some() {
                        plan.tracked_children += 1;
                    }
                    self.expression(*value, ExpressionRole::Child, element, evaluation, None);
                }
                FragmentChild::Spread { value, dynamic, .. } => {
                    let evaluation = if *dynamic {
                        Evaluation::Memo
                    } else {
                        Evaluation::Once
                    };
                    let plan = self.plan(element);
                    plan.child_expressions += 1;
                    if *dynamic {
                        plan.tracked_children += 1;
                    }
                    self.expression(*value, ExpressionRole::Spread, element, evaluation, None);
                }
                FragmentChild::Node(node) => self.node(node, Some(element), false),
                FragmentChild::Show { ternary, hole, .. } => {
                    let (condition, branches) = match hole {
                        Some(Hole::Condition(condition)) if condition.memoizes() => {
                            (Evaluation::Memo, Evaluation::Memo)
                        }
                        Some(_) => (Evaluation::Memo, Evaluation::Memo),
                        None => (Evaluation::Once, Evaluation::Once),
                    };
                    let plan = self.plan(element);
                    plan.child_expressions += 1;
                    if hole.is_some() {
                        plan.tracked_children += 1;
                    }
                    self.show(ternary, condition, branches);
                }
            }
        }
    }

    /// The tables, sorted, with what the tree located; facts without a source range dropped.
    fn finish(self) -> Analysis {
        let Tables {
            facts,
            expressions,
            elements,
            mut identifiers,
            ..
        } = self;
        // Elements: drop the unlocated, sort, and remap the indices expressions hold.
        let mut order: Vec<usize> = (0..elements.len())
            .filter(|&index| !elements[index].fact.range.is_empty())
            .collect();
        // At equal ranges, an element before the fragment the plan wraps it in (a lowered
        // `<Show>` as a component's child is planned as a fragment of one).
        order.sort_by_key(|&index| {
            let fact = &elements[index].fact;
            let range = fact.range;
            (
                range.start,
                std::cmp::Reverse(range.end),
                fact.kind == ElementKind::Fragment,
                index,
            )
        });
        let mut remap = vec![usize::MAX; elements.len()];
        let mut kept: Vec<usize> = Vec::with_capacity(order.len());
        for &old in &order {
            let fact = &elements[old].fact;
            // A fragment no source spells: the same range as the element before it.
            if fact.kind == ElementKind::Fragment
                && let Some(&previous) = kept.last()
                && elements[previous].fact.range == fact.range
            {
                remap[old] = remap[previous];
                continue;
            }
            remap[old] = kept.len();
            kept.push(old);
        }
        let order = kept;
        let mut elements: Vec<Option<PendingElement>> = elements.into_iter().map(Some).collect();
        let mut sorted: Vec<ElementFact> = order
            .iter()
            .map(|&index| elements[index].take().expect("once").fact)
            .collect();
        // Parents: the innermost earlier element whose range holds each one.
        let mut stack: Vec<usize> = Vec::new();
        for index in 0..sorted.len() {
            let range = sorted[index].range;
            while let Some(&top) = stack.last() {
                if sorted[top].range.holds(range) {
                    break;
                }
                stack.pop();
            }
            sorted[index].parent = stack.last().copied();
            stack.push(index);
        }
        let mut expressions: Vec<ExpressionFact> = expressions
            .into_iter()
            .filter_map(|pending| {
                let range = pending.range.filter(|range| !range.is_empty())?;
                let element = remap[pending.element];
                (element != usize::MAX)
                    .then_some(ExpressionFact {
                        range,
                        role: pending.role,
                        element,
                        reactive: false,
                        marked: false,
                        has_jsx: false,
                        evaluation: pending.evaluation,
                        value: pending.value,
                        reads: pending.reads,
                    })
                    .map(|fact| (pending.node, fact))
            })
            .map(|(node, mut fact)| {
                let dynamic = facts.jsx().get(node).unwrap_or_default();
                fact.reactive = dynamic.without_tags;
                fact.marked = dynamic.marked;
                fact.has_jsx = dynamic.has_jsx;
                fact
            })
            .collect();
        expressions.sort_by_key(|fact| (fact.range.start, std::cmp::Reverse(fact.range.end)));
        identifiers.retain(|fact| !fact.range.is_empty());
        identifiers.sort_by_key(|fact| fact.range.start);
        identifiers.dedup_by_key(|fact| fact.range);
        Analysis {
            skipped: false,
            expressions,
            elements: sorted,
            identifiers,
            components: Vec::new(),
            refresh: None,
            component_shapes: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

fn confident_value(confident: &Confident) -> Value {
    match confident {
        Confident::Str(value) => Value::String(value.clone()),
        Confident::Num(value) => Value::Number(*value),
        Confident::Bool(value) => Value::Boolean(*value),
    }
}

fn static_value(value: solid_semantic::StaticValue) -> Value {
    match value {
        solid_semantic::StaticValue::String(value) => Value::String(value),
        solid_semantic::StaticValue::Number(value) => Value::Number(value),
    }
}

/// One walk of the analyzed tree: the ranges of the planned expressions and elements, the
/// reads inside each expression, the identifiers the transform evaluates, and the
/// component-shaped functions (`solid_semantic::components::Finder` on the same walk).
struct Locate<'t, 'f> {
    tables: &'t mut Tables<'f>,
    facts: &'f Facts,
    /// The expressions being walked, innermost last: (index, node, functions or nested JSX
    /// entered since).
    active: Vec<(usize, NodeId, u32)>,
    /// For each open node: the child that continues its read chain (a call's callee, a
    /// member's object, through parentheses and `!`), when it is a read or continues one.
    chain: Vec<Option<NodeId>>,
    /// With [`AnalyzeOptions::component_shapes`].
    shapes: Option<solid_semantic::components::Finder>,
    program: &'f Program<'f>,
    /// The call graph the component list reads uses from (`Calls::function_use`), built for
    /// the first function with JSX of its own: under Solid's transform and Solid 2.0.4's
    /// packages by premise ([`solid_semantic::Host::SOLID`], as a check host without bundler
    /// aliases), opaque past the depth the walks recurse to.
    calls: std::cell::OnceCell<solid_semantic::Calls>,
    component_shapes: Vec<ComponentShape>,
}

/// The depth past which the call graph is not built for the component list (the checker's
/// `MAX_PLANNED_DEPTH`): its walk recurses on the tree.
const MAX_CALLS_DEPTH: usize = 256;

impl<'a> Visit<'a> for Locate<'_, '_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        if let Some(shapes) = &mut self.shapes {
            shapes.enter(kind);
        }
        let node = kind.node_id();
        if let Some(&index) = self.tables.by_node.get(&node) {
            self.tables.expressions[index].range = Some(Range::of(kind.span()));
            self.active.push((index, node, 0));
        }
        if let Some(&index) = self.tables.element_by_node.get(&node)
            && let AstKind::JSXElement(element) = kind
        {
            let span = element.opening_element.name.span();
            self.tables.elements[index].fact.tag_range = Some(Range::of(span));
        }
        let continues = self.chain.last().copied().flatten() == Some(node);
        let mut next = None;
        if let Some(&(index, _, 0)) = self.active.last() {
            let read = match kind {
                AstKind::CallExpression(call) => {
                    next = Some(call.callee.node_id());
                    Some(ReadKind::Call)
                }
                AstKind::StaticMemberExpression(member) => {
                    next = Some(member.object.node_id());
                    Some(ReadKind::Member)
                }
                AstKind::ComputedMemberExpression(member) => {
                    next = Some(member.object.node_id());
                    Some(ReadKind::Member)
                }
                AstKind::PrivateFieldExpression(member) => {
                    next = Some(member.object.node_id());
                    Some(ReadKind::Member)
                }
                AstKind::TaggedTemplateExpression(_) => Some(ReadKind::TaggedTemplate),
                AstKind::ImportExpression(_) => Some(ReadKind::Import),
                AstKind::SpreadElement(_) => Some(ReadKind::Spread),
                AstKind::BinaryExpression(binary) if binary.operator == BinaryOperator::In => {
                    Some(ReadKind::In)
                }
                AstKind::ParenthesizedExpression(parenthesized) if continues => {
                    next = Some(parenthesized.expression.node_id());
                    None
                }
                AstKind::TSNonNullExpression(non_null) if continues => {
                    next = Some(non_null.expression.node_id());
                    None
                }
                _ => None,
            };
            // A link of a chain already read is part of that read; a member of a namespace
            // import is static (the facts' own rule).
            if let Some(read) = read
                && !continues
                && self
                    .facts
                    .jsx()
                    .get(node)
                    .is_some_and(|dynamic| dynamic.without_tags)
            {
                self.tables.expressions[index].reads.push(Read {
                    range: Range::of(kind.span()),
                    kind: read,
                    root: chain_root(kind),
                });
            }
            if let AstKind::IdentifierReference(identifier) = kind {
                self.identifier(identifier);
            }
        } else if let AstKind::IdentifierReference(identifier) = kind
            && !self.active.is_empty()
        {
            self.identifier(identifier);
        }
        self.chain.push(next);
        if matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
        ) && let Some(top) = self.active.last_mut()
        {
            top.2 += 1;
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        let (program, scoping, calls) = (self.program, &self.facts.scoping, &self.calls);
        if let Some(shapes) = &mut self.shapes
            && shapes.leave_used(kind, |node| {
                calls
                    .get_or_init(|| {
                        if !solid_semantic::depth::within(program, MAX_CALLS_DEPTH) {
                            return solid_semantic::Calls::unknown();
                        }
                        let imports = solid_semantic::Imports::find(program);
                        solid_semantic::Calls::find(
                            program,
                            scoping,
                            &imports,
                            solid_semantic::Host::SOLID,
                        )
                    })
                    .function_use(node)
            })
        {
            self.component_shapes.push(ComponentShape {
                range: Range::of(kind.span()),
            });
        }
        let node = kind.node_id();
        if matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
        ) && let Some(top) = self.active.last_mut()
            && top.1 != node
        {
            top.2 = top.2.saturating_sub(1);
        }
        self.chain.pop();
        if self.active.last().is_some_and(|top| top.1 == node) {
            self.active.pop();
        }
    }
}

impl Locate<'_, '_> {
    fn identifier(&mut self, identifier: &IdentifierReference<'_>) {
        let Some(visible) = self.facts.static_values().get(identifier.node_id()) else {
            return;
        };
        let (binding, value) = match visible {
            Visible::Binding(facts) => (
                Binding::Declared {
                    constant: facts.is_const,
                    function: facts.is_function,
                },
                facts
                    .value
                    .clone()
                    .map(static_value)
                    .or(facts.flag.map(Value::Boolean)),
            ),
            Visible::Unbound | Visible::Unknown => (Binding::Unknown, None),
        };
        self.tables.identifiers.push(IdentifierFact {
            range: Range::of(identifier.span),
            name: identifier.name.to_string(),
            binding,
            value,
        });
    }
}

/// The identifier (or `this`) a call or member chain starts at.
fn chain_root(kind: AstKind<'_>) -> Option<String> {
    let mut expression = match kind {
        AstKind::CallExpression(call) => &call.callee,
        AstKind::StaticMemberExpression(member) => &member.object,
        AstKind::ComputedMemberExpression(member) => &member.object,
        AstKind::PrivateFieldExpression(member) => &member.object,
        _ => return None,
    };
    loop {
        expression = match expression {
            Expression::Identifier(identifier) => return Some(identifier.name.to_string()),
            Expression::ThisExpression(_) => return Some("this".into()),
            Expression::CallExpression(call) => &call.callee,
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            Expression::PrivateFieldExpression(member) => &member.object,
            Expression::ParenthesizedExpression(parenthesized) => &parenthesized.expression,
            Expression::TSNonNullExpression(non_null) => &non_null.expression,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => &call.callee,
                ChainElement::StaticMemberExpression(member) => &member.object,
                ChainElement::ComputedMemberExpression(member) => &member.object,
                ChainElement::PrivateFieldExpression(member) => &member.object,
                ChainElement::TSNonNullExpression(non_null) => &non_null.expression,
            },
            _ => return None,
        };
    }
}
