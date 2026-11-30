//! The project host's module graph (ARCHITECTURE.md D10): for every file of a project, its
//! import and re-export specifiers (read with `solid_syntax`), what each resolves to through a
//! pluggable [`Resolver`], the reverse graph, edge diffs on every edit, and the dirty set of an
//! edit with the [`Cutoff`] hook where D8's summary-hash cutoff plugs in.
//!
//! [`Project`] is the store over the graph: each file's text and module summary (D8,
//! `solid_summary`), the summary-hash cutoff on every edit's dirty set, and the cross-module
//! queries ([`query`]) that resolve re-exports through the graph. The per-file D4 facts join
//! it later.

mod dirty;
mod graph;
mod project;
pub mod query;
mod resolve;
mod scan;

pub use dirty::{Cutoff, DirtySet, NoCutoff};
pub use graph::{Change, EdgeDiff, FileId, ModuleGraph, Target};
pub use project::{Project, Update};
pub use query::{Resolved, Summaries};
pub use resolve::{Lookup, RelativeResolver, Resolution, Resolver, normalize_path};
pub use scan::{ImportKind, ImportRecord, same_edges, scan_imports};
pub use solid_summary::{self, Binding, Export, ExportKind, Imported, Summary};
