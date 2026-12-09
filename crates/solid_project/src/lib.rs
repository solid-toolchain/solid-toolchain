//! The project host's module graph (ARCHITECTURE.md D10): for every file of a project, its
//! import and re-export specifiers (read with `solid_syntax`), what each resolves to through a
//! pluggable [`Resolver`], the reverse graph, edge diffs on every edit, and the dirty set of an
//! edit with the [`Cutoff`] hook where D8's summary-hash cutoff plugs in.
//!
//! [`Project`] is the store over the graph: each file's text and module summary (D8,
//! `solid_summary`), the summary-hash cutoff on every edit's dirty set, and the cross-module
//! queries ([`query`]) that resolve re-exports through the graph. With [`Checks`] it also keeps
//! each file's D4 analysis and its diagnostics: the single-file rules (D6) keyed by the file's
//! text, and the cross-module rules ([`rules`]) recomputed from stored uses when a dependency's
//! summary changes. Each file is parsed once per text for all of it. [`config`] reads the rule
//! configuration (`solid-check.json`) the project's tools share. [`builds`] proves which builds
//! (client, server) load each module, from the builds' entries over the graph, and which
//! exported functions a server build renders per request, for the rules whose premise is the
//! build (`solid_check`'s `Ask::Loaded`, `Ask::Rendered`).

pub mod builds;
pub mod cache;
pub mod config;
mod dirty;
mod foreign_config;
mod foreign_props;
mod graph;
pub mod installs;
pub mod outside;
pub mod presets;
mod project;
pub mod query;
mod resolve;
pub mod rules;
mod scan;
mod store;
pub mod types;

pub use dirty::{Cutoff, DirtySet, NoCutoff};
pub use foreign_props::reads_on_disk;
pub use graph::{Change, EdgeDiff, FileId, ModuleGraph, Target};
pub use outside::is_declaration_name;
pub use project::{Contents, Demanded, Project, Reader, Update};
pub use query::{Demand, Resolved, Summaries};
pub use resolve::{
    InferredProject, JsPrograms, Lookup, ProgramConfigs, RelativeResolver, Resolution, Resolver,
    RuntimeExport, RuntimeModule, RuntimeUnknown, ViteRuns, is_javascript, normalize_path,
};
pub use rules::{ImportUse, ProjectRule, ProjectRuleSetting, TypeScope};
pub use scan::{ImportKind, ImportRecord, same_edges, scan_imports, scan_program};
pub use solid_check::{Unattested, marker_excerpt, marker_reason};
pub use solid_summary::{self, Binding, Export, ExportKind, Imported, Summary};
pub use store::{Checks, Observer, WorkspaceApp, WorkspaceApps};
pub use types::{TypeBatch, TypeOracle, TypeReply, TypeRequest, Verify};

/// The files under `directory`, read from the disk (`node_modules` and `.git` skipped, links
/// not followed), for a directory created or moved in: its events may not name them. inotify
/// watches a new directory only once it heard of it, and never reports a file written there
/// before; a directory moved in, and a folder a language client reports, is one event.
pub fn directory_files(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    ignore::WalkBuilder::new(directory)
        .standard_filters(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(ignore::DirEntry::into_path)
        .collect()
}
