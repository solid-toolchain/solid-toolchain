//! The project store over the module graph: each file's text and its module summary (D8), kept
//! current one edit at a time, with the summary-hash cutoff on the dirty set.

use std::collections::BTreeMap;

use rustc_hash::FxHashSet;
use solid_kernel::Diagnostic;
use solid_summary::{Imported, Summary, summarize};

use crate::dirty::DirtySet;
use crate::graph::{Change, FileId, ModuleGraph, Target};
use crate::query::{self, Resolved, Summaries};
use crate::resolve::Resolver;
use crate::scan::ImportRecord;

/// What an edit did: the graph's [`Change`] and the files to recheck, after the cutoff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub change: Change,
    pub dirty: DirtySet,
}

enum Pending {
    /// The summary is current.
    None,
    /// The text changed: summarize it again.
    Text,
    /// Another frontend supplied the summary (or none).
    Given(Option<Summary>),
}

struct FileState {
    /// `None` for a file another frontend supplies ([`Project::set_module`]).
    text: Option<String>,
    summary: Option<Summary>,
    /// The last summarize error; the summary is then the last one that succeeded.
    error: Option<Diagnostic>,
    pending: Pending,
}

/// A project: the module graph, each file's text and summary, and the queries cross-module
/// checks read (ARCHITECTURE.md D10 with D8's summaries).
///
/// Every edit returns the dirty set with the summary cutoff: a dirty file is summarized again
/// when its text changed, and its importers are rechecked only if what they can read of it
/// changed, which is
///
/// - its summary (compared by hash, then by value), or
/// - what one of its re-exports or stars resolves to: the edit changed the file's edges and it
///   forwards anything, or a file it forwards from (directly or through other forwarding
///   files) changed in this walk.
///
/// A body edit that keeps every export and its kind stops at the edited file.
pub struct Project<R> {
    graph: ModuleGraph<R>,
    files: Vec<Option<FileState>>,
}

impl<R: Resolver> Project<R> {
    pub fn new(resolver: R) -> Self {
        Self {
            graph: ModuleGraph::new(resolver),
            files: Vec::new(),
        }
    }

    pub fn graph(&self) -> &ModuleGraph<R> {
        &self.graph
    }

    /// Adds a file or replaces its text.
    pub fn update(&mut self, path: &str, text: &str) -> Update {
        let change = self.graph.update(path, text);
        let file = self.graph.file(path).expect("just updated");
        self.set_text(file, text.to_owned());
        self.propagate(change)
    }

    /// Adds or replaces many files at once (a project load; see [`ModuleGraph::update_many`]).
    pub fn update_many<'s>(
        &mut self,
        files: impl IntoIterator<Item = (&'s str, &'s str)> + Clone,
    ) -> Update {
        let change = self.graph.update_many(files.clone());
        for (path, text) in files {
            let file = self.graph.file(path).expect("just updated");
            self.set_text(file, text.to_owned());
        }
        self.propagate(change)
    }

    /// Adds a file or replaces it with the specifiers and summary another frontend computed
    /// (a `.tsrx` module, a virtual module); `None` when it has no summary.
    pub fn set_module(
        &mut self,
        path: &str,
        imports: Vec<ImportRecord>,
        summary: Option<Summary>,
    ) -> Update {
        let change = self.graph.set_imports(path, imports);
        let file = self.graph.file(path).expect("just set");
        let state = self.state_mut(file);
        state.text = None;
        state.error = None;
        state.pending = Pending::Given(summary);
        self.propagate(change)
    }

    pub fn remove(&mut self, path: &str) -> Option<Update> {
        let change = self.graph.remove(path)?;
        Some(self.propagate(change))
    }

    /// Moves a file (see [`ModuleGraph::rename`]); its text is summarized again under the new
    /// path, whose extension decides the dialect.
    pub fn rename(&mut self, from: &str, to: &str) -> Option<Update> {
        let change = self.graph.rename(from, to)?;
        let file = self.graph.file(to).expect("just renamed");
        if let Some(Some(state)) = self.files.get_mut(file.index())
            && state.text.is_some()
        {
            state.pending = Pending::Text;
        }
        Some(self.propagate(change))
    }

    /// Re-resolves every import after the resolver's configuration changed.
    pub fn resolve_all(&mut self) -> Update {
        let change = self.graph.resolve_all();
        self.propagate(change)
    }

    pub fn text(&self, file: FileId) -> Option<&str> {
        self.state(file)?.text.as_deref()
    }

    /// The file's summary: the last one that succeeded.
    pub fn summary(&self, file: FileId) -> Option<&Summary> {
        self.state(file)?.summary.as_ref()
    }

    /// Why the file's current text has no summary (it does not parse): its summary is then
    /// the last one that succeeded.
    pub fn summary_error(&self, file: FileId) -> Option<&Diagnostic> {
        self.state(file)?.error.as_ref()
    }

    /// See [`query::resolve_export`].
    pub fn resolve_export(&self, file: FileId, name: &str) -> Resolved {
        query::resolve_export(&self.graph, self, file, name)
    }

    /// See [`query::resolve_import`].
    pub fn resolve_import(
        &self,
        importer: FileId,
        specifier: &str,
        imported: &Imported,
    ) -> Resolved {
        query::resolve_import(&self.graph, self, importer, specifier, imported)
    }

    /// See [`query::exports`].
    pub fn exports(&self, file: FileId) -> BTreeMap<String, Resolved> {
        query::exports(&self.graph, self, file)
    }

    fn state(&self, file: FileId) -> Option<&FileState> {
        self.files.get(file.index())?.as_ref()
    }

    fn state_mut(&mut self, file: FileId) -> &mut FileState {
        if self.files.len() <= file.index() {
            self.files.resize_with(file.index() + 1, || None);
        }
        self.files[file.index()].get_or_insert(FileState {
            text: None,
            summary: None,
            error: None,
            pending: Pending::None,
        })
    }

    fn set_text(&mut self, file: FileId, text: String) {
        let state = self.state_mut(file);
        if state.text.as_deref() == Some(text.as_str()) && matches!(state.pending, Pending::None) {
            // Same text, same summary; still a root of the edit.
            return;
        }
        state.text = Some(text);
        state.pending = Pending::Text;
    }

    fn propagate(&mut self, change: Change) -> Update {
        if let Some(removed) = change.removed
            && let Some(slot) = self.files.get_mut(removed.index())
        {
            *slot = None;
        }
        let edges_changed: FxHashSet<FileId> =
            change.edges.iter().map(|diff| diff.importer).collect();
        let Self { graph, files } = self;
        let mut changed: FxHashSet<FileId> = FxHashSet::default();
        let dirty = graph.dirty(&change.roots, |file: FileId| {
            let Some(Some(state)) = files.get_mut(file.index()) else {
                return true;
            };
            let own = refresh(state, graph.path(file).unwrap_or(""));
            let forwarded = files[file.index()]
                .as_ref()
                .and_then(|state| state.summary.as_ref())
                .is_some_and(|summary| {
                    let specifiers = summary.forwarded_specifiers();
                    !specifiers.is_empty()
                        && (edges_changed.contains(&file)
                            || specifiers.iter().any(|specifier| {
                                let mut seen = FxHashSet::default();
                                match query::target(graph, file, specifier) {
                                    Target::File(next) => {
                                        reaches_changed(graph, files, next, &changed, &mut seen)
                                    }
                                    _ => false,
                                }
                            }))
                });
            let result = own || forwarded;
            if result {
                changed.insert(file);
            }
            result
        });
        debug_assert!(
            files
                .iter()
                .flatten()
                .all(|state| matches!(state.pending, Pending::None)),
            "every edited file is a root, so the walk summarized it"
        );
        Update { change, dirty }
    }
}

impl<R: Resolver> Summaries for Project<R> {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        Project::summary(self, file)
    }
}

/// Summarizes a file whose text changed; whether its summary changed.
fn refresh(state: &mut FileState, path: &str) -> bool {
    let next = match std::mem::replace(&mut state.pending, Pending::None) {
        Pending::None => return false,
        Pending::Text => {
            let text = state.text.as_deref().unwrap_or("");
            match summarize(text, path) {
                Ok(summary) => {
                    state.error = None;
                    Some(summary)
                }
                Err(error) => {
                    // An unparsable text keeps the last summary, as the graph keeps the
                    // last edges: a half-typed line does not change what importers see.
                    state.error = Some(error);
                    return false;
                }
            }
        }
        Pending::Given(summary) => summary,
    };
    let changed = match (&state.summary, &next) {
        (Some(old), Some(new)) => old.hash() != new.hash() || old != new,
        (None, None) => false,
        _ => true,
    };
    state.summary = next;
    changed
}

/// Whether `file`, or a file it forwards exports from (transitively), changed in this walk.
fn reaches_changed<R: Resolver>(
    graph: &ModuleGraph<R>,
    files: &[Option<FileState>],
    file: FileId,
    changed: &FxHashSet<FileId>,
    seen: &mut FxHashSet<FileId>,
) -> bool {
    if changed.contains(&file) {
        return true;
    }
    if !seen.insert(file) {
        return false;
    }
    let Some(Some(state)) = files.get(file.index()) else {
        return false;
    };
    let Some(summary) = &state.summary else {
        return false;
    };
    summary.forwarded_specifiers().into_iter().any(|specifier| {
        match query::target(graph, file, specifier) {
            Target::File(next) => reaches_changed(graph, files, next, changed, seen),
            _ => false,
        }
    })
}
