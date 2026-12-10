//! What the host says the project builds (`solid_semantic::host`): [`CheckCx::render_config`],
//! read from the analysis options, whether it compiles the module after the checks
//! ([`CheckCx::host_compiles`]), and what it attests of Solid's packages
//! ([`CheckCx::solid_host`]), resolved once per run.

use std::cell::OnceCell;

use solid_kernel::{Diagnostic, Span};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::calls::Host>;

/// Whether another JSX runtime compiles `module` (review lane-a F1): the host says so of its
/// package (`Host::jsx_elsewhere`: the manifests name React's or Preact's runtime and none of
/// Solid's), and the module does not prove otherwise:
///
/// - a `@jsxImportSource @solidjs/web` pragma, and no other `@jsx…` pragma: Solid 2.0.4's
///   `@solidjs/web/jsx-runtime` entry (`dist/web.js`) exports no `jsx`, `jsxs` or `Fragment`,
///   so a toolchain that reads the pragma (React's, esbuild's) fails to link the module, and
///   only Solid's transform, which ignores it, builds it;
/// - no JSX at all, and an import or re-export of a Solid package (`solid-js`, `@solidjs/…`):
///   no other runtime compiles anything there, and what it imports is Solid's.
///
/// A module with JSX and neither stays another runtime's: React compiles it as a React
/// component, one that may well use `solid-js` as a state library (where `aria-expanded={false}`
/// prints `"false"`), so no Solid premise of its JSX holds.
///
/// **Base floor** (review 6 B7): a manifest is no proof of the compiler. This fact only ever
/// withholds a report base (main) does not make, and the pragma attestation
/// (`RenderConfig::pragma_ignored`) base did not have; it never drops a rule or base's
/// report. A host that compiles the module itself with Solid's transform (`Host::compiles`:
/// the native compile) outranks a manifest: never elsewhere there.
pub fn jsx_elsewhere(module: &solid_syntax::Module<'_>, host: bool) -> bool {
    use oxc_ast::ast::Statement;
    use oxc_ast_visit::Visit;
    if !host {
        return false;
    }
    let source = module.source();
    let comments = &module.program.comments;
    let pragma = !solid_syntax::comments::other_jsx_runtime(comments, source)
        && comments.iter().any(|comment| {
            source
                .get(comment.span.start as usize..comment.span.end as usize)
                .is_some_and(|text| {
                    solid_syntax::comments::jsx_import_source(solid_syntax::comments::body(
                        text,
                        comment.is_line(),
                    )) == Some(solid_syntax::comments::SOLID_JSX_IMPORT_SOURCE)
                })
        });
    if pragma {
        return false;
    }
    let solid = |specifier: &str| {
        specifier == "solid-js"
            || specifier.starts_with("solid-js/")
            || specifier.starts_with("@solidjs/")
    };
    let imports_solid = module.program.body.iter().any(|statement| match statement {
        Statement::ImportDeclaration(import) => {
            !import.import_kind.is_type() && import.source.value.as_str().is_some_and(solid)
        }
        Statement::ExportFromDeclaration(export) => {
            !export.export_kind.is_type() && export.source.value.as_str().is_some_and(solid)
        }
        Statement::ExportAllDeclaration(export) => {
            !export.export_kind.is_type() && export.source.value.as_str().is_some_and(solid)
        }
        _ => false,
    });
    if !imports_solid {
        return true;
    }
    #[derive(Default)]
    struct Jsx(bool);
    impl<'a> Visit<'a> for Jsx {
        fn visit_jsx_element(&mut self, _: &oxc_ast::ast::JSXElement<'a>) {
            self.0 = true;
        }
        fn visit_jsx_fragment(&mut self, _: &oxc_ast::ast::JSXFragment<'a>) {
            self.0 = true;
        }
    }
    let mut jsx = Jsx::default();
    jsx.visit_program(&module.program);
    jsx.0
}

impl crate::Shared {
    /// What a run on these slots read of Solid's packages ([`CheckCx::solid_host`]); `None`
    /// when no rule asked, so no outcome depended on it.
    pub fn asked_solid_host(&self) -> Option<solid_semantic::calls::Host> {
        self.host.get().copied()
    }

    /// [`jsx_elsewhere`] of `module` under `options`, computed once per run.
    pub fn jsx_elsewhere(
        &self,
        module: &solid_syntax::Module<'_>,
        options: &solid_semantic::AnalysisOptions<'_>,
    ) -> bool {
        *self.jsx_elsewhere.get_or_init(|| {
            jsx_elsewhere(module, options.host.jsx_elsewhere && !options.host.compiles)
        })
    }

    /// The module's `const` objects a spread may read keys from
    /// ([`crate::writers::ConstObjects::of`]), found once per run.
    pub fn const_objects(
        &self,
        module: &solid_syntax::Module<'_>,
        scoping: &oxc_semantic::Scoping,
    ) -> &crate::writers::ConstObjects {
        self.const_objects
            .get_or_init(|| crate::writers::ConstObjects::of(&module.program, scoping))
    }

    /// [`Self::jsx_elsewhere`] as the run read it, else what the host says.
    pub(crate) fn jsx_elsewhere_read(&self, options: &solid_semantic::AnalysisOptions<'_>) -> bool {
        self.jsx_elsewhere
            .get()
            .copied()
            .unwrap_or(options.host.jsx_elsewhere && !options.host.compiles)
    }

    /// The rules that read, on these slots, a fact resting on Solid's identity
    /// ([`CheckCx::reads_identity`]), in the order they first did.
    pub fn identity_rules(&self) -> Vec<&'static str> {
        self.identity_rules.borrow().clone()
    }
}

impl CheckCx<'_, '_> {
    /// Records that the running rule reads a fact resting on Solid's identity: the host
    /// ([`CheckCx::solid_host`]) or a fact built on it (the call graph and every fact built on
    /// that: re-runs, writes, escapes, snapshots, placements, stores, timing). Each of those
    /// accessors calls it, also when the fact was built by another rule first, so a rule's
    /// outcome can depend on the identity only if it is recorded
    /// (`crate::identity_rules`).
    pub(crate) fn reads_identity(&self) {
        let mut rules = self.shared.identity_rules.borrow_mut();
        if !rules.contains(&self.rule) {
            rules.push(self.rule);
        }
    }
}

impl<'c> CheckCx<'c, '_> {
    /// What the host says the project builds ([`solid_semantic::host::RenderConfig`]): a rule
    /// whose premise is a field reports only when the field is known.
    /// Whether another JSX runtime compiles the module ([`jsx_elsewhere`]): a check whose
    /// premise is partly the module's JSX withholds a report base (main) never made there.
    pub fn jsx_elsewhere(&self) -> bool {
        self.shared.jsx_elsewhere(self.module, self.options)
    }

    pub fn render_config(&self) -> &'c solid_semantic::host::RenderConfig {
        self.options.host.render
    }

    /// Whether the host compiles the module after the checks ([`solid_semantic::host::Host`]'s
    /// `compiles`): the backend then reports its own refusals, and a rule that renames a
    /// compiler verdict is silent (FACTS.md V: one owner per problem).
    pub fn host_compiles(&self) -> bool {
        self.options.host.compiles
    }

    /// What the host attests of Solid's packages ([`solid_semantic::calls::Host::of_bundler`]):
    /// Solid 2.0.4 by premise, with every redirect the host knows applied, each read once per
    /// run: the bundler's aliases it forwarded (a string alias that touches a Solid specifier,
    /// a regular expression that may match one, or an entry the host cannot describe), and
    /// what its own resolver says of the module's Solid specifiers
    /// ([`solid_semantic::host::Host::redirects`]: a `tsconfig.json` `paths` pattern, a
    /// workspace package of that name, ...). Any of them leaves no Solid identity proven, with
    /// the reason in `Host::unproven`. The one view of the host: [`CheckCx::calls`] is built
    /// with it, so a rule that asks the call graph for an identity has asked this.
    pub fn solid_host(&self) -> solid_semantic::calls::Host {
        self.reads_identity();
        *self.shared.host.get_or_init(|| {
            solid_semantic::calls::Host::of_bundler(
                self.render_config().aliases.known().map(Vec::as_slice),
            )
            .resolved(self.options.host.redirects())
            // A React package's module: no pragma attested ignored (its `@jsx…` pragma stays
            // base's reason, review 6 B7).
            .pragma_ignored(
                self.render_config().pragma_ignored == solid_semantic::host::Known::Known(true)
                    && !self.shared.jsx_elsewhere(self.module, self.options),
            )
        })
    }

    /// The build that runs this module, which picks the entry of Solid's packages its imports
    /// load ([`solid_semantic::host::RenderConfig::module_build`]): a compile's own (`dom` is
    /// the client build, `ssr` the server build), or a project's with no server render (its
    /// resolver's platform and conditions decide); otherwise unknown, with the reason (a test
    /// runner's module among them). Read from the host's configuration, once per document
    /// like every field of it.
    pub fn module_build(
        &self,
    ) -> Result<solid_semantic::host::Build, solid_semantic::host::Unbuilt> {
        self.options.host.module_build()
    }

    /// Whether the build named loads this module, as far as the host can tell
    /// ([`Loads`]): proven by the host's own build ([`CheckCx::module_build`], a compile's or
    /// a project's with no server render), left to the host's module graph where its build is
    /// unknown only for want of that graph ([`solid_semantic::host::Host::asks_loaded`]: the
    /// rule then reports gated on [`crate::types::Ask::Loaded`], through
    /// [`CheckCx::report_where_loaded`]), or not proven. A project that says it has no server
    /// render (`render.serverRender: false`) is never asked about the server build. Read from
    /// the host's options: no computation.
    pub fn loads(&self, build: solid_semantic::host::Build) -> Loads {
        match self.module_build() {
            Ok(known) if known == build => Loads::Proven,
            Ok(_) => Loads::Unproven,
            Err(_)
                if self.options.host.asks_loaded()
                    && !(build == solid_semantic::host::Build::Server
                        && self.render_config().server_render
                            == solid_semantic::host::Known::Known(false)) =>
            {
                Loads::Asked
            }
            Err(_) => Loads::Unproven,
        }
    }

    /// Reports `diagnostic` only where the host proves that `build` loads the module
    /// ([`crate::types::Ask::Loaded`], a gate the project host answers from its module graph,
    /// never the type layer), and, with `unless_checked`, only where TypeScript does not check
    /// the file either ([`CheckCx::report_unless_checked`]'s condition: the type layer's
    /// [`crate::types::Ask::Checked`] no, or the file proven unchecked). For a [`Loads::Asked`]
    /// build. Nothing in server-only code.
    pub fn report_where_loaded(
        &mut self,
        build: solid_semantic::host::Build,
        diagnostic: Diagnostic,
        unless_checked: bool,
    ) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        let loaded = crate::types::Question::loaded(build);
        let (questions, yes, no) = if !unless_checked {
            (vec![loaded], vec![diagnostic], Vec::new())
        } else {
            match self.type_scope() {
                crate::types::TypeScope::Unchecked => (vec![loaded], vec![diagnostic], Vec::new()),
                crate::types::TypeScope::Checked => return,
                crate::types::TypeScope::Unknown => match self.checked_question() {
                    // Reported when the gate answers yes and TypeScript does not check the
                    // file (the outcome of the other question is no).
                    Some(checked) => (vec![loaded, checked], Vec::new(), vec![diagnostic]),
                    None => return,
                },
            }
        };
        self.push(crate::Case::Asked {
            questions,
            yes,
            no,
            unknown: Vec::new(),
        });
    }

    /// Reports `diagnostic` only where the host proves that a server build renders, per
    /// request, the exported function whose node spans `function`
    /// ([`crate::types::Ask::Rendered`], a gate the project host answers from its module graph,
    /// never the type layer). For a [`Loads::Asked`] server build. Nothing in server-only code.
    pub fn report_where_rendered(&mut self, function: Span, diagnostic: Diagnostic) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        self.push(crate::Case::Asked {
            questions: vec![crate::types::Question::rendered(function)],
            yes: vec![diagnostic],
            no: Vec::new(),
            unknown: Vec::new(),
        });
    }
}

/// Whether a build loads the module ([`CheckCx::loads`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loads {
    /// The host's own build is this one.
    Proven,
    /// The host proves it after the checks, from its module graph: report through
    /// [`CheckCx::report_where_loaded`].
    Asked,
    /// Not proven: silent.
    Unproven,
}
