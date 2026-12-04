//! What the host says the project builds (`solid_semantic::host`): [`CheckCx::render_config`],
//! read from the analysis options, whether it compiles the module after the checks
//! ([`CheckCx::host_compiles`]), and what it attests of Solid's packages
//! ([`CheckCx::solid_host`]), resolved once per run.

use std::cell::OnceCell;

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
}
