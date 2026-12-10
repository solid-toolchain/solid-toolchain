//! Whether code outside a native element may write one of its attributes after Solid does
//! ([`CheckCx::outside_writers`]): the program-wide proof a rule needs before it reports what
//! an element keeps where base reported nothing (review 6's directive).
//!
//! **Base floor.** This fact only ever withholds a report base (main) does not make: a rule
//! that reports on base's premise reads it never, and withholds base's report only on a
//! proven writer (`crate::writers::Last::replaced`). Unknown here is never a reason to drop
//! base's report.
//!
//! **Fail-closed.** The proof is the program scan's ([`solid_semantic::program`]): every
//! module and page under the root, this module read from the text checked. It holds only
//! where no code may reach an element it was not handed or write under a name it does not
//! spell ([`program::flags::DOM`]: a query, a traversal, a computed member, a global that may
//! be an element, a package's code, a `ref` that does more than store its element, a module
//! or page script the scan does not read, ...), and then only for the attributes whose names
//! no code writes ([`program::ModuleScan::names`]). With no root read, nothing holds.

use solid_semantic::program;

use crate::CheckCx;

/// What code outside an element may write ([`CheckCx::outside_writers`]).
#[derive(Clone, Debug, Default)]
pub struct Outside {
    /// Code may write any attribute of any element.
    any: bool,
    /// The names code writes ([`program::normal_name`]d), sorted.
    names: Vec<Box<str>>,
}

/// Nothing is known: any attribute may be written.
static UNKNOWN: Outside = Outside {
    any: true,
    names: Vec::new(),
};

impl Outside {
    /// Nothing is known: any attribute may be written.
    pub fn unknown() -> &'static Outside {
        &UNKNOWN
    }

    /// Whether code outside may write any attribute of any element.
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether code outside may write the attribute `name` (or the listener property of the
    /// same name) of some element.
    pub fn writes(&self, name: &str) -> bool {
        self.any || program::names_write(&self.names, name)
    }
}

impl CheckCx<'_, '_> {
    /// What code outside an element may write ([`Outside`]): this module's walk
    /// ([`program::walk_scan`]) and the host's scan of every other module and page (a relative
    /// import landing outside the scan on project code too: `ProgramScan::landing`). With no
    /// root read, [`Outside::unknown`]. One walk on first use, kept for the module's host rule
    /// ([`crate::Shared::outside_writers`]).
    pub(crate) fn outside_writers(&self) -> &Outside {
        self.shared.outside.get_or_init(|| {
            let Some(scan) = self.options.host.program else {
                return UNKNOWN.clone();
            };

            let path = self.options.host.module_path;
            // The scan's landing of this module's imports is of the specifiers it read: a text
            // loading others (a host's live text) leaves it unknown (review 7 B4).
            if !scan.knows_imports(path, self.own_scan().1) {
                return UNKNOWN.clone();
            }
            let (own, own_names) = program::walk_scan(&self.module.program, &self.facts.scoping);
            if scan.reaches_dom(path, own) {
                return UNKNOWN.clone();
            }
            let mut names = scan.names_without(path);
            names.extend(own_names);
            names.sort_unstable();
            names.dedup();
            Outside { any: false, names }
        })
    }
}

impl crate::Shared {
    /// [`CheckCx::outside_writers`] for a host's rule that has no facts of the module
    /// (`solid_project`'s no-accessor-as-prop): the run's answer, else [`Outside::unknown`].
    pub fn outside_writers(&self) -> &Outside {
        self.outside.get().unwrap_or(&UNKNOWN)
    }
}
