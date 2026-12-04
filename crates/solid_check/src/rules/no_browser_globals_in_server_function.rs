//! `solid/no-browser-globals-in-server-function`: a read of the browser's `document` that runs
//! whenever a server function is called (eslint-plugin-solid's rule of the same name, MIT,
//! narrowed to what the facts prove).
//!
//! **What it reports.** An identifier `document` that no binding declares, read (not written,
//! not the operand of `typeof` or `delete`) directly in the body of a function the
//! server-function pass extracts ([`CheckCx::server_functions`]: the pass's own sites under the
//! host's directive), where the mode facts say it runs in the server build whenever the body
//! runs to it (`CheckCx::reach`, `Run::Runs`). On the server the function's body is registered
//! and called by the runtime; evaluating an unresolvable reference throws
//! `ReferenceError: document is not defined`.
//!
//! **Why only `document`.** The rule claims the read throws, so the name must be absent from
//! every server runtime Solid 2.0.4 publishes a condition for: Node, Bun, Deno (1 and 2) and
//! workerd define no `document`. `window` is defined by Deno 1; `localStorage`, `location`,
//! `alert`, `caches` and `navigator` by some runtime or under a runtime flag (sol-pr21 P1): a
//! read of those may succeed, so none is reported. A server that installs a DOM shim on
//! `globalThis` (jsdom, happy-dom, linkedom) is outside the premise.
//!
//! **What it leaves out** (silence, never a guess):
//! - a read under any condition the mode facts do not fold in the server build: `typeof`
//!   guards, `process.env`, request data, a parameter, a call (`Run::Unknown`, whatever its
//!   reason); a read after an `isServer` (from `@solidjs/web`) exit is `Never`;
//! - a read inside a nested function or class (whether and when it runs is the callee's:
//!   `Calls::runs` is not followed), inside a `try` statement (a `catch` may handle it), or in
//!   the function's parameters (a default runs only without an argument);
//! - a module-level directive (its exports are the server functions; not followed), a
//!   generator (its body runs when iterated), JSX (when the server's markup reads an
//!   expression is the renderer's);
//! - a module that may install the global itself: one that references `global`, `globalThis`
//!   or `require` (unresolved, any form), has a side-effect-only import (`import "x"`), imports
//!   a known DOM installer (jsdom, happy-dom, linkedom, global-jsdom, jsdom-global, domino) or
//!   calls `import()`;
//! - a test runner's module (`Host::test_module`, `Unbuilt::TestRunner`): the runner's
//!   environment (Vitest's `jsdom`) may define `document`;
//! - a module that names `@solidjs/web` where a redirect of Solid's packages may apply
//!   (`CheckCx::solid_host`): the mode facts' `isServer` fold is by specifier;
//! - a module whose server functions the host does not extract (`RenderConfig::server_directive`
//!   unknown or off), and a module above the depth gate.
//!
//! **Not TypeScript's.** Without the DOM library TypeScript already rejects `document`
//! (TS2304/TS2584, "Cannot find name"), and with it a call or `new` of `document` (TS2349,
//! TS2351): the rule reports only through the gate (`report_where_accepted_anywhere`,
//! `Ask::Rejected` on those codes at the token), so only where TypeScript is known to accept the
//! token, or does not check the file at all. With no type layer and a file it may check, nothing.

use oxc_ast::ast::{
    ArrowFunctionExpression, Class, FormalParameters, Function, IdentifierReference,
    ImportExpression, JSXElement, JSXFragment, TryStatement, UnaryExpression, UnaryOperator,
    WithStatement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::Scoping;
use solid_semantic::host::Unbuilt;
use solid_semantic::imports::Declarations;
use solid_semantic::modes::Run;

use crate::{Check, CheckCx};

pub struct NoBrowserGlobalsInServerFunction;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoBrowserGlobalsInServerFunction, crate::Presets::v2(2, 2));

/// The one global the rule reports: absent from every server runtime (module documentation).
const GLOBAL: &str = "document";

/// TypeScript's own diagnostics at the token: Cannot find name (TS2304, TS2552, TS2584), not
/// callable (TS2349), not constructable (TS2351).
const TYPESCRIPT: [u32; 5] = [2304, 2349, 2351, 2552, 2584];

const MESSAGE: &str = "`document` does not exist on the server: this server function's body runs there, and this read throws `ReferenceError: document is not defined` whenever the function is called. Read what you need on the client and pass it in as an argument";

impl Check for NoBrowserGlobalsInServerFunction {
    fn rule(&self) -> &'static str {
        "solid/no-browser-globals-in-server-function"
    }

    fn description(&self) -> &'static str {
        "A read of `document` that runs whenever a server function is called: no server runtime defines it, so it throws (only where TypeScript accepts the token)"
    }

    /// The type layer only for the gate (`Ask::Rejected`).
    fn needs(&self) -> Needs {
        Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // Cheap first: the name's and the directive's text, the host's pass, the depth gate.
        if !cx.source().contains(GLOBAL) {
            return;
        }
        // A test runner's module: the runner's environment may define `document`.
        if matches!(cx.module_build(), Err(Unbuilt::TestRunner)) {
            return;
        }
        // A module that may install the global itself (`Object.assign(global, …)`, a shim's
        // `require`, `import "global-jsdom/register"`): silent. `import()` is read by the walk.
        let unresolved = cx.facts.scoping.root_unresolved_references();
        if ["global", "globalThis", "require"]
            .iter()
            .any(|name| unresolved.contains_key(*name))
            || installs(cx.import_declarations())
        {
            return;
        }
        let Some(Some(directive)) = cx.render_config().server_directive.known() else {
            return;
        };
        if !cx.source().contains(directive.as_str()) || cx.depth().is_err() {
            return;
        }
        // The mode facts fold `isServer` by its specifier: where a redirect of Solid's packages
        // may apply (`CheckCx::solid_host`), a guard on it proves nothing.
        if cx.source().contains("@solidjs/web") && cx.solid_host().unproven.is_some() {
            return;
        }
        let reads = {
            let sites = cx.server_functions(directive);
            if sites.is_empty() {
                return;
            }
            let mut find = Find {
                sites,
                scoping: &cx.facts.scoping,
                site: false,
                blocked: 0,
                reads: Vec::new(),
                dynamic_import: false,
            };
            find.visit_program(&cx.module.program);
            if find.dynamic_import {
                return;
            }
            find.reads
        };
        for span in reads {
            // The mode facts, asked for a candidate only.
            if cx.reach(span).server != Run::Runs {
                continue;
            }
            let diagnostic = cx.diagnostic(span, MESSAGE, Vec::new());
            cx.report_where_accepted_anywhere(&TYPESCRIPT, span, diagnostic);
        }
    }
}

/// Known packages that install DOM globals (`jsdom`, `global-jsdom/register`, happy-dom's
/// registrar, …), by package name.
const INSTALLERS: [&str; 6] = [
    "jsdom",
    "happy-dom",
    "linkedom",
    "global-jsdom",
    "jsdom-global",
    "domino",
];

/// Whether a value import may install a global: a side-effect-only import (`import "x"`), or
/// any import of a known DOM installer (one pass over the declarations).
fn installs(declarations: &Declarations) -> bool {
    declarations.iter().any(|declaration| {
        if declaration.type_only {
            return false;
        }
        if declaration.specifiers == 0 {
            return true;
        }
        let source = &*declaration.source;
        let package = source.split('/').next().unwrap_or_default();
        source.starts_with("@happy-dom/") || INSTALLERS.contains(&package)
    })
}

/// One walk of the module: the unbound `document` reads directly in an extracted function's
/// body, outside nested functions, classes, `try` and `with` statements.
struct Find<'s> {
    /// The pass's sites, sorted.
    sites: &'s [NodeId],
    scoping: &'s Scoping,
    /// Inside an extracted function's body.
    site: bool,
    /// How many nested functions, classes, `try` or `with` statements enclose the walk within
    /// the site.
    blocked: u32,
    reads: Vec<Span>,
    /// The module calls `import()` (it may load a shim).
    dynamic_import: bool,
}

impl Find<'_> {
    fn is_site(&self, node: NodeId) -> bool {
        !self.site && self.sites.binary_search(&node).is_ok()
    }

    /// Walks `walk` as nested (blocked) code when inside a site.
    fn nested(&mut self, walk: impl FnOnce(&mut Self)) {
        if self.site {
            self.blocked += 1;
            walk(self);
            self.blocked -= 1;
        } else {
            walk(self);
        }
    }

    /// Walks a site's body (its parameters are left out: a default runs only without an
    /// argument).
    fn in_site(&mut self, walk: impl FnOnce(&mut Self)) {
        self.site = true;
        walk(self);
        self.site = false;
    }
}

impl<'a> Visit<'a> for Find<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // A generator's body runs when it is iterated, not when it is called.
        if !function.generator && self.is_site(function.node_id()) {
            if let Some(body) = &function.body {
                self.in_site(|find| find.visit_function_body(body));
            }
        } else {
            self.nested(|find| walk::walk_function(find, function, flags));
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if self.is_site(arrow.node_id()) {
            if let Some(body) = arrow.get_function_body() {
                self.in_site(|find| find.visit_function_body(body));
            }
        } else {
            self.nested(|find| walk::walk_arrow_function_expression(find, arrow));
        }
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        self.dynamic_import = true;
        walk::walk_import_expression(self, import);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.nested(|find| walk::walk_class(find, class));
    }

    /// Whether and when the server's markup reads an expression is the renderer's.
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.nested(|find| walk::walk_jsx_element(find, element));
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.nested(|find| walk::walk_jsx_fragment(find, fragment));
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        self.nested(|find| walk::walk_try_statement(find, statement));
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.nested(|find| walk::walk_with_statement(find, statement));
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        self.nested(|find| walk::walk_formal_parameters(find, parameters));
    }

    /// `typeof document` never throws; `delete document` is a strict-mode early error.
    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if matches!(
            unary.operator,
            UnaryOperator::Typeof | UnaryOperator::Delete
        ) {
            self.nested(|find| walk::walk_unary_expression(find, unary));
        } else {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if !self.site || self.blocked > 0 || identifier.name != GLOBAL {
            return;
        }
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        if reference.symbol_id().is_none() && reference.flags().is_read() {
            self.reads.push(identifier.span);
        }
    }
}
