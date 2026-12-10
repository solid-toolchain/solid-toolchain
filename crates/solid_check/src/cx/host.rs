//! What the host says the project builds (`solid_semantic::host`): [`CheckCx::render_config`],
//! read from the analysis options, whether it compiles the module after the checks
//! ([`CheckCx::host_compiles`]), and what it attests of Solid's packages
//! ([`CheckCx::solid_host`]), resolved once per run.

use std::cell::OnceCell;

use solid_kernel::{Diagnostic, Span};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::calls::Host>;

impl crate::Shared {
    /// What a run on these slots read of Solid's packages ([`CheckCx::solid_host`]); `None`
    /// when no rule asked, so no outcome depended on it.
    pub fn asked_solid_host(&self) -> Option<solid_semantic::calls::Host> {
        self.host.get().copied()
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
    pub fn render_config(&self) -> &'c solid_semantic::host::RenderConfig {
        self.options.host.render
    }

    /// Whether the host compiles the module after the checks ([`solid_semantic::host::Host`]'s
    /// `compiles`): the backend then reports its own refusals, and a rule that renames a
    /// compiler verdict is silent (FACTS.md V: one owner per problem).
    pub fn host_compiles(&self) -> bool {
        self.options.host.compiles
    }

    /// Whether the module's JSX is compiled as this compiler compiles it, as far as the rules
    /// read quoted attribute text and folded `<textarea>` values: the host compiles it
    /// ([`CheckCx::host_compiles`]), or attests the native `@solidjs/compiler` at the release
    /// read (`RenderConfig::native_compiler`, `@solidjs/vite-plugin`'s default). Never a test
    /// runner's module (whose runner may compile it otherwise).
    pub fn compiled_as_ours(&self) -> bool {
        self.host_compiles()
            || (self.render_config().native_compiler == solid_semantic::host::Known::Known(true)
                && !self.options.host.test_module)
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
        self.report_where_loaded_at(build, diagnostic, unless_checked, None);
    }

    /// [`CheckCx::report_where_loaded`] for a diagnostic whose node runs when the node at `at`
    /// does (`CheckCx::report_ran_at`): the executes filter asks there.
    pub(crate) fn report_where_loaded_at(
        &mut self,
        build: solid_semantic::host::Build,
        diagnostic: Diagnostic,
        unless_checked: bool,
        at: Option<Span>,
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
            at,
            yes,
            no,
            unknown: Vec::new(),
        });
    }

    /// Reports `diagnostic` by the host's answer to whether every invocation of the exported
    /// component whose node spans `component` is Solid's, owned, and reached from a render
    /// ([`crate::types::Ask::Owned`], three-valued, which the project host answers from its
    /// module graph, never the type layer; review 3 of lane B, B6), and, with `loaded`, only
    /// where the build loads the module ([`crate::types::Ask::Loaded`], a gate, for a
    /// [`Loads::Asked`] build). `strict` (a report `main` does not make): only on a yes; else
    /// `main`'s report, withdrawn only on a no (review 9 of lane B: an answer the host cannot
    /// give is `main`'s). `at` as [`CheckCx::report_ran_at`]'s. Nothing in server-only code.
    pub(crate) fn report_where_owned(
        &mut self,
        component: Span,
        diagnostic: Diagnostic,
        loaded: Option<solid_semantic::host::Build>,
        at: Option<Span>,
        strict: bool,
    ) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        let mut questions = vec![crate::types::Question::owned(component)];
        questions.extend(loaded.map(crate::types::Question::loaded));
        let unknown = if strict {
            Vec::new()
        } else {
            vec![diagnostic.clone()]
        };
        self.push(crate::Case::Asked {
            questions,
            at,
            yes: vec![diagnostic],
            no: Vec::new(),
            unknown,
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
            at: None,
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
