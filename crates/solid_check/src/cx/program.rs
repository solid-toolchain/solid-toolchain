//! The host's program scan ([`solid_semantic::program::ProgramScan`]) with this module's own
//! text in place of the copy the host read from disk ([`CheckCx::program_facts`]).

use std::cell::OnceCell;

use solid_semantic::program;

use crate::CheckCx;

/// The module's own [`program::scan_module`] flags and [`program::imports_hash`].
pub(crate) type Cells = OnceCell<(u8, u64)>;

/// What the program says beyond the element a rule asks about, where the host read it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProgramFacts<'h> {
    /// No module branches on the build (`ProgramScan::builds_agree`: [`program::flags::BUILD`],
    /// a module the scan does not read, a global one build may lack read where a throw may be
    /// caught).
    pub builds_agree: bool,
    /// What the pages and the modules (this one as checked) may write through the DOM or a
    /// page's markup on an element around a mount point ([`program::flags::SPELLCHECK`],
    /// [`program::flags::HIDES`]; review 4 B2).
    pub marks: u8,
    /// The scan, for the pages' ids (`ProgramScan::page_id`).
    pub scan: &'h program::ProgramScan,
}

impl<'c> CheckCx<'c, '_> {
    /// The module's own text's [`program::scan_module`] flags and the hash of the specifiers it
    /// loads ([`program::imports_hash`]), scanned once.
    pub(crate) fn own_scan(&self) -> (u8, u64) {
        *self.shared.program.get_or_init(|| {
            let scanned = program::scan_module(self.source(), self.module.source_type);
            (scanned.flags, program::imports_hash(&scanned.specifiers))
        })
    }

    /// The program scan's facts for this module, `None` where the host read no root, or read
    /// the module with another text or not at all (each is unknown then).
    pub(crate) fn program_facts(&self) -> Option<ProgramFacts<'c>> {
        let scan = self.options.host.program?;
        let path = self.options.host.module_path;
        let (own, imports) = self.own_scan();
        // What the scan alone knows of this module (its imports' landing) is of the specifiers
        // it read: a text loading others (a host's live text) leaves it unknown (review 7 B4).
        if !scan.knows_imports(path, imports) {
            return None;
        }
        Some(ProgramFacts {
            builds_agree: scan.builds_agree(path, own),
            marks: scan.marks(path, own),
            scan,
        })
    }
}
