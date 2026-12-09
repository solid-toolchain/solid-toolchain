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
    /// Whether the module's own code may reach one of Solid 2.0.4's runtime hooks
    /// (`solid_semantic::instrumentation`): a Solid export not known inert, a subpath, a
    /// whole re-export, a namespace used dynamically, `import()`, `require`, Solid's global
    /// record; or one of the hooks by name from any module (a facade:
    /// [`CheckCx::reaches_solid`]).
    pub(crate) fn reaches_instrumentation(&self) -> bool {
        solid_semantic::instrumentation::reaches(
            &self.module.program,
            &self.facts.scoping,
            self.source(),
        ) || self.reaches_solid(solid_semantic::instrumentation::HOOKS)
    }

    /// Whether the host attests that no other module installs one of Solid's runtime hooks
    /// (`RenderConfig::uninstrumented`; never a test runner's module, whose runner may load
    /// anything first).
    pub(crate) fn uninstrumented(&self) -> bool {
        self.render_config().uninstrumented == solid_semantic::host::Known::Known(true)
            && !self.options.host.test_module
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
        use solid_semantic::values::Exported;
        let scoping = &self.facts.scoping;
        if scoping.root_unresolved_references().contains_key("require") {
            return true;
        }
        let host = &self.options.host;
        let named = |source: &str, name: &str| {
            names.contains(&name)
                || matches!(host.imported(source, name),
                    Some(Exported::Solid(solid)) if names.contains(&solid.as_str()))
        };
        let mut namespaces = rustc_hash::FxHashMap::default();
        for (symbol, import) in self.imports().iter() {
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
