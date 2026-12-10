//! The module's imports (`solid_semantic::imports`): [`CheckCx::imports`], the value imports by
//! local symbol, and [`CheckCx::import_declarations`], the declarations themselves in source
//! order. Each computed once per run on first use.

use std::cell::OnceCell;

use solid_semantic::imports::Declarations;
use solid_syntax::Module;

use crate::{CheckCx, Imports, Shared};

#[derive(Default)]
pub(crate) struct Cells {
    imports: OnceCell<Imports>,
    declarations: OnceCell<Declarations>,
}

impl Shared {
    /// The imports of `module` (the module these facts are of), by local symbol
    /// (`solid_semantic::imports`), computed on first use: the slot [`CheckCx::imports`] reads.
    pub fn imports(&self, module: &Module<'_>) -> &Imports {
        self.imports
            .imports
            .get_or_init(|| Imports::find(&module.program))
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The module's imports, by local symbol (`solid_semantic::imports`).
    pub fn imports(&self) -> &Imports {
        self.shared.imports(self.module)
    }

    /// The module's import declarations in source order, with their named specifiers and the
    /// first declaration of each module (`solid_semantic::imports::Declarations`).
    pub fn import_declarations(&self) -> &'c Declarations {
        self.shared
            .imports
            .declarations
            .get_or_init(|| Declarations::find(&self.module.program))
    }

    /// Whether the module imports one of Solid's props helpers (`merge`/`mergeProps`, `omit`,
    /// `splitProps`): when it does not, the props are the parameter alone.
    pub(crate) fn imports_props_helpers(&self) -> bool {
        self.imports()
            .imports_solid(&["merge", "mergeProps", "omit", "splitProps"])
    }
}

impl CheckCx<'_, '_> {
    /// Whether the module's own code may reach one of Solid 2.0.4's runtime hooks that breaks
    /// `premise` (`solid_semantic::instrumentation`, "Premises"): a Solid export not known inert
    /// (`OBSERVE` but as `OBSERVE.records.subscribe(…)` and the queries; `setReadWatch` breaks
    /// only the reads), a subpath, a whole re-export, a namespace used dynamically, `import()`,
    /// `require`, Solid's global record; or one of the hooks by name from a module that is not
    /// one of Solid's (a facade: [`CheckCx::reaches_solid`]).
    ///
    /// A facade is matched only where no host read it (review 7 of lane B, FN-2): a host that
    /// attests the premise (`RenderConfig::uninstrumented`, `Known(true)`) read every module of
    /// the program, a facade re-exporting a hook included (which would have refuted it), so a
    /// project module's export merely *named* like a hook (`export const DEV =
    /// import.meta.env.DEV`) is none. Elsewhere only an import the host's summaries prove is
    /// Solid's hook re-exported (`Exported::Solid`) is one.
    pub(crate) fn reaches_instrumentation(
        &self,
        premise: solid_semantic::instrumentation::Premise,
    ) -> bool {
        use solid_semantic::host::Known;
        use solid_semantic::instrumentation::{HOOKS, hook_premises, reached};
        if reached(&self.module.program, &self.facts.scoping, self.source()).breaks(premise) {
            return true;
        }
        if *self.render_config().uninstrumented.get(premise) == Known::Known(true) {
            return false;
        }
        let hooks: Vec<&str> = HOOKS
            .iter()
            .copied()
            .filter(|hook| hook_premises(hook).breaks(premise))
            .collect();
        self.reaches_names(&hooks, true)
    }

    /// Whether `premise` is certainly broken by a hook installed in the program (review 10 of
    /// lane B, B5): by a positive installation shape in the module's own code
    /// (`solid_semantic::instrumentation::installed`), or one a host found in another module
    /// (`Uninstrumented::installs`). A hook that only may be reached (an escape, a facade, a
    /// load of Solid's module) is not: it withdraws no report `main` makes.
    ///
    /// Review 11 of lane B, B6 and B8: the module's own install counts only where it runs
    /// before every other code of the module and changes the outcome
    /// (`solid_semantic::instrumentation::installed`), and none where the host refuses the
    /// program ([`CheckCx::opaque_program`]).
    pub(crate) fn installs_instrumentation(
        &self,
        premise: solid_semantic::instrumentation::Premise,
    ) -> bool {
        !self.opaque_program()
            && (solid_semantic::instrumentation::installed(
                &self.module.program,
                &self.facts.scoping,
            )
            .breaks(premise)
                || self.render_config().uninstrumented.installs(premise))
    }

    /// Review 11 of lane B, B7 and B8: the host refuses the program as read (a Babel
    /// configuration, a page loading code the host did not read: `Uninstrumented::opaque`):
    /// a rule adds no candidate and withdraws no report there (`main`'s answer).
    pub(crate) fn opaque_program(&self) -> bool {
        self.render_config().uninstrumented.opaque
    }

    /// Whether `premise` holds of the other modules of the program: no host found one that
    /// reaches a Solid runtime hook breaking it (`RenderConfig::uninstrumented`; an ordinary
    /// program installs none unless a host reads one that does: the owner's ruling of
    /// 2026-12-10).
    pub(crate) fn uninstrumented(&self, premise: solid_semantic::instrumentation::Premise) -> bool {
        self.render_config().uninstrumented.proven(premise)
    }

    /// Whether the module may reach one of Solid's exports `names` (a hook its code may install:
    /// `setReadWatch`, `OBSERVE`'s diagnostics channel), by its own code (review B2, B3):
    /// - an import of one of `names` by that name, from any module (Solid's own, or a facade
    ///   that re-exports it, by name or through `export *`; the imported name is the decoded
    ///   one, so `setReadWatch` is `setReadWatch`);
    /// - an import the host's summaries prove is one of them re-exported under another name
    ///   (`export { setReadWatch as watch } from "solid-js"`: `Exported::Solid`), a namespace
    ///   import's static member too (`F.watch`);
    /// - a namespace import used other than through static members, or a global `require`
    ///   (it may load anything; a dynamic `import()` is the caller's to add: `completes` and the
    ///   templates record it).
    ///
    /// Another module's own code installing a hook is the premise (`solid_semantic::writes`'
    /// residuals): unseen code behaves normally.
    pub(crate) fn reaches_solid(&self, names: &[&str]) -> bool {
        self.reaches_names(names, false)
    }

    /// [`CheckCx::reaches_solid`]; with `facades_only`, imports of Solid's own modules left out
    /// (`solid_semantic::instrumentation::reached` reads them, by their uses) and another
    /// module's import matched only where the host's summaries prove it Solid's export
    /// (`Exported::Solid`), not by its name.
    fn reaches_names(&self, names: &[&str], facades_only: bool) -> bool {
        use solid_semantic::values::Exported;
        let scoping = &self.facts.scoping;
        if scoping.root_unresolved_references().contains_key("require") {
            return true;
        }
        let host = &self.options.host;
        let named = |source: &str, name: &str| {
            (!facades_only && names.contains(&name))
                || matches!(host.imported(source, name),
                    Some(Exported::Solid(solid)) if names.contains(&solid.as_str()))
        };
        let mut namespaces = rustc_hash::FxHashMap::default();
        for (symbol, import) in self.imports().iter() {
            if facades_only && solid_semantic::instrumentation::solid_module(&import.source) {
                continue;
            }
            if import.is_namespace() {
                namespaces.insert(symbol, import);
            } else if named(&import.source, &import.imported) {
                return true;
            }
        }
        if namespaces.is_empty() {
            return false;
        }
        let mut walk = NamespaceUses {
            scoping,
            namespaces: &namespaces,
            members: Vec::new(),
            static_uses: rustc_hash::FxHashSet::default(),
        };
        oxc_ast_visit::Visit::visit_program(&mut walk, &self.module.program);
        let NamespaceUses {
            members,
            static_uses,
            ..
        } = walk;
        namespaces.keys().any(|&symbol| {
            scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .any(|reference| !static_uses.contains(reference))
        }) || members
            .iter()
            .any(|(symbol, name)| named(&namespaces[symbol].source, name))
    }
}

/// The static members of namespace imports ([`CheckCx::reaches_solid`]): each read `ns.name`
/// (or `ns["name"]`), and the references so read.
struct NamespaceUses<'n> {
    scoping: &'n oxc_semantic::Scoping,
    namespaces: &'n rustc_hash::FxHashMap<oxc_syntax::symbol::SymbolId, &'n solid_semantic::Import>,
    members: Vec<(oxc_syntax::symbol::SymbolId, String)>,
    static_uses: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
}

impl<'a> oxc_ast_visit::Visit<'a> for NamespaceUses<'_> {
    fn visit_member_expression(&mut self, member: &oxc_ast::ast::MemberExpression<'a>) {
        if let oxc_ast::ast::Expression::Identifier(object) = member.object()
            && let Some(reference) = object.reference_id.get()
            && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
            && self.namespaces.contains_key(&symbol)
            && let Some(name) = member.static_property_name().and_then(|name| name.as_str())
        {
            self.static_uses.insert(reference);
            self.members.push((symbol, name.to_owned()));
        }
        oxc_ast_visit::walk::walk_member_expression(self, member);
    }
}
