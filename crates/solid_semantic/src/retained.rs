//! Import retention: which of a module's imports its own code keeps.
//!
//! **Question.** For an import binding, does the module hold a value use of it that a build
//! which removes unused code must keep? A missing export fails where the import is linked
//! (Node's loader, a bundle that includes the package), but a build that leaves the package
//! external (Vite's server build, a library build) first drops every import whose binding it
//! finds unused, and then nothing fails: an error at such an import is a false report
//! (sol-pr32 1).
//!
//! **Answer.** [`Retained::uses`]: the spans of the binding's value references in code the
//! module keeps, in source order, or why there is none ([`Dropped`]):
//!
//! - [`Dropped::Unreferenced`]: no value reference at all (none, or only types: a type
//!   position, a JSDoc comment).
//! - [`Dropped::Unkept`]: referenced only in code the module itself shows unused, which a
//!   tree-shaker removes with the import.
//! - [`Dropped::Opaque`], with its reason ([`Opaque`]): a direct `eval` may read any binding
//!   (nothing is claimed either way).
//!
//! # What the module keeps
//!
//! Every reference belongs to an **owner**: the innermost declaration around it that a build
//! may drop whole (a function or class declaration, a variable declarator), or the module
//! itself. The module's own code is kept, and so is every declaration it exports; a
//! declaration is kept when kept code reads its binding (one propagation over the references,
//! each owner entered once). A reference is a **kept use** when its owner is kept and the
//! reference is not itself in something droppable:
//!
//! - **An expression statement** is dropped unless the reference is under an effect a build
//!   cannot see through: a call, `new` or tagged template whose callee is opaque (below) and
//!   that carries no `/*#__PURE__*/` annotation, an `await`, a `yield`, an `import()`, or an
//!   assignment (below). `equalFn;`, `[equalFn];`, `void equalFn;` are dropped.
//! - **A declarator's initializer** belongs to the declarator (`const x = equalFn` is dropped
//!   with an unused `x`), unless the reference is under such an effect (`const x = f(equalFn)`
//!   keeps the call whatever becomes of `x`).
//! - **An assignment** to a local binding or to a member of one flows into that binding: kept
//!   when the binding is (`let y; y = equalFn;` is dropped with an unused `y`). To anything
//!   else (a global, a parameter's member, `this`), it is an effect.
//! - **A function or class expression** runs later: its body is owned by where its value
//!   goes (the declarator it initializes, the kept code it is an argument or a return value
//!   in), and is dropped in a dropped statement. An immediately called one runs where it is
//!   written.
//! - **An opaque callee**: an import from a package, a parameter (or a member chain rooted at
//!   either), `this`, `super`, the result of another call, or a host global outside
//!   JavaScript's own namespaces (`console.log`, `setTimeout`, `it`). Not opaque, so no
//!   effect: a function, class or variable the module declares (a build reads its body:
//!   `id(equalFn)` with a pure `id` is dropped), an import from a relative file (the same),
//!   and JavaScript's own built-ins ([`PURE_GLOBALS`]: `Object.keys(equalFn)`, which bundlers
//!   know to be free of effects).
//!
//! Each rule errs towards "dropped": a use this module calls unkept may be kept by a build
//! (a top-level call of a local function with effects, JSX in a dropped statement), and the
//! reader is then silent where it could have reported. The other way round needs a build
//! that drops more than the module shows: an exported declaration nothing imports (the
//! module's exports are its contract; whether anyone uses them is the program's), a function
//! kept here that only dead code elsewhere calls, a package the bundler includes and proves
//! pure, or a bundler told that a call is pure (`manualPureFunctions`, `drop_console`).
//!
//! Whether a kept use *runs* in a build is not answered here: mode reachability
//! ([`crate::modes`]) does, and a reader that needs both asks both (`CheckCx::import_use`).
//!
//! # Cost
//!
//! One walk of the module, each node entered once with one context pushed and popped, then
//! one propagation over the references recorded (each owner and each binding entered once):
//! linear in the module. The walk recurses with the tree: it is run only below the facts'
//! depth gate (`CheckCx::depth`).

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::Imports;

/// Why an import binding has no kept use ([`Retained::uses`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// No value reference: unused, or used as a type only.
    Unreferenced,
    /// Referenced only in code the module shows unused (see the module documentation).
    Unkept,
    /// Nothing is known of the module's uses.
    Opaque(Opaque),
}

/// Why nothing is known of a module's uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opaque {
    /// A direct `eval` may read any binding.
    Eval,
    /// The module nests deeper than the facts' depth gate.
    TooDeep,
}

/// JavaScript's own global namespaces and functions, which bundlers know (or may know) to be
/// free of effects: a call rooted at one is no proof that its arguments are kept.
pub const PURE_GLOBALS: [&str; 44] = [
    "Array",
    "ArrayBuffer",
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Boolean",
    "DataView",
    "Date",
    "Error",
    "EvalError",
    "Float32Array",
    "Float64Array",
    "Function",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Intl",
    "JSON",
    "Map",
    "Math",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "RangeError",
    "ReferenceError",
    "Reflect",
    "RegExp",
    "Set",
    "String",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "URIError",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "globalThis",
    "undefined",
];

/// JavaScript's own global functions, pure by the same knowledge.
const PURE_FUNCTIONS: [&str; 10] = [
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "unescape",
];

/// The module's import retention (see the module documentation).
#[derive(Debug, Default)]
pub struct Retained {
    opaque: Option<Opaque>,
    /// Per import binding with a value reference: its kept uses, in source order (empty:
    /// referenced, none kept).
    uses: FxHashMap<SymbolId, Vec<Span>>,
}

impl Retained {
    /// The retention of `program`'s imports (`imports`: its value imports by symbol).
    pub fn find(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> Retained {
        if imports.is_empty() {
            return Retained::default();
        }
        if scoping.root_unresolved_references().contains_key("eval") {
            return Retained::opaque(Opaque::Eval);
        }
        let mut walk = Walk {
            scoping,
            imports,
            parameters: FxHashSet::default(),
            contexts: vec![Context {
                runs: Owner::Unit(ROOT),
                pending: Pending::Kept,
            }],
            saved: Vec::new(),
            units: 1,
            declares: Vec::new(),
            edges: Vec::new(),
            exported: Vec::new(),
            called: None,
        };
        walk.visit_program(program);
        walk.finish()
    }

    /// A module nothing is known of.
    pub fn opaque(reason: Opaque) -> Retained {
        Retained {
            opaque: Some(reason),
            uses: FxHashMap::default(),
        }
    }

    /// The kept value uses of the import bound to `symbol`, in source order (never empty), or
    /// why it has none.
    pub fn uses(&self, symbol: SymbolId) -> Result<&[Span], Dropped> {
        if let Some(reason) = self.opaque {
            return Err(Dropped::Opaque(reason));
        }
        match self.uses.get(&symbol) {
            None => Err(Dropped::Unreferenced),
            Some(uses) if uses.is_empty() => Err(Dropped::Unkept),
            Some(uses) => Ok(uses),
        }
    }
}

/// The module's own code: the owner that is always kept.
const ROOT: u32 = 0;

/// What a reference's being kept rests on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// A declaration unit ([`ROOT`], or a function or class declaration, or a declarator).
    Unit(u32),
    /// A binding the value flows into (an assignment's target): kept when the binding is.
    Flow(SymbolId),
    /// A dropped statement.
    Dead,
}

/// Whether a reference here is kept with the code around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// Kept when the code that runs it is.
    Kept,
    /// Kept when this owner is (a declarator's initializer, an assignment's value).
    With(Owner),
}

#[derive(Clone, Copy)]
struct Context {
    /// The owner of the statements that run here.
    runs: Owner,
    pending: Pending,
}

struct Walk<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    /// Parameters and catch bindings met so far: values the module does not see.
    parameters: FxHashSet<SymbolId>,
    contexts: Vec<Context>,
    /// One flag per entered node of a kind that may push a context: whether it did, so
    /// `leave_node` pops exactly what was pushed.
    saved: Vec<bool>,
    units: u32,
    /// Each declared binding with its unit.
    declares: Vec<(SymbolId, u32)>,
    /// Each read reference: its owner, its binding, where.
    edges: Vec<(Owner, SymbolId, Span)>,
    /// Bindings a top-level `export` declaration declares.
    exported: Vec<SymbolId>,
    /// The function expression a call calls where it is written (an immediately called one).
    called: Option<Span>,
}

impl Walk<'_> {
    fn context(&self) -> Context {
        *self.contexts.last().expect("the module's context")
    }

    fn push(&mut self, context: Context) {
        self.contexts.push(context);
        self.saved.push(true);
    }

    fn keep(&mut self) {
        self.saved.push(false);
    }

    /// The owner of a reference in the current context.
    fn owner(&self) -> Owner {
        let context = self.context();
        match context.pending {
            Pending::Kept => context.runs,
            Pending::With(owner) => owner,
        }
    }

    fn unit(&mut self) -> u32 {
        let unit = self.units;
        self.units += 1;
        unit
    }

    /// A declaration unit that declares `symbols`.
    fn declare(&mut self, symbols: impl Iterator<Item = SymbolId>) -> u32 {
        let unit = self.unit();
        self.declares.extend(symbols.map(|symbol| (symbol, unit)));
        unit
    }

    /// The context of a function or class expression's body: owned by where its value goes.
    fn deferred(&self) -> Context {
        Context {
            runs: self.owner(),
            pending: Pending::Kept,
        }
    }

    /// Under an effect a build keeps: what is here is kept with the code that runs it.
    fn effect(&mut self) {
        let runs = self.context().runs;
        self.push(Context {
            runs,
            pending: Pending::Kept,
        });
    }

    /// Whether a call of `callee` is an effect no build sees through (module documentation).
    fn opaque_callee(&self, callee: &Expression<'_>) -> bool {
        let mut callee = callee;
        // A member chain is as opaque as its root; bounded by the chain, which the walk
        // enters anyway.
        loop {
            callee = match callee {
                Expression::ParenthesizedExpression(inner) => &inner.expression,
                Expression::TSNonNullExpression(inner) => &inner.expression,
                Expression::TSAsExpression(inner) => &inner.expression,
                Expression::TSSatisfiesExpression(inner) => &inner.expression,
                Expression::ChainExpression(chain) => match &chain.expression {
                    ChainElement::CallExpression(_) => return true,
                    ChainElement::TSNonNullExpression(inner) => &inner.expression,
                    ChainElement::StaticMemberExpression(member) => &member.object,
                    ChainElement::ComputedMemberExpression(member) => &member.object,
                    ChainElement::PrivateFieldExpression(member) => &member.object,
                },
                Expression::StaticMemberExpression(member) => &member.object,
                Expression::ComputedMemberExpression(member) => &member.object,
                Expression::PrivateFieldExpression(member) => &member.object,
                Expression::Identifier(identifier) => {
                    return self.opaque_binding(identifier);
                }
                Expression::ThisExpression(_)
                | Expression::Super(_)
                | Expression::CallExpression(_)
                | Expression::NewExpression(_)
                | Expression::AwaitExpression(_)
                | Expression::YieldExpression(_)
                | Expression::TaggedTemplateExpression(_)
                | Expression::ImportExpression(_) => return true,
                _ => return false,
            };
        }
    }

    /// Whether the binding `identifier` reads is one whose value no build sees: a parameter, an
    /// import from a package, a host global.
    fn opaque_binding(&self, identifier: &IdentifierReference<'_>) -> bool {
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        match symbol {
            None => {
                let name = identifier.name.as_str();
                !PURE_GLOBALS.contains(&name) && !PURE_FUNCTIONS.contains(&name)
            }
            Some(symbol) => {
                self.parameters.contains(&symbol)
                    || self
                        .imports
                        .get(symbol)
                        .is_some_and(|import| is_package(&import.source))
            }
        }
    }

    /// The binding an assignment's value flows into: the root of its target, when the module
    /// declares it and sees its value (not a parameter, not an import).
    fn flows_into(&self, target: &AssignmentTarget<'_>) -> Option<SymbolId> {
        let mut object: &Expression<'_> = match target {
            AssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                return self.local(identifier);
            }
            AssignmentTarget::StaticMemberExpression(member) => &member.object,
            AssignmentTarget::ComputedMemberExpression(member) => &member.object,
            AssignmentTarget::PrivateFieldExpression(member) => &member.object,
            _ => return None,
        };
        loop {
            object = match object {
                Expression::ParenthesizedExpression(inner) => &inner.expression,
                Expression::StaticMemberExpression(member) => &member.object,
                Expression::ComputedMemberExpression(member) => &member.object,
                Expression::PrivateFieldExpression(member) => &member.object,
                Expression::Identifier(identifier) => return self.local(identifier),
                _ => return None,
            };
        }
    }

    fn local(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let symbol = self
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        (!self.parameters.contains(&symbol) && self.imports.get(symbol).is_none()).then_some(symbol)
    }

    fn bound(&self, pattern: &BindingPattern<'_>) -> Vec<SymbolId> {
        pattern
            .get_binding_identifiers()
            .into_iter()
            .filter_map(|identifier| identifier.symbol_id.get())
            .collect()
    }

    fn finish(self) -> Retained {
        let units = self.units as usize;
        let mut by_unit: Vec<Vec<u32>> = vec![Vec::new(); units];
        let mut by_flow: FxHashMap<SymbolId, Vec<u32>> = FxHashMap::default();
        for (at, (owner, _, _)) in self.edges.iter().enumerate() {
            match owner {
                Owner::Unit(unit) => by_unit[*unit as usize].push(at as u32),
                Owner::Flow(symbol) => by_flow.entry(*symbol).or_default().push(at as u32),
                Owner::Dead => {}
            }
        }
        let mut declared: FxHashMap<SymbolId, Vec<u32>> = FxHashMap::default();
        for (symbol, unit) in &self.declares {
            declared.entry(*symbol).or_default().push(*unit);
        }
        let mut live_unit = vec![false; units];
        let mut live_edge = vec![false; self.edges.len()];
        let mut live_symbol: FxHashSet<SymbolId> = FxHashSet::default();
        // Units and bindings to enter, each once.
        let mut units_left: Vec<u32> = vec![ROOT];
        let mut symbols_left: Vec<SymbolId> = Vec::new();
        live_unit[ROOT as usize] = true;
        for symbol in self.exported {
            if live_symbol.insert(symbol) {
                symbols_left.push(symbol);
            }
        }
        loop {
            let edges: &[u32] = if let Some(unit) = units_left.pop() {
                &by_unit[unit as usize]
            } else if let Some(symbol) = symbols_left.pop() {
                for &unit in declared.get(&symbol).map_or(&[][..], Vec::as_slice) {
                    if !std::mem::replace(&mut live_unit[unit as usize], true) {
                        units_left.push(unit);
                    }
                }
                by_flow.get(&symbol).map_or(&[][..], Vec::as_slice)
            } else {
                break;
            };
            for &edge in edges {
                solid_kernel::work::tick();
                live_edge[edge as usize] = true;
                let symbol = self.edges[edge as usize].1;
                if live_symbol.insert(symbol) {
                    symbols_left.push(symbol);
                }
            }
        }
        let mut uses: FxHashMap<SymbolId, Vec<Span>> = FxHashMap::default();
        // In source order: the walk recorded them so.
        for ((_, symbol, span), live) in self.edges.iter().zip(live_edge) {
            if self.imports.get(*symbol).is_none() {
                continue;
            }
            let kept = uses.entry(*symbol).or_default();
            if live {
                kept.push(*span);
            }
        }
        Retained { opaque: None, uses }
    }
}

/// Whether a specifier names a package (not a file of the project: a build reads those).
fn is_package(source: &str) -> bool {
    !(source.starts_with('.')
        || source.starts_with('/')
        || source.starts_with('#')
        || source.starts_with('~')
        || source.starts_with("@/"))
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        match kind {
            AstKind::Program(program) => {
                for statement in &program.body {
                    match statement {
                        Statement::ExportDeclaration(export) => match &export.declaration {
                            Declaration::VariableDeclaration(variables) => {
                                for declarator in &variables.declarations {
                                    let bound = self.bound(&declarator.id);
                                    self.exported.extend(bound);
                                }
                            }
                            Declaration::FunctionDeclaration(function) => {
                                self.exported
                                    .extend(function.id.as_ref().and_then(|id| id.symbol_id.get()));
                            }
                            Declaration::ClassDeclaration(class) => {
                                self.exported
                                    .extend(class.id.as_ref().and_then(|id| id.symbol_id.get()));
                            }
                            _ => {}
                        },
                        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                                self.exported
                                    .extend(function.id.as_ref().and_then(|id| id.symbol_id.get()));
                            }
                            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                                self.exported
                                    .extend(class.id.as_ref().and_then(|id| id.symbol_id.get()));
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }
            }
            AstKind::Function(function) => {
                let declared = function
                    .id
                    .as_ref()
                    .filter(|_| function.r#type == FunctionType::FunctionDeclaration)
                    .and_then(|id| id.symbol_id.get());
                let context = if let Some(symbol) = declared {
                    Context {
                        runs: Owner::Unit(self.declare(std::iter::once(symbol))),
                        pending: Pending::Kept,
                    }
                } else if self
                    .called
                    .take_if(|called| *called == function.span)
                    .is_some()
                {
                    // Called where it is written: its body runs there.
                    Context {
                        runs: self.context().runs,
                        pending: Pending::Kept,
                    }
                } else {
                    self.deferred()
                };
                self.push(context);
            }
            AstKind::ArrowFunctionExpression(arrow) => {
                let context = if self
                    .called
                    .take_if(|called| *called == arrow.span)
                    .is_some()
                {
                    Context {
                        runs: self.context().runs,
                        pending: Pending::Kept,
                    }
                } else {
                    self.deferred()
                };
                self.push(context);
            }
            AstKind::Class(class) => {
                let declared = class
                    .id
                    .as_ref()
                    .filter(|_| class.r#type == ClassType::ClassDeclaration)
                    .and_then(|id| id.symbol_id.get());
                let context = match declared {
                    Some(symbol) => Context {
                        runs: Owner::Unit(self.declare(std::iter::once(symbol))),
                        pending: Pending::Kept,
                    },
                    None => self.deferred(),
                };
                self.push(context);
            }
            AstKind::FormalParameter(parameter) => {
                let bound = self.bound(&parameter.pattern);
                self.parameters.extend(bound);
                self.keep();
            }
            AstKind::CatchParameter(parameter) => {
                let bound = self.bound(&parameter.pattern);
                self.parameters.extend(bound);
                self.keep();
            }
            AstKind::VariableDeclarator(declarator) => {
                let bound = self.bound(&declarator.id);
                let unit = self.declare(bound.into_iter());
                let runs = self.context().runs;
                self.push(Context {
                    runs,
                    pending: Pending::With(Owner::Unit(unit)),
                });
            }
            AstKind::ExpressionStatement(_) => {
                let runs = self.context().runs;
                self.push(Context {
                    runs,
                    pending: Pending::With(Owner::Dead),
                });
            }
            AstKind::CallExpression(call) => {
                let immediate = match call.callee.get_inner_expression() {
                    Expression::FunctionExpression(function) => Some(function.span),
                    Expression::ArrowFunctionExpression(arrow) => Some(arrow.span),
                    _ => None,
                };
                if immediate.is_some() {
                    self.called = immediate;
                    self.keep();
                } else if !call.pure && self.opaque_callee(&call.callee) {
                    self.effect();
                } else {
                    self.keep();
                }
            }
            AstKind::NewExpression(new) => {
                if !new.pure && self.opaque_callee(&new.callee) {
                    self.effect();
                } else {
                    self.keep();
                }
            }
            AstKind::TaggedTemplateExpression(tagged) => {
                if self.opaque_callee(&tagged.tag) {
                    self.effect();
                } else {
                    self.keep();
                }
            }
            AstKind::AwaitExpression(_)
            | AstKind::YieldExpression(_)
            | AstKind::ImportExpression(_) => self.effect(),
            AstKind::AssignmentExpression(assignment) => match self.flows_into(&assignment.left) {
                Some(symbol) => {
                    let runs = self.context().runs;
                    self.push(Context {
                        runs,
                        pending: Pending::With(Owner::Flow(symbol)),
                    });
                }
                None => self.effect(),
            },
            AstKind::IdentifierReference(identifier) => {
                let Some(reference) = identifier.reference_id.get() else {
                    return;
                };
                let reference = self.scoping.get_reference(reference);
                if let Some(symbol) = reference.symbol_id()
                    && reference.is_read()
                    && !reference.is_type()
                {
                    let owner = self.owner();
                    self.edges.push((owner, symbol, identifier.span));
                }
            }
            _ => {}
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        if matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::Class(_)
                | AstKind::FormalParameter(_)
                | AstKind::CatchParameter(_)
                | AstKind::VariableDeclarator(_)
                | AstKind::ExpressionStatement(_)
                | AstKind::CallExpression(_)
                | AstKind::NewExpression(_)
                | AstKind::TaggedTemplateExpression(_)
                | AstKind::AwaitExpression(_)
                | AstKind::YieldExpression(_)
                | AstKind::ImportExpression(_)
                | AstKind::AssignmentExpression(_)
        ) && self.saved.pop() == Some(true)
        {
            self.contexts.pop();
        }
    }
}
