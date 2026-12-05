//! Whether TypeScript checks the module (D12, the coverage fact): [`CheckCx::type_scope`] and
//! [`CheckCx::file_type_scope`].

use std::cell::OnceCell;

use solid_kernel::{Diagnostic, Span};

use crate::types::{Question, TypeScope};
use oxc_ast::ast::Program;

use crate::{CheckCx, Shared, types};
use oxc_ast::ast::{
    ArrowFunctionExpression, BindingPattern, CallExpression, ChainElement, Class, Expression,
    Function, JSXExpressionContainer, NewExpression, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Default)]
pub(crate) struct Cells {
    type_scope: OnceCell<types::TypeScope>,
    file_scope: OnceCell<Option<types::TypeScope>>,
    produced: OnceCell<FxHashSet<SymbolId>>,
}

impl CheckCx<'_, '_> {
    /// Whether TypeScript checks the module (D12: [`types::TypeScope`], from its leading
    /// `// @ts-check`/`// @ts-nocheck`, its dialect, then the host's knowledge of the programs
    /// that hold it). Computed once per run.
    pub fn type_scope(&self) -> types::TypeScope {
        debug_assert!(
            self.coverage,
            "{} reads the coverage without Needs::COVERAGE",
            self.rule
        );
        *self.shared.types.type_scope.get_or_init(|| {
            self.file_type_scope()
                .unwrap_or_else(|| self.options.host.programs())
        })
    }

    /// What the module alone decides of [`CheckCx::type_scope`] (its pragma, its dialect:
    /// [`types::TypeScope::of_file`]): `None` for JavaScript with no pragma, whose host answer a
    /// rule asks only when it needs it (it may cost a search of the workspace's configs).
    /// Computed once per run.
    pub fn file_type_scope(&self) -> Option<types::TypeScope> {
        self.shared.file_type_scope(&self.module.program)
    }
}

impl Shared {
    /// What `program` (the module these facts are of) alone decides of its coverage
    /// ([`types::TypeScope::of_file`]), computed on first use: the slot
    /// [`CheckCx::file_type_scope`] reads.
    pub fn file_type_scope(&self, program: &Program<'_>) -> Option<types::TypeScope> {
        *self
            .types
            .file_scope
            .get_or_init(|| types::TypeScope::of_file(program))
    }
}

/// The coverage questions, as a rule asks them (ARCHITECTURE.md D12, facts T steps 2 and 3).
/// The answers are the type layer's, computed at most once per file per run and kept in the file's one answer
/// slot (the host's), which every rule's case reads; a rule never derives them again.
impl CheckCx<'_, '_> {
    /// The question that decides an unknown [`crate::CheckCx::type_scope`] from the TypeScript
    /// programs themselves ([`types::Ask::Checked`]): `Some` when the file and the host's coverage
    /// leave it [`TypeScope::Unknown`] and the rule declared [`crate::Needs::TYPES`]; `None`
    /// when they decide it (read `type_scope`) or the rule cannot ask. Asking it costs the
    /// host's search of the workspace's configs: ask only for a finding.
    pub fn checked_question(&self) -> Option<Question> {
        (self.types && self.type_scope() == TypeScope::Unknown).then(Question::checked)
    }

    /// Reports `diagnostic` only where TypeScript does not check the file (D12: a rule reports
    /// what TypeScript would not): at once when `type_scope` is [`TypeScope::Unchecked`],
    /// never when it is checked, and when it is unknown only if the type layer answers
    /// [`types::Ask::Checked`] no (nothing without a type layer, or for a rule that does not declare
    /// [`crate::Needs::TYPES`]). Nothing in server-only code.
    pub fn report_unless_checked(&mut self, diagnostic: Diagnostic) {
        match self.type_scope() {
            TypeScope::Unchecked => self.push_reported(diagnostic),
            TypeScope::Checked => {}
            TypeScope::Unknown => {
                if let Some(question) = self.checked_question() {
                    self.ask(vec![question], None, Some(diagnostic), None);
                }
            }
        }
    }

    /// The **non-gate** form of [`types::Ask::Rejected`]: reports `diagnostic` unless TypeScript is
    /// known to report one of `codes` starting in `span`. With no type layer or an unknown
    /// answer it is reported (the rule's fast-facts result). For a value form the rule has
    /// proven TypeScript accepts (FACTS2 T2's short list: boolean literals, `!` over numeric
    /// or boolean literals, `&&`/`||` over boolean literals, `as const`), where the question
    /// only guards against what the rule could not see. For a rule declaring
    /// [`crate::Needs::TYPES`]; `codes` must make a [`types::Codes`] set (else reported as is).
    /// Nothing in server-only code.
    pub fn report_unless_rejected(&mut self, codes: &[u32], span: Span, diagnostic: Diagnostic) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        self.report_unless_rejected_anywhere(codes, span, diagnostic);
    }

    /// [`crate::CheckCx::report_unless_rejected`], in server-only code too
    /// (`no-invalid-server-capture`).
    pub(crate) fn report_unless_rejected_anywhere(
        &mut self,
        codes: &[u32],
        span: Span,
        diagnostic: Diagnostic,
    ) {
        match Question::rejected(codes, span) {
            Some(question) if self.types => self.ask_in_server_code(
                vec![question],
                None,
                Some(diagnostic.clone()),
                Some(diagnostic),
            ),
            _ => self.out.diagnostics.push(diagnostic),
        }
    }

    /// The **gate** form of [`types::Ask::Rejected`]: reports `diagnostic` only where TypeScript is
    /// known not to report one of `codes` starting in `span`. In a file TypeScript does not
    /// check ([`TypeScope::Unchecked`]) at once, unasked; elsewhere only when the type layer
    /// answers no, so with no type layer, or an unknown answer, nothing (never a report where
    /// `tsc` may report the same span). For a value form the rule has not proven accepted.
    /// Nothing for a rule that does not declare [`crate::Needs::TYPES`], or when `codes`
    /// makes no [`types::Codes`] set. Nothing in server-only code.
    pub fn report_where_accepted(&mut self, codes: &[u32], span: Span, diagnostic: Diagnostic) {
        if self.type_scope() == TypeScope::Unchecked {
            self.push_reported(diagnostic);
            return;
        }
        if let Some(question) = Question::rejected(codes, span)
            && self.types
        {
            self.ask(vec![question], None, Some(diagnostic), None);
        }
    }

    // no-browser-globals-in-server-function: begin
    /// [`CheckCx::report_where_accepted`], in server-only code too: for what is wrong with the
    /// server code itself (`no-browser-globals-in-server-function`).
    pub(crate) fn report_where_accepted_anywhere(
        &mut self,
        codes: &[u32],
        span: Span,
        diagnostic: Diagnostic,
    ) {
        if self.type_scope() == TypeScope::Unchecked {
            self.out.diagnostics.push(diagnostic);
            return;
        }
        if let Some(question) = Question::rejected(codes, span)
            && self.types
        {
            self.ask_in_server_code(vec![question], None, Some(diagnostic), None);
        }
    }
    // no-browser-globals-in-server-function: end

    /// Adds `diagnostic` as reported, unless it lies in server-only code.
    fn push_reported(&mut self, diagnostic: Diagnostic) {
        if !self.server_code().holds(diagnostic.span) {
            self.out.diagnostics.push(diagnostic);
        }
    }
}

/// Where a value is produced (#171), for a rule whose fix (or report) rests on a type answer about
/// it: [`CheckCx::produced_here`].
impl CheckCx<'_, '_> {
    /// Whether every value `expression` may evaluate to is produced by this module's own code,
    /// as far as its declared type goes: the names it reads (a call's callee and arguments, a
    /// member's object, both branches of a condition) are each produced here
    /// ([`produced`]). A type answer about such a value is TypeScript's check of this module's
    /// code, which holds where this module is checked; about any other value, it is a
    /// declaration's word (an import from unchecked JavaScript, from a `.d.ts`, from a project
    /// that does not check it; a global; a callback's parameter, which whoever calls it passes),
    /// which TypeScript does not check against what runs. The literal forms (an array, a string,
    /// a function written here) are produced here.
    pub fn produced_here(&self, expression: &Expression<'_>) -> bool {
        let produced = self.shared.types.produced.get_or_init(|| produced(self));
        let mut roots = Vec::new();
        roots_of(&self.facts.scoping, expression, &mut roots)
            && roots
                .iter()
                .all(|root| root.is_some_and(|symbol| produced.contains(&symbol)))
    }
}

/// The JavaScript standard library's globals, unshadowed: what their declarations (the
/// TypeScript `lib`) say is what runs.
const STANDARD: &[&str] = &[
    "Array",
    "BigInt",
    "Boolean",
    "Date",
    "Error",
    "Infinity",
    "Intl",
    "JSON",
    "Map",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Reflect",
    "RegExp",
    "Set",
    "String",
    "Symbol",
    "WeakMap",
    "WeakSet",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "undefined",
];

/// The names `expression`'s value comes from, into `roots` (`None`: a global): a call's callee
/// and arguments, a member's object, an `await`'s argument, both branches of a condition, each
/// side of a logical operator. `false` when a form brings a value from elsewhere (`this`, `new`,
/// an object literal holding anything, a `yield`). A literal form (an array, a string, a number,
/// a function) brings none.
fn roots_of(
    scoping: &oxc_semantic::Scoping,
    expression: &Expression<'_>,
    roots: &mut Vec<Option<SymbolId>>,
) -> bool {
    let mut work = vec![expression];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        let call: &CallExpression<'_> = match crate::rules::unwrap_ts(expression) {
            Expression::Identifier(identifier) => {
                let symbol = identifier
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id());
                // The standard library's globals are what their declarations say
                // (`items.filter(Boolean)`); any other global is declared elsewhere.
                if symbol.is_some() || !STANDARD.contains(&identifier.name.as_str()) {
                    roots.push(symbol);
                }
                continue;
            }
            Expression::CallExpression(inner) => inner,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(inner) => inner,
                ChainElement::TSNonNullExpression(inner) => {
                    work.push(&inner.expression);
                    continue;
                }
                element => match element.as_member_expression() {
                    Some(member) => {
                        work.push(member.object());
                        continue;
                    }
                    None => return false,
                },
            },
            Expression::AwaitExpression(inner) => {
                work.push(&inner.argument);
                continue;
            }
            Expression::ConditionalExpression(inner) => {
                work.push(&inner.consequent);
                work.push(&inner.alternate);
                continue;
            }
            Expression::LogicalExpression(inner) => {
                work.push(&inner.left);
                work.push(&inner.right);
                continue;
            }
            Expression::ArrayExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => continue,
            expression => match expression.as_member_expression() {
                Some(member) => {
                    work.push(member.object());
                    continue;
                }
                None => return false,
            },
        };
        work.push(&call.callee);
        for argument in &call.arguments {
            match argument.as_expression() {
                Some(argument) => work.push(argument),
                None => match argument {
                    oxc_ast::ast::Argument::SpreadElement(spread) => work.push(&spread.argument),
                    _ => return false,
                },
            }
        }
    }
    true
}

/// The bindings of the module whose value its own code produces ([`CheckCx::produced_here`]):
///
/// - a function or class declared here, and a parameter of a function that is not a callback
///   (not a call's argument nor a JSX expression: a component's props, whose type the
///   component declares; what its parent passes is the parent's module's to check), with no
///   default;
/// - an import from Solid's own modules (`solid_semantic::imports::is_solid_module`), whose
///   primitives return what they are given here, but `useContext` (what a provider anywhere
///   gave);
/// - a `const` (a `let` or `var` never assigned, declared once) whose initializer reads only
///   such bindings ([`roots_of`]), destructured or not.
///
/// Anything else (an import from another module, a global, a callback's parameter, a `catch`
/// binding, a loop's binding, a cycle) is not. One walk of the module, then a worklist over the
/// initializers' names: linear.
fn produced(cx: &CheckCx<'_, '_>) -> FxHashSet<SymbolId> {
    let scoping = &cx.facts.scoping;
    let mut walk = Producers {
        scoping,
        base: FxHashSet::default(),
        callbacks: FxHashSet::default(),
        foreign: FxHashSet::default(),
        deps: FxHashMap::default(),
    };
    walk.visit_program(&cx.module.program);
    let Producers {
        mut base,
        foreign,
        deps,
        ..
    } = walk;
    for (symbol, import) in cx.imports().iter() {
        solid_kernel::work::tick();
        if solid_semantic::imports::is_solid_module(&import.source)
            && import.imported != "useContext"
        {
            base.insert(symbol);
        }
    }
    base.retain(|symbol| !foreign.contains(symbol));
    // Each declarator's count of names not yet produced; each name, the declarators reading it.
    let mut waiting: FxHashMap<SymbolId, usize> = FxHashMap::default();
    let mut readers: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
    let mut ready: Vec<SymbolId> = base.iter().copied().collect();
    for (&symbol, reads) in &deps {
        solid_kernel::work::tick();
        if foreign.contains(&symbol) {
            continue;
        }
        let Some(reads) = reads else { continue };
        let mut names: Vec<SymbolId> = Vec::with_capacity(reads.len());
        for read in reads {
            match read {
                Some(read) => names.push(*read),
                // A global: not produced here.
                None => {
                    names.clear();
                    names.push(symbol);
                    break;
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            ready.push(symbol);
            continue;
        }
        waiting.insert(symbol, names.len());
        for name in names {
            readers.entry(name).or_default().push(symbol);
        }
    }
    let mut produced = FxHashSet::default();
    while let Some(symbol) = ready.pop() {
        solid_kernel::work::tick();
        if !produced.insert(symbol) {
            continue;
        }
        for reader in readers.remove(&symbol).unwrap_or_default() {
            if let Some(count) = waiting.get_mut(&reader) {
                *count -= 1;
                if *count == 0 {
                    ready.push(reader);
                }
            }
        }
    }
    produced
}

struct Producers<'s> {
    scoping: &'s oxc_semantic::Scoping,
    /// Produced here by their declaration.
    base: FxHashSet<SymbolId>,
    /// The spans of the functions passed as a callback: their parameters are not produced here.
    callbacks: FxHashSet<u32>,
    /// Never produced here (declared twice, assigned, a callback's parameter).
    foreign: FxHashSet<SymbolId>,
    /// Each declarator's binding and the names its initializer reads (`None`: a form that
    /// brings a value from elsewhere).
    deps: FxHashMap<SymbolId, Option<Vec<Option<SymbolId>>>>,
}

impl Producers<'_> {
    fn callback(&mut self, expression: &Expression<'_>) {
        match expression.without_parentheses() {
            Expression::ArrowFunctionExpression(function) => {
                self.callbacks.insert(function.span.start);
            }
            Expression::FunctionExpression(function) => {
                self.callbacks.insert(function.span.start);
            }
            _ => {}
        }
    }

    fn parameters(&mut self, start: u32, parameters: &oxc_ast::ast::FormalParameters<'_>) {
        let callback = self.callbacks.contains(&start);
        for parameter in &parameters.items {
            for binding in parameter.pattern.get_binding_identifiers() {
                let Some(symbol) = binding.symbol_id.get() else {
                    continue;
                };
                if callback
                    || parameter.initializer.is_some()
                    || !matches!(
                        parameter.pattern,
                        BindingPattern::BindingIdentifier(_) | BindingPattern::ObjectPattern(_)
                    )
                {
                    self.foreign.insert(symbol);
                } else {
                    self.base.insert(symbol);
                }
            }
        }
        if let Some(rest) = &parameters.rest {
            for binding in rest.rest.argument.get_binding_identifiers() {
                if let Some(symbol) = binding.symbol_id.get() {
                    self.foreign.insert(symbol);
                }
            }
        }
    }
}

impl<'a> Visit<'a> for Producers<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        for argument in &call.arguments {
            if let Some(argument) = argument.as_expression() {
                self.callback(argument);
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, call: &NewExpression<'a>) {
        for argument in &call.arguments {
            if let Some(argument) = argument.as_expression() {
                self.callback(argument);
            }
        }
        walk::walk_new_expression(self, call);
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some(expression) = container.expression.as_expression() {
            self.callback(expression);
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
            self.base.insert(symbol);
        }
        self.parameters(function.span.start, &function.params);
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, function: &ArrowFunctionExpression<'a>) {
        self.parameters(function.span.start, &function.params);
        walk::walk_arrow_function_expression(self, function);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(symbol) = class.id.as_ref().and_then(|id| id.symbol_id.get()) {
            self.base.insert(symbol);
        }
        walk::walk_class(self, class);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let reads = declarator.init.as_ref().and_then(|init| {
            let mut roots = Vec::new();
            roots_of(self.scoping, init, &mut roots).then_some(roots)
        });
        for binding in declarator.id.get_binding_identifiers() {
            let Some(symbol) = binding.symbol_id.get() else {
                continue;
            };
            let flags = self.scoping.symbol_flags(symbol);
            let assigned = !flags.is_const_variable()
                && self
                    .scoping
                    .get_resolved_references(symbol)
                    .any(|reference| reference.is_write());
            // Declared twice (`var`), assigned, or with no initializer: not known here.
            if assigned
                || declarator.init.is_none()
                || self.deps.insert(symbol, reads.clone()).is_some()
            {
                self.foreign.insert(symbol);
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}
