//! Cross-module queries over the graph and the module summaries (ARCHITECTURE.md D8): what an
//! export of a module is once its re-exports and `export *` are followed through the graph.
//! Summaries record re-exports by specifier; these queries resolve them lazily, so a summary
//! never depends on another module's text, and a cycle of re-exports ends in
//! [`Resolved::Cycle`] instead of looping.
//!
//! Cost: a query answers each (module, name) it reaches once ([`Exports`]: the strongly
//! connected components of the re-exports, on an explicit stack), so it is linear in the
//! modules and re-exports reached, however many paths of `export *` lead to one module
//! (sol-pr34 3: a walk that kept only its own path visited a shared module once per path, 2^n
//! times through n levels of two) and however deep the chain (no recursion).
//!
//! These are the functions a cross-module check reads: "is this import a component", "is this
//! a server function". They take the graph and any summary store ([`Summaries`]); a
//! [`crate::Project`] is one, and its methods call them.

use std::collections::BTreeMap;

use rustc_hash::{FxHashMap, FxHashSet};
use solid_summary::{Binding, Constant, ExportKind, Fact, Imported, Summary};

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
    Exports::new(graph, summaries).resolve(file, name)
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
    // One memo for every name: a module two names lead through is answered once for each.
    let mut answers = Exports::new(graph, summaries);
    names
        .into_keys()
        .filter_map(|name| {
            let resolved = answers.resolve(file, &name);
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
    // An explicit stack: a chain of stars of any depth.
    let mut stack = vec![(file, root)];
    while let Some((file, root)) = stack.pop() {
        if !visited.insert(file) {
            continue;
        }
        let Some(summary) = summaries.summary(file) else {
            continue;
        };
        for export in summary.exports() {
            if root || export.name != "default" {
                names.insert(export.name.clone(), ());
            }
        }
        for star in summary.stars() {
            if let Target::File(target) = step(graph, summaries, file, star) {
                stack.push((target, false));
            }
        }
    }
}

/// The answers of [`resolve_export`], each (module, name) answered once and kept: a query
/// costs the modules and re-exports it reaches for the first time.
///
/// A name's re-exports form a graph of questions: a re-export by name rests on one other
/// question, a module without the name on one question per `export *`. The answers are
/// computed by strongly connected component (Tarjan's algorithm, iteratively), dependencies
/// first:
///
/// - a question alone is answered from the answers it rests on, as the specification's
///   `ResolveExport` does: the one place its stars provide the name, [`Resolved::Ambiguous`]
///   when two differ;
/// - questions that rest on each other share one answer: [`Resolved::Cycle`] when they are all
///   re-exports by name (the name leads back to itself), else what the stars of all of them
///   provide from outside the cycle (a module already on the chain provides nothing more, the
///   specification's `resolveSet`).
struct Exports<'q, R, S> {
    graph: &'q ModuleGraph<R>,
    summaries: &'q S,
    nodes: Vec<Node>,
    by_name: rustc_hash::FxHashMap<FileId, rustc_hash::FxHashMap<String, u32>>,
    /// Whether the query is a [`ConstantQuery`], which steps only where every loader resolves
    /// as the graph did: through a relative specifier, or one an alias maps for every host
    /// ([`Resolver::alias_targets`]).
    constants: bool,
    /// Each file's targets by specifier, built on its first step, when kept
    /// ([`ConstantQuery`]: a module with n stars is then stepped through in n lookups, not n
    /// scans of its imports).
    targets: Option<rustc_hash::FxHashMap<FileId, rustc_hash::FxHashMap<&'q str, Target>>>,
    /// Whether each (file, specifier) names its target under every host
    /// ([`crate::resolve::names_one_file`]), when kept ([`ConstantQuery`]): a re-export or star
    /// whose specifier does not is not followed.
    unique: Option<rustc_hash::FxHashMap<FileId, rustc_hash::FxHashMap<String, bool>>>,
    /// Per (file, non-relative specifier), when kept ([`ConstantQuery`]): what
    /// [`Resolver::alias_targets`] proved, and once asked, the one file each of those names
    /// ([`crate::resolve::one_file`]; `None` where one names no single file).
    aliases: rustc_hash::FxHashMap<FileId, rustc_hash::FxHashMap<String, Alias>>,
    /// [`crate::resolve::one_file`] per alias target: the importers of one alias share its
    /// targets, so each is asked on disk once per query.
    one_files: rustc_hash::FxHashMap<String, Option<String>>,
}

/// What [`Resolver::alias_targets`] proved of a non-relative specifier, for a [`ConstantQuery`].
#[derive(Clone)]
enum Alias {
    /// Not proven: no step through it.
    Opaque,
    /// The paths the hosts look at, and once asked on disk, the one file each names, in the
    /// targets' order, without repeats (`Some(None)`: some target names no single file).
    Proven {
        targets: Vec<String>,
        files: Option<Option<Vec<String>>>,
    },
}

/// One question: the export `name` of `file`.
struct Node {
    file: FileId,
    name: String,
    /// The questions it rests on, in source order (a star to an external module is none).
    edges: Vec<u32>,
    /// The specifier of its first `export *` from a module outside the project.
    external: Option<String>,
    /// Whether it is a re-export by name (its one edge is the name it forwards).
    named: bool,
    /// Tarjan's index (`UNVISITED` before the walk reaches it) and low link.
    index: u32,
    low: u32,
    on_stack: bool,
    answer: Option<Resolved>,
}

const UNVISITED: u32 = u32::MAX;

impl<'q, R: Resolver, S: Summaries> Exports<'q, R, S> {
    fn new(graph: &'q ModuleGraph<R>, summaries: &'q S) -> Self {
        Exports {
            graph,
            summaries,
            nodes: Vec::new(),
            by_name: rustc_hash::FxHashMap::default(),
            constants: false,
            targets: None,
            unique: None,
            aliases: rustc_hash::FxHashMap::default(),
            one_files: rustc_hash::FxHashMap::default(),
        }
    }

    /// Whether [`Resolver::alias_targets`] proves where the hosts look for the non-relative
    /// `specifier` of `file` (asked once per (file, specifier); no look at the disk).
    fn aliased(&mut self, file: FileId, specifier: &str) -> bool {
        let graph = self.graph;
        // Looked up by `&str`: a repeated ask allocates nothing.
        if let Some(alias) = self.aliases.get(&file).and_then(|by| by.get(specifier)) {
            return !matches!(alias, Alias::Opaque);
        }
        solid_kernel::work::tick();
        let alias = graph
            .path(file)
            .and_then(|importer| graph.resolver().alias_targets(importer, specifier))
            .filter(|targets| !targets.is_empty())
            .map_or(Alias::Opaque, |targets| Alias::Proven {
                targets,
                files: None,
            });
        let answer = !matches!(alias, Alias::Opaque);
        self.aliases
            .entry(file)
            .or_default()
            .insert(specifier.to_owned(), alias);
        answer
    }

    /// The files the non-relative `specifier` of `file` may load under every host: each
    /// target [`Resolver::alias_targets`] proved, as the one file it names
    /// ([`crate::resolve::one_file`]); `None` when not proven, or when a target names no single
    /// file. Asked on disk once per (file, specifier).
    fn alias_files(&mut self, file: FileId, specifier: &str) -> Option<Vec<String>> {
        if !self.aliased(file, specifier) {
            return None;
        }
        let graph = self.graph;
        let one_files = &mut self.one_files;
        let alias = self
            .aliases
            .get_mut(&file)
            .and_then(|by| by.get_mut(specifier))
            .expect("asked above");
        let Alias::Proven {
            targets,
            files: found_files,
        } = alias
        else {
            return None;
        };
        if found_files.is_none() {
            let mut files: Vec<String> = Vec::with_capacity(targets.len());
            let mut all = true;
            for target in targets.iter() {
                let found = one_files.entry(target.clone()).or_insert_with(|| {
                    crate::resolve::one_file(target, |path| {
                        solid_kernel::work::tick();
                        graph.file(path).is_some() || graph.resolver().exists_beyond_project(path)
                    })
                });
                match found.clone() {
                    Some(found) => {
                        if !files.contains(&found) {
                            files.push(found);
                        }
                    }
                    None => all = false,
                }
            }
            *found_files = Some(all.then_some(files));
        }
        found_files.clone().flatten()
    }

    /// Whether `specifier`, written in `file` and resolved to `next`, names `next` under every
    /// host ([`crate::resolve::names_one_file`], asked once per (file, specifier)).
    fn unique(&mut self, file: FileId, specifier: &str, next: FileId) -> bool {
        let graph = self.graph;
        let Some(unique) = &mut self.unique else {
            return true;
        };
        if let Some(&answer) = unique.get(&file).and_then(|known| known.get(specifier)) {
            return answer;
        }
        let answer = match (graph.path(file), graph.path(next)) {
            (Some(importer), Some(target)) if relative_specifier(specifier) => {
                crate::resolve::names_one_file(importer, specifier, target, |path| {
                    solid_kernel::work::tick();
                    graph.file(path).is_some() || graph.resolver().exists_beyond_project(path)
                })
            }
            // An alias's step: every host's one file is the graph's (a re-export through it
            // whose conditions may pick another file is not followed).
            (Some(_), Some(target)) => self
                .alias_files(file, specifier)
                .is_some_and(|files| files.len() == 1 && files[0] == target),
            _ => false,
        };
        self.unique
            .as_mut()
            .expect("kept")
            .entry(file)
            .or_default()
            .insert(specifier.to_owned(), answer);
        answer
    }

    /// The target of `specifier` in `file`, unresolved where the query does not follow it.
    fn step(&mut self, file: FileId, specifier: &str) -> Target {
        match self.target(file, specifier) {
            Target::File(next) if !self.unique(file, specifier, next) => Target::Unresolved,
            found => found,
        }
    }

    /// [`Exports::step`] without [`Exports::unique`]'s question.
    fn target(&mut self, file: FileId, specifier: &str) -> Target {
        // A constant's step through another specifier than a relative one or a proven alias
        // is no answer, and never wanted resolved (a bare package's).
        if self.constants && !relative_specifier(specifier) && !self.aliased(file, specifier) {
            return Target::Unresolved;
        }
        let Some(targets) = &mut self.targets else {
            return step(self.graph, self.summaries, file, specifier);
        };
        let graph = self.graph;
        let found = targets
            .entry(file)
            .or_insert_with(|| {
                let mut by_specifier = rustc_hash::FxHashMap::default();
                // The first import of a specifier, as [`target`] finds it.
                for (record, target) in graph.imports(file) {
                    solid_kernel::work::tick();
                    if record.kind != ImportKind::Dynamic {
                        by_specifier
                            .entry(record.specifier.as_str())
                            .or_insert(target);
                    }
                }
                by_specifier
            })
            .get(specifier)
            .copied()
            .unwrap_or(Target::Unresolved);
        if found == Target::Unresolved {
            self.summaries.unresolved(file, specifier);
        }
        found
    }

    fn node(&mut self, file: FileId, name: &str) -> u32 {
        if let Some(&node) = self.by_name.get(&file).and_then(|names| names.get(name)) {
            return node;
        }
        let node = self.nodes.len() as u32;
        self.nodes.push(Node {
            file,
            name: name.to_owned(),
            edges: Vec::new(),
            external: None,
            named: false,
            index: UNVISITED,
            low: 0,
            on_stack: false,
            answer: None,
        });
        self.by_name
            .entry(file)
            .or_default()
            .insert(name.to_owned(), node);
        node
    }

    /// Reads the question at `node` from its module's summary: its answer when the summary
    /// gives it (a declaration, a namespace, an external or unresolved re-export, nothing), or
    /// the questions it rests on.
    fn open(&mut self, node: u32) {
        let (file, name) = {
            let node = &self.nodes[node as usize];
            (node.file, node.name.clone())
        };
        let summaries = self.summaries;
        let Some(summary) = summaries.summary(file) else {
            self.nodes[node as usize].answer = Some(Resolved::Opaque(file));
            return;
        };
        if let Some(export) = summary.export(&name) {
            let answer = match &export.binding {
                Binding::Local(kind) => Resolved::Export {
                    file,
                    name,
                    kind: *kind,
                },
                Binding::ReExport {
                    specifier,
                    imported,
                } => match (self.step(file, specifier), imported) {
                    (Target::File(next), Imported::Namespace) => Resolved::Namespace(next),
                    (Target::File(next), Imported::Name(imported)) => {
                        let next = self.node(next, imported);
                        let node = &mut self.nodes[node as usize];
                        node.named = true;
                        node.edges.push(next);
                        return;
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
            self.nodes[node as usize].answer = Some(answer);
            return;
        }
        if name == "default" || summary.stars().is_empty() {
            self.nodes[node as usize].answer = Some(Resolved::Missing);
            return;
        }
        for star in summary.stars() {
            match self.step(file, star) {
                Target::File(next) => {
                    let next = self.node(next, &name);
                    self.nodes[node as usize].edges.push(next);
                }
                Target::External => {
                    self.nodes[node as usize]
                        .external
                        .get_or_insert_with(|| star.clone());
                }
                Target::Unresolved => {}
            }
        }
    }

    /// The export `name` of `file`.
    fn resolve(&mut self, file: FileId, name: &str) -> Resolved {
        let root = self.node(file, name);
        if self.nodes[root as usize].answer.is_none() {
            self.walk(root);
        }
        self.nodes[root as usize]
            .answer
            .clone()
            .unwrap_or(Resolved::Missing)
    }

    /// Answers `root` and every question it rests on that has no answer yet.
    fn walk(&mut self, root: u32) {
        // Indexes restart per walk: an answered question is never entered again, and an
        // unanswered one is not on the stack between walks.
        let mut next_index = 0;
        let mut component: Vec<u32> = Vec::new();
        // (question, how many of its edges were followed).
        let mut frames: Vec<(u32, usize)> = Vec::new();
        let mut enter = |this: &mut Self,
                         node: u32,
                         frames: &mut Vec<(u32, usize)>,
                         component: &mut Vec<u32>| {
            this.open(node);
            let entered = &mut this.nodes[node as usize];
            if entered.answer.is_some() {
                return;
            }
            entered.index = next_index;
            entered.low = next_index;
            entered.on_stack = true;
            next_index += 1;
            component.push(node);
            frames.push((node, 0));
        };
        enter(self, root, &mut frames, &mut component);
        while let Some(frame) = frames.last_mut() {
            let at = frame.0;
            if let Some(&next) = self.nodes[at as usize].edges.get(frame.1) {
                frame.1 += 1;
                let (answered, index, on_stack) = {
                    let next = &self.nodes[next as usize];
                    (next.answer.is_some(), next.index, next.on_stack)
                };
                if answered {
                    continue;
                }
                if on_stack {
                    let node = &mut self.nodes[at as usize];
                    node.low = node.low.min(index);
                } else {
                    enter(self, next, &mut frames, &mut component);
                }
                continue;
            }
            frames.pop();
            let (low, index) = {
                let node = &self.nodes[at as usize];
                (node.low, node.index)
            };
            if let Some(&(parent, _)) = frames.last() {
                let parent = &mut self.nodes[parent as usize];
                parent.low = parent.low.min(low);
            }
            if low == index {
                // `at` is the root of its component: everything pushed since it.
                let start = component
                    .iter()
                    .rposition(|&member| member == at)
                    .expect("on the stack");
                let members: Vec<u32> = component.drain(start..).collect();
                self.close(&members);
            }
        }
    }

    /// Answers the questions of one component (in the order the walk met them).
    fn close(&mut self, members: &[u32]) {
        let alone =
            members.len() == 1 && !self.nodes[members[0] as usize].edges.contains(&members[0]);
        if alone && self.nodes[members[0] as usize].named {
            // A re-export by name: the answer of the name it forwards.
            let next = self.nodes[members[0] as usize].edges[0];
            let answer = self.nodes[next as usize].answer.clone();
            let node = &mut self.nodes[members[0] as usize];
            node.answer = answer;
            node.on_stack = false;
            return;
        }
        let cycle = !alone
            && members
                .iter()
                .all(|&member| self.nodes[member as usize].named);
        // What the stars of the component's modules provide from outside it.
        let mut found: Option<Resolved> = None;
        let mut ambiguous = false;
        let mut opaque: Option<FileId> = None;
        let mut external: Option<String> = None;
        for &member in members {
            let node = &self.nodes[member as usize];
            if node.named {
                continue;
            }
            if external.is_none() {
                external.clone_from(&node.external);
            }
            for &next in &node.edges {
                let next = &self.nodes[next as usize];
                // Inside the component: a module already on the chain.
                if next.on_stack {
                    continue;
                }
                match next.answer.as_ref() {
                    None | Some(Resolved::Missing | Resolved::Cycle) => {}
                    Some(Resolved::Opaque(file)) => {
                        opaque.get_or_insert(*file);
                    }
                    Some(Resolved::Ambiguous) => ambiguous = true,
                    Some(resolved) => match &found {
                        Some(previous) if previous != resolved => ambiguous = true,
                        Some(_) => {}
                        None => found = Some(resolved.clone()),
                    },
                }
            }
        }
        for &member in members {
            let answer = if cycle {
                Resolved::Cycle
            } else if ambiguous {
                Resolved::Ambiguous
            } else if let Some(found) = &found {
                found.clone()
            } else if let Some(file) = opaque {
                Resolved::Opaque(file)
            } else {
                match &external {
                    Some(specifier) => Resolved::External {
                        specifier: specifier.clone(),
                        name: Some(self.nodes[member as usize].name.clone()),
                    },
                    None => Resolved::Missing,
                }
            };
            self.nodes[member as usize].answer = Some(answer);
        }
        for &member in members {
            self.nodes[member as usize].on_stack = false;
        }
    }
}

impl<R: Resolver, S: Summaries> ConstantQuery<'_, R, S> {
    /// Whether `file`'s export `name` is `isServer` of `@solidjs/web` re-exported as it is
    /// ([`Fact::IsServer`]): a chain of named re-exports (`export { isServer } from
    /// "@solidjs/web"`, or `import { isServer } from …; export { isServer }`, renamed or not),
    /// each step to the one file every host loads ([`Exports::step`]), none a declaration
    /// file's or a `"use server"` module's, the last naming `@solidjs/web` itself (the premise
    /// of a direct import's fold: Solid's package). No star, no namespace.
    fn reexports_is_server(&mut self, file: FileId, name: &str) -> bool {
        let (mut file, mut name) = (file, name.to_owned());
        let mut seen = FxHashSet::default();
        loop {
            solid_kernel::work::tick();
            if !seen.insert((file, name.clone())) {
                return false;
            }
            let graph = self.exports.graph;
            if graph
                .path(file)
                .is_none_or(solid_summary::constants::is_declaration_file)
            {
                return false;
            }
            let Some(summary) = self.exports.summaries.summary(file) else {
                return false;
            };
            if summary.server() {
                return false;
            }
            let Some(Binding::ReExport {
                specifier,
                imported: Imported::Name(imported),
            }) = summary.export(&name).map(|export| &export.binding)
            else {
                return false;
            };
            if specifier == solid_semantic::modes::IS_SERVER_MODULE {
                return imported == "isServer";
            }
            let (specifier, imported) = (specifier.clone(), imported.clone());
            let Target::File(next) = self.exports.step(file, &specifier) else {
                return false;
            };
            (file, name) = (next, imported);
        }
    }
}

/// Whether `specifier` names a file relative to its importer (`./a`, `../a`, `.`, `..`): a path
/// every loader and bundler resolves by the same rule as the graph (no package `exports`, no
/// `paths` mapping, no workspace package read as its sources). Anything else (a bare
/// specifier, an alias, an absolute path) may load another file than the graph's
/// (`Resolver::runtime_export`, #86).
pub fn relative_specifier(specifier: &str) -> bool {
    specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../")
}

/// The exported constants an importer reads (ARCHITECTURE.md D8, [`Summary::constant`]), each
/// (module, name) resolved once per query (one per file, or one per pass over many files).
///
/// The import resolves to the declaring module's entry only where the importer's runtime is
/// sure to link that declaration:
///
/// - every step, the import and each re-export on the way, is a relative specifier
///   ([`relative_specifier`]) or an alias every host maps alike ([`Resolver::alias_targets`]:
///   the package's `imports`, a `paths` mapping), which the graph resolves to a project file
///   (an unresolved, external or deferred one is no answer, and a question never loads or
///   works out one: a deferred alias is wanted, through [`Summaries::unresolved`]), and that
///   file is the only one any host could take for it ([`crate::resolve::names_one_file`],
///   [`crate::resolve::one_file`]: Vite tries `flags.js` before `flags.ts` and reads a
///   directory's `package.json`, TypeScript and esbuild do neither, so where two candidates
///   exist no host's answer is proven);
/// - where an alias's conditions may pick different files for different hosts (`browser`,
///   `node`), the import itself is answered only when the declarations of all of them hold the
///   same constant; a re-export through such an alias is not followed;
/// - the declaring module is no `"use server"` module (its exports are server references on
///   the client);
/// - the chain ends at a declaration (a re-export by name or an `export *`, followed as the
///   specification's `ResolveExport` does, [`resolve_export`]); a cycle, a name two stars
///   provide from different places, or a module with no summary is no answer. A star the query
///   does not follow adds no answer of its own: if it provided the name too, the import would
///   be ambiguous and fail to link (no read produces a value);
/// - the declaring module is no declaration file (its declarations are ambient), and its
///   summary has a `const` line for the name ([`ConstantQuery::answer`]), or (#134) `inplace`
///   lines: the props the component inserts in place ([`ConstantQuery::fact`], a [`Fact`]).
pub struct ConstantQuery<'q, R, S> {
    exports: Exports<'q, R, S>,
    /// The names a constant can be read under ([`constant_names`]): a non-relative import of
    /// another name is no answer, asked of no resolver and wanted worked out by no one. Built on
    /// the first such ask (in the host's cell when given: [`ConstantQuery::with_names`]), so a
    /// pass with none builds nothing.
    names: Option<std::sync::Arc<rustc_hash::FxHashSet<String>>>,
    shared: Option<&'q std::sync::OnceLock<std::sync::Arc<rustc_hash::FxHashSet<String>>>>,
    /// Which files are in no import cycle over a complete closure ([`ConstantQuery::acyclic`]),
    /// as the walk closed them.
    closure: Closure,
    /// The host's walk, kept across queries ([`ConstantQuery::sharing_closures`]).
    closures: Option<&'q std::sync::Mutex<Closures>>,
    /// Ruling UC's provider tags by the name they import ([`provider_index`]): built on the
    /// first hook question (in the host's cell when given: [`ConstantQuery::with_providers`]).
    providers: Option<std::sync::Arc<ProviderIndex>>,
    shared_providers: Option<&'q std::sync::OnceLock<std::sync::Arc<ProviderIndex>>>,
    /// [`ConstantQuery::reexports_esm`]'s answers, by the question: the importers of one
    /// export through a chain of barrels ask the same one (n importers over a chain of n were
    /// n² steps).
    esm_chains: FxHashMap<(FileId, Option<String>), Option<bool>>,
}

/// Ruling UC's provider tags of the project ([`solid_summary::Provider::Import`]), by the name
/// each imports: the files rendering one ([`provider_index`]).
pub type ProviderIndex = rustc_hash::FxHashMap<String, Vec<FileId>>;

/// The files of `graph` rendering a provider tag of an import, by the imported name: one pass
/// over the summaries.
pub fn provider_index<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
) -> ProviderIndex {
    let mut index = ProviderIndex::default();
    for file in graph.files() {
        solid_kernel::work::tick();
        let Some(summary) = summaries.summary(file) else {
            continue;
        };
        for provider in summary.providers() {
            if let solid_summary::Provider::Import { name, .. } = provider {
                let files = index.entry(name.clone()).or_default();
                if files.last() != Some(&file) {
                    files.push(file);
                }
            }
        }
    }
    index
}

/// What one summary adds to [`constant_names`]: its constants' names and its components' with
/// props in place ([`Summary::in_place`]), and its by-name
/// re-export renames as `imported\0name`, sorted. The names move only where these do.
pub fn name_keys(summary: &Summary) -> Vec<String> {
    let mut keys: Vec<String> = summary
        .constants()
        .iter()
        .map(|(name, _)| name.clone())
        .chain(
            summary
                .in_place_exports()
                .iter()
                .map(|(name, _)| name.clone()),
        )
        .chain(
            summary
                .exports()
                .iter()
                .filter_map(|export| match &export.binding {
                    Binding::ReExport {
                        imported: Imported::Name(imported),
                        ..
                    } if imported != &export.name => Some(format!("{imported}\0{}", export.name)),
                    _ => None,
                }),
        )
        .collect();
    keys.sort_unstable();
    keys
}

/// The names a constant (or a component's props in place, [`Fact`]) can be read under, over
/// every summary of the graph: each declared constant's (`Summary::constants`) and component's
/// (`Summary::in_place`), and to a fixpoint each by-name re-export's whose
/// imported name is one (`export { a as b } from`, `b` once `a` is). A star forwards a name
/// as it is. An answer is a declared constant reached through by-name hops and stars, each
/// hop's name in the set, so a name outside it has none.
pub fn constant_names<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
) -> rustc_hash::FxHashSet<String> {
    let mut names = rustc_hash::FxHashSet::default();
    let mut renames: Vec<(&str, &str)> = Vec::new();
    for file in graph.files() {
        let Some(summary) = summaries.summary(file) else {
            continue;
        };
        for (constant, _) in summary.constants() {
            names.insert(constant.clone());
        }
        for (component, _) in summary.in_place_exports() {
            names.insert(component.clone());
        }
        for export in summary.exports() {
            if let Binding::ReExport {
                imported: Imported::Name(imported),
                ..
            } = &export.binding
                && imported != &export.name
            {
                renames.push((imported.as_str(), export.name.as_str()));
            }
        }
    }
    // Each round adds a name or ends: at most one round per rename.
    loop {
        let before = names.len();
        for (from, to) in &renames {
            if names.contains(*from) && !names.contains(*to) {
                names.insert((*to).to_owned());
            }
        }
        if names.len() == before {
            return names;
        }
    }
}

impl<'q, R: Resolver, S: Summaries> ConstantQuery<'q, R, S> {
    pub fn new(graph: &'q ModuleGraph<R>, summaries: &'q S) -> Self {
        let mut exports = Exports::new(graph, summaries);
        exports.constants = true;
        exports.targets = Some(rustc_hash::FxHashMap::default());
        exports.unique = Some(rustc_hash::FxHashMap::default());
        ConstantQuery {
            exports,
            names: None,
            shared: None,
            closure: Closure::default(),
            closures: None,
            providers: None,
            shared_providers: None,
            esm_chains: FxHashMap::default(),
        }
    }

    /// This query with [`ConstantQuery::acyclic`]'s walk kept in `closures` (a host's cell):
    /// what one query closed, the next asks no more, while the graph stays at the revision
    /// the walk read ([`ModuleGraph::revision`]) or the host drops only the files an edit may
    /// move ([`Closures::forget`]). The summaries must be the host's, the same for every query
    /// sharing the cell.
    pub fn sharing_closures(mut self, closures: &'q std::sync::Mutex<Closures>) -> Self {
        self.closures = Some(closures);
        self
    }

    /// This query with ruling UC's [`provider_index`] kept in `providers` (a host's cell, which
    /// it empties when a summary's provider tags change), built there on the first hook
    /// question.
    pub fn with_providers(
        mut self,
        providers: &'q std::sync::OnceLock<std::sync::Arc<ProviderIndex>>,
    ) -> Self {
        self.shared_providers = Some(providers);
        self
    }

    /// [`ConstantQuery::new`] with the [`constant_names`] kept in `names` (a host's cell, which
    /// it empties when a summary changes), built there on the first non-relative ask.
    pub fn with_names(
        graph: &'q ModuleGraph<R>,
        summaries: &'q S,
        names: &'q std::sync::OnceLock<std::sync::Arc<rustc_hash::FxHashSet<String>>>,
    ) -> Self {
        let mut query = ConstantQuery::new(graph, summaries);
        query.shared = Some(names);
        query
    }

    /// The paths [`Resolver::alias_targets`] proved for the non-relative `specifier` of
    /// `importer`, if this query asked it.
    pub fn asked_targets(&self, importer: FileId, specifier: &str) -> Option<&[String]> {
        match self.exports.aliases.get(&importer)?.get(specifier)? {
            Alias::Proven { targets, .. } => Some(targets),
            Alias::Opaque => None,
        }
    }

    /// What `import { name } from "specifier"` (`"default"` for a default import), written in
    /// `importer`, reads, when proven: [`ConstantQuery::fact`]'s constant.
    pub fn answer(&mut self, importer: FileId, specifier: &str, name: &str) -> Option<Constant> {
        match self.fact(importer, specifier, name)? {
            Fact::Constant(constant) => Some(constant),
            Fact::InPlace(_) | Fact::IsServer | Fact::Hoisted | Fact::Evaluated | Fact::Hook => {
                None
            }
        }
    }

    /// What the summaries prove of `import { name } from "specifier"` (`"default"` for a
    /// default import), written in `importer`: the constant it reads, or the props the
    /// component it names inserts in place (#134), under the same resolution.
    pub fn fact(&mut self, importer: FileId, specifier: &str, name: &str) -> Option<Fact> {
        solid_kernel::work::tick();
        if let Some(name) = name.strip_prefix(HOOK) {
            return self.provided_hook(importer, specifier, name);
        }
        if let Some(name) = name.strip_prefix(INITIALIZED) {
            return self.initialized(importer, specifier, name);
        }
        if !relative_specifier(specifier) {
            let (graph, summaries) = (self.exports.graph, self.exports.summaries);
            let shared = self.shared;
            let names = self.names.get_or_insert_with(|| match shared {
                Some(cell) => std::sync::Arc::clone(
                    cell.get_or_init(|| std::sync::Arc::new(constant_names(graph, summaries))),
                ),
                None => std::sync::Arc::new(constant_names(graph, summaries)),
            });
            if !names.contains(name) {
                return None;
            }
            return self.aliased_answer(importer, specifier, name);
        }
        // The import's own step is asked whether it names one file only once a constant is
        // found (most imports are none: no look at the disk for them).
        let Target::File(imported) = self.exports.target(importer, specifier) else {
            return None;
        };
        let constant = self.constant(imported, name)?;
        self.exports
            .unique(importer, specifier, imported)
            .then_some(constant)
    }

    /// [`ConstantQuery::answer`] through an alias ([`Resolver::alias_targets`]): the graph's
    /// target is one of the files the hosts may load (each target naming one file), and each
    /// of those files' declarations holds the same constant. Where the hosts' conditions pick
    /// different files (`browser`, `node`), a read is one of them whichever host built it.
    fn aliased_answer(&mut self, importer: FileId, specifier: &str, name: &str) -> Option<Fact> {
        // Not an alias proven for every host: no step (and no resolution wanted, below).
        let Target::File(imported) = self.exports.target(importer, specifier) else {
            return None;
        };
        let constant = self.constant(imported, name)?;
        // Only once a constant is found: the targets on disk.
        let files = self.exports.alias_files(importer, specifier)?;
        let graph = self.exports.graph;
        let imported_path = graph.path(imported)?;
        if !files.iter().any(|file| file == imported_path) {
            return None;
        }
        for file in &files {
            if file == imported_path {
                continue;
            }
            let other = graph.file(file)?;
            if self.constant(other, name)? != constant {
                return None;
            }
        }
        Some(constant)
    }

    /// What `file` exports as `name` ([`Summary::fact`]), through its re-exports, when proven
    /// (no type, no server reference, no declaration file).
    fn constant(&mut self, file: FileId, name: &str) -> Option<Fact> {
        let Resolved::Export { file, name, kind } = self.exports.resolve(file, name) else {
            return self
                .reexports_is_server(file, name)
                .then_some(Fact::IsServer);
        };
        // A type has no value; a `"use server"` module's export is a server reference on the
        // client (a function), whatever its declaration holds.
        if matches!(kind, ExportKind::Type | ExportKind::ServerFunction) {
            return None;
        }
        let path = self.exports.graph.path(file)?;
        if solid_summary::constants::is_declaration_file(path) {
            return None;
        }
        self.exports.summaries.summary(file)?.fact(&name)
    }
}

/// The prefix of the name an importer asks [`ConstantQuery::fact`] under for its import's
/// binding being initialized ([`ConstantQuery::initialized`]): the store keys every answer a
/// file's checks read by (specifier, name), so this question rides on them (recorded, cached,
/// asked again when the summaries or the graph move). An export spelled so is asked as this
/// question (its constant is then no answer: a loss, never a wrong one).
pub const INITIALIZED: &str = "\0initialized\0";

/// The name [`ConstantQuery::fact`] answers `name`'s binding being initialized under.
pub fn initialized_key(name: &str) -> String {
    format!("{INITIALIZED}{name}")
}

/// The prefix of the name an importer asks [`ConstantQuery::fact`] under for ruling UC's
/// question about its import's plain call ([`ConstantQuery::provided_hook`]). It starts with
/// [`INITIALIZED`]: the answer rests on the graph past the importer as that one does (and on
/// every module's provider tags), so the host asks every file reading one again on every change
/// (`Project::reconstant`).
pub const HOOK: &str = "\0initialized\0\0hook\0";

/// The name [`ConstantQuery::fact`] answers ruling UC's question about `name`'s call under.
pub fn hook_key(name: &str) -> String {
    format!("{HOOK}{name}")
}

/// Whether `path` has a `node_modules` segment: an installed package's file.
fn in_node_modules(path: &str) -> bool {
    path.split('/').any(|segment| segment == "node_modules")
}

/// What [`ConstantQuery::acyclic`]'s walk knows of each file it reached.
#[derive(Default)]
struct Closure {
    marks: rustc_hash::FxHashMap<FileId, Mark>,
    next: u32,
}

/// [`ConstantQuery::acyclic`]'s walk kept by a host across queries and edits
/// ([`ConstantQuery::sharing_closures`]): each file's mark is a function of what the file
/// reaches through the graph's edges (their targets, the files' summaries and scan errors, the
/// resolver's answers about them), so an edit moves the marks of the files that reach a file
/// it changed alone ([`Closures::forget`]). Valid at one graph revision
/// ([`ModuleGraph::revision`]): asked at another, emptied first.
#[derive(Default)]
pub struct Closures {
    revision: Option<u64>,
    closure: Closure,
}

impl Closures {
    /// Empties the walk unless it was made at `revision`, then keeps it for `revision`.
    fn at(&mut self, revision: u64) {
        if self.revision != Some(revision) {
            self.closure = Closure::default();
            self.revision = Some(revision);
        }
    }

    /// Whether no file is marked (nothing for [`Closures::forget`] to drop).
    pub fn is_empty(&self) -> bool {
        self.closure.marks.is_empty()
    }

    /// Forgets every file's mark.
    pub fn clear(&mut self) {
        self.revision = None;
        self.closure = Closure::default();
    }

    /// The edit from the graph at `before` to the one at `after` moved what `files` reach and
    /// nothing else: their marks are dropped, the others kept for `after`. A walk made at
    /// another revision than `before` is emptied.
    pub fn forget(&mut self, before: u64, after: u64, files: impl IntoIterator<Item = FileId>) {
        if self.revision != Some(before) {
            self.clear();
            return;
        }
        for file in files {
            self.closure.marks.remove(&file);
        }
        self.revision = Some(after);
    }
}

#[derive(Clone, Copy)]
enum Mark {
    /// On the walk's stack: Tarjan's index and low link.
    Open { index: u32, low: u32 },
    /// Its component closed: whether every module it reaches lists its imports, each named
    /// alike under every host (`complete`), and whether it is in no import cycle (`alone`).
    Closed { complete: bool, alone: bool },
}

/// One import of a module, as [`ConstantQuery::acyclic`]'s walk reads it.
enum Edge {
    /// It loads nothing that can import a module of the project: an installed package, an
    /// asset, a builtin.
    Leaf,
    /// It loads this project module.
    Module(FileId),
    /// It may load a module the walk cannot see.
    Unknown,
}

impl<R: Resolver, S: Summaries> ConstantQuery<'_, R, S> {
    /// Whether the binding `import { name } from "specifier"` reads (`"*"`: a namespace import)
    /// is initialized wherever `importer`'s code reads it ([`Fact::Hoisted`],
    /// [`Fact::Evaluated`]; research F1, the read alone):
    ///
    /// - the importer, the module the specifier names, and every module the name's re-exports
    ///   and stars visit on the way are project ES modules ([`Summary::esm`]: no CommonJS
    ///   interop, where a bundler compiles the read to a member read of an `exports` object,
    ///   which may run a getter), none a declaration file or a `"use server"` module, each step
    ///   to the one file every host loads ([`Exports::step`]);
    /// - [`Fact::Hoisted`]: the binding is a function declaration's ([`Summary::hoisted`]) and
    ///   no step is an `export default <expression>`'s (that binding is set when its statement
    ///   runs, [`Summary::snapshot_default`]). Instantiation initializes it before any module
    ///   of the graph runs, so even inside an import cycle;
    /// - [`Fact::Evaluated`]: the importer is in no import cycle over a complete closure
    ///   ([`ConstantQuery::acyclic`]), so every module it reaches finishes running before any
    ///   of its code runs (none of them can reach a function of it). For a namespace import,
    ///   every module its re-exports and stars visit is a project ES module.
    pub fn initialized(&mut self, importer: FileId, specifier: &str, name: &str) -> Option<Fact> {
        if !self.esm_file(importer) {
            return None;
        }
        let Target::File(imported) = self.exports.step(importer, specifier) else {
            return None;
        };
        if name == "*" {
            self.reexports_esm(imported, None)?;
            return self.acyclic(importer).then_some(Fact::Evaluated);
        }
        let snapshot = self.reexports_esm(imported, Some(name))?;
        let Resolved::Export { file, name, kind } = self.exports.resolve(imported, name) else {
            return None;
        };
        if matches!(kind, ExportKind::Type | ExportKind::ServerFunction) {
            return None;
        }
        if !snapshot && self.exports.summaries.summary(file)?.hoisted(&name) {
            return Some(Fact::Hoisted);
        }
        self.acyclic(importer).then_some(Fact::Evaluated)
    }

    /// Ruling UC: whether a plain call with no argument of the import `name` of `specifier`,
    /// written in `importer`, reads an exported context hook ([`Fact::Hook`]):
    ///
    /// - the importer is in no import cycle over a complete closure
    ///   ([`ConstantQuery::acyclic`]): the hook's module finished running before any of the
    ///   importer's code runs (its module-level bindings are initialized; the importer's
    ///   checks add the loader premise, as for [`Fact::Evaluated`]);
    /// - the name resolves, through ES modules alone ([`ConstantQuery::initialized`]'s steps),
    ///   to a declared export that the module's summary lists as a context hook
    ///   ([`Summary::hooks`]);
    /// - the hook's module's resolver sends Solid's specifiers to the installed packages
    ///   ([`Resolver::solid_redirects`]): its `useContext` and `createContext` are Solid's;
    /// - each context the hook reads is provided somewhere in the project: a provider tag of
    ///   the module's own ([`solid_summary::Provider::Local`]), or of an import, in any module
    ///   the host parsed, that resolves to the context's export ([`ProviderIndex`]).
    pub fn provided_hook(&mut self, importer: FileId, specifier: &str, name: &str) -> Option<Fact> {
        if !self.esm_file(importer) || !self.acyclic(importer) {
            return None;
        }
        let Target::File(imported) = self.exports.step(importer, specifier) else {
            return None;
        };
        self.reexports_esm(imported, Some(name))?;
        let Resolved::Export { file, name, kind } = self.exports.resolve(imported, name) else {
            return None;
        };
        if matches!(kind, ExportKind::Type | ExportKind::ServerFunction) || !self.esm_file(file) {
            return None;
        }
        let graph = self.exports.graph;
        if !graph
            .resolver()
            .solid_redirects(graph.path(file)?)
            .is_empty()
        {
            return None;
        }
        let hooks: Vec<solid_summary::Hook> =
            self.exports.summaries.summary(file)?.hooks(&name).to_vec();
        if hooks.is_empty() {
            return None;
        }
        for hook in &hooks {
            if !self.provided(file, hook) {
                return None;
            }
        }
        Some(Fact::Hook)
    }

    /// Whether a provider of `hook`'s context, declared in `file`, is rendered in the project
    /// ([`ConstantQuery::provided_hook`]).
    fn provided(&mut self, file: FileId, hook: &solid_summary::Hook) -> bool {
        let summary = self.exports.summaries.summary(file);
        if summary.is_some_and(|summary| {
            summary
                .providers()
                .contains(&solid_summary::Provider::Local(hook.context.clone()))
        }) {
            return true;
        }
        let (graph, summaries) = (self.exports.graph, self.exports.summaries);
        let shared = self.shared_providers;
        let index = std::sync::Arc::clone(self.providers.get_or_insert_with(|| match shared {
            Some(cell) => std::sync::Arc::clone(
                cell.get_or_init(|| std::sync::Arc::new(provider_index(graph, summaries))),
            ),
            None => std::sync::Arc::new(provider_index(graph, summaries)),
        }));
        for exported in &hook.exported {
            for &provider in index.get(exported).map(Vec::as_slice).unwrap_or_default() {
                solid_kernel::work::tick();
                let Some(summary) = self.exports.summaries.summary(provider) else {
                    continue;
                };
                let specifiers: Vec<String> = summary
                    .providers()
                    .iter()
                    .filter_map(|tag| match tag {
                        solid_summary::Provider::Import { specifier, name } if name == exported => {
                            Some(specifier.clone())
                        }
                        _ => None,
                    })
                    .collect();
                for specifier in specifiers {
                    let Target::File(target) = self.exports.step(provider, &specifier) else {
                        continue;
                    };
                    if let Resolved::Export {
                        file: declared,
                        name,
                        ..
                    } = self.exports.resolve(target, exported)
                        && declared == file
                        && hook.exported.contains(&name)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether `file` is a project ES module with a summary ([`Summary::esm`]), no declaration
    /// file and no `"use server"` module.
    fn esm_file(&self, file: FileId) -> bool {
        let graph = self.exports.graph;
        graph.path(file).is_some_and(|path| {
            !in_node_modules(path) && !solid_summary::constants::is_declaration_file(path)
        }) && self
            .exports
            .summaries
            .summary(file)
            .is_some_and(|summary| summary.esm() && !summary.server())
    }

    /// Every module the export `name` of `file` (every export, `None`) is forwarded through
    /// is an [`ConstantQuery::esm_file`], each step to one file: whether some step is an
    /// `export default <expression>` of an import ([`Summary::snapshot_default`]); `None`
    /// otherwise. Over-approximated: every star of a module without the name is visited.
    fn reexports_esm(&mut self, file: FileId, name: Option<&str>) -> Option<bool> {
        let key = (file, name.map(str::to_owned));
        if let Some(&answer) = self.esm_chains.get(&key) {
            return answer;
        }
        let answer = self.reexports_esm_walk(file, name);
        self.esm_chains.insert(key, answer);
        answer
    }

    fn reexports_esm_walk(&mut self, file: FileId, name: Option<&str>) -> Option<bool> {
        let mut stack: Vec<(FileId, Option<String>)> = vec![(file, name.map(str::to_owned))];
        let mut seen: FxHashSet<(FileId, Option<String>)> = FxHashSet::default();
        let mut snapshot = false;
        while let Some((file, name)) = stack.pop() {
            solid_kernel::work::tick();
            if !seen.insert((file, name.clone())) {
                continue;
            }
            if !self.esm_file(file) {
                return None;
            }
            let summary = self.exports.summaries.summary(file)?;
            let mut next: Vec<(String, Option<String>)> = Vec::new();
            let forwarded = |imported: &Imported| match imported {
                Imported::Name(imported) => Some(imported.clone()),
                Imported::Namespace => None,
            };
            match &name {
                Some(name) => match summary.export(name).map(|export| &export.binding) {
                    Some(Binding::Local(_)) => {}
                    Some(Binding::ReExport {
                        specifier,
                        imported,
                    }) => {
                        snapshot |= name == "default" && summary.snapshot_default();
                        next.push((specifier.clone(), forwarded(imported)));
                    }
                    // `export *` forwards no default.
                    None if name != "default" => next.extend(
                        summary
                            .stars()
                            .iter()
                            .map(|star| (star.clone(), Some(name.clone()))),
                    ),
                    None => {}
                },
                None => {
                    for export in summary.exports() {
                        if let Binding::ReExport {
                            specifier,
                            imported,
                        } = &export.binding
                        {
                            next.push((specifier.clone(), forwarded(imported)));
                        }
                    }
                    next.extend(summary.stars().iter().map(|star| (star.clone(), None)));
                }
            }
            for (specifier, name) in next {
                let Target::File(target) = self.exports.step(file, &specifier) else {
                    return None;
                };
                stack.push((target, name));
            }
        }
        Some(snapshot)
    }

    /// Whether `file` is in no import cycle over a complete closure: every module it reaches
    /// (through every import but a type-only one, dynamic ones included) is
    ///
    /// - an installed package's file, or a specifier the resolver finds installed under
    ///   `node_modules` ([`ModuleGraph::deferred`], [`ModuleGraph::unloaded`]): a package
    ///   imports no module of the project (premise: no bundler alias sends an installed
    ///   package's name into the project, which the host checks where it attests the loader:
    ///   `builds::compile::root_compile`);
    /// - an asset or a stylesheet the resolver finds on disk under a relative specifier
    ///   ([`crate::Resolution::External`]; a relative import of a missing file is
    ///   [`crate::Resolution::Unresolved`], and leaves the closure incomplete) (no
    ///   query: `?raw`, `?worker` are a plugin's; no `/src/x`, which Vite resolves from its
    ///   root, the resolver from the disk's), a `node:` builtin, or one of Solid's
    ///   packages (whose identity the module's resolver keeps: below), none of which imports a
    ///   module of the project. Any other specifier the resolver does not send to a project
    ///   file (a virtual module, a URL, a package that resolves to nothing, which an alias
    ///   may resolve) leaves the closure incomplete;
    /// - or a project module whose import list is complete: it parsed, it imports nothing
    ///   its list does not name ([`Summary::hidden`]), its resolver sends Solid's specifiers
    ///   to the installed packages (Solid's compiler adds an import of `@solidjs/web` to a
    ///   module with JSX: [`Resolver::solid_redirects`]), and each import resolves to the one
    ///   file every host loads ([`Exports::unique`], [`Exports::alias_files`]);
    ///
    /// and none of them reaches `file` back, nor does `file` import itself. Then each module
    /// `file` reaches finishes running before `file` starts (the specification's evaluation
    /// order, Rolldown's, Vite's module runner's), and no function of `file` exists before
    /// `file` starts but in a module that imports it, which none of those does: no code of
    /// `file` runs before them.
    ///
    /// One walk (Tarjan's algorithm, iteratively) over what the question reaches, kept for the
    /// query: each file's imports are read once per query.
    pub fn acyclic(&mut self, file: FileId) -> bool {
        // The host's walk, while it was made on this graph (a panic below leaves it empty).
        let mut kept = self.closures.map(|closures| {
            let mut kept = closures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            kept.at(self.exports.graph.revision());
            std::mem::swap(&mut self.closure, &mut kept.closure);
            kept
        });
        if !matches!(self.closure.marks.get(&file), Some(Mark::Closed { .. })) {
            self.close(file);
        }
        let acyclic = matches!(
            self.closure.marks.get(&file),
            Some(Mark::Closed {
                complete: true,
                alone: true
            })
        );
        if let Some(kept) = &mut kept {
            std::mem::swap(&mut self.closure, &mut kept.closure);
        }
        acyclic
    }

    /// Tarjan's walk from `root`, closing every component it reaches.
    fn close(&mut self, root: FileId) {
        struct Frame {
            file: FileId,
            edges: Vec<FileId>,
            at: usize,
            /// Its own imports complete, and every component it reaches outside its own.
            complete: bool,
            looped: bool,
        }
        // Every file a walk opened is closed when it ends: the indexes order the open ones.
        self.closure.next = 0;
        let mut frames: Vec<Frame> = Vec::new();
        let mut stack: Vec<FileId> = Vec::new();
        let open =
            |query: &mut Self, file: FileId, frames: &mut Vec<Frame>, stack: &mut Vec<FileId>| {
                let index = query.closure.next;
                query.closure.next += 1;
                query
                    .closure
                    .marks
                    .insert(file, Mark::Open { index, low: index });
                stack.push(file);
                let (edges, complete) = match query.edges(file) {
                    Some(edges) => (edges, true),
                    None => (Vec::new(), false),
                };
                let looped = edges.contains(&file);
                frames.push(Frame {
                    file,
                    edges,
                    at: 0,
                    complete,
                    looped,
                });
            };
        open(self, root, &mut frames, &mut stack);
        while let Some(frame) = frames.last_mut() {
            solid_kernel::work::tick();
            if frame.at < frame.edges.len() {
                let next = frame.edges[frame.at];
                frame.at += 1;
                match self.closure.marks.get(&next).copied() {
                    None => open(self, next, &mut frames, &mut stack),
                    Some(Mark::Open { index, .. }) => {
                        let file = frame.file;
                        if let Some(Mark::Open { low, .. }) = self.closure.marks.get_mut(&file) {
                            *low = (*low).min(index);
                        }
                    }
                    Some(Mark::Closed { complete, .. }) => frame.complete &= complete,
                }
                continue;
            }
            let frame = frames.pop().expect("a frame");
            let Some(Mark::Open { index, low }) = self.closure.marks.get(&frame.file).copied()
            else {
                unreachable!("an open file")
            };
            if let Some(parent) = frames.last_mut() {
                let parent_file = parent.file;
                if let Some(Mark::Open {
                    low: parent_low, ..
                }) = self.closure.marks.get_mut(&parent_file)
                {
                    *parent_low = (*parent_low).min(low);
                }
            }
            // A member that roots no component: its completeness is its component's, carried
            // up the walk's tree to the member that roots it (every member of a component is
            // below its root, through members only).
            let complete = frame.complete;
            if low != index {
                if let Some(parent) = frames.last_mut() {
                    parent.complete &= complete;
                }
                continue;
            }
            let start = stack
                .iter()
                .rposition(|&member| member == frame.file)
                .expect("on the stack");
            let members: Vec<FileId> = stack.drain(start..).collect();
            let alone = members.len() == 1 && !frame.looped;
            for member in members {
                self.closure
                    .marks
                    .insert(member, Mark::Closed { complete, alone });
            }
            if let Some(parent) = frames.last_mut() {
                parent.complete &= complete;
            }
        }
    }

    /// The project modules `file` imports ([`ConstantQuery::acyclic`]'s edges), or `None`
    /// where its imports are not complete.
    fn edges(&mut self, file: FileId) -> Option<Vec<FileId>> {
        let graph = self.exports.graph;
        let path = graph.path(file)?;
        if in_node_modules(path) || graph.error(file).is_some() {
            return None;
        }
        let summary = self.exports.summaries.summary(file)?;
        if summary.hidden() || !graph.resolver().solid_redirects(path).is_empty() {
            return None;
        }
        let deferred: FxHashSet<&str> = graph
            .deferred(file)
            .map(|record| record.specifier.as_str())
            .collect();
        let installed: FxHashSet<&str> = graph
            .unloaded(file)
            .filter(|(_, answer)| in_node_modules(answer))
            .map(|(record, _)| record.specifier.as_str())
            .collect();
        let mut edges = Vec::new();
        let records: Vec<(String, Target)> = graph
            .imports(file)
            .filter(|(record, _)| record.kind != ImportKind::TypeOnly)
            .map(|(record, target)| (record.specifier.clone(), target))
            .collect();
        for (specifier, target) in records {
            solid_kernel::work::tick();
            let edge = if specifier.contains('?') || specifier.starts_with('/') {
                // A query is a plugin's. `/src/x` is a path from Vite's root, which the
                // resolver reads from the disk's (no file there: `Target::External`).
                Edge::Unknown
            } else if relative_specifier(&specifier) {
                match target {
                    Target::File(next) => self.module_edge(file, &specifier, next),
                    // A file on disk the resolver reads as no module (a stylesheet, an asset,
                    // JSON); a path naming no file is unresolved (`Resolution::External`).
                    Target::External => Edge::Leaf,
                    Target::Unresolved if installed.contains(specifier.as_str()) => Edge::Leaf,
                    Target::Unresolved => Edge::Unknown,
                }
            } else {
                match target {
                    Target::File(next) => self.module_edge(file, &specifier, next),
                    Target::Unresolved
                        if deferred.contains(specifier.as_str())
                            || installed.contains(specifier.as_str()) =>
                    {
                        Edge::Leaf
                    }
                    Target::External
                        if specifier.starts_with("node:")
                            || solid_semantic::is_solid_module(&specifier) =>
                    {
                        Edge::Leaf
                    }
                    Target::External | Target::Unresolved => Edge::Unknown,
                }
            };
            match edge {
                Edge::Leaf => {}
                Edge::Module(next) => edges.push(next),
                Edge::Unknown => return None,
            }
        }
        Some(edges)
    }

    /// An import of `file` the graph resolves to `next`: an installed package's file, or a
    /// project module every host loads for it.
    fn module_edge(&mut self, file: FileId, specifier: &str, next: FileId) -> Edge {
        let graph = self.exports.graph;
        if graph.path(next).is_some_and(in_node_modules) {
            return Edge::Leaf;
        }
        let one = if relative_specifier(specifier) {
            self.exports.unique(file, specifier, next)
        } else {
            self.exports.aliased(file, specifier) && self.exports.unique(file, specifier, next)
        };
        if one {
            Edge::Module(next)
        } else {
            Edge::Unknown
        }
    }
}
