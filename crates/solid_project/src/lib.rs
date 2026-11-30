//! The project host's module graph (ARCHITECTURE.md D10): for every file of a project, its
//! import and re-export specifiers (read with `solid_syntax`), what each resolves to through a
//! pluggable [`Resolver`], the reverse graph, edge diffs on every edit, and the dirty set of an
//! edit with the [`Cutoff`] hook where D8's summary-hash cutoff plugs in.
//!
//! The per-file facts (D4) and module summaries (D8) the full host keeps join this crate
//! later; nothing here depends on them.

mod dirty;
mod graph;
mod resolve;
mod scan;

pub use dirty::{Cutoff, DirtySet, NoCutoff};
pub use graph::{Change, EdgeDiff, FileId, ModuleGraph, Target};
pub use resolve::{Lookup, RelativeResolver, Resolution, Resolver, normalize_path};
pub use scan::{ImportKind, ImportRecord, same_edges, scan_imports};
