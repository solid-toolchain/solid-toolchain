//! Where bubbling puts each function declaration of a statement list, decided once for the
//! server-function pass and for every walk that reads the tree as the pass leaves it (the
//! sites, client dead-code removal).
//!
//! Bubbling moves a named function declaration to the top of its statement list
//! ([`Hoist::Const`]): a server function as `const f = function f() {}` (a `let` where the module
//! writes its name), whose value the reference replaces, and any other declaration as itself
//! (the reference transform makes every one a `const`, which a module of an import cycle meets
//! uninitialized and a write rejects: #193). That is the declaration's own behavior wherever it
//! is the only binding of its name in a block's lexical scope, and it is wrong in two places,
//! where the pass does something else:
//!
//! - **A `switch` case.** A case's declaration belongs to the whole `switch` block: another case
//!   may call it, and a `const` at the top of its own case would still be in its temporal dead
//!   zone there. The declaration stays where it is ([`Hoist::Kept`]), and a server function
//!   (whose body moves out, leaving a reference that reads only module bindings) is hoisted into
//!   a block around the `switch` as a `let` ([`Hoist::AboveSwitch`]), its discriminant evaluated
//!   first, outside that block, when it names a hoisted function. Where that cannot be done
//!   without a binding some code may observe, or a server function's name is declared twice in
//!   the cases, the `switch`'s cases are bubbled as any block's ([`cases`], [`Cases::Bubbled`]);
//!   that is no better, so the server facts report the module as an error there.
//! - **A name another declaration of its var scope binds.** In a function body (or a script's
//!   top level), a function declaration may share its name with a parameter, a `var` or
//!   another function declaration, and a server function in a program or a namespace body with
//!   a TypeScript namespace that emits code (which merges into any other function, hoisted as
//!   itself); a `const` would declare it twice, a syntax error. The declaration stays where it
//!   is ([`Hoist::Kept`]). A server function cannot stay, so it is
//!   hoisted as `var f = function f() {}` when it is the last declaration of its name (the one
//!   the binding starts with: [`Hoist::Var`]), and as an expression statement bound to nothing
//!   when a later declaration overrides it ([`Hoist::Unbound`]). Either moves one declaration of
//!   a name declared twice, so the server facts report the module as an error there too. (At a
//!   module's top level a function declaration is lexical: there, any such pair is already an
//!   early error.)
//!
//! The plans keep [`Hoist::Var`], [`Hoist::Unbound`] and [`Cases::Bubbled`] so that every walk
//! agrees on the tree up to that error; the pass never emits them (pass hygiene:
//! [`super::hygiene`], which also bails on a direct `eval`, a `with`, and a sloppy function
//! declared in a block).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;
use rustc_hash::{FxHashMap, FxHashSet};

use super::bubbled;

/// What bubbling does with one statement of a list ([`plan`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hoist {
    /// Stays where it is: any statement but a hoisted function declaration.
    Kept,
    /// At the top of the list: `const f = function f() {}` for a server function (`let` where the
    /// module writes its name), the declaration itself for any other.
    Const,
    /// `var f = function f() {}`, at the top of the list: a server function whose name another
    /// declaration of its scope binds, and the last function declaration of that name. (An
    /// error in the server facts: never emitted.)
    Var,
    /// `(function f() {});`, at the top of the list: a server function whose name a later
    /// function declaration of its scope binds. Extracted, but its binding is the later one's.
    /// (An error in the server facts: never emitted.)
    Unbound,
    /// A server function declared in a `switch` case: `let f = function f() {}` in a block
    /// that holds the `switch` (a `let`: a case's function binding is writable).
    AboveSwitch,
}

impl Hoist {
    /// Whether the declaration leaves its place for the top of the list (or above the switch).
    pub fn moves(self) -> bool {
        self != Hoist::Kept
    }
}

/// The kind of a statement list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// A function body, a program, a class static block or a namespace body: the list of a
    /// var scope, where function declarations share bindings with parameters and `var`s.
    Scope,
    /// A block's list: its function declarations are lexical, each the only one of its name.
    Block,
    /// A `switch` case's consequent.
    Case,
}

/// Each statement's [`Hoist`] in `statements`, a list of kind `list` (with the `params` of its
/// function, for a function body). `is_site` says whether a function declaration is one the
/// pass extracts. `None` when bubbling does the default: [`Hoist::Const`] for each
/// [`bubbled`] declaration, [`Hoist::Kept`] for the rest ([`hoist`] reads either).
///
/// A var scope's names are collected only when its list declares a function, from its
/// statements alone (never an expression: no `var` is in one outside a nested function), so
/// each statement is read at most once per enclosing var scope.
pub fn plan<'a>(
    statements: &[Statement<'a>],
    list: List,
    params: Option<&FormalParameters<'a>>,
    is_site: impl Fn(&Function<'a>) -> bool,
) -> Option<Vec<Hoist>> {
    match list {
        List::Block => None,
        List::Case => {
            if !statements
                .iter()
                .any(|statement| bubbled(statement).is_some())
            {
                return None;
            }
            Some(
                statements
                    .iter()
                    .map(|statement| match bubbled(statement) {
                        Some(function) if is_site(function) => Hoist::AboveSwitch,
                        _ => Hoist::Kept,
                    })
                    .collect(),
            )
        }
        List::Scope => {
            // The function declarations of the list, by name: how many, and the last.
            let mut declared: FxHashMap<&str, (u32, usize)> = FxHashMap::default();
            // The names of the list's server functions.
            let mut sites: FxHashSet<&str> = FxHashSet::default();
            for (index, statement) in statements.iter().enumerate() {
                solid_kernel::work::tick();
                if let Some(function) = bubbled(statement) {
                    let name = function.id.as_ref().map_or("", |id| id.name.as_str());
                    let entry = declared.entry(name).or_insert((0, index));
                    entry.0 += 1;
                    entry.1 = index;
                    if is_site(function) {
                        sites.insert(name);
                    }
                }
            }
            if declared.is_empty() {
                return None;
            }
            let mut redeclared: FxHashSet<&str> = declared
                .iter()
                .filter(|(_, (count, _))| *count > 1)
                .map(|(name, _)| *name)
                .collect();
            let mut also_bound = |name: &str| {
                if let Some((key, _)) = declared.get_key_value(name) {
                    redeclared.insert(key);
                }
            };
            if let Some(params) = params {
                for param in &params.items {
                    for id in param.pattern.get_binding_identifiers() {
                        also_bound(&id.name);
                    }
                }
                if let Some(rest) = &params.rest {
                    for id in rest.rest.argument.get_binding_identifiers() {
                        also_bound(&id.name);
                    }
                }
            }
            var_names(statements, &mut also_bound);
            // A namespace merges into a function hoisted as itself; only a server function's
            // `const` would declare its name twice.
            namespace_names(statements, &mut |name| {
                if sites.contains(name) {
                    also_bound(name);
                }
            });
            if redeclared.is_empty() {
                return None;
            }
            Some(
                statements
                    .iter()
                    .enumerate()
                    .map(|(index, statement)| {
                        let Some(function) = bubbled(statement) else {
                            return Hoist::Kept;
                        };
                        let name = function.id.as_ref().map_or("", |id| id.name.as_str());
                        if !redeclared.contains(name) {
                            Hoist::Const
                        } else if !is_site(function) {
                            Hoist::Kept
                        } else if declared[name].1 == index {
                            Hoist::Var
                        } else {
                            Hoist::Unbound
                        }
                    })
                    .collect(),
            )
        }
    }
}

/// How bubbling treats a `switch`'s cases ([`cases`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cases {
    /// Each case's list under its [`List::Case`] plan: its declarations stay, its server
    /// functions go above the `switch` ([`Hoist::AboveSwitch`]). `bind_discriminant`: the
    /// discriminant names one of them, so it is evaluated first, into a generated binding
    /// outside the block that holds them.
    Kept { bind_discriminant: bool },
    /// Each case's list as a block's (the reference transform's output, `const f = function f()
    /// {}` at the top of its case), where hoisting is not proven to keep the source's behavior:
    /// - the discriminant refers to `eval` (direct or not, or an alias of it): a direct `eval`
    ///   there reads the scope around the `switch`, where a `let` above it or a generated binding
    ///   is visible by a name no identifier spells;
    /// - it names a hoisted function and a case refers to `eval`: a direct `eval` in the cases
    ///   could read the discriminant's generated binding;
    /// - a server function's name is declared by more than one function declaration of the
    ///   cases (sloppy code: the last one is the `switch` block's binding, and a declaration left
    ///   in a case would shadow the hoisted one).
    ///
    /// Neither keeps the source's behavior either (a case calling a sibling case's declaration
    /// meets its `const` uninitialized), so the server facts report every such `switch` as an
    /// error ([`super::hygiene`]) and the pass never emits it; the walks still read it, so they
    /// agree on the tree up to that error.
    Bubbled(Unproven),
}

/// Why a `switch`'s cases are [`Cases::Bubbled`], and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// The discriminant, or a case beside a discriminant that needs a binding, refers to `eval`.
    Eval(Span),
    /// A server function's name, declared by another function declaration of the cases too:
    /// the server function's own name.
    Redeclared(Span),
}

/// How bubbling treats `switch`'s cases. `is_site` says whether a function declaration is one
/// the pass extracts. The discriminant is read whenever a case declares a server function; the
/// cases are read again only when the discriminant names one.
pub fn cases<'a>(switch: &SwitchStatement<'a>, is_site: impl Fn(&Function<'a>) -> bool) -> Cases {
    // The function declarations of the cases, by name: how many, and the name of the first
    // that is a site.
    let mut declared: FxHashMap<&str, (u32, Option<Span>)> = FxHashMap::default();
    for statement in switch.cases.iter().flat_map(|case| &case.consequent) {
        solid_kernel::work::tick();
        if let Some(function) = bubbled(statement) {
            let id = function.id.as_ref();
            let name = id.map_or("", |id| id.name.as_str());
            let entry = declared.entry(name).or_insert((0, None));
            entry.0 += 1;
            if entry.1.is_none() && is_site(function) {
                entry.1 = Some(id.map_or(function.span, |id| id.span));
            }
        }
    }
    let mut sites = Vec::new();
    for (name, (count, site)) in &declared {
        if let Some(site) = site {
            if *count > 1 {
                return Cases::Bubbled(Unproven::Redeclared(*site));
            }
            sites.push(*name);
        }
    }
    if sites.is_empty() {
        return Cases::Kept {
            bind_discriminant: false,
        };
    }
    let mut reads = Reads {
        names: &sites,
        name: false,
        eval: None,
    };
    reads.visit_expression(&switch.discriminant);
    if let Some(eval) = reads.eval {
        return Cases::Bubbled(Unproven::Eval(eval));
    }
    if !reads.name {
        return Cases::Kept {
            bind_discriminant: false,
        };
    }
    let mut eval = Reads {
        names: &[],
        name: false,
        eval: None,
    };
    for case in &switch.cases {
        eval.visit_switch_case(case);
        if let Some(eval) = eval.eval {
            return Cases::Bubbled(Unproven::Eval(eval));
        }
    }
    Cases::Kept {
        bind_discriminant: true,
    }
}

/// Whether an expression refers to one of `names` (a nested binding of the same name counts
/// too, which only costs a binding for the discriminant), or to `eval` (any reference: a direct
/// call reads the scope it is called in, and an alias may be called directly later).
struct Reads<'n> {
    names: &'n [&'n str],
    name: bool,
    /// The first reference to `eval`.
    eval: Option<Span>,
}

impl<'a> Visit<'a> for Reads<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == "eval" {
            self.eval.get_or_insert(it.span);
        } else if self.names.contains(&it.name.as_str()) {
            self.name = true;
        }
        walk::walk_identifier_reference(self, it);
    }
}

/// The plan of a case's list in a `switch` whose cases bubbling treats as `cases`.
pub fn case_plan<'a>(
    statements: &[Statement<'a>],
    cases: Cases,
    is_site: impl Fn(&Function<'a>) -> bool,
) -> Option<Vec<Hoist>> {
    match cases {
        Cases::Kept { .. } => plan(statements, List::Case, None, is_site),
        Cases::Bubbled(_) => None,
    }
}

/// What bubbling does with the statement at `index` of a list whose [`plan`] is `plan`.
pub fn hoist(plan: Option<&[Hoist]>, index: usize, statement: &Statement<'_>) -> Hoist {
    match plan {
        Some(plan) => plan[index],
        None if bubbled(statement).is_some() => Hoist::Const,
        None => Hoist::Kept,
    }
}

/// Calls `bound` with every name a TypeScript namespace of `statements` (a program's or a
/// namespace body's list) binds at runtime: TypeScript merges `namespace f {}` into a function
/// declaration `f` of the same list, and emits an assignment to `f` for it, which a `const`
/// beside it rejects (a build error under esbuild). A `declare` namespace, and one whose body
/// declares only types, emits nothing; any other body counts as emitting (a nested namespace
/// included, unread).
fn namespace_names<'s>(statements: &'s [Statement<'_>], bound: &mut impl FnMut(&'s str)) {
    fn types_only(statement: &Statement<'_>) -> bool {
        match statement {
            Statement::TSInterfaceDeclaration(_) | Statement::TSTypeAliasDeclaration(_) => true,
            Statement::ExportDeclaration(export) => matches!(
                export.declaration,
                Declaration::TSInterfaceDeclaration(_) | Declaration::TSTypeAliasDeclaration(_)
            ),
            _ => false,
        }
    }
    for statement in statements {
        solid_kernel::work::tick();
        let namespace = match statement {
            Statement::TSNamespaceDeclaration(namespace) => namespace,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::TSNamespaceDeclaration(namespace) => namespace,
                _ => continue,
            },
            _ => continue,
        };
        if namespace.declare {
            continue;
        }
        let emits = match &namespace.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => !block.body.iter().all(|it| {
                solid_kernel::work::tick();
                types_only(it)
            }),
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(_) => true,
        };
        if emits {
            bound(namespace.id.name.as_str());
        }
    }
}

/// Calls `bound` with every name a `var` declares in `statements` (a var scope's list), nested
/// statements included and nested functions, classes and namespaces left out. A worklist, not
/// recursion: the nesting is the input's.
pub(super) fn var_names<'s>(statements: &'s [Statement<'_>], bound: &mut impl FnMut(&'s str)) {
    fn declaration<'s>(declaration: &'s VariableDeclaration<'_>, bound: &mut dyn FnMut(&'s str)) {
        if declaration.kind == VariableDeclarationKind::Var && !declaration.declare {
            for declarator in &declaration.declarations {
                for id in declarator.id.get_binding_identifiers() {
                    bound(id.name.as_str());
                }
            }
        }
    }
    let mut pending: Vec<&'s Statement<'_>> = statements.iter().collect();
    while let Some(statement) = pending.pop() {
        solid_kernel::work::tick();
        match statement {
            Statement::VariableDeclaration(it) => declaration(it, bound),
            Statement::ExportDeclaration(export) => {
                if let Declaration::VariableDeclaration(it) = &export.declaration {
                    declaration(it, bound);
                }
            }
            Statement::BlockStatement(block) => pending.extend(&block.body),
            Statement::IfStatement(it) => {
                pending.push(&it.consequent);
                pending.extend(&it.alternate);
            }
            Statement::ForStatement(it) => {
                if let Some(ForStatementInit::VariableDeclaration(init)) = &it.init {
                    declaration(init, bound);
                }
                pending.push(&it.body);
            }
            Statement::ForInStatement(it) => {
                if let ForStatementLeft::VariableDeclaration(left) = &it.left {
                    declaration(left, bound);
                }
                pending.push(&it.body);
            }
            Statement::ForOfStatement(it) => {
                if let ForStatementLeft::VariableDeclaration(left) = &it.left {
                    declaration(left, bound);
                }
                pending.push(&it.body);
            }
            Statement::WhileStatement(it) => pending.push(&it.body),
            Statement::DoWhileStatement(it) => pending.push(&it.body),
            Statement::LabeledStatement(it) => pending.push(&it.body),
            Statement::WithStatement(it) => pending.push(&it.body),
            Statement::TryStatement(it) => {
                pending.extend(&it.block.body);
                if let Some(handler) = &it.handler {
                    pending.extend(&handler.body.body);
                }
                if let Some(finalizer) = &it.finalizer {
                    pending.extend(&finalizer.body);
                }
            }
            Statement::SwitchStatement(it) => {
                for case in &it.cases {
                    pending.extend(&case.consequent);
                }
            }
            _ => {}
        }
    }
}
