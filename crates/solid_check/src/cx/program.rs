//! The host's program scan ([`solid_semantic::program::ProgramScan`]) with this module's own
//! text in place of the copy the host read from disk ([`CheckCx::program_facts`]).

use std::cell::OnceCell;

use solid_semantic::program::{self, flags};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<(u8, program::Names)>;

/// What the program says beyond the element a rule asks about, where the host read it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProgramFacts {
    /// Nothing in the program but this module may decide an element's drag, and this module
    /// names no style or interaction construct and imports no package that may
    /// ([`flags::STYLE`]). This module's own `draggable` attributes are the rule's to read
    /// ([`ProgramFacts::module_draggable`]).
    pub styles_known: bool,
    /// This module's text names `draggable` other than as a JSX attribute ([`flags::DRAGGABLE`]).
    pub module_draggable: bool,
    /// No module branches on the build (`ProgramScan::builds_agree`: [`flags::BUILD`], a module
    /// the scan does not read, a global one build may lack read where a throw may be caught).
    pub builds_agree: bool,
}

impl CheckCx<'_, '_> {
    /// The program scan's facts for this module, `None` where the host read no root (each
    /// is unknown then).
    pub(crate) fn program_facts(&self) -> Option<ProgramFacts> {
        let scan = self.options.host.program?;
        let path = self.options.host.module_path;
        let (own, names) = self.shared.program.get_or_init(|| {
            let scanned = program::scan_module(self.source(), self.module.source_type);
            (scanned.flags, scanned.names)
        });
        let own = *own;
        Some(ProgramFacts {
            styles_known: scan.styles_known(path, names) && own & flags::STYLE == 0,
            module_draggable: own & flags::DRAGGABLE != 0,
            builds_agree: scan.builds_agree(path, own),
        })
    }
}
