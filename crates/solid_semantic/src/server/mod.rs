//! `"use server"` functions: which functions the server-function pass extracts, what each one
//! is called, which exports a module-level directive registers, and what makes the file invalid.
//!
//! The pass first bubbles function declarations to the top of their statement list (a server
//! function into `const f = function f() {}`), and only then looks for directives. The order it meets functions in
//! (which numbers same-named ids) and the names it gives them are therefore those of the bubbled
//! tree. The visitors here walk the original tree in that order: in each statement list, the
//! named function declarations last to first, then everything else ([`bubbled_order`]), under
//! the list's [`plan`] (a declaration in a `switch` case, or one whose name another declaration
//! of its scope binds, stays in place; a server function there moves above the `switch` or
//! becomes a `var`).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::{node::NodeId, scope::ScopeFlags};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_syntax::Module;

mod broadcast;
mod bubbling;
mod captures;
mod exports;
pub mod hygiene;
mod only;

pub use broadcast::BroadcastError;
pub use bubbling::{Cases, Hoist, List, Unproven, case_plan, cases, hoist, plan};
pub use captures::{CaptureError, Implicit, method_message};
pub use exports::{
    Binding, ExportedBinding, ModuleExports, UnsupportedExport, UnsupportedReason,
    synthesizes_default, top_level_plan,
};
pub use only::ServerOnly;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerOptions<'o> {
    /// The directive text, `use server` by default.
    pub directive: &'o str,
    /// Client builds replace extracted functions, which can orphan what only they used.
    pub client: bool,
    /// The modules whose `broadcast`, `respond` and `getRequestEvent` are the runtime's.
    pub runtime_sources: &'o [&'o str],
    /// Whether the server-function pass runs on this module at all (a check host's setting:
    /// `false` where server functions are off or their filter leaves the module out). Without
    /// it the directive's functions stay where they are written and capture nothing
    /// ([`invalid_captures`] is empty); the pass itself always runs with `true`.
    pub extracted: bool,
}

impl Default for ServerOptions<'_> {
    fn default() -> Self {
        Self {
            directive: "use server",
            client: false,
            runtime_sources: &[],
            extracted: true,
        }
    }
}

pub struct ServerFacts {
    /// `Some` when the module starts with the directive: then its exports are the server
    /// functions, and there are no function-level sites.
    pub module: Option<ModuleExports>,
    /// Functions whose body starts with the directive, in the order the pass extracts them.
    pub sites: Vec<Site>,
    /// The file's names shaped like generated ones (`name_1`), which generated names skip.
    pub taken: FxHashSet<String>,
    /// Why the file cannot be transformed: the first failed check, in the order they run.
    pub error: Option<ServerError>,
}

/// A function the pass replaces with a reference.
pub struct Site {
    /// The `ArrowFunctionExpression` or `Function` node.
    pub function: NodeId,
    /// The dotted path of enclosing names (`handlers.save`), or `anonymous`.
    pub name: String,
    /// How many functions before this one share its name; non-zero values suffix the id.
    pub ordinal: u32,
}

pub enum ServerError {
    Capture(CaptureError),
    Broadcast(BroadcastError),
    Export(UnsupportedExport),
    /// A binding the pass would introduce or a declaration it would move is observable
    /// ([`hygiene::Hygiene::observable`]): the pass keeps the module as written.
    Unobservable(hygiene::Unobservable),
}

impl ServerFacts {
    /// Whether the client build replaces function bodies, the only change that orphans code.
    pub fn replaces_on_client(&self, options: &ServerOptions<'_>) -> bool {
        options.client && self.module.is_none() && !self.sites.is_empty()
    }
}

/// Whether `directives` (a function body's or the program's) hold the server directive: the
/// one test the pass, its checks, client dead-code removal and [`ServerOnly`] share.
///
/// The directive is its literal text: `"use\x20server"` is not one. That is what the Vite
/// plugin's gate and build filter see (they skip a module without the text), what Babel's
/// `DirectiveLiteral` (the original solid-start transform) compared, and how JavaScript itself
/// reads `"use strict"`. So whether a function is extracted, validated or neither never
/// depends on anything but its own directive. (The official compiler 2.0.3 extracts the
/// escaped spelling by its value but validates it only when the literal text appears elsewhere
/// in the file.)
pub fn has_directive(directives: &[Directive<'_>], directive: &str) -> bool {
    directives.iter().any(|entry| entry.directive == directive)
}

fn is_module_level(program: &Program<'_>, directive: &str) -> bool {
    has_directive(&program.directives, directive)
}

/// Whether analysis reads scopes for this file: the capture check and client dead-code removal
/// (a function body has the directive, so its text is in the source), the broadcast check
/// (`broadcast` is imported from the runtime), or, in a module-level directive file with no ES
/// module syntax, whether `exports` and `module` are CommonJS's (#205).
pub(crate) fn reads_scopes(module: &Module<'_>, options: &ServerOptions<'_>) -> bool {
    let program = &module.program;
    if broadcast::applies(program, module.source(), options.runtime_sources) {
        return true;
    }
    if is_module_level(program, options.directive) {
        // Whether a reference is CommonJS's own `exports` or `module` (#205).
        return exports::reads_commonjs_scopes(program);
    }
    module.source().contains(options.directive)
}

// no-invalid-server-capture: begin
/// Every closure capture the server-function pass rejects in `module` (its capture check, the
/// first of which is [`ServerFacts::error`]'s), in source walk order: the bindings and the
/// `this`/`arguments` a function-level server function takes from an enclosing non-module
/// scope, and directives on methods. Empty for a module-level `"use server"` file (its closures
/// stay intact on the server), when the source does not hold the directive's text (the
/// pass's own gate), and where no pass runs on the module ([`ServerOptions::extracted`]).
/// `scoping` is the module's.
/// `modes`: where the caller keeps the module's mode facts ([`crate::modes`]), asked when a
/// capture first needs them (a module whose server functions capture nothing never asks);
/// without it they are found then, as the pass finds them. They must be the pass's view: found
/// from the module alone (no [`crate::values::Outside`]), since more constants rule out more
/// code and the check would then skip captures the pass rejects.
pub fn invalid_captures<'s>(
    module: &'s Module<'s>,
    scoping: &'s Scoping,
    options: &ServerOptions<'s>,
    modes: Option<Box<dyn Fn() -> &'s crate::modes::Modes + 's>>,
) -> Vec<CaptureError> {
    let program = &module.program;
    if !options.extracted
        || is_module_level(program, options.directive)
        || !module.source().contains(options.directive)
    {
        return Vec::new();
    }
    captures::validate_all(program, scoping, options.directive, modes)
}
// no-invalid-server-capture: end

// valid-use-server: begin
/// The pass's facts on `module` (with its `scoping`) under `options`, as a compile computes
/// them under [`crate::Needs::SERVER`]: for a host that runs no server-function pass and asks
/// them of one module (`solid/valid-use-server`'s module-level exports).
pub fn facts(module: &Module<'_>, scoping: &Scoping, options: &ServerOptions<'_>) -> ServerFacts {
    analyze(module, scoping, options)
}

/// Whether the program's own directive prologue holds the directive: a module-level
/// directive file ([`ServerFacts::module`]).
pub fn module_level(program: &Program<'_>, directive: &str) -> bool {
    is_module_level(program, directive)
}

/// Every expression statement of a module or function body, past its directive prologue,
/// that is the directive's exact text as a string literal (`"use server";` or
/// `'use server';`, no escape, not parenthesized), in source order: a directive the parser
/// does not read as one ([`has_directive`]), since a statement other than a directive comes
/// before it; and every such statement of a nested block (`if (x) { "use server"; }`, a loop's,
/// a bare block's, a class's static block, a `switch` case's), which has no prologue at all:
/// an expression statement the parser never reads as a directive (eslint-plugin-solid's
/// valid-use-server invalid #1; the official pass extracts nothing, so the block's code stays
/// in the client bundle), and every such statement that is the whole body of an `if`, a loop,
/// a label or a `with` (`if (x) "use server";`). A template, a parenthesized string, an escaped spelling or another
/// text is not listed. One walk of the program.
pub fn misplaced_directives(module: &Module<'_>, directive: &str) -> Vec<Span> {
    struct Misplaced<'d> {
        directive: &'d str,
        source: &'d str,
        found: Vec<Span>,
    }
    impl Misplaced<'_> {
        fn statements(&mut self, statements: &[Statement<'_>]) {
            for statement in statements {
                solid_kernel::work::tick();
                let Statement::ExpressionStatement(statement) = statement else {
                    continue;
                };
                let Expression::StringLiteral(literal) = &statement.expression else {
                    continue;
                };
                // Parentheses are gone from the tree: a parenthesized string starts after
                // its statement does.
                if literal.span.start != statement.span.start {
                    continue;
                }
                let raw = literal.span.source_text(self.source);
                let quoted = raw.len() >= 2 && &raw[1..raw.len() - 1] == self.directive;
                if quoted {
                    self.found.push(statement.span);
                }
            }
        }
    }
    impl<'a> Visit<'a> for Misplaced<'_> {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
            // An expression-bodied arrow's body (`() => "use server"`) holds the returned
            // expression as its one statement, with no brace.
            if self.source.as_bytes().get(body.span.start as usize) == Some(&b'{') {
                self.statements(&body.statements);
            }
            walk::walk_function_body(self, body);
        }

        fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
            // No prologue: every statement is past it.
            self.statements(&block.body);
            walk::walk_block_statement(self, block);
        }

        fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
            self.statements(&block.body);
            walk::walk_static_block(self, block);
        }

        fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
            self.statements(&case.consequent);
            walk::walk_switch_case(self, case);
        }

        // A statement that is the whole body of an `if`, a loop, a label or a `with`
        // (`if (x) "use server";`): no block, so no prologue either.
        fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
            self.statements(std::slice::from_ref(&it.consequent));
            if let Some(alternate) = &it.alternate {
                self.statements(std::slice::from_ref(alternate));
            }
            walk::walk_if_statement(self, it);
        }

        fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_while_statement(self, it);
        }

        fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_do_while_statement(self, it);
        }

        fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_for_statement(self, it);
        }

        fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_for_in_statement(self, it);
        }

        fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_for_of_statement(self, it);
        }

        fn visit_labeled_statement(&mut self, it: &LabeledStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_labeled_statement(self, it);
        }

        fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
            self.statements(std::slice::from_ref(&it.body));
            walk::walk_with_statement(self, it);
        }
    }
    let mut misplaced = Misplaced {
        directive,
        source: module.source(),
        found: Vec::new(),
    };
    misplaced.statements(&module.program.body);
    misplaced.visit_program(&module.program);
    misplaced.found
}
// valid-use-server: end

/// The functions the server-function pass extracts from `module` under the server
/// `directive` ([`ServerFacts::sites`]: the pass's own eligibility, declarations (an anonymous
/// default export's included: [`anonymous_default`]), expressions and block-bodied arrows
/// whose body's directive prologue holds the directive; never methods,
/// accessors or functions nested in an extracted one), sorted by [`NodeId`]. Empty for a
/// module-level directive (its exports are the server functions, not sites) and when the
/// source does not hold the directive's text (the pass's own gate). One walk of the module.
pub fn extracted(module: &Module<'_>, directive: &str) -> Vec<NodeId> {
    extracted_from(&module.program, module.source(), directive)
}

/// [`extracted`] from the module's program and its `source`.
pub(crate) fn extracted_from(program: &Program<'_>, source: &str, directive: &str) -> Vec<NodeId> {
    if directive.is_empty() || is_module_level(program, directive) || !source.contains(directive) {
        return Vec::new();
    }
    let mut finder = Sites {
        directive,
        path: Vec::new(),
        sites: Vec::new(),
        seen: FxHashMap::default(),
        plans: BodyPlans::default(),
        cases: Cases::Kept {
            bind_discriminant: false,
        },
        hygiene: None,
        unobservable: None,
        first: None,
    };
    finder.visit_program(program);
    let mut sites: Vec<NodeId> = finder.sites.into_iter().map(|site| site.function).collect();
    sites.sort_unstable();
    sites
}

pub(crate) fn analyze(
    module: &Module<'_>,
    scoping: &Scoping,
    options: &ServerOptions<'_>,
) -> ServerFacts {
    let program = &module.program;
    let source = module.source();
    let broadcast = || {
        broadcast::validate(program, source, scoping, options.runtime_sources)
            .map(ServerError::Broadcast)
    };
    let (module_exports, sites, error) = if is_module_level(program, options.directive) {
        let (exports, unsupported) = exports::analyze(program);
        let unsupported = exports::commonjs_export(program, scoping).or(unsupported);
        // Its rewrite moves top-level declarations only (one whose name another declaration
        // binds stays), and adds top-level bindings: the module's scope is the chain of both.
        // The module's scopes are not built for a module-level directive file, but for one with
        // no ES module syntax that spells `exports`. A classic script has no ES module export,
        // so its rewrite registers nothing and imports no runtime: it stays a script. One that
        // exports through CommonJS is an error (#205: an [`UnsupportedReason::CommonJs`]
        // export), as nothing would register its functions.
        let generated = || {
            let at = Span::empty(0);
            hygiene::Hygiene::new(program, None)
                .observable(&hygiene::Change::Binding { at })
                .filter(|found| found.reason != hygiene::Reason::Script)
                .map(ServerError::Unobservable)
        };
        let error = broadcast()
            .or(unsupported.map(ServerError::Export))
            .or_else(generated);
        (Some(exports), Vec::new(), error)
    } else {
        // Without the directive's text there is no marked function to validate, no site, and
        // no scope built ([`reads_scopes`]).
        let marked = source.contains(options.directive);
        let capture = marked
            .then(|| captures::validate(program, scoping, options.directive))
            .flatten()
            .map(ServerError::Capture);
        let hygiene = marked.then(|| hygiene::Hygiene::new(program, Some(scoping)));
        let mut finder = Sites {
            directive: options.directive,
            path: Vec::new(),
            sites: Vec::new(),
            seen: FxHashMap::default(),
            plans: BodyPlans::default(),
            cases: Cases::Kept {
                bind_discriminant: false,
            },
            hygiene: hygiene.as_ref(),
            unobservable: None,
            first: None,
        };
        finder.visit_program(program);
        // Nothing is rewritten without a site, so nothing can be observed. Every rewrite adds
        // the runtime imports at the top of the module. A declaration the pass cannot extract
        // (an `if` body, a labelled one: a classic script's alone) is asked too: its body would
        // stay, in both builds.
        let unobservable = || {
            let hygiene = hygiene.as_ref()?;
            let at = finder.first?;
            hygiene
                .observable(&hygiene::Change::Binding { at })
                .or_else(|| finder.unobservable.clone())
                .map(ServerError::Unobservable)
        };
        let error = capture.or_else(broadcast).or_else(unobservable);
        (None, finder.sites, error)
    };
    let generates = module_exports.is_some() || !sites.is_empty();
    ServerFacts {
        module: module_exports,
        sites,
        taken: if generates {
            generated_shaped_names(program)
        } else {
            FxHashSet::default()
        },
        error,
    }
}

/// The function a statement declares: a function declaration, exported or not, with or
/// without a name or a body.
fn declared_function<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Function<'a>> {
    let function = match statement {
        Statement::FunctionDeclaration(function) => function,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(function) => function,
            _ => return None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => function,
            _ => return None,
        },
        _ => return None,
    };
    Some(function)
}

/// The function a statement list's bubbling hoists: a named function declaration with a body,
/// exported or not. `declare function f(): T;` and overload signatures have no runtime value
/// and are not hoisted (a `const` needs an initializer).
pub fn bubbled<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Function<'a>> {
    declared_function(statement).filter(|function| function.id.is_some() && function.body.is_some())
}

/// An overload signature (`function f(a: string): void;` before `function f(a) {}`), exported
/// or not, named or an anonymous default export's. Bubbling drops a signature its
/// implementation is hoisted with: a named one in every statement list, an anonymous one at
/// the top of a module-level directive's module (where the implementation gets a generated
/// binding) or with an extracted anonymous default export ([`default_signature`]). Left in
/// place, it would declare the name again beside the `const`.
pub fn overload_signature<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Function<'a>> {
    declared_function(statement).filter(|function| function.body.is_none() && !function.declare)
}

/// A named [`overload_signature`]: the ones bubbling drops from any statement list.
pub fn dropped_signature(statement: &Statement<'_>) -> bool {
    overload_signature(statement).is_some_and(|function| function.id.is_some())
}

/// `export default function () {}`: an anonymous default export's function declaration, with a
/// body (#204). Where its body holds the directive the function-level pass extracts it as the
/// default-exported function expression it then is (`export default createServerReference(…)`,
/// named `anonymous` as `export default async () => {}` is), and drops its overload signatures
/// (`export default function (a: string): void;`) with it. It counts among the `anonymous` ids
/// in source order (`anonymous-<hash>-<n>`). Unlike the declaration, its reference is not
/// hoisted: a module of an import cycle that calls the default before this one runs meets it
/// uninitialized, as it does `export default async () => {}` and every server function's
/// binding ([`hygiene::Hygiene::observable`]).
/// Only a module's own statement list holds one: the parser rejects `export default` in a
/// namespace, and a body in an ambient `declare module`.
pub fn anonymous_default<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Function<'a>> {
    match statement {
        Statement::ExportDefaultDeclaration(export) => default_function(export),
        _ => None,
    }
}

fn default_function<'s, 'a>(export: &'s ExportDefaultDeclaration<'a>) -> Option<&'s Function<'a>> {
    match &export.declaration {
        ExportDefaultDeclarationKind::FunctionDeclaration(function)
            if function.id.is_none() && function.body.is_some() =>
        {
            Some(function)
        }
        _ => None,
    }
}

/// An anonymous default export's overload signature: one the function-level pass drops when it
/// extracts the implementation ([`anonymous_default`]).
pub fn default_signature(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::ExportDefaultDeclaration(_))
        && overload_signature(statement).is_some_and(|function| function.id.is_none())
}

pub enum Bubbled<'s, 'a> {
    /// Hoisted from a function declaration to the top of its list ([`Hoist::Const`],
    /// [`Hoist::Var`] or [`Hoist::Unbound`]).
    Hoisted(&'s Function<'a>),
    /// Any other statement, where it was.
    Kept(&'s Statement<'a>),
}

/// A statement list in its bubbled order, under its [`plan`]: the hoisted functions last to
/// first, then the rest (without the overload signatures bubbling drops, and without the
/// server functions of a `switch` case, which go above the `switch`).
/// What bubbling leaves in a hoisted export's place (`export { f }`, `export default f`) holds
/// nothing to visit, so it is not listed.
pub fn bubbled_order<'s, 'a>(
    statements: &'s [Statement<'a>],
    plan: Option<&'s [Hoist]>,
) -> impl Iterator<Item = Bubbled<'s, 'a>> {
    let hoisted = statements
        .iter()
        .enumerate()
        .rev()
        .filter(move |&(index, statement)| {
            matches!(
                hoist(plan, index, statement),
                Hoist::Const | Hoist::Var | Hoist::Unbound
            )
        })
        .filter_map(|(_, statement)| bubbled(statement))
        .map(Bubbled::Hoisted);
    let kept = statements
        .iter()
        .enumerate()
        .filter(move |&(index, statement)| {
            hoist(plan, index, statement) == Hoist::Kept && !dropped_signature(statement)
        })
        .map(|(_, statement)| Bubbled::Kept(statement));
    hoisted.chain(kept)
}

/// The [`plan`]s of the function bodies a walk is about to enter, by the body's id: a body's
/// plan needs its function's parameters, which the walk has left behind when it reaches the
/// body. Only plans other than the default are kept (rare: the map is usually empty).
#[derive(Default)]
pub struct BodyPlans(FxHashMap<NodeId, Vec<Hoist>>);

impl BodyPlans {
    /// Records the plan of `function`'s body, as the walk enters the function.
    pub fn enter_function<'a>(
        &mut self,
        function: &Function<'a>,
        is_site: impl Fn(&Function<'a>) -> bool,
    ) {
        if let Some(body) = &function.body {
            self.enter(body, &function.params, is_site);
        }
    }

    /// Records the plan of `arrow`'s body, as the walk enters the arrow.
    pub fn enter_arrow<'a>(
        &mut self,
        arrow: &ArrowFunctionExpression<'a>,
        is_site: impl Fn(&Function<'a>) -> bool,
    ) {
        if let Some(body) = arrow.get_function_body() {
            self.enter(body, &arrow.params, is_site);
        }
    }

    fn enter<'a>(
        &mut self,
        body: &FunctionBody<'a>,
        params: &FormalParameters<'a>,
        is_site: impl Fn(&Function<'a>) -> bool,
    ) {
        if let Some(plan) = plan(&body.statements, List::Scope, Some(params), is_site) {
            self.0.insert(body.node_id(), plan);
        }
    }

    /// The plan of `body`, as the walk reaches it.
    pub fn take(&mut self, body: &FunctionBody<'_>) -> Option<Vec<Hoist>> {
        if self.0.is_empty() {
            return None;
        }
        self.0.remove(&body.node_id())
    }
}

/// Every binding, reference and label name that has the shape `prefix_<n>` a generated name
/// takes, which are the only ones a generated name can collide with.
fn generated_shaped_names(program: &Program<'_>) -> FxHashSet<String> {
    struct Names(FxHashSet<String>);
    impl Names {
        fn add(&mut self, name: &str) {
            let shaped = name.rsplit_once('_').is_some_and(|(_, suffix)| {
                !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
            });
            if shaped {
                self.0.insert(name.to_owned());
            }
        }
    }
    impl<'a> Visit<'a> for Names {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
            self.add(&it.name);
        }
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
            self.add(&it.name);
        }
        fn visit_label_identifier(&mut self, it: &LabelIdentifier<'a>) {
            self.add(&it.name);
        }
    }
    let mut names = Names(FxHashSet::default());
    names.visit_program(program);
    names.0
}

/// Path segments must be JS identifiers: the id is `<name>-<hash>[-<ordinal>]`, so a `-` would
/// break `id.split("-")[1]` and a `.` would read as a segment boundary. A key that is not
/// identifier-shaped contributes no segment.
fn identifier_segment(name: &str) -> Option<String> {
    let mut chars = name.chars();
    let first = chars.next()?;
    if !(first.is_alphabetic() || first == '_' || first == '$') {
        return None;
    }
    if !chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$') {
        return None;
    }
    Some(name.to_owned())
}

fn static_key_segment(key: &PropertyKey<'_>) -> Option<String> {
    key.static_name()
        .and_then(|name| identifier_segment(name.as_str()?))
}

/// Finds the function-level sites and names each one after its enclosing named containers:
/// declarators, object and class member keys, classes, and named functions.
struct Sites<'d> {
    directive: &'d str,
    path: Vec<String>,
    sites: Vec<Site>,
    seen: FxHashMap<String, u32>,
    plans: BodyPlans,
    /// How bubbling treats the cases of the `switch` being walked.
    cases: Cases,
    /// Where the pass asks whether a move it plans is observable
    /// ([`hygiene::Hygiene::observable`]); `None` where only the sites are asked for.
    hygiene: Option<&'d hygiene::Hygiene>,
    /// The first planned move that is.
    unobservable: Option<hygiene::Unobservable>,
    /// Where the first function with the directive is: a site, or a function declaration the
    /// pass cannot extract (an `if` body or a labelled statement, in a classic script: no
    /// statement list holds it, so bubbling leaves it a declaration).
    first: Option<Span>,
}

impl<'d> Sites<'d> {
    fn has_directive(&self, body: Option<&FunctionBody<'_>>) -> bool {
        body.is_some_and(|body| has_directive(&body.directives, self.directive))
    }

    /// Whether the pass extracts this function declaration where the walk meets it: its body
    /// holds the directive (nothing inside an extracted function is walked).
    fn is_site(&self) -> impl Fn(&Function<'_>) -> bool + use<'d> {
        let directive = self.directive;
        move |function| {
            function
                .body
                .as_deref()
                .is_some_and(|body| has_directive(&body.directives, directive))
        }
    }

    /// Records `function`'s move if it is observable: a server function whose name another
    /// declaration of its scope binds ([`Hoist::Var`], [`Hoist::Unbound`], or declared twice in
    /// a `switch`'s cases).
    fn redeclared(&mut self, function: &Function<'_>) {
        let Some(hygiene) = self.hygiene else {
            return;
        };
        if self.unobservable.is_some() {
            return;
        }
        let change = hygiene::Change::Move {
            function,
            redeclared: true,
        };
        self.unobservable = hygiene.observable(&change);
    }

    /// Records a `switch` whose cases bubbling leaves to the reference transform: no move of
    /// it is proven unobservable ([`Cases::Bubbled`]).
    fn bubbled_cases(&mut self, switch: &SwitchStatement<'_>, unproven: Unproven) {
        if self.hygiene.is_none() || self.unobservable.is_some() {
            return;
        }
        match unproven {
            Unproven::Eval(span) => {
                self.unobservable = Some(hygiene::Unobservable {
                    reason: hygiene::Reason::Eval,
                    span,
                });
            }
            Unproven::Redeclared(span) => {
                let function = switch
                    .cases
                    .iter()
                    .flat_map(|case| &case.consequent)
                    .filter_map(bubbled)
                    .find(|function| function.id.as_ref().is_some_and(|id| id.span == span));
                if let Some(function) = function {
                    self.redeclared(function);
                }
            }
        }
    }

    /// A statement list in the pass's order, under its plan.
    fn list<'a>(&mut self, statements: &[Statement<'a>], plan: Option<&[Hoist]>) {
        if let Some(plan) = plan {
            for (statement, hoist) in statements.iter().zip(plan) {
                if matches!(hoist, Hoist::Var | Hoist::Unbound)
                    && let Some(function) = bubbled(statement)
                {
                    self.redeclared(function);
                }
            }
        }
        for statement in bubbled_order(statements, plan) {
            match statement {
                Bubbled::Hoisted(function) => self.visit_hoisted(function),
                Bubbled::Kept(statement) => self.visit_statement(statement),
            }
        }
    }

    fn with_segment(&mut self, segment: Option<String>, walk: impl FnOnce(&mut Self)) {
        let pushed = segment.is_some();
        if let Some(segment) = segment {
            self.path.push(segment);
        }
        walk(self);
        if pushed {
            self.path.pop();
        }
    }

    /// A named function names what is inside it, unless its name repeats the last segment
    /// (`const submit = function submit() {}` is one binding named twice).
    fn own_name_segment(&self, own_name: Option<&str>) -> Option<String> {
        let segment = identifier_segment(own_name?)?;
        (self.path.last() != Some(&segment)).then_some(segment)
    }

    fn record(&mut self, function: NodeId, span: Span, own_segment: Option<String>) {
        self.first.get_or_insert(span);
        let mut segments: Vec<&str> = self.path.iter().map(String::as_str).collect();
        segments.extend(own_segment.as_deref());
        let name = if segments.is_empty() {
            "anonymous".to_owned()
        } else {
            segments.join(".")
        };
        let ordinal = match self.seen.get_mut(&name) {
            Some(count) => {
                *count += 1;
                *count
            }
            None => {
                self.seen.insert(name.clone(), 0);
                0
            }
        };
        self.sites.push(Site {
            function,
            name,
            ordinal,
        });
    }

    /// `const f = function f() {}`: the declarator names it, and the function's own name
    /// repeats that segment.
    fn visit_hoisted(&mut self, function: &Function<'_>) {
        let name = function.id.as_ref().map(|id| id.name.as_str());
        self.with_segment(name.and_then(identifier_segment), |sites| {
            if sites.has_directive(function.body.as_deref()) {
                let own = sites.own_name_segment(name);
                sites.record(function.node_id(), function.span, own);
            } else {
                sites.visit_function(function, ScopeFlags::Function);
            }
        });
    }
}

impl<'a> Visit<'a> for Sites<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    /// A block's list (the other lists are their owners').
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        self.list(statements, None);
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        let plan = plan(&program.body, List::Scope, None, self.is_site());
        self.list(&program.body, plan.as_deref());
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let plan = self.plans.take(body);
        self.list(&body.statements, plan.as_deref());
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let is_site = self.is_site();
        self.plans.enter_arrow(arrow, is_site);
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&block.body, plan.as_deref());
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&block.body, plan.as_deref());
    }

    /// Where the cases are kept, the server functions declared in them come first: the pass
    /// hoists them into a block around the `switch`, in source order.
    fn visit_switch_statement(&mut self, switch: &SwitchStatement<'a>) {
        let cases = cases(switch, self.is_site());
        if let Cases::Bubbled(unproven) = cases {
            self.bubbled_cases(switch, unproven);
        } else {
            for case in &switch.cases {
                let Some(plan) = plan(&case.consequent, List::Case, None, self.is_site()) else {
                    continue;
                };
                for (statement, hoist) in case.consequent.iter().zip(plan) {
                    if hoist == Hoist::AboveSwitch
                        && let Some(function) = bubbled(statement)
                    {
                        self.visit_hoisted(function);
                    }
                }
            }
        }
        let outer = std::mem::replace(&mut self.cases, cases);
        walk::walk_switch_statement(self, switch);
        self.cases = outer;
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        if let Some(test) = &case.test {
            self.visit_expression(test);
        }
        let plan = case_plan(&case.consequent, self.cases, self.is_site());
        self.list(&case.consequent, plan.as_deref());
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let segment = match &declarator.id {
            BindingPattern::BindingIdentifier(id) => identifier_segment(&id.name),
            _ => None,
        };
        self.with_segment(segment, |sites| {
            walk::walk_variable_declarator(sites, declarator);
        });
    }

    /// `export default async function () { "use server" }` is extracted as the function
    /// expression it becomes ([`anonymous_default`], #204): no binding names it.
    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let Some(function) = default_function(export)
            && self.has_directive(function.body.as_deref())
        {
            self.record(function.node_id(), function.span, None);
            return;
        }
        walk::walk_export_default_declaration(self, export);
    }

    /// Reached by functions that are not extracted: their name names what is inside them.
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // A named declaration with the directive reaches here only outside a statement list.
        if function.is_declaration()
            && function.id.is_some()
            && self.has_directive(function.body.as_deref())
        {
            self.first.get_or_insert(function.span);
        }
        let segment = self.own_name_segment(function.id.as_ref().map(|id| id.name.as_str()));
        let is_site = self.is_site();
        self.plans.enter_function(function, is_site);
        self.with_segment(segment, |sites| walk::walk_function(sites, function, flags));
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        let segment = class
            .id
            .as_ref()
            .and_then(|id| identifier_segment(&id.name));
        self.with_segment(segment, |sites| walk::walk_class(sites, class));
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        let segment = static_key_segment(&property.key);
        self.with_segment(segment, |sites| {
            walk::walk_property_definition(sites, property);
        });
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        let segment = static_key_segment(&method.key);
        self.with_segment(segment, |sites| walk::walk_method_definition(sites, method));
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        let segment = static_key_segment(&property.key);
        self.with_segment(segment, |sites| {
            walk::walk_accessor_property(sites, property)
        });
    }

    /// Arrows with a block body and function expressions are extracted; nothing inside an
    /// extracted function is.
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        match expression {
            Expression::ArrowFunctionExpression(arrow)
                if !arrow.is_expression() && self.has_directive(arrow.get_function_body()) =>
            {
                self.record(arrow.node_id(), arrow.span, None);
            }
            Expression::FunctionExpression(function)
                if self.has_directive(function.body.as_deref()) =>
            {
                let own = self.own_name_segment(function.id.as_ref().map(|id| id.name.as_str()));
                self.record(function.node_id(), function.span, own);
            }
            _ => walk::walk_expression(self, expression),
        }
    }

    /// `{ save() {} }` and accessors are never extracted (Babel's `ObjectMethod`), so a method's
    /// own function is walked past instead of offered to `visit_expression`. A computed key
    /// belongs to the enclosing scope and is walked before the key's segment is pushed.
    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        let segment = static_key_segment(&property.key);
        self.visit_property_key(&property.key);
        self.with_segment(segment, |sites| sites.visit_expression(&property.value));
    }

    fn visit_object_method_property(&mut self, property: &ObjectMethodProperty<'a>) {
        let segment = static_key_segment(&property.key);
        self.visit_property_key(&property.key);
        self.with_segment(segment, |sites| {
            let is_site = sites.is_site();
            sites.plans.enter_function(&property.value, is_site);
            walk::walk_function(sites, &property.value, ScopeFlags::Function);
        });
    }
}
