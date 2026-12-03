//! Per-edit latency and work of the incremental checks against today's per-file path, on real
//! files and generated large ones; cold one-shot cost with tracking off; retained memory.
//!
//! cargo run --release -p solid_fine --example bench -- <dirs or files> [--edits 40]
//!     [--rounds 5] [--seed 1] [--generate <components>] [--cold]
//!
//! Wall times are medians over interleaved rounds (each round runs baseline then incremental
//! on the same edit sequence); the work counts are deterministic.

#[path = "common/mod.rs"]
mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use solid_fine::edits::{self, Rng};
use solid_fine::parsed::{Parsed, scratch};
use solid_fine::{Doc, slice_checks};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values.get(values.len() / 2).copied().unwrap_or_default()
}

fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

/// A typing session on `text`: an edit inside a body or JSX, then (every other step) its undo.
fn session(path: &str, text: &str, edits_wanted: usize, rng: &mut Rng) -> Vec<String> {
    let checks = Rc::new(slice_checks());
    let mut texts = vec![text.to_owned()];
    let mut current = text.to_owned();
    let mut undo: Option<edits::Edit> = None;
    let mut tries = 0;
    while texts.len() <= edits_wanted && tries < edits_wanted * 20 {
        tries += 1;
        let edit = if let Some(inverse) = undo.take() {
            inverse
        } else {
            let parsed = Parsed::new(path, &current, checks.clone());
            if parsed.error.is_some() {
                break;
            }
            let kind = edits::TYPING[rng.below(edits::TYPING.len())];
            let Some(edit) = edits::make(kind, &current, &parsed.anchors(), rng, None) else {
                continue;
            };
            let next = edit.apply(&current);
            if Parsed::new(path, &next, checks.clone()).error.is_some() {
                continue;
            }
            undo = Some(edit.inverse(&current));
            edit
        };
        current = edit.apply(&current);
        texts.push(current.clone());
    }
    texts
}

fn generate(components: usize) -> String {
    let mut out =
        String::from("import { createSignal, createMemo, For, Show } from \"solid-js\";\n\n");
    for i in 0..components {
        out.push_str(&format!(
            r#"const LABELS_{i} = ["a{i}", "b{i}", "c{i}"];

export function Row{i}(props) {{
  const [count, setCount] = createSignal({i});
  const doubled = createMemo(() => count() * 2);
  const {{ title }} = props;
  return (
    <div class="row-{i}" onClick={{() => setCount(count() + 1)}}>
      <span>{{title}}</span>
      <ul>{{props.items.map((item) => <li>{{item.name}}</li>)}}</ul>
      <Show when={{doubled() > 2}}><b></b></Show>
      <Child{i} value={{doubled()}} labels={{LABELS_{i}}} />
    </div>
  );
}}

function Child{i}(props) {{
  return <p title={{props.labels[0]}}>{{props.value}}</p>;
}}

"#
        ));
    }
    out
}

#[derive(Default)]
struct Totals {
    edits: u64,
    base: Vec<Duration>,
    fine: Vec<Duration>,
    floor: Vec<Duration>,
    anchors: u64,
    results_executed: u64,
    results_reused: u64,
    firewall_cutoff: u64,
    firewall_executed: u64,
    sites_run: u64,
    sites_seen: u64,
    stages: [Duration; 4],
    firewalls_time: Duration,
    recomputed: Vec<u64>,
    anchors_time: Duration,
    facts_base: Vec<Duration>,
    facts_fine: Vec<Duration>,
    calls_executed: u64,
    calls_reused: u64,
    values_executed: u64,
    values_reused: u64,
    render_executed: u64,
    render_cutoff: u64,
}

fn stat(doc: &Doc, name: &str) -> solid_incr::Stats {
    doc.stats()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| s)
        .unwrap_or_default()
}

fn run_file(path: &str, texts: &[String], rounds: usize, facts: bool, totals: &mut Totals) {
    let checks = Rc::new(slice_checks());
    let mut base_rounds: Vec<Vec<Duration>> = vec![Vec::new(); texts.len()];
    let mut fine_rounds: Vec<Vec<Duration>> = vec![Vec::new(); texts.len()];
    let mut floor_rounds: Vec<Vec<Duration>> = vec![Vec::new(); texts.len()];
    for round in 0..rounds {
        // Baseline: today's per-file path for each text.
        for (i, text) in texts.iter().enumerate().skip(1) {
            let clock = Instant::now();
            let out = scratch(path, text, &checks);
            base_rounds[i].push(clock.elapsed());
            std::hint::black_box(out);
        }
        // Incremental.
        let mut doc = Doc::new(path, texts[0].clone(), checks.clone(), true);
        doc.diagnostics();
        let before = (stat(&doc, "results"), stat(&doc, "firewall"), doc.work());
        for (i, text) in texts.iter().enumerate().skip(1) {
            doc.set_text(text.clone());
            let executed = stat(&doc, "results").executed;
            let clock = Instant::now();
            let out = doc.diagnostics();
            fine_rounds[i].push(clock.elapsed());
            if round == 0 {
                totals
                    .recomputed
                    .push(stat(&doc, "results").executed - executed);
            }
            let parsed = doc.current();
            floor_rounds[i]
                .push(parsed.timings.iter().sum::<Duration>() + parsed.anchors_time.get());
            if round == 0 {
                totals.anchors += parsed.anchors().list.len() as u64;
                totals.anchors_time += parsed.anchors_time.get();
            }
            std::hint::black_box(out);
        }
        if round == 0 {
            let results = stat(&doc, "results").since(before.0);
            let firewall = stat(&doc, "firewall").since(before.1);
            let work = doc.work();
            totals.results_executed += results.executed;
            totals.results_reused += results.reused;
            totals.firewall_cutoff += firewall.cutoff;
            totals.firewall_executed += firewall.executed;
            totals.sites_run += work.sites_run - before.2.sites_run;
            totals.sites_seen += work.sites_seen - before.2.sites_seen;
            for (total, (now, then)) in totals
                .stages
                .iter_mut()
                .zip(work.stages.iter().zip(before.2.stages.iter()))
            {
                *total += *now - *then;
            }
            totals.firewalls_time += work.firewalls - before.2.firewalls;
            totals.edits += (texts.len() - 1) as u64;
        }
    }
    for i in 1..texts.len() {
        totals
            .base
            .push(median(std::mem::take(&mut base_rounds[i])));
        totals
            .fine
            .push(median(std::mem::take(&mut fine_rounds[i])));
        totals
            .floor
            .push(median(std::mem::take(&mut floor_rounds[i])));
    }
    if facts {
        // Facts: every projection pulled after each edit, against a fresh document's.
        let doc = Doc::new(path, texts[0].clone(), checks.clone(), true);
        let mut doc = doc;
        doc.facts();
        let before = (
            stat(&doc, "calls_of"),
            stat(&doc, "values_of"),
            stat(&doc, "render_of"),
        );
        for text in texts.iter().skip(1) {
            let fresh = Doc::new(path, text.clone(), checks.clone(), true);
            let clock = Instant::now();
            std::hint::black_box(fresh.facts());
            totals.facts_base.push(clock.elapsed());
            doc.set_text(text.clone());
            let clock = Instant::now();
            std::hint::black_box(doc.facts());
            totals.facts_fine.push(clock.elapsed());
        }
        let calls = stat(&doc, "calls_of").since(before.0);
        let values = stat(&doc, "values_of").since(before.1);
        let render = stat(&doc, "render_of").since(before.2);
        totals.calls_executed += calls.executed;
        totals.calls_reused += calls.reused;
        totals.values_executed += values.executed;
        totals.values_reused += values.reused;
        totals.render_executed += render.executed;
        totals.render_cutoff += render.cutoff;
    }
}

fn report(name: &str, totals: &Totals) {
    let sum = |v: &[Duration]| v.iter().map(|d| us(*d)).sum::<f64>();
    let n = totals.base.len().max(1) as f64;
    let base = sum(&totals.base) / n;
    let fine = sum(&totals.fine) / n;
    let floor = sum(&totals.floor) / n;
    println!("## {name}");
    println!(
        "edits {}  mean anchors/file {:.0}",
        totals.edits,
        totals.anchors as f64 / totals.edits.max(1) as f64
    );
    println!(
        "per-edit mean of medians: per-file path {base:.1} us, incremental {fine:.1} us (speedup {:.2}x); floor (load+analysis+anchors) {floor:.1} us = {:.0}% of incremental",
        base / fine,
        100.0 * floor / fine
    );
    println!(
        "per-edit p50: per-file {:.1} us, incremental {:.1} us",
        us(median(totals.base.clone())),
        us(median(totals.fine.clone()))
    );
    println!(
        "rule results per edit: recomputed {:.2}, reused {:.2} ({:.1}% reused); hooks run {:.2} of {:.2} sites ({:.1}% skipped)",
        totals.results_executed as f64 / totals.edits.max(1) as f64,
        totals.results_reused as f64 / totals.edits.max(1) as f64,
        100.0 * totals.results_reused as f64
            / (totals.results_reused + totals.results_executed).max(1) as f64,
        totals.sites_run as f64 / totals.edits.max(1) as f64,
        totals.sites_seen as f64 / totals.edits.max(1) as f64,
        100.0 * (1.0 - totals.sites_run as f64 / totals.sites_seen.max(1) as f64)
    );
    let e = totals.edits.max(1) as f64;
    // stages[1] holds the refresh (anchors, then firewalls) and the verification.
    let anchors = us(totals.anchors_time) / e;
    let refresh = us(totals.firewalls_time) / e;
    println!(
        "incremental stages per edit (round 1): parse+analysis {:.1} us, anchors {anchors:.1} us, firewalls {:.1} us, verify per-anchor memos {:.1} us, batched walk+hooks {:.1} us, assembly {:.1} us",
        us(totals.stages[0]) / e,
        refresh - anchors,
        us(totals.stages[1]) / e - refresh,
        us(totals.stages[2]) / e,
        us(totals.stages[3]) / e
    );
    println!(
        "firewalls per edit: changed {:.1}, unchanged {:.1}",
        totals.firewall_executed as f64 / totals.edits.max(1) as f64,
        totals.firewall_cutoff as f64 / totals.edits.max(1) as f64
    );
    let mut recomputed = totals.recomputed.clone();
    recomputed.sort_unstable();
    let pick = |q: f64| {
        recomputed
            .get(((recomputed.len() as f64 - 1.0) * q).round() as usize)
            .copied()
            .unwrap_or(0)
    };
    println!(
        "rule results recomputed per edit: p50 {} p90 {} max {}",
        pick(0.5),
        pick(0.9),
        pick(1.0)
    );
    if !totals.facts_base.is_empty() {
        let fb = sum(&totals.facts_base) / totals.facts_base.len() as f64;
        let ff = sum(&totals.facts_fine) / totals.facts_fine.len() as f64;
        println!(
            "facts per edit: fresh {fb:.1} us, incremental {ff:.1} us ({:.2}x); calls recomputed {:.2} reused {:.2}; values recomputed {:.2} reused {:.2}; render executed {:.1} cut off {:.1}",
            fb / ff,
            totals.calls_executed as f64 / totals.edits.max(1) as f64,
            totals.calls_reused as f64 / totals.edits.max(1) as f64,
            totals.values_executed as f64 / totals.edits.max(1) as f64,
            totals.values_reused as f64 / totals.edits.max(1) as f64,
            totals.render_executed as f64 / totals.edits.max(1) as f64,
            totals.render_cutoff as f64 / totals.edits.max(1) as f64
        );
    }
}

fn cold(files: &[(String, String)], rounds: usize) {
    let checks = Rc::new(slice_checks());
    let mut main = Vec::new();
    let mut untracked = Vec::new();
    let mut tracked = Vec::new();
    for _ in 0..rounds {
        let clock = Instant::now();
        for (path, text) in files {
            std::hint::black_box(scratch(path, text, &checks));
        }
        main.push(clock.elapsed());
        let clock = Instant::now();
        for (path, text) in files {
            std::hint::black_box(Doc::new(path, text.clone(), checks.clone(), false).diagnostics());
        }
        untracked.push(clock.elapsed());
        let clock = Instant::now();
        for (path, text) in files {
            std::hint::black_box(Doc::new(path, text.clone(), checks.clone(), true).diagnostics());
        }
        tracked.push(clock.elapsed());
    }
    let (m, u, t) = (
        median(main.clone()),
        median(untracked.clone()),
        median(tracked.clone()),
    );
    let spread = |v: &[Duration]| {
        let lo = v.iter().min().copied().unwrap_or_default();
        let hi = v.iter().max().copied().unwrap_or_default();
        format!(
            "{:.1}–{:.1}",
            lo.as_secs_f64() * 1e3,
            hi.as_secs_f64() * 1e3
        )
    };
    println!(
        "## cold one-shot, {} files, {rounds} interleaved rounds (median, min–max ms)",
        files.len()
    );
    println!(
        "per-file path (main)        {:.2} ms ({})",
        m.as_secs_f64() * 1e3,
        spread(&main)
    );
    println!(
        "engine, tracking off        {:.2} ms ({}) {:+.1}%",
        u.as_secs_f64() * 1e3,
        spread(&untracked),
        100.0 * (u.as_secs_f64() / m.as_secs_f64() - 1.0)
    );
    println!(
        "engine, tracking on (cold)  {:.2} ms ({}) {:+.1}%",
        t.as_secs_f64() * 1e3,
        spread(&tracked),
        100.0 * (t.as_secs_f64() / m.as_secs_f64() - 1.0)
    );
}

fn memory(files: &[(String, String)]) {
    let checks = Rc::new(slice_checks());
    let base = live();
    let mut docs = Vec::new();
    for (path, text) in files {
        let doc = Doc::new(path, text.clone(), checks.clone(), true);
        doc.diagnostics();
        docs.push(doc);
    }
    let with_docs = live() - base;
    let parsed: usize = {
        let before = live();
        let kept: Vec<Parsed> = files
            .iter()
            .map(|(p, t)| Parsed::new(p, t, checks.clone()))
            .collect();
        let size = live() - before;
        drop(kept);
        size
    };
    let text: usize = files.iter().map(|(_, t)| t.len()).sum();
    println!(
        "## memory, {} files ({:.1} MB of text)",
        files.len(),
        text as f64 / 1e6
    );
    println!(
        "documents retained {:.1} MB; of which the revision's parse and analysis {:.1} MB; memo tables and anchors' results {:.1} MB",
        with_docs as f64 / 1e6,
        parsed as f64 / 1e6,
        (with_docs.saturating_sub(parsed)) as f64 / 1e6
    );
    drop(docs);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let edits_wanted: usize = common::arg(&args, "--edits").map_or(40, |s| s.parse().unwrap());
    let rounds: usize = common::arg(&args, "--rounds").map_or(5, |s| s.parse().unwrap());
    let seed: u64 = common::arg(&args, "--seed").map_or(1, |s| s.parse().unwrap());
    let facts = args.iter().any(|a| a == "--facts");
    let mut rng = Rng::new(seed);
    let mut inputs: Vec<(String, String)> = Vec::new();
    if let Some(n) = common::arg(&args, "--generate") {
        let n: usize = n.parse().unwrap();
        inputs.push((format!("generated-{n}.tsx"), generate(n)));
    }
    for path in common::collect(&common::positional(&args)) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            inputs.push((path.to_string_lossy().to_string(), text));
        }
    }
    if args.iter().any(|a| a == "--cold") {
        cold(&inputs, rounds);
        memory(&inputs);
        return;
    }
    let mut totals = Totals::default();
    let mut bytes = 0usize;
    for (path, text) in &inputs {
        let texts = session(path, text, edits_wanted, &mut rng);
        if texts.len() < 2 {
            continue;
        }
        bytes += text.len();
        run_file(path, &texts, rounds, facts, &mut totals);
    }
    report(
        &format!("{} files, {:.1} KB", inputs.len(), bytes as f64 / 1e3),
        &totals,
    );
}
