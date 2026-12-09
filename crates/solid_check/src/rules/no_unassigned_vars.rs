//! `solid/no-unassigned-vars`: a `let` or `var` that is read but never assigned, so always
//! `undefined` (eslint-plugin-solid's rule of the same name: ESLint's `no-unassigned-vars`,
//! with `ref={el}` counted as an assignment).
//!
//! **Where TypeScript checks the file, only what it does not report** (ARCHITECTURE.md D12). In
//! a file TypeScript checks or may check (a TypeScript dialect, `.tsrx` included, JavaScript
//! under `// @ts-check`, or JavaScript with no pragma that the host says a checking program may
//! hold), its control-flow typing reports a variable never assigned (TS2454, at every read,
//! nested functions' included since TypeScript 5.7: it is never initialized) unless its type
//! takes `undefined`, and one with no type under `noImplicitAny` when it is exported (TS7005)
//! or read from a flow container of its own (TS7034). The rule reports there, with no type
//! layer, what TypeScript leaves: a type that takes `undefined` as written (`any`, `unknown`,
//! a union with `undefined`, `any` or `unknown`: not `T | null`, nor `void`), a
//! definite `let x!: T`, and no type (no JSDoc `@type` either) with every read in the
//! declaration's own flow container and no `export`. Those still ask the type layer whether
//! TypeScript reports TS2454, TS7005 or TS7034 over the declarator and its references
//! (`report_unless_rejected`: dropped only on yes). Every other type (an alias, `number`,
//! `T | null`, a JSDoc `@type`), and no type read from another container or exported, is
//! reported only where the type layer answers that TypeScript reports none of them there (the
//! gate `report_where_accepted`: TypeScript silent, as for a type that takes `undefined` or a
//! project without `strictNullChecks`); with no type layer, nothing. It reports every case
//! under `// @ts-nocheck` (in any dialect; pragmas as TypeScript reads them,
//! `solid_semantic::pragmas`), and in JavaScript with no pragma that the host knows no
//! checking program holds (the shared coverage fact, `TypeScope`, asked only for a variable to
//! report), where it still leaves what TypeScript would report under `checkJs` (so its reports
//! did not grow when the coverage fact replaced the host's boolean; a reviewer may lift this: a
//! JSDoc `@type` tag, not `@typedef` or `@typeParam`, in the comments before the statement or
//! its `export`, or before the binding: TS2454; an exported `let`/`var`: TS7005; a script
//! global read in a flow container: TS7034).
//!
//! A variable is reported when it is declared without an initializer (not in a `for`-`in`/`of`
//! head, not `declare`d, not in an ambient `declare module`/`namespace`/`global`), has exactly
//! one declaration, no reference writes it (the scopes: `=`, `+=`, `++`, a destructuring or
//! `for`-`of` target), some reference reads it (`typeof x` included), and no `ref` the compiler
//! assigns names it. Not a namespace's exported `let`/`var`: a property of the namespace object
//! (`N.x`), which `N.x = 5` or another block of the merged namespace writes. Nothing is reported in a module with a direct `eval` or a `with`, either
//! of which can write any name. In a file with no `import` and no `export`
//! (`solid_semantic::script`), which may be a classic script, a top-level `var` or `let` is
//! global, and another script may assign it: only bindings below the top level are looked at.
//! A file the compiler transforms (one with JSX, `.jsx`/`.tsx`, `.tsrx`) is never one: its
//! output is an ES module, loaded as one by the bundler. Nor is CommonJS (`.cjs`), whose top
//! level is Node's module function: a top-level `var` named after one of its parameters
//! (`exports`, `require`, `module`, `__filename`, `__dirname`) redeclares it and keeps its value.
//! (A `.js` file with no import or export, which Node runs as CommonJS by default, is a possible
//! classic script: its top level is not looked at.) In sloppy code (a possible classic script
//! or CommonJS, not under `"use strict"` or in a class), a `var` that a block-level function of
//! the same name assigns (Annex B.3.3) and `var arguments` in a non-arrow function or at
//! CommonJS's top level (the arguments object) are skipped.
//!
//! **The compiler's ref** (`solid_plan::assigned_ref`, the rule the JSX transforms apply): on a
//! native or universal element, `ref={el}` through `!` and `as` writes the element to `el`; on a
//! component, through `!`, `as` and `satisfies`, it writes the component's ref argument. Any
//! other form is a read: `ref={[el, f]}`, `ref={c ? el : f}`, `ref={el ?? f}`, a native
//! `ref={el satisfies T}`, `{...{ ref: el }}`, which apply or pass `el`'s value, `undefined` here.
//! Such a read, whose value only ever becomes a ref (the value through wrappers, an array's
//! elements, a conditional's branches, a logical expression's operands, a spread object's `ref`)
//! or is only tested to fall back (`ref={el ? el : f}`, `el != null ? el : f`), does not count:
//! `undefined` there is no ref, or the fallback; the variable is reported when something else
//! reads it. There is no fix: what to assign is the author's.

use oxc_ast::Comment;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use solid_kernel::Span;
use solid_semantic::jsx::Extents;

use crate::{Check, CheckCx, Needs};

pub struct NoUnassignedVars;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoUnassignedVars, crate::Presets::all(2));

impl Check for NoUnassignedVars {
    fn rule(&self) -> &'static str {
        "solid/no-unassigned-vars"
    }

    fn description(&self) -> &'static str {
        "A `let`/`var` read but never assigned (always `undefined`); `ref={el}` counts as an assignment, as the compiler writes the element there"
    }

    /// Review 3 F1: plain bindings; a `ref` counted as an assignment only keeps it silent.
    fn premise_outside_jsx(&self) -> bool {
        true
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::COVERAGE | Needs::TYPES
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let program = &cx.module.program;
        // Where TypeScript checks the file, it reports these variables (TS2454) unless the
        // declared type admits `undefined`: only what it leaves is reported (D12). What the
        // file decides alone here (its pragma, its dialect); for JavaScript with no pragma,
        // read as unchecked until a report, and the host's answer (it may cost a search of
        // the workspace's configs) asked only then.
        let mut check = match cx.file_type_scope() {
            Some(scope) if scope.may_be_checked() => FileCheck::Checked,
            Some(_) => FileCheck::Unchecked,
            None => FileCheck::MaybeChecked,
        };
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
                    && may_be_uninitialized(source, &program.comments, scoping.symbol_span(symbol))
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
        // A classic script's top-level bindings are global: another script may assign them.
        // A file the compiler transforms (JSX, `.jsx`/`.tsx`, `.tsrx`) is always an ES module,
        // and CommonJS wraps its top level in the module function.
        let compiled = program.source_type.is_jsx()
            || cx.module.is_tsrx()
            || cx.facts.jsx().extents().of(program.node_id()).is_some();
        let commonjs = !compiled && program.source_type.is_commonjs();
        let script = !commonjs && solid_semantic::script::is_script(program);
        let root = scoping.root_scope_id();
        let candidates: FxHashSet<SymbolId> = candidates
            .into_iter()
            .filter(|&symbol| {
                let top_level = scoping.symbol_scope_id(symbol) == root;
                if top_level && !compiled && script {
                    return false;
                }
                // CommonJS: a top-level `var` of a module function parameter's name redeclares
                // the parameter, which keeps its value.
                !(top_level
                    && commonjs
                    && scoping
                        .symbol_flags(symbol)
                        .contains(SymbolFlags::FunctionScopedVariable)
                    && COMMONJS_PARAMETERS.contains(&scoping.symbol_name(symbol)))
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        let mut bindings: Vec<u32> = candidates
            .iter()
            .map(|&symbol| scoping.symbol_span(symbol).start)
            .collect();
        bindings.sort_unstable();
        let mut finder = Finder {
            scoping,
            source,
            comments: &program.comments,
            // TypeScript reads a JSDoc type in JavaScript only.
            jsdoc: check != FileCheck::Unchecked && !program.source_type.is_typescript(),
            extents: cx.facts.jsx().extents(),
            bindings: &bindings,
            candidates: &candidates,
            declared: Vec::new(),
            excluded: FxHashSet::default(),
            inert: FxHashSet::default(),
            export_start: None,
            namespaces: 0,
            sloppy: !compiled && (script || commonjs) && !program.has_use_strict_directive(),
        };
        finder.visit_program(program);
        // The variables the rule may report: read other than as a ref's value.
        let counted = |declared: &Declared| {
            !finder.excluded.contains(&declared.symbol)
                && scoping
                    .get_resolved_reference_ids(declared.symbol)
                    .iter()
                    .any(|&id| scoping.get_reference(id).is_read() && !finder.inert.contains(&id))
        };
        // JavaScript with no pragma: the host's answer, asked only for a variable to report.
        // Where a checking program may hold the file, only what TypeScript leaves.
        if check == FileCheck::MaybeChecked
            && finder.declared.iter().any(counted)
            && cx.type_scope().may_be_checked()
        {
            check = FileCheck::Checked;
        }
        // JavaScript with no pragma may be checked (`checkJs`, which the host may not know):
        // what TypeScript would report there is left to it.
        let maybe_checked = check == FileCheck::MaybeChecked;
        // TypeScript reads a file with no import or export as a global script, and reports a
        // top-level variable with no type read in a flow container of its own (TS7034): a
        // function, a namespace body (both scopes), a class property or a method's computed
        // key (`FlowContainers`, walked only for such globals).
        let maybe_global = |declared: &Declared| {
            maybe_checked
                && script
                && !declared.jsdoc_typed
                && scoping.symbol_scope_id(declared.symbol) == root
        };
        // Where TypeScript checks the file, a variable with no type read in a flow container
        // of its own may be reported (TS7034 under `noImplicitAny`).
        let checked = check == FileCheck::Checked;
        let mut containers = FlowContainers {
            symbols: finder
                .declared
                .iter()
                .filter(|declared| {
                    maybe_global(declared) || (checked && declared.annotation == Annotation::None)
                })
                .map(|declared| declared.symbol)
                .collect(),
            depth: 0,
            reads: FxHashSet::default(),
            spanned: if checked {
                finder
                    .declared
                    .iter()
                    .flat_map(|declared| scoping.get_resolved_reference_ids(declared.symbol))
                    .copied()
                    .collect()
            } else {
                FxHashSet::default()
            },
            spans: FxHashMap::default(),
        };
        if !containers.symbols.is_empty() || !containers.spanned.is_empty() {
            containers.visit_program(program);
        }
        // Each scope's answer found once (a read's ancestors are walked only up to a scope
        // already answered).
        let mut in_function =
            Nearest::new(scoping, ScopeFlags::Function | ScopeFlags::TsModuleBlock);
        // Sloppy code (Annex B.3.3): a block-level function declaration assigns its
        // function's `var` of the same name when its block runs.
        let block_functions: FxHashSet<(ScopeId, &str)> =
            if finder.declared.iter().any(|declared| declared.sloppy_var) {
                block_functions(scoping)
            } else {
                FxHashSet::default()
            };
        for declared in finder.declared {
            if maybe_global(&declared)
                && scoping
                    .get_resolved_reference_ids(declared.symbol)
                    .iter()
                    .any(|&id| {
                        containers.reads.contains(&id)
                            || in_function
                                .of(scoping.get_reference(id).scope_id())
                                .is_some()
                    })
            {
                continue;
            }
            // A JSDoc `@type` (TS2454 under `checkJs`), or an exported `let`/`var`, which
            // TypeScript does not narrow and reports under `noImplicitAny` (TS7005).
            if maybe_checked && (declared.jsdoc_typed || declared.exported) {
                continue;
            }
            if declared.sloppy_var {
                let scope = scoping.symbol_scope_id(declared.symbol);
                let name = scoping.symbol_name(declared.symbol);
                let flags = scoping.scope_flags(scope);
                // `var arguments` in a sloppy non-arrow function (CommonJS's module function
                // included) is the arguments object.
                if name == "arguments"
                    && ((flags.contains(ScopeFlags::Function)
                        && !flags.contains(ScopeFlags::Arrow))
                        || (commonjs && scope == root))
                {
                    continue;
                }
                if block_functions.contains(&(scope, name)) {
                    continue;
                }
            }
            if !counted(&declared) {
                continue;
            }
            let name = scoping.symbol_name(declared.symbol);
            let message = format!("'{name}' is always 'undefined' because it's never assigned.");
            if checked {
                let references = scoping.get_resolved_reference_ids(declared.symbol);
                // The declarator and every reference: where TypeScript would report the
                // variable (TS2454 at a read, TS7005 at a read or the binding, TS7034 at the
                // binding).
                let span = references
                    .iter()
                    .filter_map(|id| containers.spans.get(id))
                    .fold(declared.span, |span, read| {
                        Span::new(span.start.min(read.start), span.end.max(read.end))
                    });
                let declaration_container =
                    in_function.of(scoping.symbol_scope_id(declared.symbol));
                let silent = match declared.annotation {
                    // TypeScript assumes the variable initialized (`!`), or its type takes the
                    // `undefined` it starts with: no TS2454.
                    Annotation::Admits | Annotation::Definite => true,
                    // No type: TypeScript reads `undefined` where the declaration's flow
                    // container reads it; an exported binding (TS7005) or a read from another
                    // container (TS7034) may be reported under `noImplicitAny`.
                    Annotation::None => {
                        !declared.exported
                            && references.iter().all(|&id| {
                                !containers.reads.contains(&id)
                                    && in_function.of(scoping.get_reference(id).scope_id())
                                        == declaration_container
                            })
                    }
                    Annotation::Other => false,
                };
                if silent {
                    // Unless the type layer finds TypeScript reports it after all.
                    let diagnostic = cx.diagnostic(declared.span, message, Vec::new());
                    cx.report_unless_rejected(&TYPESCRIPT_REPORTS, span, diagnostic);
                } else {
                    // A type the rule cannot decide: only where the type layer finds
                    // TypeScript silent.
                    let diagnostic = cx.diagnostic(declared.span, message, Vec::new());
                    cx.report_where_accepted(&TYPESCRIPT_REPORTS, span, diagnostic);
                }
                continue;
            }
            cx.report(declared.span, message, Vec::new());
        }
    }
}

/// What TypeScript reports of a variable never assigned: TS2454 ("used before being assigned"),
/// TS7005 and TS7034 (no type, under `noImplicitAny`).
const TYPESCRIPT_REPORTS: [u32; 3] = [2454, 7005, 7034];

/// The parameters of Node's CommonJS module function.
const COMMONJS_PARAMETERS: [&str; 5] = ["exports", "require", "module", "__filename", "__dirname"];

/// The nearest scope, from a scope up (itself included), whose flags intersect `flags`, each
/// scope's answer kept: over all the scopes asked, each scope is looked at once.
struct Nearest<'s> {
    scoping: &'s Scoping,
    flags: ScopeFlags,
    known: FxHashMap<ScopeId, Option<ScopeId>>,
}

impl<'s> Nearest<'s> {
    fn new(scoping: &'s Scoping, flags: ScopeFlags) -> Self {
        Self {
            scoping,
            flags,
            known: FxHashMap::default(),
        }
    }

    fn of(&mut self, scope: ScopeId) -> Option<ScopeId> {
        let mut path = Vec::new();
        let mut at = Some(scope);
        let found = loop {
            solid_kernel::work::tick();
            let Some(current) = at else {
                break None;
            };
            if let Some(&known) = self.known.get(&current) {
                break known;
            }
            if self.scoping.scope_flags(current).intersects(self.flags) {
                break Some(current);
            }
            path.push(current);
            at = self.scoping.scope_parent_id(current);
        };
        for scope in path {
            self.known.insert(scope, found);
        }
        found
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
        match solid_syntax::comments::ending_at(comments, text.len() as u32) {
            Some(comment) => at = comment.span.start,
            None => return text,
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

/// The reads of `symbols` that TypeScript's control flow analysis takes from a container of
/// their own with no scope of its own (`getControlFlowContainer`: a property declaration, and
/// a function-like node, whose computed key is in it): a class property (initializer, computed
/// key, decorators; `static` and `accessor` too) and a method or accessor (class or object
/// literal, its computed key). A static block, an object property and `extends` are not.
struct FlowContainers {
    symbols: FxHashSet<SymbolId>,
    depth: u32,
    reads: FxHashSet<ReferenceId>,
    /// The references whose spans to record (in a file TypeScript checks, the candidates').
    spanned: FxHashSet<ReferenceId>,
    spans: FxHashMap<ReferenceId, Span>,
}

impl FlowContainers {
    fn within(&mut self, walk: impl FnOnce(&mut Self)) {
        self.depth += 1;
        walk(self);
        self.depth -= 1;
    }
}

impl<'a> Visit<'a> for FlowContainers {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(reference) = identifier.reference_id.get() {
            if self.depth > 0 {
                self.reads.insert(reference);
            }
            if self.spanned.contains(&reference) {
                self.spans.insert(reference, identifier.span);
            }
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

    fn visit_object_method_property(&mut self, property: &ObjectMethodProperty<'a>) {
        self.within(|this| walk::walk_object_method_property(this, property));
    }
}

/// The block-level function declarations, as (the scope their `var` would be in, name).
fn block_functions(scoping: &Scoping) -> FxHashSet<(ScopeId, &str)> {
    let mut var_scope = Nearest::new(scoping, ScopeFlags::Var);
    scoping
        .symbol_ids()
        .filter(|&symbol| scoping.symbol_flags(symbol).contains(SymbolFlags::Function))
        .filter_map(|symbol| {
            let scope = scoping.symbol_scope_id(symbol);
            if scoping.scope_flags(scope).intersects(ScopeFlags::Var) {
                return None;
            }
            Some((var_scope.of(scope)?, scoping.symbol_name(symbol)))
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

/// How the rule reads a file TypeScript does not check (D12).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FileCheck {
    /// JavaScript with no pragma that the host knows no checking program holds: what
    /// TypeScript would report under `checkJs` is still left out.
    MaybeChecked,
    /// `// @ts-nocheck`, in any dialect.
    Unchecked,
    /// A file TypeScript checks (a TypeScript dialect, `// @ts-check`), or may: only what it
    /// does not report (no TS2454, TS7005, TS7034).
    Checked,
}

/// A declarator's type, as TypeScript reads it for TS2454.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Annotation {
    /// No type (no annotation, no JSDoc `@type`).
    None,
    /// One that takes `undefined`: `any`, `unknown`, or a union with `undefined`, `any` or
    /// `unknown` (TypeScript reports no TS2454).
    Admits,
    /// `let x!: T`: TypeScript assumes it initialized.
    Definite,
    /// Any other type (an alias, `T | null`, a JSDoc `@type`): undecided here.
    Other,
}

/// Whether `ty` takes `undefined` as written (no alias resolved): `any`, `unknown` (TypeScript
/// assumes such a variable initialized), or a union with `undefined`, `any` or `unknown` (one
/// TypeScript's flow typing leaves alone). Not `T | null`, nor `void` in any form (the fuzzer
/// found TypeScript reporting `T | void`): those wait for the type layer.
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

/// Whether `comment` is a JSDoc comment with a `@type` tag (not `@typedef`, `@typeParam`).
fn jsdoc_type(source: &str, comment: &Comment) -> bool {
    solid_kernel::work::tick();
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
        // A line comment's span runs past `end` by the whitespace ending its line.
        let Some(comment) = solid_syntax::comments::ending_at(comments, end) else {
            return false;
        };
        if jsdoc_type(source, comment) {
            return true;
        }
        at = comment.span.start;
    }
}

/// Whether a JSDoc `@type` lies in `before`, between the declaration's keyword (or the previous
/// declarator) and the binding (`let /** @type {T} */ x`): found by binary search, so each
/// comment is looked at for one declarator only.
fn jsdoc_type_within(source: &str, comments: &[Comment], before: Span) -> bool {
    solid_syntax::comments_in(comments, before)
        .iter()
        .any(|comment| jsdoc_type(source, comment))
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
    /// `export let x`: TypeScript does not narrow it.
    exported: bool,
    /// Its type, as TypeScript reads it.
    annotation: Annotation,
    /// A `var` in sloppy code (a classic script not under `"use strict"`, outside a class).
    sloppy_var: bool,
}

/// The reads `value`, a ref, applies or tests to fall back ([`Finder::ref_values`]), in one
/// walk: each conditional's test is decided after the walk, against the applied reads of its
/// branches (a contiguous run of `reads`, so a binary search of the tested variable's), not
/// by rescanning them, which nested conditionals made quadratic. A test kept adds no variable
/// to any run, as its variable is already in its own branches': deciding the tests after the
/// walk gives what deciding each in place would.
fn applied_reads(scoping: &Scoping, value: &Expression<'_>, reads: &mut Vec<ReferenceId>) {
    let base = reads.len();
    // (the tested read, its variable, where its branches' reads start and end).
    let mut tests: Vec<(ReferenceId, SymbolId, usize, usize)> = Vec::new();
    enum Step<'v, 'a> {
        Visit(&'v Expression<'a>),
        /// The end of a conditional's branches: (its test's read and variable, their start).
        Close(ReferenceId, SymbolId, usize),
    }
    let mut stack = vec![Step::Visit(value)];
    while let Some(step) = stack.pop() {
        solid_kernel::work::tick();
        let value = match step {
            Step::Visit(value) => value,
            Step::Close(tested, symbol, first) => {
                tests.push((tested, symbol, first, reads.len()));
                continue;
            }
        };
        match value.without_parentheses() {
            Expression::Identifier(identifier) => reads.extend(identifier.reference_id.get()),
            Expression::TSAsExpression(inner) => stack.push(Step::Visit(&inner.expression)),
            Expression::TSSatisfiesExpression(inner) => stack.push(Step::Visit(&inner.expression)),
            Expression::TSNonNullExpression(inner) => stack.push(Step::Visit(&inner.expression)),
            Expression::TSTypeAssertion(inner) => stack.push(Step::Visit(&inner.expression)),
            Expression::ArrayExpression(array) => {
                for element in array.elements.iter().rev() {
                    if let Some(element) = element.as_expression() {
                        stack.push(Step::Visit(element));
                    }
                }
            }
            Expression::LogicalExpression(logical) => {
                stack.push(Step::Visit(&logical.right));
                stack.push(Step::Visit(&logical.left));
            }
            Expression::ConditionalExpression(conditional) => {
                if let Some(tested) = tested_read(&conditional.test)
                    && let Some(symbol) = scoping.get_reference(tested).symbol_id()
                {
                    stack.push(Step::Close(tested, symbol, reads.len()));
                }
                stack.push(Step::Visit(&conditional.alternate));
                stack.push(Step::Visit(&conditional.consequent));
            }
            _ => {}
        }
    }
    if tests.is_empty() {
        return;
    }
    // Each variable's applied reads, by position in `reads` (ascending).
    let mut positions: FxHashMap<SymbolId, Vec<usize>> = FxHashMap::default();
    for (at, &read) in reads.iter().enumerate().skip(base) {
        if let Some(symbol) = scoping.get_reference(read).symbol_id() {
            positions.entry(symbol).or_default().push(at);
        }
    }
    for (tested, symbol, first, end) in tests {
        solid_kernel::work::tick();
        if let Some(at) = positions.get(&symbol)
            && at
                .get(at.partition_point(|&at| at < first))
                .is_some_and(|&at| at < end)
        {
            reads.push(tested);
        }
    }
}

/// The variable a conditional's test checks for a value: `x`, `!x`, `x != null`,
/// `x === undefined` (either side), through parentheses and TypeScript wrappers.
fn tested_read(test: &Expression<'_>) -> Option<ReferenceId> {
    match test.without_parentheses().get_inner_expression() {
        Expression::Identifier(identifier) => identifier.reference_id.get(),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
            tested_read(&unary.argument)
        }
        Expression::BinaryExpression(binary) if binary.operator.is_equality() => {
            let nullish =
                |side: &Expression<'_>| side.is_null() || side.without_parentheses().is_undefined();
            if nullish(&binary.right) {
                tested_read(&binary.left)
            } else if nullish(&binary.left) {
                tested_read(&binary.right)
            } else {
                None
            }
        }
        _ => None,
    }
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
    /// How many (non-ambient) namespace bodies the visit is in: an `export` there is the
    /// namespace's.
    namespaces: u32,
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

    /// The reads whose value `value`, a ref, applies as is (through parentheses and
    /// TypeScript wrappers, an array's elements, a conditional's branches, a logical
    /// expression's operands: `ref ?? capture`, `ref || capture`, `ok && ref`) or only tests to
    /// fall back (a conditional's test of a variable a branch applies: `ref ? ref : capture`,
    /// `ref != null ? ref : capture`): `undefined` there is no ref, or the fallback.
    fn ref_values(&mut self, value: &Expression<'_>) {
        let mut reads = Vec::new();
        applied_reads(self.scoping, value, &mut reads);
        self.inert.extend(reads);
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
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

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
            // A namespace's exported variable is a property of the namespace object (`N.x`),
            // which `N.x = 5` or another block of the merged namespace may write.
            let namespace_export = exported && self.namespaces > 0;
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
                if !self.candidates.contains(&symbol) || namespace_export {
                    continue;
                }
                let jsdoc_typed = self.jsdoc
                    && (*typed_statement.get_or_insert_with(|| {
                        jsdoc_type_before_statement(self.source, self.comments, statement)
                    }) || jsdoc_type_within(self.source, self.comments, before));
                let annotation = if declarator.definite {
                    Annotation::Definite
                } else if let Some(ty) = &declarator.type_annotation {
                    if admits_undefined(&ty.type_annotation) {
                        Annotation::Admits
                    } else {
                        Annotation::Other
                    }
                } else if jsdoc_typed {
                    Annotation::Other
                } else {
                    Annotation::None
                };
                self.declared.push(Declared {
                    symbol,
                    span: declarator.span,
                    jsdoc_typed,
                    exported,
                    annotation,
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
            self.namespaces += 1;
            walk::walk_ts_namespace_declaration(self, declaration);
            self.namespaces -= 1;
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
                    // A `ref() {}` method holds no read to apply.
                    if let ObjectPropertyKind::ObjectProperty(property) = property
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
