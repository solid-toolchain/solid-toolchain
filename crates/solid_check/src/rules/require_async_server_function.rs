//! `solid/require-async-server-function`: a server function that is not `async` although none
//! of its `return`s gives a Promise (eslint-plugin-solid's rule of the same name, MIT),
//! narrowed to what is always true of the code.
//!
//! **What Solid 2.0.4 does** (`@solidjs/web/server-functions`, probed in
//! `solid_equiv/tests/require_async_server_function.rs`): the client build replaces an
//! extracted function with a reference whose every call fetches, so a call there returns a
//! Promise, unless the app's `configureServerFunctionsClient({ responseHandler })` intercepts
//! it. The server build keeps the function and calls it in process: by default a call there
//! returns what the function returns, as is (`transformDirectResult`/`wrapInvocation` may
//! change that, and a replaced `then` on a built-in prototype makes the runtime treat even a
//! number as a thenable). So the same caller sees the value on the server and a Promise of it
//! in the browser, and TypeScript, which types the source declaration, types both as the
//! value: `getCount(1).toFixed()` type-checks, runs on the server and throws on the client.
//! An `async` function returns a Promise everywhere. The message therefore states only what
//! the code is (not `async`, no `return` gives a Promise) and the client's default runtime.
//!
//! **Reported:** a function the server-function pass extracts under the host's directive
//! (`CheckCx::server_functions`, the pass's own sites; nothing where the host runs no pass),
//! not `async`, not a generator, with at least one `return <value>`, where every `return` of
//! its own body (not of nested functions) gives a value that is never a Promise whatever the
//! program does (`never_a_promise`: literals but regular expressions, templates, unary,
//! binary and update results, `undefined`/`NaN`/`Infinity` as globals, array literals, object
//! literals without spreads, computed keys, `then` or `__proto__`, the value kinds below, and
//! `&&`/`||`/`??`/`? :`/`,` over those). Reported at the function's head, in server-only code
//! too.
//!
//! **A module-level directive file** (RASF-1, #93): its exports are the server functions
//! (`CheckCx::server_module`, the pass's export trace; [`exported_functions`]). The server build
//! registers each export's traced value, the client build is a reference per export, the same
//! `createServerReference` a function-level site gets (probed). Nothing where the analysis
//! options' directive is not the host's, where the pass rejects the file, or unless every export
//! is proven a function (`registerServerReference` throws on any other value when the server
//! loads the module: every client call rejects).
//!
//! **Value kinds** (M15, [`Kinds`], [`conversion`]): a read that gives a primitive whenever it
//! gives anything. Solid's `isServer`, imported by name from `@solidjs/web` (2.0.4: `const
//! isServer = false` in `web.js`, `true` in `server.js`, and so in their `dev`/`observe`
//! variants) or `solid-js/web` (1.x alike; 2.0.4's `solid-js` has no `web` entry), or an import
//! the host proves is it re-exported: a boolean in every build. A `const` declared alone by a
//! plain binding with a primitive literal (`serializable::closed_literal`), in strict code, not
//! `declare`d, not in a namespace: a write to it throws. A direct call of the global `String`,
//! `Number`, `Boolean` or `JSON.stringify`, where F4 proves `Conversions` intact for the module:
//! a string, a number, a boolean, a string or `undefined`. Such a call may run its argument's
//! code and throw (`Number(Symbol())`, a cycle in `JSON.stringify`); a `return` that throws
//! gives no value, and the client's call is a Promise all the same (it rejects), as for
//! `return 1n + 1`. Their arguments do not matter to the kind; a parameter returned as well is
//! read by `String`/`Number`/`Boolean` as a template, `+` and `!` read it (inert), by
//! `JSON.stringify` not (a replacer may be handed its parts).
//!
//! **Silent where the client never creates the reference** (ruling M on the client build, #265):
//! only a client call returns the Promise, so nothing is reported where the function's head is
//! in code that never runs in the client build ([`CheckCx::dead`] at the head: a condition the
//! build folds, an abrupt predecessor, a function never called, a callback of an empty array, an
//! `isServer` branch), nor where it is created in a helper only server code references
//! (`ServerOnly`, #287 P-2: the client build drops it with the server code).
//!
//! **Only a value the client receives** (#287 P-1): Solid's runtime encodes the result with
//! seroval, which rejects a function or a symbol anywhere in it, and then the client's call
//! *rejects* ("could not be encoded"): no Promise of the value. So every `return` must also give
//! a value the runtime encodes (`solid_semantic::serializable`: literals, operator results and
//! array and object literals of those; no method, getter, setter, function, call, member or
//! unknown binding), where an identifier is accepted only as a parameter of the site that the
//! module cannot have changed: in a strict module (no sloppy `f.arguments`) with no direct
//! `eval`, a plain binding with no default, of a function that reads no `arguments` and whose
//! parameter list holds no pattern or rest; and, since rich arguments keep identity across the
//! arguments (`f(o, o)` decodes into `a === b`), every parameter of the list never written or
//! redeclared, with every reference to it
//! either a part of a returned value or an operand of a primitive operator or a test (a binary
//! operator but `instanceof`, a unary operator, an untagged template, the test of an `if`, a
//! loop, a `switch` or a `? :`, a discarded expression statement, through parentheses,
//! logicals, branches and sequences). A client call's
//! argument is what the client encoded and the server decoded, which the runtime encodes again;
//! the residual is a caller (unseen) handing it a `Blob`, a `File` or, under rich arguments, an
//! async iterable, which the server decodes into a value it does not encode back (probed), and
//! a user codec's plugin that decodes objects carrying their own methods.
//!
//! A string at the top is read back by the client as UTF-8 (`serializable`): its every part
//! must be proven (#335), a literal, a parameter as above (its text is the client's, so it
//! counts as returned), a primitive kind, or a conversion of the realm; a string the module
//! builds otherwise (a local `let`, a member, `String.fromCharCode(0xFEFF)`, `s.slice(1)`) may
//! start with U+FEFF or hold a lone surrogate, which the client reads back otherwise: silent.
//!
//! **The module's own conversions**, for every report: an inert read runs a built-in
//! prototype's `valueOf`, `toString` or `Symbol.toPrimitive` on an argument, a top-level string
//! an array's `join`, the encoder `toJSON`. So nothing is reported where the module writes
//! through a built-in prototype, writes a `join`, or writes a member named `toString`,
//! `valueOf` or `toJSON` on any receiver or a key it does not spell (`CheckCx::intrinsics`, F4:
//! `ObjectStatics` and `ArrayProto` intact, `conversions_written` false; a prototype reached
//! through reflection touches every group, #290). A replacement in another module is the unseen
//! caller's premise.
//!
//! **Not TypeScript's:** TypeScript never reports the mismatch (it types the declaration), but
//! it rejects a `return 1` whose expected return type is a Promise (TS2322). The rule reports
//! only functions with no expected return type at all: a function declaration or a variable's
//! initializer written directly, with no return type, no declarator type, no overload
//! signatures and no JSDoc type tag anywhere in the module (`@type`, `@return`, `@satisfies`,
//! `@overload`). TypeScript then infers the return type from the very `return`s the rule read.
//!
//! **No fix:** `async` turns a synchronous throw into a rejection (a caller's `try` around an
//! un-awaited call stops catching it) and the server's in-process result into a Promise for
//! every caller of the module: not equivalent.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, Scoping, SymbolId};
use oxc_span::Span;
use oxc_syntax::{
    node::NodeId,
    scope::{ScopeFlags, ScopeId},
};
use rustc_hash::FxHashSet;
use solid_semantic::Needs;
use solid_semantic::host::Build;
use solid_semantic::server::{Binding, ModuleExports};
use solid_semantic::values::Exported;

use crate::{Check, CheckCx};

pub struct RequireAsyncServerFunction;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&RequireAsyncServerFunction, crate::Presets::v2(2, 2));

const MESSAGE: &str = "This server function is not `async` and none of its `return`s gives a Promise, yet with Solid's default server-function runtime a call from the client returns a Promise (the client's reference fetches the result): callers there get a Promise of the value, not the value TypeScript types the call as. Mark it `async` so every caller gets a Promise";

/// JSDoc tags that can give a function an expected return type in a JavaScript file.
const JSDOC_TYPE_TAGS: [&str; 4] = ["@type", "@return", "@satisfies", "@overload"];

impl Check for RequireAsyncServerFunction {
    fn rule(&self) -> &'static str {
        "solid/require-async-server-function"
    }

    fn description(&self) -> &'static str {
        "A server function that is not `async` while none of its `return`s gives a Promise: a client call returns a Promise of the value (Solid's default server-function runtime)"
    }

    /// Only the tree and its scopes (which every analysis has).
    fn needs(&self) -> Needs {
        Needs::JSX
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The host's server-function pass: nothing when it runs none on the module.
        let Some(Some(directive)) = cx.render_config().server_directive.known() else {
            return;
        };
        let source = cx.source();
        if !source.contains(directive.as_str())
            || JSDOC_TYPE_TAGS.iter().any(|tag| source.contains(tag))
            || cx.depth().is_err()
        {
            return;
        }
        // The generated reference imports `@solidjs/web/server-functions`: a redirect of
        // Solid's packages may replace the runtime the message describes.
        if cx.solid_host().unproven.is_some() {
            return;
        }
        // A module-level directive file (#93, RASF-1): its exports are the server functions.
        // The pass registers each export's traced value, and the client build is nothing but
        // a reference per export, whose call fetches (the same `createServerReference` a
        // function-level site gets). Only where the analysis options' directive is the host's
        // (`CheckCx::server_module` is found under the former) and the pass accepts the file
        // (otherwise the compile fails and nothing registers), and where every export is a
        // function written as one: `registerServerReference` throws on any other value when
        // the server build loads the module (`solid/valid-use-server`'s runtime oracle), so
        // an export not proven a function (`export const db = createDb()`) may make every
        // client call reject.
        let exported: Vec<NodeId>;
        let sites: &[NodeId] =
            if solid_semantic::server::module_level(&cx.module.program, directive) {
                if cx.options.server.directive != directive.as_str() {
                    return;
                }
                let Some(functions) = cx
                    .server_module()
                    .filter(|server| server.error.is_none())
                    .and_then(|server| server.module.as_ref())
                    .and_then(|exports| exported_functions(&cx.module.program, exports))
                else {
                    return;
                };
                exported = functions;
                &exported
            } else {
                cx.server_functions(directive)
            };
        let heads = {
            if sites.is_empty() {
                return;
            }
            let strict = cx.module.program.source_type.is_strict();
            let kinds = Kinds::find(&cx.module.program, &cx.facts.scoping, strict, |symbol| {
                cx.imports().get(symbol).is_some_and(|import| {
                    !import.is_namespace()
                        && import.imported == "isServer"
                        && IS_SERVER_MODULES.contains(&&*import.source)
                }) || cx.imported(symbol) == Some(Exported::IsServer)
            });
            let mut find = Find {
                sites,
                scoping: &cx.facts.scoping,
                kinds: &kinds,
                arguments: cx.reads_arguments(),
                closable: cx.module.program.source_type.is_strict()
                    && !cx
                        .facts
                        .scoping
                        .root_unresolved_references()
                        .contains_key("eval"),
                uncontextual: None,
                frame: None,
                heads: Vec::new(),
            };
            find.visit_program(&cx.module.program);
            find.heads
        };
        // The module's own conversions (F4, `CheckCx::intrinsics`), for every head: a returned
        // parameter's inert reads run the built-in prototypes' `valueOf`/`toString`/
        // `Symbol.toPrimitive` (`x > 1`, `` `${x}` ``, `k in x`), a top-level string an array's
        // `join`, the encoder `toJSON`. The module must write through no built-in prototype (F4's
        // route 5 touches every group), no `join` (the array group), and no member named
        // `toString`, `valueOf` or `toJSON` on any receiver nor a key it does not spell (a
        // prototype reached through reflection touches every group, #290). Asked once a head is
        // found.
        if heads.is_empty() {
            return;
        }
        let heads: Vec<Span> = {
            use solid_semantic::intrinsics::Builtin;
            let intrinsics = cx.intrinsics();
            if !intrinsics.intact(Builtin::ObjectStatics)
                || !intrinsics.intact(Builtin::ArrayProto)
                || intrinsics.conversions_written()
            {
                return;
            }
            // A head whose proof calls a conversion function (`String(x)`): only where the
            // module leaves them the realm's own (F4 `Conversions`).
            heads
                .into_iter()
                .filter(|&(_, converts)| !converts || intrinsics.intact(Builtin::Conversions))
                .map(|(head, _)| head)
                .collect()
        };
        // Ruling M on the client build: only the client's reference returns a Promise, so a
        // head the client never creates (`CheckCx::dead` at the creation), or creates in a
        // helper only server code references, which the client drops (#287 P-2), has no client
        // call. The server-only set is read only under the directive the sites are found by.
        let only = (cx.options.server.directive == directive.as_str())
            .then(|| cx.server_code())
            .filter(|only| !only.is_module());
        let dropped = |head: Span| only.is_some_and(|only| only.holds(head));
        let heads: Vec<Span> = heads
            .into_iter()
            .filter(|&head| !dropped(head) && !cx.dead(head, Build::Client))
            .collect();
        for head in heads {
            cx.report_in_server_code(head, MESSAGE);
        }
    }
}

/// The functions a module-level directive file registers ([`ModuleExports`]), sorted: a
/// top-level function declaration the pass bubbles (`Binding::Function`), or a top-level
/// declarator's initializer when it is a function written directly (`Binding::Variable`).
/// `None` unless every registered value is proven a function (a function declaration, or an
/// arrow or function expression through TS wrappers): the server build registers every
/// export when it loads the module, and `registerServerReference` throws on a value that is
/// not a function (a call's result, `new`, a member, a class), so every client call rejects.
/// A wrapped function (`(() => …) as T`) and the generated default binding (`export default
/// () => …`) are proven functions but no site, as at function level: TypeScript may give them
/// an expected type.
fn exported_functions(program: &Program<'_>, exports: &ModuleExports) -> Option<Vec<NodeId>> {
    fn function_written(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => true,
            Expression::TSAsExpression(inner) => function_written(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => function_written(&inner.expression),
            Expression::TSNonNullExpression(inner) => function_written(&inner.expression),
            Expression::TSTypeAssertion(inner) => function_written(&inner.expression),
            _ => false,
        }
    }
    let mut declarators: FxHashSet<NodeId> = FxHashSet::default();
    let mut functions: Vec<NodeId> = Vec::new();
    let mut default_export = false;
    for binding in &exports.bindings {
        match binding.binding {
            Binding::Function(function) => functions.push(function),
            Binding::Variable(declarator) => {
                declarators.insert(declarator);
            }
            Binding::DefaultExport => default_export = true,
        }
    }
    let mut found = 0;
    for statement in &program.body {
        solid_kernel::work::tick();
        let declaration = match statement {
            Statement::VariableDeclaration(declaration) => declaration,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) => declaration,
                _ => continue,
            },
            Statement::ExportDefaultDeclaration(export) if default_export => {
                let function = match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        function.body.is_some()
                    }
                    declaration => declaration.as_expression().is_some_and(function_written),
                };
                if !function {
                    return None;
                }
                default_export = false;
                continue;
            }
            _ => continue,
        };
        for declarator in &declaration.declarations {
            if !declarators.contains(&declarator.node_id()) {
                continue;
            }
            found += 1;
            match &declarator.init {
                Some(Expression::ArrowFunctionExpression(arrow)) => functions.push(arrow.node_id()),
                Some(Expression::FunctionExpression(function)) => {
                    functions.push(function.node_id())
                }
                Some(init) if function_written(init) => {}
                _ => return None,
            }
        }
    }
    // Every traced declarator, and the default export, read.
    if found != declarators.len() || default_export {
        return None;
    }
    functions.sort_unstable();
    Some(functions)
}

/// The site being read: its head and what its `return`s proved so far.
struct Frame {
    head: Span,
    /// Nested functions and classes the walk is in (their `return`s are not the site's).
    nested: u32,
    /// A `return <value>` seen.
    valued: bool,
    /// Every `return` seen gives a value that is never a Promise and that the runtime encodes,
    /// its parameters aside (`returned`).
    proven: bool,
    /// The proof reads a call of a conversion function as the realm's own ([`conversion`]):
    /// the head holds only where F4 proves `Conversions` intact.
    converts: bool,
    /// The site's parameters a returned value may hold: plain bindings with no default, of a
    /// function that does not read its `arguments` and whose list holds no pattern or rest.
    params: FxHashSet<SymbolId>,
    /// Every binding of that list: under rich arguments seroval keeps identity across them
    /// (`f(o, o)` gives `a === b`), so a write through any one changes a returned one.
    siblings: Vec<SymbolId>,
    /// The parameters a `return` gives as its value or a part of it.
    returned: FxHashSet<SymbolId>,
    /// References to those read where they neither alias nor change: a part of a returned
    /// value, an operand of a primitive operator, a test, a discarded value.
    inert: FxHashSet<ReferenceId>,
}

impl Frame {
    /// A returned identifier: one of the site's parameters (checked when the site is done).
    fn leaf(&mut self, scoping: &Scoping, identifier: &IdentifierReference<'_>) -> bool {
        let Some(reference) = identifier.reference_id.get() else {
            return false;
        };
        let Some(symbol) = scoping.get_reference(reference).symbol_id() else {
            return false;
        };
        if !self.params.contains(&symbol) {
            return false;
        }
        self.returned.insert(symbol);
        self.inert.insert(reference);
        true
    }

    /// Whether the module cannot have changed the returned parameters: once one is returned,
    /// every parameter (any may be the same object) never written nor redeclared, every
    /// reference inert.
    fn closed(&self, scoping: &Scoping) -> bool {
        self.returned.is_empty()
            || self.siblings.iter().all(|&symbol| {
                scoping.symbol_redeclarations(symbol).is_empty()
                    && scoping
                        .get_resolved_reference_ids(symbol)
                        .iter()
                        .all(|&reference| {
                            solid_kernel::work::tick();
                            !scoping.get_reference(reference).is_write()
                                && self.inert.contains(&reference)
                        })
            })
    }
}

/// One walk of the module: each candidate site's own `return`s.
struct Find<'s> {
    /// The pass's sites, sorted.
    sites: &'s [NodeId],
    scoping: &'s Scoping,
    /// The bindings whose every read gives a primitive ([`Kinds`]).
    kinds: &'s Kinds,
    /// The `function`s that read their `arguments` (`CheckCx::reads_arguments`).
    arguments: &'s FxHashSet<ScopeId>,
    /// Whether a parameter can be closed at all: strict code (a sloppy function's
    /// `f.arguments` lets any callee change it, `with` turns a name into a member) and no direct
    /// `eval` (which may name it).
    closable: bool,
    /// The function a variable declarator initializes directly, with no declarator type.
    uncontextual: Option<NodeId>,
    frame: Option<Frame>,
    /// Each head found, with whether its proof calls a conversion function.
    heads: Vec<(Span, bool)>,
}

impl Find<'_> {
    /// Whether `node` is a site the rule reads: extracted, not `async`, not a generator, no
    /// written return type, and either a declaration (`declared`) or the uncontextual
    /// initializer.
    fn candidate(&self, node: NodeId, declared: bool) -> bool {
        self.frame.is_none()
            && (declared || self.uncontextual == Some(node))
            && self.sites.binary_search(&node).is_ok()
    }

    fn nested(&mut self, walk: impl FnOnce(&mut Self)) {
        if let Some(frame) = &mut self.frame {
            frame.nested += 1;
            walk(self);
            if let Some(frame) = &mut self.frame {
                frame.nested -= 1;
            }
        } else {
            walk(self);
        }
    }

    /// `own_arguments`: the scope of a `function` (an arrow has no `arguments` of its own).
    fn site(
        &mut self,
        head: Span,
        params: &FormalParameters<'_>,
        own_arguments: Option<ScopeId>,
        body: &FunctionBody<'_>,
    ) {
        // Every binding the list declares, each with whether it has a default; none at all where
        // one is a pattern or a rest (its own reads are member reads of an argument).
        let bindings: Option<Vec<(SymbolId, bool)>> = if !self.closable
            || params.rest.is_some()
            || own_arguments.is_some_and(|scope| self.arguments.contains(&scope))
        {
            None
        } else {
            params
                .items
                .iter()
                .map(|param| match &param.pattern {
                    BindingPattern::BindingIdentifier(binding) => binding
                        .symbol_id
                        .get()
                        .map(|symbol| (symbol, param.initializer.is_some())),
                    _ => None,
                })
                .collect()
        };
        let bindings = bindings.unwrap_or_default();
        self.frame = Some(Frame {
            head,
            nested: 0,
            valued: false,
            proven: true,
            converts: false,
            params: bindings
                .iter()
                .filter(|(_, default)| !default)
                .map(|&(symbol, _)| symbol)
                .collect(),
            siblings: bindings.into_iter().map(|(symbol, _)| symbol).collect(),
            returned: FxHashSet::default(),
            inert: FxHashSet::default(),
        });
        self.visit_function_body(body);
        if let Some(frame) = self.frame.take()
            && frame.valued
            && frame.proven
            && frame.closed(self.scoping)
        {
            self.heads.push((frame.head, frame.converts));
        }
    }

    /// Marks the references `expression` reads as an operand of a primitive operator or a test:
    /// through parentheses, TypeScript wrappers, logicals, branches and sequences, whose value
    /// is the operand's. A worklist.
    fn inert(&mut self, expression: &Expression<'_>) {
        let Some(frame) = self.frame.as_mut().filter(|frame| !frame.params.is_empty()) else {
            return;
        };
        let mut work = vec![expression];
        while let Some(expression) = work.pop() {
            solid_kernel::work::tick();
            match expression {
                Expression::Identifier(identifier) => {
                    if let Some(reference) = identifier.reference_id.get() {
                        frame.inert.insert(reference);
                    }
                }
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    work.push(&logical.right);
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.consequent);
                    work.push(&conditional.alternate);
                }
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.iter())
                }
                Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
                Expression::TSAsExpression(inner) => work.push(&inner.expression),
                Expression::TSSatisfiesExpression(inner) => work.push(&inner.expression),
                Expression::TSNonNullExpression(inner) => work.push(&inner.expression),
                Expression::TSTypeAssertion(inner) => work.push(&inner.expression),
                _ => {}
            }
        }
    }

    /// Whether a function declaration's name is declared again (overload signatures).
    fn redeclared(&self, function: &Function<'_>) -> bool {
        function.id.as_ref().is_some_and(|id| {
            id.symbol_id
                .get()
                .is_none_or(|symbol| !self.scoping.symbol_redeclarations(symbol).is_empty())
        })
    }

    /// Whether `expression` evaluates to something that is never a Promise, whatever the
    /// program has replaced: no recursion (a worklist over the operands that become the value).
    fn never_a_promise(&mut self, expression: &Expression<'_>) -> bool {
        let mut work = vec![expression];
        while let Some(expression) = work.pop() {
            solid_kernel::work::tick();
            match expression {
                Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BigIntLiteral(_)
                | Expression::StringLiteral(_)
                | Expression::TemplateLiteral(_)
                | Expression::UnaryExpression(_)
                | Expression::BinaryExpression(_)
                | Expression::UpdateExpression(_)
                | Expression::ArrayExpression(_) => {}
                Expression::Identifier(identifier)
                    if matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity")
                        && self.unbound(identifier) => {}
                Expression::Identifier(identifier)
                    if self.kinds.holds(self.scoping, identifier) => {}
                Expression::CallExpression(call) if conversion(self.scoping, call).is_some() => {
                    if let Some(frame) = &mut self.frame {
                        frame.converts = true;
                    }
                }
                Expression::ObjectExpression(object) if plain_object(object) => {}
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    work.push(&logical.right);
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.consequent);
                    work.push(&conditional.alternate);
                }
                Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                    Some(last) => work.push(last),
                    None => return false,
                },
                Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
                Expression::TSAsExpression(inner) => work.push(&inner.expression),
                Expression::TSSatisfiesExpression(inner) => work.push(&inner.expression),
                Expression::TSNonNullExpression(inner) => work.push(&inner.expression),
                Expression::TSTypeAssertion(inner) => work.push(&inner.expression),
                _ => return false,
            }
        }
        true
    }

    /// A global the program cannot replace (`undefined`, `NaN` and `Infinity` are read-only
    /// properties of the global object): no binding of the module or above declares it.
    fn unbound(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .is_some_and(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
    }
}

/// The modules whose `isServer` is a boolean in every entry: `@solidjs/web` 2.0.4 (`web.js`,
/// `server.js` and their `dev`/`observe` variants: `const isServer = false`/`true`) and
/// `solid-js/web` 1.x (`web.js`, `dev.js`, `server.js` alike; 2.0.4's `solid-js` has no `web`
/// entry, so there the import does not resolve and nothing runs).
const IS_SERVER_MODULES: [&str; 2] = ["@solidjs/web", "solid-js/web"];

/// The bindings whose every read gives a primitive the runtime encodes, whatever the program
/// does: Solid's `isServer` (a boolean: imported by name from [`IS_SERVER_MODULES`], an import
/// binding no code can write, or an import the host proves is that one re-exported,
/// `Exported::IsServer`), and, in strict code (no `with` to turn a name into a member, no
/// sloppy `eval` to declare one), a `const` declared alone by a plain binding with a primitive
/// literal for its initializer (`serializable::closed_literal`): a write to it throws, so every
/// read that does not throw (the temporal dead zone) gives that literal. Not a `declare`d one
/// (no binding at run time) nor one in a TypeScript namespace or `declare global` block (an
/// exported member there is compiled into a property of the namespace object, which any code
/// may write), nor one redeclared.
#[derive(Default)]
struct Kinds {
    symbols: FxHashSet<SymbolId>,
}

impl Kinds {
    /// One walk for the `const`s (none in sloppy code), then the imports.
    fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        strict: bool,
        is_server: impl Fn(SymbolId) -> bool,
    ) -> Kinds {
        struct Consts<'s> {
            scoping: &'s Scoping,
            symbols: FxHashSet<SymbolId>,
        }
        impl<'a> Visit<'a> for Consts<'_> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }
            fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
                if declaration.kind == VariableDeclarationKind::Const && !declaration.declare {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                            && let Some(symbol) = binding.symbol_id.get()
                            && let Some(init) = &declarator.init
                            && self.scoping.symbol_redeclarations(symbol).is_empty()
                            && solid_semantic::serializable::closed_literal(init)
                        {
                            self.symbols.insert(symbol);
                        }
                    }
                }
                walk::walk_variable_declaration(self, declaration);
            }
            fn visit_ts_module_block(&mut self, _: &TSModuleBlock<'a>) {}
            fn visit_ts_global_declaration(&mut self, _: &TSGlobalDeclaration<'a>) {}
        }
        let mut symbols = if strict {
            let mut consts = Consts {
                scoping,
                symbols: FxHashSet::default(),
            };
            consts.visit_program(program);
            consts.symbols
        } else {
            FxHashSet::default()
        };
        // Only the root scope's bindings are imports.
        for symbol in scoping.iter_bindings_in(scoping.root_scope_id()) {
            solid_kernel::work::tick();
            if is_server(symbol) {
                symbols.insert(symbol);
            }
        }
        Kinds { symbols }
    }

    fn holds(&self, scoping: &Scoping, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| self.symbols.contains(&symbol))
    }
}

/// What a call of a conversion function gives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Conversion {
    /// `String(…)`, `Number(…)`, `Boolean(…)`: a string, a number, a boolean.
    Primitive,
    /// `JSON.stringify(…)`: a string or `undefined`.
    Stringify,
}

/// A direct call (not `new`, not optional) of the global
/// `String`, `Number` or `Boolean`, or of `JSON.stringify` as a static member of the global
/// `JSON`, no binding of the module declaring the name: when the realm's own (F4's
/// `Conversions`, the caller's to ask) and the call returns, a primitive. It may run the
/// argument's code and throw (`Number(Symbol())`, `JSON.stringify` of a cycle or a bigint):
/// then the `return` gives nothing, and the client's call rejects all the same.
fn conversion(scoping: &Scoping, call: &CallExpression<'_>) -> Option<Conversion> {
    let unbound = |identifier: &IdentifierReference<'_>| {
        identifier
            .reference_id
            .get()
            .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none())
    };
    if call.optional {
        return None;
    }
    match &call.callee {
        Expression::Identifier(callee)
            if matches!(callee.name.as_str(), "String" | "Number" | "Boolean")
                && unbound(callee) =>
        {
            Some(Conversion::Primitive)
        }
        Expression::StaticMemberExpression(member)
            if !member.optional
                && member.property.name == "stringify"
                && matches!(&member.object, Expression::Identifier(json)
                    if json.name == "JSON" && unbound(json)) =>
        {
            Some(Conversion::Stringify)
        }
        _ => None,
    }
}

/// An object literal that is a plain object with no `then` and its prototype untouched: no
/// spread, no computed key, no `then` or `__proto__` key.
fn plain_object(object: &ObjectExpression<'_>) -> bool {
    let plain = |key: &PropertyKey<'_>| {
        key.literal_name()
            .is_some_and(|name| name != "then" && name != "__proto__")
    };
    object.properties.iter().all(|property| match property {
        ObjectPropertyKind::ObjectProperty(property) => plain(&property.key),
        ObjectPropertyKind::MethodProperty(method) => plain(&method.key),
        ObjectPropertyKind::SpreadProperty(_) => false,
    })
}

impl<'a> Visit<'a> for Find<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let direct = match (&declarator.init, &declarator.type_annotation) {
            (Some(Expression::ArrowFunctionExpression(arrow)), None) => Some(arrow.node_id()),
            (Some(Expression::FunctionExpression(function)), None) => Some(function.node_id()),
            _ => None,
        };
        let saved = self.uncontextual;
        if self.frame.is_none() && matches!(declarator.id, BindingPattern::BindingIdentifier(_)) {
            self.uncontextual = direct;
        }
        walk::walk_variable_declarator(self, declarator);
        self.uncontextual = saved;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let declared = function.is_declaration();
        if !function.r#async
            && !function.generator
            && function.return_type.is_none()
            && self.candidate(function.node_id(), declared)
            && !(declared && self.redeclared(function))
            && let Some(body) = &function.body
        {
            let head = Span::new(function.span.start, body.span.start);
            self.site(head, &function.params, function.scope_id.get(), body);
        } else {
            self.nested(|find| walk::walk_function(find, function, flags));
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if !arrow.r#async
            && arrow.return_type.is_none()
            && self.candidate(arrow.node_id(), false)
            && let Some(body) = arrow.get_function_body()
        {
            let head = Span::new(arrow.span.start, body.span.start);
            self.site(head, &arrow.params, None, body);
        } else {
            self.nested(|find| walk::walk_arrow_function_expression(find, arrow));
        }
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.nested(|find| walk::walk_class(find, class));
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.frame.is_some() {
            match expression {
                Expression::BinaryExpression(binary)
                    if binary.operator != BinaryOperator::Instanceof =>
                {
                    self.inert(&binary.left);
                    self.inert(&binary.right);
                }
                Expression::UnaryExpression(unary) => self.inert(&unary.argument),
                // Untagged: a tag's quasi is visited as a template literal, not an expression.
                Expression::TemplateLiteral(template) => {
                    for expression in &template.expressions {
                        self.inert(expression);
                    }
                }
                Expression::ConditionalExpression(conditional) => self.inert(&conditional.test),
                // `String(x)`, `Number(x)`, `Boolean(x)` read their arguments as a template, a
                // unary `+` and `!` do (the realm's own: the head then needs F4's
                // `Conversions`). `JSON.stringify`'s replacer may be handed parts of its
                // argument: not marked.
                Expression::CallExpression(call)
                    if conversion(self.scoping, call) == Some(Conversion::Primitive) =>
                {
                    if let Some(frame) = &mut self.frame {
                        frame.converts = true;
                    }
                    for argument in &call.arguments {
                        if let Some(argument) = argument.as_expression() {
                            self.inert(argument);
                        }
                    }
                }
                _ => {}
            }
        }
        walk::walk_expression(self, expression);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.frame.is_some() {
            match statement {
                Statement::IfStatement(statement) => self.inert(&statement.test),
                Statement::WhileStatement(statement) => self.inert(&statement.test),
                Statement::DoWhileStatement(statement) => self.inert(&statement.test),
                Statement::ForStatement(statement) => {
                    if let Some(test) = &statement.test {
                        self.inert(test);
                    }
                }
                Statement::SwitchStatement(statement) => self.inert(&statement.discriminant),
                // A value discarded.
                Statement::ExpressionStatement(statement) => self.inert(&statement.expression),
                _ => {}
            }
        }
        walk::walk_statement(self, statement);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(frame) = &self.frame
            && frame.nested == 0
        {
            let (valued, proven) = match &statement.argument {
                Some(argument) => {
                    let never = self.never_a_promise(argument);
                    let scoping = self.scoping;
                    let kinds = self.kinds;
                    let encoded = never
                        && self.frame.as_mut().is_some_and(|frame| {
                            solid_semantic::serializable::serializable(argument, scoping, |leaf| {
                                match leaf {
                                    Expression::Identifier(identifier) => {
                                        kinds.holds(scoping, identifier)
                                            || frame.leaf(scoping, identifier)
                                    }
                                    // A primitive (the realm's: the head needs F4's
                                    // `Conversions`), at the top or in a top-level string's
                                    // parts (#335), which `never_a_promise` does not read.
                                    Expression::CallExpression(call) => {
                                        let converts = conversion(scoping, call).is_some();
                                        frame.converts |= converts;
                                        converts
                                    }
                                    _ => false,
                                }
                            })
                        });
                    (true, encoded)
                }
                None => (false, true),
            };
            if let Some(frame) = &mut self.frame {
                frame.valued |= valued;
                frame.proven &= proven;
            }
        }
        walk::walk_return_statement(self, statement);
    }
}
