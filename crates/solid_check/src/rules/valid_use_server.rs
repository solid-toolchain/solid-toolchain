//! `solid/valid-use-server`: a server directive the server-function pass ignores or rejects
//! (eslint-plugin-solid 0.20.1's rule of the same name, MIT), narrowed to what the pass's own
//! facts decide. Report only, never a fix: moving or rewriting a directive moves code between
//! the client and the server (sol-pr13).
//!
//! - **A module-level directive file's export that is never a function.** The pass registers
//!   every export of such a file as a server function (`registerServerReference`, which throws
//!   on a non-function when the server build loads the module). The pass's own trace of each
//!   export to its value (`solid_semantic::server::ExportedBinding::not_a_function`: a literal,
//!   a template, an array or object literal, a unary, binary or update expression). Nothing
//!   where the pass rejects the file (its error is the compile's).
//! - **A directive on a method, getter or setter.** The pass's own error (`solid/server-function`,
//!   its capture check's `CaptureError::Method`, read from [`CheckCx::server_captures`] with its
//!   message): renamed here only in a check-only host (FACTS.md V, one owner per problem;
//!   [`CheckCx::host_compiles`]). A compile leaves it to the pass: where the pass runs (the Vite
//!   plugin), it rejects the module before the JSX compile sees it, and a compile host attests
//!   nothing about whether it runs (a bare `transform` defaults `serverDirective` without running
//!   `transformDirectives`, where the directive does nothing; #89 follow-up).
//! - **The directive's exact text where no directive can be.** A string statement of a module or
//!   function body past its directive prologue, or of a nested block (an `if`'s, a loop's, a
//!   bare block's, a static block's, a `switch` case's: no prologue at all; or the whole body of
//!   an `if`, a loop, a label or a `with`: `if (x) "use server";`), the configured
//!   directive's literal text, not parenthesized ([`CheckCx::misplaced_directives`]): the
//!   parser does not read it as a directive, so the pass ignores it (eslint-plugin-solid's
//!   invalid #1, proven with the official `transformDirectives`: nothing extracted, the body
//!   stays in the client bundle). Nothing in server-only code (it changes nothing there).
//!   A template, a parenthesized string, an escape or a near miss is not reported (writing one
//!   is a way to keep the text inert; intent is not a fact).
//!
//! - **A server-function helper imported from `@solidjs/web`** (eslint-plugin-solid's invalid
//!   #10): `GET`, `createServerReference`, ... live in `@solidjs/web/server-functions`
//!   ([`SERVER_FUNCTIONS`], the names both its client and server entries export in 2.0.4); an
//!   import of one from `@solidjs/web` fails to link (Vite: "No matching export", Node: a
//!   `SyntaxError`). The runtime link fact decides it ([`Ask::MissingExport`], the project
//!   host's resolver over every installed copy and condition, as `solid/imports` asks), where
//!   the module keeps a running use of the binding ([`CheckCx::import_use`]), TypeScript does
//!   not check the file (it reports TS2305 there) and no alias touches Solid's specifiers. A
//!   value re-export (`export { GET } from "@solidjs/web"`) is the same link, used or not (a
//!   re-export is never elided). Not gated on the directive: the import fails wherever it is
//!   written. A call through a namespace import (`web.createServerReference()`, not optional)
//!   is the same missing export read from the namespace: `undefined`, no function to call
//!   (review lane-a F6), where the call is not dead in both builds. The message says what Solid
//!   2 lacks, not when a throw comes (an argument may throw first: review 6 B10).
//!
//!   The link fact needs the workspace's boundary (a repository, `.git`): with none, which
//!   installed copies a build may load (a bundler's `root` or `dedupe` reaches any of the
//!   workspace's `node_modules`) and whether a TypeScript program emits the file (as CommonJS,
//!   where the missing name is `undefined` and nothing fails to link) are not known, and the
//!   host's notice says so. The other reports read the module alone and need no repository.
//!
//! **The host's directive** (`serverDirective`): nothing where the host runs no server-function
//! pass on the module, or does not say, as `solid/no-invalid-server-capture`.
//!
//! **Not TypeScript's.** TypeScript accepts every reported form.

use solid_semantic::Needs;
use solid_semantic::imports::Import;
use solid_semantic::server::{CaptureError, method_message};

use crate::types::{Ask, Question, TypeScope};
use crate::{Check, CheckCx};

/// The names `@solidjs/web/server-functions` exports under both its client and server entries
/// in Solid 2.0.4 (`server-functions/dist/client.js`, `server.js`), sorted.
const SERVER_FUNCTIONS: [&str; 31] = [
    "ChunkReader",
    "ERROR_HEADER",
    "FLASH_COOKIE",
    "GET",
    "REDIRECT_HEADER",
    "SERVER_FUNCTION_INVOKE",
    "SINGLE_FLIGHT_HEADER",
    "UNKNOWN_HEADER",
    "broadcast",
    "clearFlashCookie",
    "createChunk",
    "createEventChunk",
    "createServerReference",
    "decodeErrorHeaderValue",
    "decodeRedirectHeaderValue",
    "decodeResponse",
    "decodeResponsePayload",
    "encodeErrorHeaderValue",
    "frameAddress",
    "getServerFunctionInvocation",
    "getServerFunctionMetadata",
    "hasFlashCookie",
    "invoke",
    "isServerFunction",
    "live",
    "parseServerFunctionActionUrl",
    "registerServerReference",
    "serverFunctionActionUrl",
    "serverFunctionUrl",
    "subscribeFlightData",
    "withMeta",
];

/// A server-function helper imported from `@solidjs/web` (see the module documentation).
fn helpers_from_web(cx: &mut CheckCx<'_, '_>) {
    let reexported = reexports_from_web(cx);
    let called = namespace_calls(cx);
    let candidate = !reexported.is_empty()
        || !called.is_empty()
        || cx.imports().iter().any(|(_, import)| {
            &*import.source == "@solidjs/web"
                && SERVER_FUNCTIONS.contains(&import.imported.as_str())
        });
    if !candidate {
        return;
    }
    if cx
        .file_type_scope()
        .is_some_and(|scope| scope != TypeScope::Unchecked)
    {
        return;
    }
    let declarations = cx.import_declarations();
    let shared: &CheckCx<'_, '_> = cx;
    let found: Vec<(solid_kernel::Span, solid_kernel::Span, String, Import)> = declarations
        .iter()
        .filter(|declaration| !declaration.type_only && &*declaration.source == "@solidjs/web")
        .flat_map(|declaration| {
            declarations
                .named(declaration)
                .iter()
                .filter(|named| {
                    SERVER_FUNCTIONS.contains(&&*named.imported)
                        && !named.type_only
                        && !named.span.is_empty()
                        && named
                            .local
                            .is_some_and(|local| shared.import_use(local).is_ok())
                })
                .map(move |named| {
                    (
                        named.span,
                        named.token,
                        named.imported.to_string(),
                        Import {
                            source: declaration.source.clone(),
                            imported: named.imported.to_string(),
                            kind: declaration.kind,
                        },
                    )
                })
        })
        .chain(reexported)
        .collect();
    if (found.is_empty() && called.is_empty())
        || cx.type_scope() != TypeScope::Unchecked
        || cx.solid_host().aliased_away()
    {
        return;
    }
    for (token, name) in called {
        let import = Import {
            source: "@solidjs/web".into(),
            imported: name.clone(),
            kind: solid_semantic::imports::ImportKind::Value,
        };
        let message = format!(
            "`{name}` is not exported by \"@solidjs/web\": it is a server-function helper of \"@solidjs/web/server-functions\", so this member of the namespace is `undefined`, no function to call. Import it from \"@solidjs/web/server-functions\"."
        );
        let diagnostic = cx.diagnostic(token, message, Vec::new());
        cx.imported_token_in_server_code(token, &import);
        cx.ask_in_server_code(
            vec![Question::new(Ask::MissingExport, token)],
            Some(diagnostic),
            None,
            None,
        );
    }
    for (span, token, name, import) in found {
        let message = format!(
            "`{name}` is not exported by \"@solidjs/web\": it is a server-function helper of \"@solidjs/web/server-functions\", so this import fails to link (the build stops, Node throws a `SyntaxError`). Import it from \"@solidjs/web/server-functions\"."
        );
        let diagnostic = cx.diagnostic(span, message, Vec::new());
        cx.imported_token_in_server_code(token, &import);
        // The link fails in every build, server code's included.
        cx.ask_in_server_code(
            vec![Question::new(Ask::MissingExport, token)],
            Some(diagnostic),
            None,
            None,
        );
    }
}

/// Every call `web.name(...)` (not optional, nor `web?.name`) of a [`SERVER_FUNCTIONS`]
/// helper through a namespace import of `@solidjs/web` (`import * as web`), in code that runs in
/// some build (`CheckCx::dead`): the namespace has no such member, so the callee is
/// `undefined`, no function to call (review lane-a F6; esbuild and Vite replace the member with
/// `void 0`). The member's name and its span.
fn namespace_calls(cx: &CheckCx<'_, '_>) -> Vec<(solid_kernel::Span, String)> {
    use oxc_ast::ast::{CallExpression, Expression, NewExpression, TaggedTemplateExpression};
    use oxc_ast_visit::{Visit, walk};
    let namespaces: Vec<oxc_syntax::symbol::SymbolId> = cx
        .imports()
        .iter()
        .filter(|(_, import)| &*import.source == "@solidjs/web" && import.is_namespace())
        .map(|(symbol, _)| symbol)
        .collect();
    if namespaces.is_empty() {
        return Vec::new();
    }
    struct Calls<'c, 'x, 'y> {
        cx: &'c CheckCx<'x, 'y>,
        namespaces: &'c [oxc_syntax::symbol::SymbolId],
        found: Vec<(solid_kernel::Span, String)>,
    }
    impl Calls<'_, '_, '_> {
        fn callee(&mut self, callee: &Expression<'_>) {
            let Expression::StaticMemberExpression(member) = callee.without_parentheses() else {
                return;
            };
            if member.optional {
                return;
            }
            let Expression::Identifier(object) = &member.object else {
                return;
            };
            let scoping = &self.cx.facts.scoping;
            let Some(symbol) = object
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
            else {
                return;
            };
            let name = member.property.name.as_str();
            if !self.namespaces.contains(&symbol) || !SERVER_FUNCTIONS.contains(&name) {
                return;
            }
            let span = member.property.span;
            if !self.cx.new_call_may_run(span) {
                return;
            }
            self.found.push((span, name.to_owned()));
        }
    }
    impl<'a> Visit<'a> for Calls<'_, '_, '_> {
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if !call.optional {
                self.callee(&call.callee);
            }
            walk::walk_call_expression(self, call);
        }
        fn visit_new_expression(&mut self, call: &NewExpression<'a>) {
            self.callee(&call.callee);
            walk::walk_new_expression(self, call);
        }
        fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
            self.callee(&tagged.tag);
            walk::walk_tagged_template_expression(self, tagged);
        }
    }
    let mut calls = Calls {
        cx,
        namespaces: &namespaces,
        found: Vec::new(),
    };
    calls.visit_program(&cx.module.program);
    calls.found
}

/// Every `export { name } from "@solidjs/web"` (a value re-export, not `export type` nor
/// `{ type name }`) naming a [`SERVER_FUNCTIONS`] helper: the link needs the export as an
/// import does, used or not (a re-export is never elided).
fn reexports_from_web(
    cx: &CheckCx<'_, '_>,
) -> Vec<(solid_kernel::Span, solid_kernel::Span, String, Import)> {
    use oxc_ast::ast::{ModuleExportName, Statement};
    use oxc_span::GetSpan;
    if !cx.source().contains("@solidjs/web") {
        return Vec::new();
    }
    let mut found = Vec::new();
    for statement in &cx.module.program.body {
        let Statement::ExportFromDeclaration(export) = statement else {
            continue;
        };
        let source = &export.source;
        if export.export_kind.is_type() || source.value.as_str() != Some("@solidjs/web") {
            continue;
        }
        for specifier in &export.specifiers {
            let token = specifier.local.span();
            let name: &str = match &specifier.local {
                ModuleExportName::IdentifierName(name) => &name.name,
                ModuleExportName::IdentifierReference(name) => &name.name,
                ModuleExportName::StringLiteral(name) => {
                    let Some(name) = name.value.as_str() else {
                        continue;
                    };
                    name
                }
            };
            if specifier.export_kind.is_type() || !SERVER_FUNCTIONS.contains(&name) {
                continue;
            }
            found.push((
                specifier.span,
                token,
                name.to_string(),
                Import {
                    source: "@solidjs/web".into(),
                    imported: name.to_string(),
                    kind: solid_semantic::imports::ImportKind::Value,
                },
            ));
        }
    }
    found
}

pub struct ValidUseServer;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&ValidUseServer, crate::Presets::v2(2, 2));

impl Check for ValidUseServer {
    fn rule(&self) -> &'static str {
        "solid/valid-use-server"
    }

    fn description(&self) -> &'static str {
        "A server directive the server-function pass ignores (placed after another statement, or in a nested block) or rejects (on a method), a module-level directive file exporting a value that is never a function, or a server-function helper imported from `@solidjs/web`"
    }

    fn needs(&self) -> Needs {
        // The project host settles the import's question from its resolver's runtime link
        // fact (`Ask::MissingExport`); the coverage decides where TypeScript reports it.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn coverage_partial(&self) -> bool {
        // Only the imported helpers rest on the coverage; the directive's reports read the
        // syntax and the server pass (review 7 B3: base reports them under any pragma).
        true
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !cx.coverage_ambiguous() {
            helpers_from_web(cx);
        }
        // The host's server-function pass (`RenderConfig::server_directive`): nothing when it
        // runs none on the module, or when the host does not say.
        if !matches!(cx.render_config().server_directive.known(), Some(Some(_))) {
            return;
        }
        let directive = cx.options.server.directive;
        // Every report holds the directive's text.
        if !cx.source().contains(directive) {
            return;
        }
        if let Some(server) = cx.server_module() {
            // The pass rejects the file: its error is the compile's, nothing registers.
            if server.error.is_some() {
                return;
            }
            let exports = server.module.iter().flat_map(|module| &module.bindings);
            for span in exports.filter_map(|binding| binding.not_a_function) {
                cx.report_in_server_code(
                    span,
                    format!(
                        "Every export of a module-level \"{directive}\" file is registered as a server function, and this value is never a function: Solid's `registerServerReference` throws on it when the server build loads the module. Move it to another module."
                    ),
                );
            }
            // The whole module is server code: no other directive in it does anything.
            return;
        }
        if !cx.host_compiles() {
            // The pass's validator (`CheckCx::server_captures`): empty on a `.tsrx` module, whose
            // pass runs on the compiled output (#169).
            for capture in cx.server_captures() {
                if let CaptureError::Method { name, span } = capture {
                    // The pass's text, as a sentence.
                    let message = method_message(name, directive);
                    let message = format!("A{}", &message[1..]);
                    cx.report_in_server_code(*span, message);
                }
            }
        }
        // Too deep to walk: nothing (unknown).
        let Ok(misplaced) = cx.misplaced_directives() else {
            return;
        };
        for &span in misplaced {
            cx.report(
                span,
                format!(
                    "This \"{directive}\" is not a directive: a directive must come before every other statement of its function or module body (only comments and other directives may precede it; a nested block holds none), so the server-function pass ignores this string."
                ),
                Vec::new(),
            );
        }
    }
}
