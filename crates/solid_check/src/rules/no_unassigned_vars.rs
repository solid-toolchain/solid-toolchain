//! `solid/no-unassigned-vars`: a `let` or `var` that is read but never assigned, so always
//! `undefined` (eslint-plugin-solid's rule of the same name: ESLint's `no-unassigned-vars`,
//! with `ref={el}` counted as an assignment).
//!
//! A variable is reported when it is declared without an initializer (not in a `for`-`in`/`of`
//! head, not `declare`d, not in an ambient `declare module`/`namespace`/`global`), has exactly
//! one declaration, no reference writes it (the scopes: `=`, `+=`, `++`, a destructuring or
//! `for`-`of` target), some reference reads it (`typeof x` included), and no `ref` the compiler
//! assigns names it. Nothing is reported in a module with a direct `eval` or a `with`, either
//! of which can write any name. In a file with no `import` and no `export`
//! (`solid_semantic::script`), which may be a classic script, a top-level `var` or `let` is
//! global, and another script may assign it: only bindings below the top level are looked at.
//! A file the compiler transforms (one with JSX, `.jsx`/`.tsx`, `.tsrx`) is never one: its
//! output is an ES module, loaded as one by the bundler; nor is CommonJS (`.cjs`), whose top
//! level is the module function's. TypeScript still reads such a `.jsx`/`.tsx` file as a global
//! script, and reports a top-level variable with no type read in a function, a class property, a
//! method's computed key or a namespace (TS7034): where it checks the file, those are left to it.
//! So is an exported `let`/`var` with no type, which TypeScript does not narrow and reports
//! under `noImplicitAny` (TS7005). In sloppy code (a possible classic script, not under
//! `"use strict"` or in a class), a `var` that a block-level function of the same name assigns
//! (Annex B.3.3) and `var arguments` in a non-arrow function (the arguments object) are skipped.
//!
//! **The compiler's ref** (`solid_plan::assigned_ref`, the rule the JSX transforms apply): on a
//! native or universal element, `ref={el}` through `!` and `as` writes the element to `el`; on a
//! component, through `!`, `as` and `satisfies`, it writes the component's ref argument. Any
//! other form is a read: `ref={[el, f]}`, `ref={c ? el : f}`, a native `ref={el satisfies T}`,
//! `{...{ ref: el }}`, which apply or pass `el`'s value, `undefined` here. Such a read, whose
//! value only ever becomes a ref (the value through wrappers, an array's elements, a
//! conditional's branches, a spread object's `ref`), does not count: `undefined` there is no
//! ref, so nothing can tell; the variable is reported when something else reads it.
//!
//! **Never TypeScript's** (ARCHITECTURE.md D12). Under `strictNullChecks`, TypeScript reports a
//! never-assigned variable whose declared type excludes `undefined` wherever it is read
//! (TS2454, closures included). It accepts the rest: no annotation (`let x;`), an annotation
//! that admits `undefined` (`any`, `unknown`, `undefined`, or a union with one; not `void`), and a
//! definite assignment assertion (`let x!: T`). In a file TypeScript checks (a TypeScript
//! dialect, `.tsrx` included, or JavaScript under `// @ts-check` or `checkJs`), the rule reports
//! only those. A TypeScript annotation it cannot read as admitting `undefined` (another type, an
//! alias) is left to TypeScript, and so is a JavaScript declaration with a JSDoc `@type` tag
//! (not `@typedef` or `@typeParam`; `@type-x` and `foo@type` are taken for one), which
//! `checkJs` may type (a miss when the project does not check it): one anywhere in the run of
//! comments before the statement (before its `export`, if any), or between `export`, the
//! keyword or the previous declarator and the binding. Under `// @ts-nocheck`, every case is reported; the pragmas are read as TypeScript
//! reads them (`solid_semantic::pragmas`: line comments before the first token, the last wins). There is no fix: what to assign is the author's.

use oxc_ast::Comment;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::jsx::Extents;

use crate::{Check, CheckCx};

pub struct NoUnassignedVars;

impl Check for NoUnassignedVars {
    fn rule(&self) -> &'static str {
        "solid/no-unassigned-vars"
    }

    fn description(&self) -> &'static str {
        "A `let`/`var` read but never assigned (always `undefined`); `ref={el}` counts as an assignment, as the compiler writes the element there"
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let scoping = &cx.facts.scoping;
        let source = cx.source();
        // From the scopes alone: a non-`const` variable with one declaration, read, never
        // written, whose binding is written like a declarator without an initializer (the walk
        // decides; this only keeps parameters and `let x = ...` out). Most modules have none
        // and stop here.
        let candidates: FxHashSet<SymbolId> = scoping
            .symbol_ids()
            .filter(|&symbol| {
                let flags = scoping.symbol_flags(symbol);
                flags.intersects(
                    SymbolFlags::FunctionScopedVariable | SymbolFlags::BlockScopedVariable,
                ) && !flags.intersects(SymbolFlags::ConstVariable | SymbolFlags::Ambient)
                    && scoping.symbol_redeclarations(symbol).is_empty()
                    && may_be_uninitialized(
                        source,
                        &cx.module.program.comments,
                        scoping.symbol_span(symbol),
                    )
                    && unassigned_but_read(scoping, symbol)
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        if scoping.scope_descendants_from_root().any(|scope| {
            scoping
                .scope_flags(scope)
                .intersects(ScopeFlags::DirectEval | ScopeFlags::With)
        }) {
            return;
        }
        let program = &cx.module.program;
        // A classic script's top-level bindings are global: another script may assign them.
        // A file the compiler transforms (JSX, `.jsx`/`.tsx`, `.tsrx`) is always an ES module,
        // and CommonJS wraps its top level in the module function.
        let compiled = program.source_type.is_jsx()
            || cx.module.is_tsrx()
            || cx.facts.jsx().extents().of(program.node_id()).is_some();
        let script =
            !program.source_type.is_commonjs() && solid_semantic::script::is_script(program);
        let candidates: FxHashSet<SymbolId> = if !compiled && script {
            let root = scoping.root_scope_id();
            candidates
                .into_iter()
                .filter(|&symbol| scoping.symbol_scope_id(symbol) != root)
                .collect()
        } else {
            candidates
        };
        if candidates.is_empty() {
            return;
        }
        let mut bindings: Vec<u32> = candidates
            .iter()
            .map(|&symbol| scoping.symbol_span(symbol).start)
            .collect();
        bindings.sort_unstable();
        let check = FileCheck::of(program);
        let mut finder = Finder {
            scoping,
            source,
            comments: &program.comments,
            jsdoc: check == FileCheck::JavaScript,
            extents: cx.facts.jsx().extents(),
            bindings: &bindings,
            candidates: &candidates,
            declared: Vec::new(),
            excluded: FxHashSet::default(),
            inert: FxHashSet::default(),
            export_start: None,
            sloppy: !compiled && script && !program.has_use_strict_directive(),
        };
        finder.visit_program(program);
        // TypeScript reads a file with no import or export as a global script whatever its
        // dialect, and reports a top-level variable with no type read in a flow container of
        // its own (TS7034): a function, a namespace body (both scopes), a class property or a
        // method's computed key (`FlowContainers`, walked only for such globals). Those are
        // TypeScript's where it checks the file.
        let root = scoping.root_scope_id();
        let maybe_global = |declared: &Declared| {
            script
                && check != FileCheck::Unchecked
                && !declared.typed
                && scoping.symbol_scope_id(declared.symbol) == root
        };
        let mut containers = FlowContainers {
            symbols: finder
                .declared
                .iter()
                .filter(|declared| maybe_global(declared))
                .map(|declared| declared.symbol)
                .collect(),
            depth: 0,
            reads: FxHashSet::default(),
        };
        if !containers.symbols.is_empty() {
            containers.visit_program(program);
        }
        let typescript_global = |declared: &Declared| {
            maybe_global(declared)
                && scoping
                    .get_resolved_reference_ids(declared.symbol)
                    .iter()
                    .any(|&id| {
                        containers.reads.contains(&id)
                            || read_in_function(scoping, scoping.get_reference(id).scope_id())
                    })
        };
        // Sloppy code (Annex B.3.3): a block-level function declaration assigns its
        // function's `var` of the same name when its block runs.
        let block_functions: FxHashSet<(oxc_syntax::scope::ScopeId, &str)> =
            if finder.declared.iter().any(|declared| declared.sloppy_var) {
                block_functions(scoping)
            } else {
                FxHashSet::default()
            };
        for declared in finder.declared {
            if typescript_global(&declared) {
                continue;
            }
            // An exported `let`/`var` with no type: TypeScript does not narrow it, and
            // reports it under `noImplicitAny` (TS7005) where it checks the file.
            if declared.exported && !declared.typed && check != FileCheck::Unchecked {
                continue;
            }
            if declared.sloppy_var {
                let scope = scoping.symbol_scope_id(declared.symbol);
                let name = scoping.symbol_name(declared.symbol);
                let flags = scoping.scope_flags(scope);
                // `var arguments` in a sloppy non-arrow function is the arguments object.
                if name == "arguments"
                    && flags.contains(ScopeFlags::Function)
                    && !flags.contains(ScopeFlags::Arrow)
                {
                    continue;
                }
                if block_functions.contains(&(scope, name)) {
                    continue;
                }
            }
            if finder.excluded.contains(&declared.symbol)
                || !scoping
                    .get_resolved_reference_ids(declared.symbol)
                    .iter()
                    .any(|&id| scoping.get_reference(id).is_read() && !finder.inert.contains(&id))
            {
                continue;
            }
            let typescript_accepts = match check {
                FileCheck::Unchecked => true,
                FileCheck::TypeScript => declared.definite || declared.annotation_admits_undefined,
                FileCheck::JavaScript => !declared.jsdoc_typed,
            };
            if !typescript_accepts {
                continue;
            }
            let name = scoping.symbol_name(declared.symbol);
            cx.report(
                declared.span,
                format!("'{name}' is always 'undefined' because it's never assigned."),
                Vec::new(),
            );
        }
    }
}

/// Whether the binding at `span` may be a declarator with no initializer, by the text around it:
/// right after `let`/`var` (`let x`, `let x!: T`, `for (let x of`), or after a `,` and not
/// followed by `=`, `)` or `=>` (`let a = 1, b;`, but not a parameter `(a, b)` or `b = 1`). A
/// parameter after `(`, a pattern's binding and `let x = ...` are not; comments around the
/// binding are skipped (`let /* c */ x`). Only a prefilter: the walk finds the declarators.
fn may_be_uninitialized(source: &str, comments: &[Comment], span: Span) -> bool {
    let after = skip_comments_forward(source, comments, span.end);
    if after.starts_with('=') || after.starts_with(')') {
        return false;
    }
    let before = skip_comments_back(source, comments, span.start);
    if before.ends_with(',') {
        return true;
    }
    ["let", "var"].iter().any(|keyword| {
        before.strip_suffix(keyword).is_some_and(|rest| {
            !rest
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
        })
    })
}

/// The source before `at`, without the whitespace and comments that end it.
fn skip_comments_back<'s>(source: &'s str, comments: &[Comment], mut at: u32) -> &'s str {
    loop {
        let text = source[..at as usize].trim_end();
        let end = text.len() as u32;
        match comments.binary_search_by_key(&end, |comment| comment.span.end) {
            Ok(index) => at = comments[index].span.start,
            Err(_) => return text,
        }
    }
}

/// The source after `at`, without the whitespace and comments that begin it.
fn skip_comments_forward<'s>(source: &'s str, comments: &[Comment], mut at: u32) -> &'s str {
    loop {
        let text = source[at as usize..].trim_start();
        let start = source.len() as u32 - text.len() as u32;
        match comments.binary_search_by_key(&start, |comment| comment.span.start) {
            Ok(index) => at = comments[index].span.end,
            Err(_) => return text,
        }
    }
}

/// Whether `scope` is in a function or a namespace body, which TypeScript's control flow
/// analysis takes for containers of their own (the reference is not at the top level).
fn read_in_function(scoping: &Scoping, scope: oxc_syntax::scope::ScopeId) -> bool {
    scoping.scope_ancestors(scope).any(|scope| {
        scoping
            .scope_flags(scope)
            .intersects(ScopeFlags::Function | ScopeFlags::TsModuleBlock)
    })
}

/// The reads of `symbols` that TypeScript's control flow analysis takes from a container of
/// their own with no scope of its own (`getControlFlowContainer`: a property declaration, and
/// a function-like node, whose computed key is in it): a class property (initializer, computed
/// key, decorators; `static` and `accessor` too) and a method or accessor (class or object
/// literal, its computed key). A static block, an object property and `extends` are not.
struct FlowContainers {
    symbols: FxHashSet<SymbolId>,
    depth: u32,
    reads: FxHashSet<ReferenceId>,
}

impl FlowContainers {
    fn within(&mut self, walk: impl FnOnce(&mut Self)) {
        self.depth += 1;
        walk(self);
        self.depth -= 1;
    }
}

impl<'a> Visit<'a> for FlowContainers {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.depth > 0
            && let Some(reference) = identifier.reference_id.get()
        {
            self.reads.insert(reference);
        }
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.within(|this| walk::walk_property_definition(this, property));
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        self.within(|this| walk::walk_accessor_property(this, property));
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.within(|this| walk::walk_method_definition(this, method));
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.method || property.kind != PropertyKind::Init {
            self.within(|this| walk::walk_object_property(this, property));
        } else {
            walk::walk_object_property(self, property);
        }
    }
}

/// The block-level function declarations, as (the scope their `var` would be in, name).
fn block_functions(scoping: &Scoping) -> FxHashSet<(oxc_syntax::scope::ScopeId, &str)> {
    scoping
        .symbol_ids()
        .filter(|&symbol| scoping.symbol_flags(symbol).contains(SymbolFlags::Function))
        .filter_map(|symbol| {
            let scope = scoping.symbol_scope_id(symbol);
            if scoping.scope_flags(scope).intersects(ScopeFlags::Var) {
                return None;
            }
            let var_scope = scoping
                .scope_ancestors(scope)
                .find(|&scope| scoping.scope_flags(scope).intersects(ScopeFlags::Var))?;
            Some((var_scope, scoping.symbol_name(symbol)))
        })
        .collect()
}

/// No reference writes `symbol`, and one reads it.
fn unassigned_but_read(scoping: &Scoping, symbol: SymbolId) -> bool {
    let mut read = false;
    for reference in scoping.get_resolved_references(symbol) {
        if reference.is_write() {
            return false;
        }
        read |= reference.is_read();
    }
    read
}

/// What the file's own text and dialect say of TypeScript's check (D12).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FileCheck {
    /// A TypeScript dialect (`.tsrx` lowered to TSX included).
    TypeScript,
    /// JavaScript, checked (`// @ts-check`, or `checkJs`) or not: unannotated declarations
    /// are accepted either way.
    JavaScript,
    /// `// @ts-nocheck`, in any dialect.
    Unchecked,
}

impl FileCheck {
    /// From the file's pragmas as TypeScript reads them (`solid_semantic::pragmas`).
    fn of(program: &Program<'_>) -> FileCheck {
        if solid_semantic::pragmas::ts_check(program) == Some(false) {
            FileCheck::Unchecked
        } else if program.source_type.is_typescript() {
            FileCheck::TypeScript
        } else {
            FileCheck::JavaScript
        }
    }
}

/// Whether `comment` is a JSDoc comment with a `@type` tag (not `@typedef`, `@typeParam`).
fn jsdoc_type(source: &str, comment: &Comment) -> bool {
    if !comment.is_jsdoc() {
        return false;
    }
    let text = comment.content_span().source_text(source);
    text.match_indices("@type").any(|(at, tag)| {
        !text[at + tag.len()..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
    })
}

/// Whether a JSDoc `@type` is in the run of comments right before `statement` (only whitespace
/// and comments between): `checkJs` types its declarators from it. Each statement's run is
/// walked once.
fn jsdoc_type_before_statement(source: &str, comments: &[Comment], statement: Span) -> bool {
    let mut at = statement.start;
    loop {
        let end = source[..at as usize].trim_end().len() as u32;
        let Ok(index) = comments.binary_search_by_key(&end, |comment| comment.span.end) else {
            return false;
        };
        if jsdoc_type(source, &comments[index]) {
            return true;
        }
        at = comments[index].span.start;
    }
}

/// Whether a JSDoc `@type` lies in `before`, between the declaration's keyword (or the previous
/// declarator) and the binding (`let /** @type {T} */ x`): found by binary search, so each
/// comment is looked at for one declarator only.
fn jsdoc_type_within(source: &str, comments: &[Comment], before: Span) -> bool {
    let first = comments.partition_point(|comment| comment.span.start < before.start);
    comments[first..]
        .iter()
        .take_while(|comment| comment.span.end <= before.end)
        .any(|comment| jsdoc_type(source, comment))
}

/// Whether a type annotation admits `undefined`, so TypeScript never reports the variable
/// used before assignment: `any`, `unknown`, `undefined`, or a union with one of them (not
/// `void`: TypeScript reports `string | void` unassigned).
fn admits_undefined(ty: &TSType<'_>) -> bool {
    match ty {
        TSType::TSAnyKeyword(_) | TSType::TSUnknownKeyword(_) | TSType::TSUndefinedKeyword(_) => {
            true
        }
        TSType::TSParenthesizedType(inner) => admits_undefined(&inner.type_annotation),
        TSType::TSUnionType(union) => union.types.iter().any(admits_undefined),
        _ => false,
    }
}

/// A declaration of a candidate: `let x;`.
struct Declared {
    symbol: SymbolId,
    /// The declarator's.
    span: Span,
    /// In a JavaScript file, a JSDoc `@type` that `checkJs` may type the declarator from: one
    /// in the run of comments right before the statement, or one between the declaration's
    /// keyword (or the previous declarator) and the binding (`let /** @type {T} */ x`).
    jsdoc_typed: bool,
    /// Typed: a TypeScript annotation, `!`, or a JSDoc `@type` (TypeScript infers no `any`).
    typed: bool,
    definite: bool,
    annotation_admits_undefined: bool,
    /// `export let x`: TypeScript does not narrow it.
    exported: bool,
    /// A `var` in sloppy code (a classic script not under `"use strict"`, outside a class).
    sloppy_var: bool,
}

/// The candidates' declarations without an initializer, and the candidates a compiler-assigned
/// `ref` names or a `for`-`in`/`of` head declares.
///
/// It walks only what can hold them: a statement or expression whose span holds a candidate's
/// binding, or whose subtree holds JSX (the JSX facts' `Extents`), and all of a JSX element.
struct Finder<'f> {
    scoping: &'f Scoping,
    source: &'f str,
    comments: &'f [Comment],
    /// Whether to look for JSDoc types (a JavaScript file TypeScript may check).
    jsdoc: bool,
    extents: &'f Extents,
    /// The candidates' binding offsets, sorted.
    bindings: &'f [u32],
    candidates: &'f FxHashSet<SymbolId>,
    declared: Vec<Declared>,
    excluded: FxHashSet<SymbolId>,
    /// Reads whose value only ever becomes a ref (`ref={c ? el : f}`, `ref={[el, f]}`,
    /// `{...{ ref: el }}`): `undefined` there is no ref, so such a read changes nothing.
    inert: FxHashSet<ReferenceId>,
    /// The start of the `export` whose declaration is being visited: a JSDoc before it is the
    /// statement's (`/** @type {T} */ export let x`).
    export_start: Option<(u32, u32)>,
    /// Whether the code being visited is sloppy: a possible classic script, not under
    /// `"use strict"` or in a class.
    sloppy: bool,
}

impl Finder<'_> {
    /// Whether the node at `span` (`id`) can hold a candidate's declaration or a `ref`.
    fn holds(&self, span: Span, id: NodeId) -> bool {
        let first = self.bindings.partition_point(|&start| start < span.start);
        self.bindings
            .get(first)
            .is_some_and(|&start| start < span.end)
            || self.extents.of(id).is_some()
    }

    /// The identifiers whose value `value`, a ref, applies as is: through parentheses and
    /// TypeScript wrappers, an array's elements, a conditional's branches.
    fn ref_values(&mut self, value: &Expression<'_>) {
        match value.without_parentheses() {
            Expression::Identifier(identifier) => {
                if let Some(id) = identifier.reference_id.get() {
                    self.inert.insert(id);
                }
            }
            Expression::TSAsExpression(inner) => self.ref_values(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => self.ref_values(&inner.expression),
            Expression::TSNonNullExpression(inner) => self.ref_values(&inner.expression),
            Expression::TSTypeAssertion(inner) => self.ref_values(&inner.expression),
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    if let Some(element) = element.as_expression() {
                        self.ref_values(element);
                    }
                }
            }
            Expression::ConditionalExpression(conditional) => {
                self.ref_values(&conditional.consequent);
                self.ref_values(&conditional.alternate);
            }
            _ => {}
        }
    }

    fn exclude_declared(&mut self, declaration: &VariableDeclaration<'_>) {
        for declarator in &declaration.declarations {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                && let Some(symbol) = id.symbol_id.get()
            {
                self.excluded.insert(symbol);
            }
        }
    }
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.holds(statement.span(), statement.node_id()) {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if matches!(
            expression,
            Expression::JSXElement(_) | Expression::JSXFragment(_)
        ) || self.holds(expression.span(), expression.node_id())
        {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if !declaration.declare
            && matches!(
                declaration.kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Var
            )
        {
            // `export let x`: the statement starts at `export`.
            let (statement, exported) = match self.export_start {
                Some((export, inner)) if inner == declaration.span.start => {
                    (Span::new(export, declaration.span.end), true)
                }
                _ => (declaration.span, false),
            };
            let mut previous_end = statement.start;
            // Looked for once per statement, on its first candidate.
            let mut typed_statement = None;
            for declarator in &declaration.declarations {
                let before = Span::new(previous_end, declarator.id.span().start);
                previous_end = declarator.span.end;
                if declarator.init.is_some() {
                    continue;
                }
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    continue;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    continue;
                };
                if !self.candidates.contains(&symbol) {
                    continue;
                }
                let jsdoc_typed = self.jsdoc
                    && (*typed_statement.get_or_insert_with(|| {
                        jsdoc_type_before_statement(self.source, self.comments, statement)
                    }) || jsdoc_type_within(self.source, self.comments, before));
                self.declared.push(Declared {
                    symbol,
                    span: declarator.span,
                    jsdoc_typed,
                    typed: jsdoc_typed
                        || declarator.definite
                        || declarator.type_annotation.is_some(),
                    definite: declarator.definite,
                    annotation_admits_undefined: declarator
                        .type_annotation
                        .as_ref()
                        .is_none_or(|annotation| admits_undefined(&annotation.type_annotation)),
                    exported,
                    sloppy_var: self.sloppy && declaration.kind == VariableDeclarationKind::Var,
                });
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        let outer = self.export_start;
        if let Declaration::VariableDeclaration(declaration) = &export.declaration {
            self.export_start = Some((export.span.start, declaration.span.start));
        }
        walk::walk_export_declaration(self, export);
        self.export_start = outer;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let outer = self.sloppy;
        if function
            .body
            .as_ref()
            .is_some_and(|body| body.has_use_strict_directive())
        {
            self.sloppy = false;
        }
        walk::walk_function(self, function, flags);
        self.sloppy = outer;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let outer = self.sloppy;
        if arrow.has_use_strict_directive() {
            self.sloppy = false;
        }
        walk::walk_arrow_function_expression(self, arrow);
        self.sloppy = outer;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        let outer = self.sloppy;
        self.sloppy = false;
        walk::walk_class(self, class);
        self.sloppy = outer;
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left {
            self.exclude_declared(declaration);
        }
        walk::walk_for_in_statement(self, statement);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left {
            self.exclude_declared(declaration);
        }
        walk::walk_for_of_statement(self, statement);
    }

    // Ambient declarations: types, not variables.
    fn visit_ts_external_module_declaration(&mut self, _: &TSExternalModuleDeclaration<'a>) {}

    fn visit_ts_global_declaration(&mut self, _: &TSGlobalDeclaration<'a>) {}

    fn visit_ts_namespace_declaration(&mut self, declaration: &TSNamespaceDeclaration<'a>) {
        if !declaration.declare {
            walk::walk_ts_namespace_declaration(self, declaration);
        }
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        for item in &element.attributes {
            if let JSXAttributeItem::Attribute(attribute) = item
                && attribute.is_identifier("ref")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(value) = container.expression.as_expression()
            {
                self.ref_values(value);
            }
            // `{...{ ref: el }}`.
            if let JSXAttributeItem::SpreadAttribute(spread) = item
                && let Expression::ObjectExpression(object) = spread.argument.without_parentheses()
            {
                for property in &object.properties {
                    if let ObjectPropertyKind::ObjectProperty(property) = property
                        && property.kind == PropertyKind::Init
                        && property.key.is_specific_static_name("ref")
                    {
                        self.ref_values(&property.value);
                    }
                }
            }
            if let JSXAttributeItem::Attribute(attribute) = item
                && attribute.is_identifier("ref")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(value) = container.expression.as_expression()
                && let Some(target) = solid_plan::assigned_ref(&element.name, value)
                && let Some(reference) = target.reference_id.get()
                && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
            {
                self.excluded.insert(symbol);
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }
}
