//! Whether TypeScript checks the module (D12, the coverage fact): [`CheckCx::type_scope`] and
//! [`CheckCx::file_type_scope`].

use std::cell::OnceCell;

use crate::{CheckCx, types};

#[derive(Default)]
pub(crate) struct Cells {
    type_scope: OnceCell<types::TypeScope>,
    file_scope: OnceCell<Option<types::TypeScope>>,
}

impl CheckCx<'_, '_> {
    /// Whether TypeScript checks the module (D12: [`types::TypeScope`], from its leading
    /// `// @ts-check`/`// @ts-nocheck`, its dialect, then the host's knowledge of the programs
    /// that hold it). Computed once per run.
    pub fn type_scope(&self) -> types::TypeScope {
        *self.shared.types.type_scope.get_or_init(|| {
            self.file_type_scope()
                .unwrap_or_else(|| self.options.host.programs())
        })
    }

    /// What the module alone decides of [`CheckCx::type_scope`] (its pragma, its dialect:
    /// [`types::TypeScope::of_file`]): `None` for JavaScript with no pragma, whose host answer a
    /// rule asks only when it needs it (it may cost a search of the workspace's configs).
    /// Computed once per run.
    pub fn file_type_scope(&self) -> Option<types::TypeScope> {
        *self
            .shared
            .types
            .file_scope
            .get_or_init(|| types::TypeScope::of_file(&self.module.program))
    }
}
