//! The summary cutoff (D8) on the graph benchmark's synthetic project (`graph_bench`: 5,000
//! Solid component modules, four project imports each): a project load with every summary, then
//! edits through `Project::update`, comparing the dirty set the summary cutoff leaves with the
//! one without a cutoff (the roots and every transitive importer):
//! `cargo run --release -p solid_project --example summary_bench [modules]`.

use std::time::{Duration, Instant};

use solid_project::{FileId, NoCutoff, Project, RelativeResolver};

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

/// `graph_bench`'s module, with `extra` more exports.
fn module(index: usize, imports: &[usize], salt: usize, extra: usize) -> String {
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
    for extra in 0..extra {
        source.push_str(&format!("export const extra{extra} = {extra};\n"));
    }
    source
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
        .map(|index| (path(index), module(index, &imports[index], 0, 0)))
        .collect();
    println!("{count} modules");

    let load = || {
        let mut project = Project::new(RelativeResolver::default());
        project.update_many(files.iter().map(|(p, s)| (p.as_str(), s.as_str())));
        project
    };
    let time = (0..3)
        .map(|_| {
            let start = Instant::now();
            load();
            start.elapsed()
        })
        .min()
        .unwrap();
    println!(
        "load with summaries (update_many): {time:.1?} ({:.1?} per module)",
        time / count as u32
    );
    let mut project = load();
    let graph_id = |index: usize, project: &Project<RelativeResolver>| -> FileId {
        project.graph().file(&path(index)).unwrap()
    };
    let hub_file = project
        .graph()
        .files()
        .max_by_key(|file| project.graph().importers(*file).len())
        .unwrap();
    let hub = (0..count)
        .find(|index| graph_id(*index, &project) == hub_file)
        .unwrap();

    let runs = 1_000;
    let report = |label: &str,
                  project: &mut Project<RelativeResolver>,
                  pick: &mut dyn FnMut(usize) -> (usize, String)| {
        let (mut with, mut without) = (0usize, 0usize);
        let (mut time_with, mut time_without) = (Duration::ZERO, Duration::ZERO);
        for run in 0..runs {
            let (index, source) = pick(run);
            let start = Instant::now();
            let update = project.update(&path(index), &source);
            time_with += start.elapsed();
            with += update.dirty.files.len();
            let start = Instant::now();
            let full = project.graph().dirty(&update.change.roots, NoCutoff);
            time_without += start.elapsed();
            without += full.files.len();
        }
        println!(
            "{label}: update with the cutoff {:.1?} mean, {:.2} files dirty mean; without: {:.1} files dirty mean (dirty walk alone {:.1?})",
            time_with / runs as u32,
            with as f64 / runs as f64,
            without as f64 / runs as f64,
            time_without / runs as u32,
        );
    };

    let mut salt = 0;
    report("body edit, random file ", &mut project, &mut |_| {
        let index = rng.below(count);
        salt += 1;
        (index, module(index, &imports[index], salt, 0))
    });
    report("body edit, hub          ", &mut project, &mut |run| {
        (hub, module(hub, &imports[hub], run + 1, 0))
    });
    // An added or removed export: its importers are rechecked, and stop there.
    report("export edit, random file", &mut project, &mut |_| {
        let index = rng.below(count);
        salt += 1;
        (index, module(index, &imports[index], 0, salt % 2))
    });
    report("export edit, hub        ", &mut project, &mut |run| {
        (hub, module(hub, &imports[hub], 0, run % 2 + 1))
    });
}
