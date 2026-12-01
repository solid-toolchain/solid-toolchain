//! The dirty set of an edit: the changed files and their transitive importers, visited
//! dependencies first, with the hook where D8's summary-hash cutoff plugs in.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::collections::hash_map::Entry;

use rustc_hash::FxHashMap;

use crate::graph::{FileId, ModuleGraph};
use crate::resolve::Resolver;

/// Decides whether a dirty file's importers must be rechecked too.
///
/// The walk calls [`Cutoff::summary_changed`] once for each dirty file, after every dirty file
/// it imports (dependencies first; the members of an import cycle one after the other). The
/// hook rechecks the file and answers whether what its importers read of it changed. Under
/// D8 that is "re-summarize the module and compare the summary's hash with the stored one";
/// until then it is [`NoCutoff`]: always changed, so the dirty set is the roots and every
/// transitive importer.
pub trait Cutoff {
    fn summary_changed(&mut self, file: FileId) -> bool;
}

/// Every dirty file's summary counts as changed.
pub struct NoCutoff;

impl Cutoff for NoCutoff {
    fn summary_changed(&mut self, _: FileId) -> bool {
        true
    }
}

impl<F: FnMut(FileId) -> bool> Cutoff for F {
    fn summary_changed(&mut self, file: FileId) -> bool {
        self(file)
    }
}

/// The result of [`ModuleGraph::dirty`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirtySet {
    /// The files to recheck, dependencies first (an import cycle's members together, by id).
    pub files: Vec<FileId>,
    /// The dirty files whose summary the cutoff found unchanged: propagation stopped there.
    pub cut: Vec<FileId>,
}

impl DirtySet {
    pub fn contains(&self, file: FileId) -> bool {
        self.files.contains(&file)
    }
}

impl<R: Resolver> ModuleGraph<R> {
    /// The files an edit makes stale: `roots` (a [`crate::Change`]'s) and, transitively, the
    /// importers of every file whose summary `cutoff` reports changed.
    ///
    /// A cycle is decided as a unit: if any member's summary changed (or a file it imports
    /// from outside the cycle did) every member is dirty and counts as changed (members may
    /// re-export each other); when none did, only its roots are dirty.
    ///
    /// Cost: the files the cutoff lets through and their importers, nothing past them. The
    /// walk goes through the graph's import cycles and a dependencies-first order of them,
    /// which the graph keeps across edits that leave it valid (a body edit, an export
    /// change, an import of a file earlier in the order) and builds again, in one pass over
    /// the whole graph, on the first walk after an edit that does not (an import cycle made
    /// or broken, an import against the order, a new file imported). A walk from many roots
    /// with no order built (a project's load) is [`ModuleGraph::dirty_eager`]'s instead.
    /// The same files are dirty, and cut, as [`ModuleGraph::dirty_eager`]'s; the order is
    /// dependencies first with each cycle's members together by id, but files that do not
    /// depend on each other may come in another order.
    pub fn dirty(&self, roots: &[FileId], cutoff: impl Cutoff) -> DirtySet {
        if self.built_order().is_none() {
            let live = roots
                .iter()
                .filter(|&&root| self.path(root).is_some())
                .count();
            // Building the order costs a pass over the whole graph; a walk from this many
            // roots is about one either way, and the next keystroke builds it.
            if live > EAGER_ROOTS && live.saturating_mul(EAGER_SHARE) >= self.len() {
                return self.dirty_eager(roots, cutoff);
            }
        }
        self.dirty_in_order(self.order(), roots, cutoff)
    }

    fn dirty_in_order(&self, order: &Order, roots: &[FileId], mut cutoff: impl Cutoff) -> DirtySet {
        // A component waiting to be decided, by rank: one of its files, whether it holds a
        // root, and whether a component it imports changed.
        #[derive(Clone, Copy)]
        struct Waiting {
            file: FileId,
            rooted: bool,
            reached: bool,
        }
        let mut waiting: FxHashMap<u32, Waiting> = FxHashMap::default();
        // Ranks, smallest (dependencies) first: a component is decided after every component
        // it imports that the walk reached, since those rank below it, and nothing reached
        // later can rank below it (the walk only goes up, to importers).
        let mut queue: BinaryHeap<Reverse<u32>> = BinaryHeap::new();
        for &root in roots {
            if self.path(root).is_none() {
                continue;
            }
            let rank = order.rank(root);
            match waiting.entry(rank) {
                Entry::Occupied(mut entry) => entry.get_mut().rooted = true,
                Entry::Vacant(entry) => {
                    entry.insert(Waiting {
                        file: root,
                        rooted: true,
                        reached: false,
                    });
                    queue.push(Reverse(rank));
                }
            }
        }
        let mut set = DirtySet::default();
        while let Some(Reverse(rank)) = queue.pop() {
            let Waiting {
                file,
                rooted,
                reached,
            } = waiting[&rank];
            debug_assert!(rooted || reached);
            let single = [file];
            let members = order.members(rank).unwrap_or(&single);
            let mut any = false;
            for &member in members {
                any |= cutoff.summary_changed(member);
            }
            if !any && !reached {
                // See `dirty_eager`: a cycle with a root in it, where nothing changed, rechecks
                // its roots only.
                let roots = members.iter().filter(|member| roots.contains(member));
                set.files.extend(roots.clone());
                set.cut.extend(roots);
                continue;
            }
            set.files.extend_from_slice(members);
            if !any {
                set.cut.extend_from_slice(members);
                continue;
            }
            for &member in members {
                for &importer in self.importers(member) {
                    let above = order.rank(importer);
                    if above == rank {
                        continue;
                    }
                    debug_assert!(above > rank, "importers rank above their dependencies");
                    match waiting.entry(above) {
                        Entry::Occupied(mut entry) => entry.get_mut().reached = true,
                        Entry::Vacant(entry) => {
                            entry.insert(Waiting {
                                file: importer,
                                rooted: false,
                                reached: true,
                            });
                            queue.push(Reverse(above));
                        }
                    }
                }
            }
        }
        set
    }

    /// [`ModuleGraph::dirty`] as it was before the graph kept its order: it visits every
    /// importer reachable from the roots, orders them (strongly connected components over
    /// that set, dependencies first), then decides them. The same files are dirty and cut;
    /// the order among files that do not depend on each other may differ. Linear in the
    /// reachable importers. The tests compare the two; a project's load (many roots, no order
    /// built yet) takes this one.
    pub fn dirty_eager(&self, roots: &[FileId], mut cutoff: impl Cutoff) -> DirtySet {
        // 1. Everything the roots can reach through importers, in breadth-first order.
        let mut local: FxHashMap<FileId, u32> = FxHashMap::default();
        let mut nodes: Vec<FileId> = Vec::new();
        for &root in roots {
            if self.path(root).is_some() && !local.contains_key(&root) {
                local.insert(root, nodes.len() as u32);
                nodes.push(root);
            }
        }
        let mut next = 0;
        while next < nodes.len() {
            for &importer in self.importers(nodes[next]) {
                local.entry(importer).or_insert_with(|| {
                    nodes.push(importer);
                    (nodes.len() - 1) as u32
                });
            }
            next += 1;
        }
        let is_root: Vec<bool> = {
            let mut is_root = vec![false; nodes.len()];
            for root in roots {
                if let Some(&index) = local.get(root) {
                    is_root[index as usize] = true;
                }
            }
            is_root
        };
        // Edges importer → dependency, inside the reachable set.
        let dependencies: Vec<Vec<u32>> = nodes
            .iter()
            .map(|&file| {
                self.dependencies(file)
                    .iter()
                    .filter_map(|dependency| local.get(dependency).copied())
                    .collect()
            })
            .collect();

        // 2. Components, dependencies first.
        let mut components: Vec<Vec<u32>> = Vec::new();
        tarjan(
            nodes.len(),
            |node, index| dependencies[node as usize].get(index).copied(),
            |component| components.push(component.to_vec()),
        );

        // 3. Decide each component after the ones it imports.
        let mut component_of = vec![0u32; nodes.len()];
        for (index, component) in components.iter().enumerate() {
            for &node in component {
                component_of[node as usize] = index as u32;
            }
        }
        let mut changed = vec![false; components.len()];
        let mut set = DirtySet::default();
        for (index, component) in components.iter().enumerate() {
            let reached = component.iter().any(|&node| {
                dependencies[node as usize].iter().any(|&dependency| {
                    let other = component_of[dependency as usize] as usize;
                    other != index && changed[other]
                })
            });
            let rooted = component.iter().any(|&node| is_root[node as usize]);
            if !reached && !rooted {
                continue;
            }
            let mut members: Vec<FileId> =
                component.iter().map(|&node| nodes[node as usize]).collect();
            members.sort_unstable();
            let mut any = false;
            for &member in &members {
                any |= cutoff.summary_changed(member);
            }
            changed[index] = any;
            if !any && !reached {
                // A cycle with a root in it, where no member's summary changed and nothing it
                // imports from outside did: what the other members read is unchanged, so only
                // the roots are rechecked (a body edit of a module in an import cycle).
                let roots: Vec<FileId> = members
                    .iter()
                    .copied()
                    .filter(|member| roots.contains(member))
                    .collect();
                set.files.extend_from_slice(&roots);
                set.cut.extend_from_slice(&roots);
                continue;
            }
            set.files.extend_from_slice(&members);
            if !any {
                set.cut.extend_from_slice(&members);
            }
        }
        set
    }
}

/// A walk from more than [`EAGER_ROOTS`] roots and at least one root in [`EAGER_SHARE`] files,
/// with no order built, is the eager one (a project's load).
const EAGER_ROOTS: usize = 64;
const EAGER_SHARE: usize = 8;

/// The graph's strongly connected components (its import cycles) and a dependencies-first
/// order of them, by rank: a file's dependencies rank at or below it, at it only in its own
/// cycle. Built in one pass over the graph; kept by the edits that leave it valid.
pub(crate) struct Order {
    /// By file index (removed files included): its component's rank.
    rank: Vec<u32>,
    /// The components of two files or more, by rank: their members, sorted.
    cycles: FxHashMap<u32, Box<[FileId]>>,
    /// The rank a new file gets: above every other.
    next: u32,
}

impl Order {
    pub(crate) fn build<R: Resolver>(graph: &ModuleGraph<R>) -> Self {
        let count = graph.id_bound();
        let mut rank = vec![0u32; count];
        let mut cycles = FxHashMap::default();
        let mut next = 0u32;
        tarjan(
            count,
            |node, index| {
                graph
                    .dependencies(FileId(node))
                    .get(index)
                    .map(|file| file.0)
            },
            |component| {
                for &node in component {
                    rank[node as usize] = next;
                }
                if component.len() > 1 {
                    let mut members: Box<[FileId]> =
                        component.iter().map(|&node| FileId(node)).collect();
                    members.sort_unstable();
                    cycles.insert(next, members);
                }
                next += 1;
            },
        );
        Self { rank, cycles, next }
    }

    fn rank(&self, file: FileId) -> u32 {
        self.rank[file.index()]
    }

    /// A cycle's members, sorted; `None` for a component of one file.
    fn members(&self, rank: u32) -> Option<&[FileId]> {
        self.cycles.get(&rank).map(|members| &members[..])
    }

    /// A new file, importing nothing yet: it ranks above every other.
    pub(crate) fn insert(&mut self, file: FileId) {
        debug_assert_eq!(self.rank.len(), file.index());
        self.rank.push(self.next);
        self.next += 1;
    }

    /// Whether the order holds after `importer`'s edges changed: every file it now imports
    /// ranks at or below it (no import against the order, so no new cycle either), and it
    /// dropped no import inside its own cycle (which may break the cycle apart). A removed
    /// file's importers drop their imports of it, so a cycle that loses a member drops the
    /// order there.
    pub(crate) fn keeps(&self, importer: FileId, added: &[FileId], removed: &[FileId]) -> bool {
        let at = self.rank(importer);
        added.iter().all(|&file| self.rank(file) <= at)
            && !(self.cycles.contains_key(&at) && removed.iter().any(|&file| self.rank(file) == at))
    }
}

/// Tarjan's strongly connected components, iterative, over `count` nodes whose edges
/// `edge(node, index)` lists. Emits a component only after every component it reaches: with
/// edges importer → dependency, dependencies first.
fn tarjan(count: usize, edge: impl Fn(u32, usize) -> Option<u32>, mut emit: impl FnMut(&[u32])) {
    const UNSET: u32 = u32::MAX;
    let mut index = vec![UNSET; count];
    let mut low = vec![0u32; count];
    let mut on_stack = vec![false; count];
    let mut stack: Vec<u32> = Vec::new();
    let mut calls: Vec<(u32, usize)> = Vec::new();
    let mut counter = 0u32;
    for start in 0..count as u32 {
        if index[start as usize] != UNSET {
            continue;
        }
        index[start as usize] = counter;
        low[start as usize] = counter;
        counter += 1;
        stack.push(start);
        on_stack[start as usize] = true;
        calls.push((start, 0));
        while let Some(&mut (v, ref mut next)) = calls.last_mut() {
            let v_index = v as usize;
            if let Some(w) = edge(v, *next) {
                *next += 1;
                let w_index = w as usize;
                if index[w_index] == UNSET {
                    index[w_index] = counter;
                    low[w_index] = counter;
                    counter += 1;
                    stack.push(w);
                    on_stack[w_index] = true;
                    calls.push((w, 0));
                } else if on_stack[w_index] {
                    low[v_index] = low[v_index].min(index[w_index]);
                }
                continue;
            }
            calls.pop();
            if let Some(&(parent, _)) = calls.last() {
                low[parent as usize] = low[parent as usize].min(low[v_index]);
            }
            if low[v_index] == index[v_index] {
                let at = stack
                    .iter()
                    .rposition(|&w| w == v)
                    .expect("v is on the stack");
                for &w in &stack[at..] {
                    on_stack[w as usize] = false;
                }
                emit(&stack[at..]);
                stack.truncate(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tarjan;

    #[test]
    fn components_come_dependencies_first() {
        // 0 → 1 → 2 → 1, 2 → 3, 4 → 0
        let edges: Vec<Vec<u32>> = vec![vec![1], vec![2], vec![1, 3], vec![], vec![0]];
        let mut components: Vec<Vec<u32>> = Vec::new();
        tarjan(
            edges.len(),
            |node, index| edges[node as usize].get(index).copied(),
            |component| components.push(component.to_vec()),
        );
        for component in &mut components {
            component.sort_unstable();
        }
        assert_eq!(components, vec![vec![3], vec![1, 2], vec![0], vec![4]]);
    }
}
