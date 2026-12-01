//! The lazy dirty walk against the eager one it replaced: the same files dirty and cut, the
//! same files asked, and an order that is dependencies first with each cycle together by id.

#![allow(dead_code)] // each test crate uses part of it

use std::collections::BTreeSet;

use solid_project::{DirtySet, FileId, ModuleGraph, Resolver};

/// Runs both walks with the same answers and compares them; returns the lazy walk's set.
pub fn compare<R: Resolver>(
    graph: &ModuleGraph<R>,
    roots: &[FileId],
    answer: impl Fn(FileId) -> bool,
    context: &str,
) -> DirtySet {
    let (mut lazy_asked, mut eager_asked) = (Vec::new(), Vec::new());
    let lazy = graph.dirty(roots, |file| {
        lazy_asked.push(file);
        answer(file)
    });
    let eager = graph.dirty_eager(roots, |file| {
        eager_asked.push(file);
        answer(file)
    });
    let set = |files: &[FileId]| files.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(
        set(&lazy.files),
        set(&eager.files),
        "{context}: dirty files"
    );
    assert_eq!(set(&lazy.cut), set(&eager.cut), "{context}: cut files");
    assert_eq!(
        set(&lazy_asked),
        set(&eager_asked),
        "{context}: asked files"
    );
    assert_eq!(
        lazy.files.len(),
        set(&lazy.files).len(),
        "{context}: repeats"
    );
    assert_eq!(lazy.cut.len(), eager.cut.len(), "{context}: cut repeats");
    assert_eq!(
        lazy_asked.len(),
        eager_asked.len(),
        "{context}: asked twice"
    );
    dependencies_first(graph, &lazy.files, &format!("{context}: lazy files"));
    dependencies_first(graph, &lazy_asked, &format!("{context}: lazy asked"));
    dependencies_first(graph, &eager.files, &format!("{context}: eager files"));
    lazy
}

/// Every file after the files it depends on (transitively), except its own cycle's members,
/// which come together and by id.
pub fn dependencies_first<R: Resolver>(graph: &ModuleGraph<R>, files: &[FileId], context: &str) {
    let reach: Vec<BTreeSet<FileId>> = files
        .iter()
        .map(|&file| {
            let mut seen = BTreeSet::new();
            let mut stack = vec![file];
            while let Some(next) = stack.pop() {
                for &dependency in graph.dependencies(next) {
                    if seen.insert(dependency) {
                        stack.push(dependency);
                    }
                }
            }
            seen
        })
        .collect();
    for i in 0..files.len() {
        for j in i + 1..files.len() {
            let (early, late) = (files[i], files[j]);
            let early_needs_late = reach[i].contains(&late);
            let late_needs_early = reach[j].contains(&early);
            if early_needs_late && !late_needs_early {
                panic!("{context}: {early:?} before its dependency {late:?} in {files:?}");
            }
            if early_needs_late && late_needs_early {
                assert!(early < late, "{context}: a cycle not by id in {files:?}");
                for k in i + 1..j {
                    assert!(
                        reach[k].contains(&early) && reach[i].contains(&files[k]),
                        "{context}: a cycle split in {files:?}"
                    );
                }
            }
        }
    }
}
