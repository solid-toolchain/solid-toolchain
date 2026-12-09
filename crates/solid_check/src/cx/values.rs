//! The module's folded constants (`solid_semantic::values`): [`CheckCx::values`] and
//! [`CheckCx::value`].

use std::cell::OnceCell;

use oxc_ast::ast::{Expression, JSXAttributeValue, ObjectExpression};
use oxc_syntax::symbol::SymbolId;
use solid_semantic::Import;
use solid_semantic::values::{Exported, Outside, Value};
use solid_syntax::comments::Kinds;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::Values>;

/// The host's module summaries as an [`Outside`]: an imported name the host proves an exported
/// constant reads as that constant ([`Exported::Constant`]); an environment read is no known
/// value ([`CheckCx::environment`] answers it), and anything else stays `Dynamic(Import)`.
pub(crate) struct HostImports<'h> {
    host: &'h solid_semantic::host::Host<'h>,
}

impl Outside for HostImports<'_> {
    fn import(&self, import: &Import) -> Option<Value> {
        match self.host.imported(&import.source, &import.imported)? {
            Exported::Constant(constant) => Some(Value::Known(constant)),
            Exported::Environment
            | Exported::IsServer
            | Exported::Solid(_)
            | Exported::InPlace(_) => None,
        }
    }

    fn reexports_is_server(&self, import: &Import) -> bool {
        matches!(
            self.host.imported(&import.source, &import.imported),
            Some(Exported::IsServer)
        )
    }
}

impl CheckCx<'_, '_> {
    /// The module's constants, folded once (`solid_semantic::values`), computed on first use:
    /// what JavaScript computes for an expression at compile time ([`solid_semantic::Value`]:
    /// `Known`, `OneOf`, `Dynamic` with its source, or `Unknown`), in the confident core the
    /// module documents. Imports are `Dynamic`, but for an exported constant the host's module
    /// summaries prove ([`CheckCx::imported`]: a project host's D8 `const` lines), which reads as
    /// a local `const` of that value; an opaque module (`eval`, a classic script) answers `Unknown`.
    /// A `.jsx`/`.tsx` file with no `import` or `export` that Solid's transform compiles into a
    /// module is one (`solid_semantic::script::compiled_module`): the check host's premise,
    /// unless a `@jsx…` pragma names another transform. So
    /// does a module deeper than [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH), as for
    /// [`CheckCx::render`], with the reason [`CheckCx::depth`]: the constants' walk recurses on
    /// the tree, and a rule asks from inside the check's own walk, as deep as the node it checks.
    pub fn values(&self) -> &solid_semantic::Values {
        self.shared.values.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::Values::unknown();
            }
            let outside = self.outside();
            let program = &self.module.program;
            // The comments' kinds are read only where the answer matters (no module syntax);
            // a JSX pragma's runtime only where one is there (`Calls::solid_jsx`'s reading).
            let solid_jsx = solid_semantic::script::is_script(program)
                && solid_semantic::script::jsx_file(self.module.source_type)
                && !(self.comments().all().intersects(Kinds::JSX_PRAGMA)
                    && solid_syntax::comments::other_jsx_runtime(
                        &program.comments,
                        program.source_text,
                    ));
            solid_semantic::Values::find(
                program,
                &self.facts.scoping,
                self.imports(),
                outside.as_ref().map(|outside| outside as &dyn Outside),
                solid_jsx,
            )
        })
    }

    /// The host's answers for the module's imports, as the constants read them: `None` for a
    /// host with no module summaries.
    pub(crate) fn outside(&self) -> Option<HostImports<'_>> {
        self.options.host.ask_import.map(|_| HostImports {
            host: &self.options.host,
        })
    }

    /// What the host's module summaries prove of the import bound to `symbol`
    /// ([`solid_semantic::host::Host::imported`]): an exported constant or a read of the build's
    /// environment, or `None` (not an import, a namespace, not proven, or no summaries).
    pub fn imported(&self, symbol: SymbolId) -> Option<Exported> {
        let import = self.imports().get(symbol)?;
        if import.is_namespace() {
            return None;
        }
        self.options.host.imported(&import.source, &import.imported)
    }

    /// [`CheckCx::imported`] for the import a component tag names
    /// ([`solid_semantic::host::Host::imported_component`]).
    pub fn imported_component(&self, symbol: SymbolId) -> Option<Exported> {
        let import = self.imports().get(symbol)?;
        if import.is_namespace() {
            return None;
        }
        self.options
            .host
            .imported_component(&import.source, &import.imported)
    }

    /// Whether `symbol` holds a read of the build's environment: a local `const` of one
    /// ([`solid_semantic::Origins::environment`]) or an import of another module's
    /// ([`CheckCx::imported`]: [`Exported::Environment`]). The same at every read of one build.
    pub fn environment(&self, symbol: SymbolId) -> bool {
        self.origins().environment(symbol)
            || matches!(self.imported(symbol), Some(Exported::Environment))
    }

    /// The value of `expression` ([`CheckCx::values`]), kept by node.
    pub fn value(&self, expression: &Expression<'_>) -> solid_semantic::Value {
        self.values().of(&self.facts.scoping, expression)
    }

    /// The value a JSX attribute passes ([`solid_semantic::Values::of_attribute`]): a string
    /// written as one, its character references decoded as the transform decodes them; an
    /// expression's value, kept by node.
    pub fn attribute_value(&self, value: &JSXAttributeValue<'_>) -> solid_semantic::Value {
        self.values().of_attribute(&self.facts.scoping, value)
    }

    /// The own keys an object literal creates ([`solid_semantic::values::keys`]): each
    /// property's name as `Object.keys` gives it (a computed key's when the constants know
    /// it: [`CheckCx::value`], so the module's constants are built only for an object with a
    /// computed key), and whether a spread or `__proto__` may add others. Linear in the
    /// object's properties.
    pub fn keys(&self, object: &ObjectExpression<'_>) -> solid_semantic::values::Keys {
        solid_semantic::values::keys(object, |key| self.value(key))
    }
}
