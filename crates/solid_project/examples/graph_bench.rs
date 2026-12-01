//! Times the module graph on a synthetic project: 5,000 modules in 50 directories, each a small
//! Solid component importing four earlier modules (relative, across directories) and
//! `solid-js`. Best of 5 for builds, mean of many runs for edits:
//! `cargo run --release -p solid_project --example graph_bench [modules]`.

use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use solid_project::{FileId, ModuleGraph, NoCutoff, RelativeResolver, scan_imports};

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

const PER_DIR: usize = 100;

fn path(index: usize) -> String {
    format!("/app/src/d{}/m{}.tsx", index / PER_DIR, index)
}

fn specifier(from: usize, to: usize) -> String {
    if from / PER_DIR == to / PER_DIR {
        format!("./m{to}")
    } else {
        format!("../d{}/m{to}", to / PER_DIR)
    }
}

fn module(index: usize, imports: &[usize], salt: usize) -> String {
    let mut source = String::from("import { createSignal, For } from \"solid-js\";\n");
    for &import in imports {
        source.push_str(&format!(
            "import {{ M{import} }} from \"{}\";\n",
            specifier(index, import)
        ));
    }
    source.push_str(&format!(
        "\nexport function M{index}(props: {{ items: string[] }}) {{\n  const [count, setCount] = createSignal({salt});\n  return (\n    <section class=\"m{index}\">\n      <button onClick={{() => setCount(count() + 1)}}>{{count()}}</button>\n      <For each={{props.items}}>{{(item) => <span>{{item}}</span>}}</For>\n"
    ));
    for &import in imports {
        source.push_str(&format!("      <M{import} items={{props.items}} />\n"));
    }
    source.push_str("    </section>\n  );\n}\n");
    source
}

fn best_of_5(mut run: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .unwrap()
}

fn build(files: &[(String, String)]) -> ModuleGraph<RelativeResolver> {
    let mut graph = ModuleGraph::new(RelativeResolver::default());
    for (path, source) in files {
        graph.update(path, source);
    }
    graph
}

fn main() {
    let count: usize = std::env::args()
        .nth(1)
        .map_or(5_000, |arg| arg.parse().expect("a module count"));
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let imports: Vec<Vec<usize>> = (0..count)
        .map(|index| {
            let mut picks: Vec<usize> = (0..4.min(index)).map(|_| rng.below(index)).collect();
            picks.sort_unstable();
            picks.dedup();
            picks
        })
        .collect();
    let files: Vec<(String, String)> = (0..count)
        .map(|index| (path(index), module(index, &imports[index], 0)))
        .collect();
    let bytes: usize = files.iter().map(|(_, source)| source.len()).sum();
    let edges: usize = imports.iter().map(Vec::len).sum();
    println!(
        "{count} modules, {} KB, {edges} project edges (+{count} external)",
        bytes / 1024
    );

    let allocator = Allocator::default();
    let mut allocator = allocator;
    let scan = best_of_5(|| {
        for (path, source) in &files {
            scan_imports(&allocator, path, source).unwrap();
            allocator.reset();
        }
    });
    println!("scan only (parse + specifiers): {scan:.2?}");

    let forward = best_of_5(|| {
        build(&files);
    });
    println!("build, dependencies first:      {forward:.2?}");
    let reversed: Vec<(String, String)> = files.iter().rev().cloned().collect();
    let backward = best_of_5(|| {
        build(&reversed);
    });
    println!("build, importers first:         {backward:.2?}");
    let many = best_of_5(|| {
        let mut graph = ModuleGraph::new(RelativeResolver::default());
        graph.update_many(
            reversed
                .iter()
                .map(|(path, source)| (path.as_str(), source.as_str())),
        );
    });
    println!("build, update_many (any order): {many:.2?}");

    let mut graph = build(&files);
    println!("watches: {}", graph.watch_count());

    // The most imported module: an edit there dirties the most.
    let hub = graph
        .files()
        .max_by_key(|file| graph.importers(*file).len())
        .unwrap();
    let hub_index = (0..count)
        .find(|index| graph.file(&path(*index)) == Some(hub))
        .unwrap();
    println!(
        "hub {}: {} direct importers",
        path(hub_index),
        graph.importers(hub).len()
    );

    let runs = 2_000;
    let start = Instant::now();
    for run in 0..runs {
        let index = rng.below(count);
        graph.update(&path(index), &module(index, &imports[index], run + 1));
    }
    println!(
        "update, body edit (same edges):  {:.1?} mean",
        start.elapsed() / runs as u32
    );

    let start = Instant::now();
    for _ in 0..runs {
        let index = 1 + rng.below(count - 1);
        let mut changed = imports[index].clone();
        changed.push(rng.below(index));
        changed.sort_unstable();
        changed.dedup();
        graph.update(&path(index), &module(index, &changed, 0));
    }
    println!(
        "update, import edit (new edges): {:.1?} mean",
        start.elapsed() / runs as u32
    );
    let mut graph = build(&files);

    let leafward: Vec<FileId> = (0..runs).map(|_| FileId(rng.below(count) as u32)).collect();
    let start = Instant::now();
    let mut total = 0;
    for root in &leafward {
        total += graph.dirty(&[*root], NoCutoff).files.len();
    }
    println!(
        "dirty set, random file:          {:.1?} mean, {} files mean",
        start.elapsed() / runs as u32,
        total / runs
    );
    let hub_dirty = graph.dirty(&[hub], NoCutoff);
    let time = best_of_5(|| {
        graph.dirty(&[hub], NoCutoff);
    });
    println!(
        "dirty set, hub:                  {time:.1?}, {} files",
        hub_dirty.files.len()
    );

    let time = best_of_5(|| {
        graph.dirty_eager(&[hub], NoCutoff);
    });
    println!("dirty set, hub, eager walk:      {time:.1?}");

    // With the cutoff: a body edit (the root's summary unchanged: nothing past it) and an
    // export edit (the root's changed, its importers' not), the walk against the eager one.
    let mean = |roots: &[FileId], walk: &dyn Fn(FileId) -> usize| {
        let start = Instant::now();
        let total: usize = roots.iter().map(|&root| walk(root)).sum();
        (start.elapsed() / roots.len() as u32, total / roots.len())
    };
    let hubs = vec![hub; runs];
    for (name, roots) in [("random file", &leafward), ("hub", &hubs)] {
        let (time, files) = mean(roots, &|root| graph.dirty(&[root], |_| false).files.len());
        let (eager, _) = mean(roots, &|root| {
            graph.dirty_eager(&[root], |_| false).files.len()
        });
        println!(
            "cutoff, body edit, {name:<12} {time:.1?} mean against {eager:.1?} eager, {files} files"
        );
        let (time, files) = mean(roots, &|root| {
            graph.dirty(&[root], |file| file == root).files.len()
        });
        let (eager, _) = mean(roots, &|root| {
            graph.dirty_eager(&[root], |file| file == root).files.len()
        });
        println!(
            "cutoff, export edit, {name:<10} {time:.1?} mean against {eager:.1?} eager, {files} files"
        );
    }

    // An edit that changes edges, then its walk (an export edit's): the order is kept when
    // the new import ranks below the file, built again on the walk when not.
    let edits: Vec<(usize, Vec<usize>)> = (0..runs)
        .map(|_| {
            let index = 1 + rng.below(count - 1);
            let mut changed = imports[index].clone();
            changed.push(rng.below(index));
            changed.sort_unstable();
            changed.dedup();
            (index, changed)
        })
        .collect();
    for eager in [false, true] {
        let mut graph = build(&files);
        graph.dirty(&[hub], |_| false);
        let start = Instant::now();
        for (index, changed) in &edits {
            let change = graph.update(&path(*index), &module(*index, changed, 0));
            let root = change.roots[0];
            if eager {
                graph.dirty_eager(&change.roots, |file| file == root);
            } else {
                graph.dirty(&change.roots, |file| file == root);
            }
        }
        println!(
            "import edit + its walk{}: {:.1?} mean",
            if eager { ", eager" } else { "       " },
            start.elapsed() / runs as u32
        );
    }

    let hub_path = path(hub_index);
    let hub_source = files[hub_index].1.clone();
    let time = best_of_5(|| {
        graph.remove(&hub_path).unwrap();
        graph.update(&hub_path, &hub_source);
    });
    println!("remove + re-add hub:             {time:.1?}");
    // Re-adding the hub drops the order (files import a new file): the next walk builds it.
    let mut first = Vec::new();
    let mut again = Vec::new();
    for _ in 0..5 {
        graph.remove(&hub_path).unwrap();
        let change = graph.update(&hub_path, &hub_source);
        let start = Instant::now();
        graph.dirty(&change.roots[..1], |_| false);
        first.push(start.elapsed());
        let start = Instant::now();
        graph.dirty(&change.roots[..1], |_| false);
        again.push(start.elapsed());
    }
    println!(
        "walk building the order:         {:.1?} (the next walk {:.1?})",
        first.iter().min().unwrap(),
        again.iter().min().unwrap()
    );
}
