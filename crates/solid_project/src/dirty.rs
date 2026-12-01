//! The dirty set of an edit: the changed files and their transitive importers, visited
//! dependencies first, with the hook where D8's summary-hash cutoff plugs in.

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
    /// Cost: linear in the importers reachable from the roots (the upper bound), then one
    /// strongly connected components pass over them so that each file is decided after its
    /// dependencies. A cycle is decided as a unit: if any member's summary changed (or a file
    /// it imports from outside the cycle did) every member is dirty and counts as changed
    /// (members may re-export each other); when none did, only its roots are dirty.
    pub fn dirty(&self, roots: &[FileId], mut cutoff: impl Cutoff) -> DirtySet {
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
        let components = tarjan(&dependencies);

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

/// Tarjan's strongly connected components, iterative. Emits a component only after every
/// component it reaches: with edges importer → dependency, dependencies first.
fn tarjan(edges: &[Vec<u32>]) -> Vec<Vec<u32>> {
    const UNSET: u32 = u32::MAX;
    let n = edges.len();
    let mut index = vec![UNSET; n];
    let mut low = vec![0u32; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut calls: Vec<(u32, usize)> = Vec::new();
    let mut counter = 0u32;
    let mut components = Vec::new();
    for start in 0..n as u32 {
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
            if let Some(&w) = edges[v_index].get(*next) {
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
                let mut component = Vec::new();
                loop {
                    let w = stack.pop().expect("v is on the stack");
                    on_stack[w as usize] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                components.push(component);
            }
        }
    }
    components
}

#[cfg(test)]
mod tests {
    use super::tarjan;

    #[test]
    fn components_come_dependencies_first() {
        // 0 → 1 → 2 → 1, 2 → 3, 4 → 0
        let edges = vec![vec![1], vec![2], vec![1, 3], vec![], vec![0]];
        let mut components = tarjan(&edges);
        for component in &mut components {
            component.sort_unstable();
        }
        assert_eq!(components, vec![vec![3], vec![1, 2], vec![0], vec![4]]);
    }
}
