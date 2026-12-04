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
//! literals without spreads, computed keys, `then` or `__proto__`, and `&&`/`||`/`??`/`? :`/`,`
//! over those). Reported at the function's head, in server-only code too.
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
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::{node::NodeId, scope::ScopeFlags};
use solid_semantic::Needs;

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
        let heads = {
            let sites = cx.server_functions(directive);
            if sites.is_empty() {
                return;
            }
            let mut find = Find {
                sites,
                scoping: &cx.facts.scoping,
                uncontextual: None,
                frame: None,
                heads: Vec::new(),
            };
            find.visit_program(&cx.module.program);
            find.heads
        };
        for head in heads {
            cx.report_in_server_code(head, MESSAGE);
        }
    }
}

/// The site being read: its head and what its `return`s proved so far.
struct Frame {
    head: Span,
    /// Nested functions and classes the walk is in (their `return`s are not the site's).
    nested: u32,
    /// A `return <value>` seen.
    valued: bool,
    /// Every `return` seen gives a value that is never a Promise.
    proven: bool,
}

/// One walk of the module: each candidate site's own `return`s.
struct Find<'s> {
    /// The pass's sites, sorted.
    sites: &'s [NodeId],
    scoping: &'s Scoping,
    /// The function a variable declarator initializes directly, with no declarator type.
    uncontextual: Option<NodeId>,
    frame: Option<Frame>,
    heads: Vec<Span>,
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

    fn site(&mut self, head: Span, body: &FunctionBody<'_>) {
        self.frame = Some(Frame {
            head,
            nested: 0,
            valued: false,
            proven: true,
        });
        self.visit_function_body(body);
        if let Some(frame) = self.frame.take()
            && frame.valued
            && frame.proven
        {
            self.heads.push(frame.head);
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
    fn never_a_promise(&self, expression: &Expression<'_>) -> bool {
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
            self.site(head, body);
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
            self.site(head, body);
        } else {
            self.nested(|find| walk::walk_arrow_function_expression(find, arrow));
        }
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.nested(|find| walk::walk_class(find, class));
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(frame) = &self.frame
            && frame.nested == 0
        {
            let (valued, proven) = match &statement.argument {
                Some(argument) => (true, self.never_a_promise(argument)),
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
