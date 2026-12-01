//! Cross-module queries over the graph and the module summaries (ARCHITECTURE.md D8): what an
//! export of a module is once its re-exports and `export *` are followed through the graph.
//! Summaries record re-exports by specifier; these queries resolve them lazily, so a summary
//! never depends on another module's text, and a cycle of re-exports ends in
//! [`Resolved::Cycle`] instead of looping.
//!
//! These are the functions a cross-module check reads: "is this import a component", "is this
//! a server function". They take the graph and any summary store ([`Summaries`]); a
//! [`crate::Project`] is one, and its methods call them.

use std::collections::BTreeMap;

use rustc_hash::FxHashSet;
use solid_summary::{Binding, ExportKind, Imported, Summary};

use crate::graph::{FileId, ModuleGraph, Target};
use crate::resolve::Resolver;
use crate::scan::ImportKind;

/// Where summaries come from.
pub trait Summaries {
    fn summary(&self, file: FileId) -> Option<&Summary>;

    /// A query stepped through `specifier` as written in `importer` and found it unresolved:
    /// the answer could change once the file the resolver named there is loaded
    /// ([`ModuleGraph::unloaded`]). Nothing by default; [`Demand`] records it, so a host can
    /// load exactly the modules a question needed (the packages' modules, lazily) and ask again.
    fn unresolved(&self, importer: FileId, specifier: &str) {
        let _ = (importer, specifier);
    }
}

impl Summaries for rustc_hash::FxHashMap<FileId, Summary> {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        self.get(&file)
    }
}

impl<S: Summaries + ?Sized> Summaries for &S {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        (**self).summary(file)
    }

    fn unresolved(&self, importer: FileId, specifier: &str) {
        (**self).unresolved(importer, specifier);
    }
}

/// A [`Summaries`] store that records every unresolved step a query took
/// ([`Summaries::unresolved`]): what the question would need loaded to be answered as if every
/// module the resolver named were in the project.
pub struct Demand<S> {
    pub summaries: S,
    wanted: std::cell::RefCell<Vec<(FileId, String)>>,
}

impl<S: Summaries> Demand<S> {
    pub fn new(summaries: S) -> Self {
        Demand {
            summaries,
            wanted: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// The (importer, specifier) pairs the queries found unresolved, in order, with repeats.
    pub fn into_wanted(self) -> Vec<(FileId, String)> {
        self.wanted.into_inner()
    }

    /// Those steps whose import could answer otherwise once worked out or loaded: the
    /// resolver deferred it ([`ModuleGraph::deferred`]) or named a file the graph does not hold
    /// ([`ModuleGraph::unloaded`]). Type-only and dynamic imports are never needed (no loader
    /// follows them). Sorted, without repeats.
    pub fn into_needed<R: Resolver>(self, graph: &ModuleGraph<R>) -> Vec<(FileId, String)> {
        let mut needed: Vec<(FileId, String)> = self
            .into_wanted()
            .into_iter()
            .filter(|(importer, specifier)| needs_loading(graph, *importer, specifier))
            .collect();
        needed.sort_unstable();
        needed.dedup();
        needed
    }
}

/// Whether an import of `importer` written `specifier` is deferred or names a file the graph
/// does not hold (not counting type-only and dynamic imports).
pub fn needs_loading<R: Resolver>(
    graph: &ModuleGraph<R>,
    importer: FileId,
    specifier: &str,
) -> bool {
    let followed = |kind: ImportKind| !matches!(kind, ImportKind::TypeOnly | ImportKind::Dynamic);
    graph
        .deferred(importer)
        .any(|record| record.specifier == specifier && followed(record.kind))
        || graph.unloaded(importer).any(|(record, answer)| {
            record.specifier == specifier && followed(record.kind) && graph.file(answer).is_none()
        })
}

impl<S: Summaries> Summaries for Demand<S> {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        self.summaries.summary(file)
    }

    fn unresolved(&self, importer: FileId, specifier: &str) {
        self.summaries.unresolved(importer, specifier);
        self.wanted
            .borrow_mut()
            .push((importer, specifier.to_owned()));
    }
}

/// What a name exported by a module turns out to be.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Resolved {
    /// Declared in `file` as `name` (the end of the re-export chain).
    Export {
        file: FileId,
        name: String,
        kind: ExportKind,
    },
    /// The namespace object of `file` (`export * as ns`, `import * as ns; export { ns }`).
    Namespace(FileId),
    /// Forwarded from a module outside the project (`node_modules`): `name` there, or its
    /// namespace when `None`. A star from an external module may export any name, so a name
    /// found nowhere else but behind such a star is this too.
    External {
        specifier: String,
        name: Option<String>,
    },
    /// Forwarded from a specifier that resolves to nothing.
    Unresolved { specifier: String },
    /// The chain reaches a project file that has no summary (it never parsed, or another
    /// frontend supplied its imports without one).
    Opaque(FileId),
    /// The module exports no such name.
    Missing,
    /// Two `export *` provide the name from different places: JavaScript exports neither.
    Ambiguous,
    /// The name's re-exports lead back to themselves.
    Cycle,
}

impl Resolved {
    /// The kind, when the chain ends at a declaration.
    pub fn kind(&self) -> Option<ExportKind> {
        match self {
            Resolved::Export { kind, .. } => Some(*kind),
            _ => None,
        }
    }
}

/// What `specifier`, as written in `file`, resolves to in the graph (a re-export, an import or a
/// type-only one; not a dynamic `import()`).
pub fn target<R: Resolver>(graph: &ModuleGraph<R>, file: FileId, specifier: &str) -> Target {
    graph
        .imports(file)
        .find(|(record, _)| record.specifier == specifier && record.kind != ImportKind::Dynamic)
        .map_or(Target::Unresolved, |(_, target)| target)
}

/// [`target`], telling `summaries` about an unresolved step.
fn step<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    specifier: &str,
) -> Target {
    let found = target(graph, file, specifier);
    if found == Target::Unresolved {
        summaries.unresolved(file, specifier);
    }
    found
}

/// The export `name` of `file`, re-exports and stars followed.
pub fn resolve_export<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    name: &str,
) -> Resolved {
    let mut stack = Vec::new();
    resolve(graph, summaries, file, name, &mut stack)
}

/// What `importer` gets from `specifier` under `imported` (a name, `"default"`, or the
/// namespace): the question a check asks about an import declaration.
pub fn resolve_import<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    importer: FileId,
    specifier: &str,
    imported: &Imported,
) -> Resolved {
    match (step(graph, summaries, importer, specifier), imported) {
        (Target::File(file), Imported::Namespace) => Resolved::Namespace(file),
        (Target::File(file), Imported::Name(name)) => resolve_export(graph, summaries, file, name),
        (Target::External, Imported::Namespace) => Resolved::External {
            specifier: specifier.to_owned(),
            name: None,
        },
        (Target::External, Imported::Name(name)) => Resolved::External {
            specifier: specifier.to_owned(),
            name: Some(name.clone()),
        },
        (Target::Unresolved, _) => Resolved::Unresolved {
            specifier: specifier.to_owned(),
        },
    }
}

/// Every name `file` exports, stars expanded (never `default` through a star), each resolved.
/// Names no star provides are left out; an ambiguous one is kept as [`Resolved::Ambiguous`].
pub fn exports<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
) -> BTreeMap<String, Resolved> {
    let mut names: BTreeMap<String, ()> = BTreeMap::new();
    let mut visited = FxHashSet::default();
    collect_names(graph, summaries, file, true, &mut visited, &mut names);
    names
        .into_keys()
        .filter_map(|name| {
            let resolved = resolve_export(graph, summaries, file, &name);
            (resolved != Resolved::Missing).then_some((name, resolved))
        })
        .collect()
}

fn collect_names<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    root: bool,
    visited: &mut FxHashSet<FileId>,
    names: &mut BTreeMap<String, ()>,
) {
    if !visited.insert(file) {
        return;
    }
    let Some(summary) = summaries.summary(file) else {
        return;
    };
    for export in summary.exports() {
        if root || export.name != "default" {
            names.insert(export.name.clone(), ());
        }
    }
    for star in summary.stars() {
        if let Target::File(target) = step(graph, summaries, file, star) {
            collect_names(graph, summaries, target, false, visited, names);
        }
    }
}

fn resolve<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    name: &str,
    stack: &mut Vec<(FileId, String)>,
) -> Resolved {
    if stack.iter().any(|(f, n)| *f == file && n == name) {
        return Resolved::Cycle;
    }
    let Some(summary) = summaries.summary(file) else {
        return Resolved::Opaque(file);
    };
    if let Some(export) = summary.export(name) {
        return match &export.binding {
            Binding::Local(kind) => Resolved::Export {
                file,
                name: name.to_owned(),
                kind: *kind,
            },
            Binding::ReExport {
                specifier,
                imported,
            } => match (step(graph, summaries, file, specifier), imported) {
                (Target::File(next), Imported::Namespace) => Resolved::Namespace(next),
                (Target::File(next), Imported::Name(imported)) => {
                    stack.push((file, name.to_owned()));
                    let resolved = resolve(graph, summaries, next, imported, stack);
                    stack.pop();
                    resolved
                }
                (Target::External, imported) => Resolved::External {
                    specifier: specifier.clone(),
                    name: match imported {
                        Imported::Name(name) => Some(name.clone()),
                        Imported::Namespace => None,
                    },
                },
                (Target::Unresolved, _) => Resolved::Unresolved {
                    specifier: specifier.clone(),
                },
            },
        };
    }
    if name == "default" || summary.stars().is_empty() {
        return Resolved::Missing;
    }
    // `export *`: the one place that provides the name; a module already on the chain provides
    // nothing more (the specification's `exportStarSet`).
    stack.push((file, name.to_owned()));
    let mut found: Option<Resolved> = None;
    let mut ambiguous = false;
    let mut external: Option<&str> = None;
    let mut opaque: Option<FileId> = None;
    for star in summary.stars() {
        match step(graph, summaries, file, star) {
            Target::File(next) => {
                if stack.iter().any(|(f, n)| *f == next && n == name) {
                    continue;
                }
                match resolve(graph, summaries, next, name, stack) {
                    Resolved::Missing | Resolved::Cycle => {}
                    Resolved::Opaque(file) => {
                        opaque.get_or_insert(file);
                    }
                    Resolved::Ambiguous => ambiguous = true,
                    resolved => match &found {
                        Some(previous) if *previous != resolved => ambiguous = true,
                        Some(_) => {}
                        None => found = Some(resolved),
                    },
                }
            }
            Target::External => {
                external.get_or_insert(star);
            }
            Target::Unresolved => {}
        }
    }
    stack.pop();
    if ambiguous {
        return Resolved::Ambiguous;
    }
    if let Some(found) = found {
        return found;
    }
    if let Some(file) = opaque {
        return Resolved::Opaque(file);
    }
    match external {
        Some(specifier) => Resolved::External {
            specifier: specifier.to_owned(),
            name: Some(name.to_owned()),
        },
        None => Resolved::Missing,
    }
}
