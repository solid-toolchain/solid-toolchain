//! The query graph of one document over [`solid_incr`]:
//!
//! ```text
//! text (input) ──► parsed ──► firewall(anchor) ──► results(anchor)   (rule hooks: batched)
//!                    │                      └────► calls_of(anchor) (call-graph projection: batched)
//!                    │                      └────► values_of(anchor) (constants projection: batched)
//!                    └──────────────────────────► render_of(element) (render facts, exact)
//! diagnostics = assembly of results(anchor) for the current anchors (positions applied)
//! ```
//!
//! `parsed` changes on every text edit (no equality: it is the revision's parse). `firewall`
//! re-executes for every anchor on every edit (a hash lookup) and cuts off when the anchor's
//! hashes did not change. The per-anchor results and fact projections depend on `firewall`
//! alone and read `parsed` untracked: that is the firewall claim ([`crate::anchors`]),
//! checked by the equivalence fuzzer. Render facts read `parsed` directly (exact, recomputed
//! when pulled, cut off by value): their module-wide premises (a `<script>` anywhere, a spread
//! on any native element) are not in the syntactic firewall.

use std::fmt::Write as _;
use std::rc::Rc;

use oxc_ast::AstKind;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_check::Site;
use solid_incr::{Database, InputTable, MemoTable, Runtime, Stats, Table, TableId};
use solid_kernel::{Diagnostic, Edit, Severity, Suggestion};
use solid_project::Checks;

use crate::anchors::{Key, Kind, mix, mix3};
use crate::parsed::Parsed;

/// The revision's parse, compared by identity (a new parse is always a change).
#[derive(Clone)]
pub struct ParsedRef(pub Rc<Parsed>);

impl PartialEq for ParsedRef {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for ParsedRef {}

/// A span inside the anchor, relative to its start; or outside it, absolute (the result then
/// holds only at the anchor's current position).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelSpan {
    In(u32, u32),
    Abs(u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RelDiagnostic {
    code: &'static str,
    severity: Severity,
    span: RelSpan,
    message: String,
    suggestions: Vec<(String, Vec<(RelSpan, String)>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SiteOut {
    /// 0 component (at its end), 1 child, 2 whole element, 3 opening element.
    hook: u8,
    span: (u32, u32),
    reported: Vec<RelDiagnostic>,
    unknown: Vec<RelDiagnostic>,
}

/// The rule hooks' results at one anchor's sites.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnchorResults {
    sites: Vec<SiteOut>,
    /// The anchor's start when a span lies outside it.
    positional: Option<u32>,
}

impl AnchorResults {
    fn fits(&self, start: u32) -> bool {
        self.positional.is_none_or(|at| at == start)
    }

    pub fn len(&self) -> usize {
        self.sites
            .iter()
            .map(|site| site.reported.len() + site.unknown.len())
            .sum()
    }
}

/// A fact projected onto an anchor, position-free (spans relative to the anchor, ids replaced by
/// anchor keys).
pub type FactView = Rc<str>;

pub struct Db {
    runtime: Runtime,
    pub(crate) text: InputTable<(), String>,
    pub(crate) parsed: MemoTable<Db, (), ParsedRef>,
    pub(crate) firewall: InputTable<Key, Option<u64>>,
    /// The parse whose firewalls are in `firewall`, and the keys set to `Some` from it.
    refreshed: std::cell::RefCell<(Option<Rc<Parsed>>, Vec<Key>)>,
    pub(crate) results: MemoTable<Db, Key, AnchorResults>,
    pub(crate) calls: MemoTable<Db, Key, Option<FactView>>,
    pub(crate) values: MemoTable<Db, Key, Option<FactView>>,
    pub(crate) render: MemoTable<Db, Key, Option<FactView>>,
    path: String,
    checks: Rc<Checks>,
    /// Sites whose hooks ran, and sites the walks passed, since the document was made.
    pub(crate) sites_run: std::cell::Cell<u64>,
    pub(crate) sites_seen: std::cell::Cell<u64>,
    /// Batched walks run.
    pub(crate) walks: std::cell::Cell<u64>,
    /// Time in the stages of [`Doc::diagnostics`]: parse (with anchors), verification of the
    /// per-anchor memos (firewalls included), the batched walk, the assembly.
    pub(crate) stages: std::cell::Cell<[std::time::Duration; 4]>,
    /// Time computing and setting the firewall inputs (inside `stages[1]`).
    pub(crate) refresh_time: std::cell::Cell<std::time::Duration>,
}

/// Work counters of a document ([`Doc::work`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    pub sites_run: u64,
    pub sites_seen: u64,
    pub walks: u64,
    pub stages: [std::time::Duration; 4],
    /// Of `stages[1]`: computing and setting the firewalls.
    pub firewalls: std::time::Duration,
}

const TEXT: TableId = 0;
const PARSED: TableId = 1;
const FIREWALL: TableId = 2;
const RESULTS: TableId = 3;
const CALLS: TableId = 4;
const VALUES: TableId = 5;
const RENDER: TableId = 6;

impl Database for Db {
    fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    fn table(&self, table: TableId) -> &dyn Table<Self> {
        match table {
            TEXT => &self.text,
            PARSED => &self.parsed,
            FIREWALL => &self.firewall,
            RESULTS => &self.results,
            CALLS => &self.calls,
            VALUES => &self.values,
            RENDER => &self.render,
            _ => unreachable!("table {table}"),
        }
    }
}

/// One document's incremental checks.
pub struct Doc {
    db: Db,
}

/// What the projections pass found ([`Doc::facts`]).
#[derive(Default, Debug)]
pub struct FactsPulled {
    pub calls: Vec<(Key, FactView)>,
    pub values: Vec<(Key, FactView)>,
    pub render: Vec<(Key, FactView)>,
}

impl Doc {
    /// A document at `path` with `text`, checked with `checks`' rules (every one must be a
    /// hook rule: [`solid_check::run_sites`]). `tracking` off: every query recomputes once per
    /// revision.
    pub fn new(path: &str, text: String, checks: Rc<Checks>, tracking: bool) -> Self {
        let runtime = if tracking {
            Runtime::new()
        } else {
            Runtime::untracked_mode()
        };
        let db = Db {
            runtime,
            text: InputTable::new(TEXT, "text"),
            parsed: MemoTable::new(PARSED, "parsed", |db: &Db, _| {
                let text = db.text.get(db, &());
                ParsedRef(Rc::new(Parsed::new(&db.path, &text, db.checks.clone())))
            }),
            firewall: InputTable::new(FIREWALL, "firewall"),
            refreshed: Default::default(),
            results: MemoTable::new(RESULTS, "results", |db: &Db, key| {
                single(db, key, batch_results)
            }),
            calls: MemoTable::new(CALLS, "calls_of", |db: &Db, key| {
                single(db, key, batch_calls)
            }),
            values: MemoTable::new(VALUES, "values_of", |db: &Db, key| {
                single(db, key, batch_values)
            }),
            render: MemoTable::new(RENDER, "render_of", render_of),
            path: path.to_owned(),
            checks,
            sites_run: Default::default(),
            sites_seen: Default::default(),
            walks: Default::default(),
            stages: Default::default(),
            refresh_time: Default::default(),
        };
        db.text.set(&db.runtime, (), text);
        Doc { db }
    }

    /// The document's new text: starts a revision when it changed.
    pub fn set_text(&mut self, text: String) {
        self.db.text.set(&self.db.runtime, (), text);
    }

    pub fn text(&self) -> Rc<String> {
        self.db
            .runtime
            .untracked(|| self.db.text.get(&self.db, &()))
    }

    /// Bounds the per-anchor tables to `capacity` values each (LRU).
    pub fn set_capacity(&self, capacity: usize) {
        self.db.results.set_capacity(capacity);
        self.db.calls.set_capacity(capacity);
        self.db.values.set_capacity(capacity);
        self.db.render.set_capacity(capacity);
    }

    fn parsed(&self) -> Rc<Parsed> {
        let parsed = self.db.parsed.get(&self.db, &()).0.clone();
        refresh(&self.db, &parsed);
        parsed
    }

    /// The rules' diagnostics, as [`crate::parsed::scratch`] reports them.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let db = &self.db;
        let clock = std::time::Instant::now();
        let mut stages = db.stages.get();
        let parsed = self.db.parsed.get(&self.db, &()).0.clone();
        stages[0] += clock.elapsed();
        if let Some(error) = &parsed.error {
            db.stages.set(stages);
            return vec![error.clone()];
        }
        // Tracking off (a one-shot run): the per-file computation on this revision's parse,
        // nothing per anchor (no anchors built, nothing recorded).
        if !db.runtime.tracking() {
            let clock = std::time::Instant::now();
            let out = parsed
                .with(|module, facts, plans, options| {
                    solid_check::run(module, facts, plans, options, &db.checks.rules)
                })
                .unwrap_or_default();
            stages[2] += clock.elapsed();
            db.stages.set(stages);
            return out;
        }
        let clock = std::time::Instant::now();
        refresh(db, &parsed);
        db.refresh_time.set(db.refresh_time.get() + clock.elapsed());
        let anchors = &parsed.anchors().list;
        let mut have: Vec<Option<Rc<AnchorResults>>> = vec![None; anchors.len()];
        let mut dirty = Vec::new();
        for (index, anchor) in anchors.iter().enumerate() {
            match db.results.peek_valid(db, &anchor.key) {
                Some(results) if results.fits(anchor.span.start) => have[index] = Some(results),
                _ => dirty.push(index as u32),
            }
        }
        stages[1] += clock.elapsed();
        let clock = std::time::Instant::now();
        if !dirty.is_empty() {
            for (index, value) in batch_results(db, &parsed, &dirty) {
                let key = anchors[index as usize].key;
                let ((), deps) = db.runtime.capture(|| read_firewall(db, &key));
                have[index as usize] = Some(db.results.insert(db, &key, value, deps));
            }
        }
        stages[2] += clock.elapsed();
        let clock = std::time::Instant::now();
        let out = assemble(&parsed, &have);
        stages[3] += clock.elapsed();
        db.stages.set(stages);
        out
    }

    /// Pulls every fact projection (call graph and constants per function, render facts per
    /// element), batched the same way; returns them for the fuzzer to compare.
    pub fn facts(&self) -> FactsPulled {
        let db = &self.db;
        let parsed = self.parsed();
        let mut pulled = FactsPulled::default();
        if parsed.error.is_some() {
            return pulled;
        }
        let anchors = &parsed.anchors().list;
        type Batch = fn(&Db, &Parsed, &[u32]) -> Vec<(u32, Option<FactView>)>;
        let tables: [(&MemoTable<Db, Key, Option<FactView>>, Batch, Kind); 2] = [
            (&db.calls, batch_calls, Kind::Function),
            (&db.values, batch_values, Kind::Function),
        ];
        for (slot, (table, batch, kind)) in tables.into_iter().enumerate() {
            let mut dirty = Vec::new();
            let mut found = Vec::new();
            for (index, anchor) in anchors.iter().enumerate() {
                if anchor.kind != kind {
                    continue;
                }
                match table.peek_valid(db, &anchor.key) {
                    Some(value) => found.push((anchor.key, value)),
                    None => dirty.push(index as u32),
                }
            }
            for (index, value) in batch(db, &parsed, &dirty) {
                let key = anchors[index as usize].key;
                let ((), deps) = db.runtime.capture(|| read_firewall(db, &key));
                found.push((key, table.insert(db, &key, value, deps)));
            }
            let out = if slot == 0 {
                &mut pulled.calls
            } else {
                &mut pulled.values
            };
            out.extend(
                found
                    .into_iter()
                    .filter_map(|(key, value)| value.as_ref().clone().map(|v| (key, v))),
            );
        }
        for anchor in anchors {
            if anchor.kind == Kind::Element
                && let Some(view) = db.render.get(db, &anchor.key).as_ref().clone()
            {
                pulled.render.push((anchor.key, view));
            }
        }
        pulled.calls.sort();
        pulled.values.sort();
        pulled.render.sort();
        pulled
    }

    /// Drops the per-anchor slots of anchors the current text no longer has.
    pub fn sweep(&self) {
        let parsed = self.parsed();
        let live = &parsed.anchors().by_key;
        self.db.results.retain(|key| live.contains_key(key));
        self.db.calls.retain(|key| live.contains_key(key));
        self.db.values.retain(|key| live.contains_key(key));
        self.db.render.retain(|key| live.contains_key(key));
    }

    /// Every table's counters.
    pub fn stats(&self) -> Vec<(&'static str, Stats)> {
        (0..=RENDER)
            .map(|table| {
                let table = self.db.table(table);
                (table.name(), table.stats())
            })
            .collect()
    }

    /// Every current anchor's firewall hash (for debugging a hole).
    pub fn firewalls(&self) -> FxHashMap<Key, u64> {
        let parsed = self.parsed();
        parsed
            .anchors()
            .list
            .iter()
            .filter_map(|anchor| Some((anchor.key, firewall(&parsed, anchor.key)?)))
            .collect()
    }

    /// Hooks run and sites passed, cumulated.
    pub fn work(&self) -> Work {
        Work {
            sites_run: self.db.sites_run.get(),
            sites_seen: self.db.sites_seen.get(),
            walks: self.db.walks.get(),
            stages: self.db.stages.get(),
            firewalls: self.db.refresh_time.get(),
        }
    }

    /// The current parse (its timings, its anchors).
    pub fn current(&self) -> Rc<Parsed> {
        self.parsed()
    }

    /// The anchor count of the current parse.
    pub fn anchor_count(&self) -> usize {
        self.parsed().anchors().list.len()
    }
}

/// Sets every anchor's firewall input from `parsed` (once per parse, one pass, one revision
/// for all the anchors whose firewall changed); anchors gone read `None`. Untracked: nothing
/// to verify against, so nothing is set.
fn refresh(db: &Db, parsed: &Rc<Parsed>) {
    if !db.runtime.tracking() {
        return;
    }
    let mut refreshed = db.refreshed.borrow_mut();
    if refreshed
        .0
        .as_ref()
        .is_some_and(|seen| Rc::ptr_eq(seen, parsed))
    {
        return;
    }
    let live = &parsed.anchors().by_key;
    let gone: Vec<(Key, Option<u64>)> = refreshed
        .1
        .iter()
        .filter(|key| !live.contains_key(key))
        .map(|&key| (key, None))
        .collect();
    let keys: Vec<Key> = parsed
        .anchors()
        .list
        .iter()
        .map(|anchor| anchor.key)
        .collect();
    let current = keys.iter().map(|&key| (key, firewall(parsed, key)));
    db.firewall
        .set_all(&db.runtime, gone.into_iter().chain(current));
    *refreshed = (Some(parsed.clone()), keys);
}

/// Reads the anchor's firewall input (recording it), when tracking.
fn read_firewall(db: &Db, key: &Key) {
    if db.runtime.tracking() && db.firewall.contains(key) {
        db.firewall.get(db, key);
    }
}

/// The firewall memo: the anchor's hashes and the exact per-anchor projections the syntax
/// does not decide (server-only code, re-rendered component shapes); `None` when the text has
/// no such anchor.
fn firewall(parsed: &Parsed, key: Key) -> Option<u64> {
    let index = *parsed.anchors().by_key.get(&key)?;
    let anchor = &parsed.anchors().list[index as usize];
    let (server, rerendered) = parsed
        .with(|module, facts, _, options| {
            let server = parsed.server.get_or_init(|| {
                solid_semantic::ServerOnly::find(module, &facts.scoping, options.server.directive)
            });
            let span = anchor.span;
            let server = if server.holds(span) {
                1
            } else {
                let mut hash = 2u64;
                for inner in server.spans() {
                    if inner.end > span.start && inner.start < span.end {
                        let start = inner.start.max(span.start) - span.start;
                        let end = inner.end.min(span.end) - span.start;
                        hash = mix3(hash, start as u64, end as u64);
                    }
                }
                hash
            };
            let rerendered = anchor.kind == Kind::Function
                && parsed
                    .rerendered
                    .get_or_init(|| {
                        solid_semantic::components::ReRendered::find(
                            &module.program,
                            &facts.scoping,
                            facts.jsx(),
                        )
                    })
                    .contains(anchor.node);
            (server, rerendered)
        })
        .unwrap_or((0, false));
    Some(mix(
        mix3(
            anchor.context(),
            parsed.anchors().module_flags,
            anchor.kind as u64,
        ),
        mix(server, rerendered as u64),
    ))
}

/// A batched memo computed alone (a `get` outside a batch): the same batch, one anchor.
fn single<V: Clone + Default>(
    db: &Db,
    key: &Key,
    batch: impl FnOnce(&Db, &Parsed, &[u32]) -> Vec<(u32, V)>,
) -> V {
    let parsed = db.runtime().untracked(|| db.parsed.get(db, &()).0.clone());
    refresh(db, &parsed);
    read_firewall(db, key);
    let Some(&index) = parsed.anchors().by_key.get(key) else {
        return V::default();
    };
    db.runtime()
        .untracked(|| batch(db, &parsed, &[index]))
        .pop()
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// Runs the rule hooks at the sites of `dirty` anchors (one walk of the module) and returns
/// each anchor's results, relative to it.
fn batch_results(db: &Db, parsed: &Parsed, dirty: &[u32]) -> Vec<(u32, AnchorResults)> {
    let anchors = &parsed.anchors();
    let mut wanted = vec![false; anchors.list.len()];
    for &index in dirty {
        wanted[index as usize] = true;
    }
    let mut out: FxHashMap<u32, AnchorResults> = dirty
        .iter()
        .map(|&index| (index, AnchorResults::default()))
        .collect();
    let mut last: Option<(Span, Option<u32>)> = None;
    let mut locate = |span: Span| -> Option<u32> {
        if let Some((seen, index)) = last
            && seen == span
        {
            return index;
        }
        let index = anchors.innermost(span);
        last = Some((span, index));
        index
    };
    let rules = &db.checks.rules;
    let mut found: Vec<(u32, SiteOut)> = Vec::new();
    parsed.with(|module, facts, plans, options| {
        db.walks.set(db.walks.get() + 1);
        let mut want = |site: Site| {
            db.sites_seen.set(db.sites_seen.get() + 1);
            let run = locate(site.span()).is_some_and(|index| wanted[index as usize]);
            if run {
                db.sites_run.set(db.sites_run.get() + 1);
            }
            run
        };
        let mut got = |site: Site, reported: Vec<Diagnostic>, unknown: Vec<Diagnostic>| {
            let Some(index) = anchors.innermost(site.span()) else {
                return;
            };
            let base = anchors.list[index as usize].span;
            let hook = match site {
                Site::Component(_) => 0,
                Site::Child(_) => 1,
                Site::WholeElement(_) => 2,
                Site::Element(_) => 3,
            };
            let span = site.span();
            found.push((
                index,
                SiteOut {
                    hook,
                    span: (span.start - base.start, span.end - base.start),
                    reported: reported.iter().map(|d| relative(d, base)).collect(),
                    unknown: unknown.iter().map(|d| relative(d, base)).collect(),
                },
            ));
        };
        solid_check::run_sites(module, facts, plans, options, rules, &mut want, &mut got);
    });
    for (index, site) in found {
        let results = out.get_mut(&index).expect("dirty anchor");
        let base = anchors.list[index as usize].span.start;
        let outside = site
            .reported
            .iter()
            .chain(&site.unknown)
            .any(RelDiagnostic::outside);
        if outside {
            results.positional = Some(base);
        }
        results.sites.push(site);
    }
    let mut out: Vec<(u32, AnchorResults)> = out.into_iter().collect();
    out.sort_unstable_by_key(|(index, _)| *index);
    out
}

impl RelDiagnostic {
    fn outside(&self) -> bool {
        matches!(self.span, RelSpan::Abs(..))
            || self
                .suggestions
                .iter()
                .flat_map(|(_, edits)| edits)
                .any(|(span, _)| matches!(span, RelSpan::Abs(..)))
    }

    fn absolute(&self, base: u32) -> Diagnostic {
        Diagnostic {
            code: self.code,
            severity: self.severity,
            span: self.span.absolute(base),
            message: self.message.clone(),
            suggestions: self
                .suggestions
                .iter()
                .map(|(message, edits)| Suggestion {
                    message: message.clone(),
                    edits: edits
                        .iter()
                        .map(|(span, text)| Edit::new(span.absolute(base), text.clone()))
                        .collect(),
                })
                .collect(),
        }
    }
}

impl RelSpan {
    fn of(span: Span, base: Span) -> Self {
        if base.start <= span.start && span.end <= base.end {
            RelSpan::In(span.start - base.start, span.end - base.start)
        } else {
            RelSpan::Abs(span.start, span.end)
        }
    }

    fn absolute(self, base: u32) -> Span {
        match self {
            RelSpan::In(start, end) => Span::new(base + start, base + end),
            RelSpan::Abs(start, end) => Span::new(start, end),
        }
    }
}

fn relative(diagnostic: &Diagnostic, base: Span) -> RelDiagnostic {
    RelDiagnostic {
        code: diagnostic.code,
        severity: diagnostic.severity,
        span: RelSpan::of(diagnostic.span, base),
        message: diagnostic.message.clone(),
        suggestions: diagnostic
            .suggestions
            .iter()
            .map(|suggestion| {
                (
                    suggestion.message.clone(),
                    suggestion
                        .edits
                        .iter()
                        .map(|edit| (RelSpan::of(edit.span, base), edit.replacement.clone()))
                        .collect(),
                )
            })
            .collect(),
    }
}

/// The diagnostics in `solid_check::run`'s order: the hooks' reports in the walk's order, then
/// the type cases resolved as unknown, stably sorted by span.
fn assemble(parsed: &Parsed, have: &[Option<Rc<AnchorResults>>]) -> Vec<Diagnostic> {
    let anchors = &parsed.anchors().list;
    // The walk's order: a site's hook fires at its node's start (child, then whole element,
    // then opening element), a component's after its body, at its end, inner ones first.
    let mut events: Vec<((u32, u8, u32), &SiteOut, u32)> = Vec::new();
    for (index, results) in have.iter().enumerate() {
        let Some(results) = results else { continue };
        let base = anchors[index].span.start;
        for site in &results.sites {
            let start = base + site.span.0;
            let end = base + site.span.1;
            let order = if site.hook == 0 {
                (end, 0, u32::MAX - start)
            } else {
                (start, site.hook, 0)
            };
            events.push((order, site, base));
        }
    }
    events.sort_by_key(|(order, ..)| *order);
    let mut diagnostics = Vec::new();
    let mut unknown = Vec::new();
    for (_, site, base) in &events {
        diagnostics.extend(site.reported.iter().map(|d| d.absolute(*base)));
        unknown.extend(site.unknown.iter().map(|d| d.absolute(*base)));
    }
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    // `run_typed` sorts the pending cases by span across the module before they are resolved.
    unknown.sort_by_key(|d| (d.span.start, d.span.end));
    diagnostics.extend(unknown);
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    diagnostics
}

/// The node → anchor map of a parse.
fn anchor_of_node(parsed: &Parsed) -> FxHashMap<NodeId, u32> {
    parsed
        .anchors()
        .list
        .iter()
        .enumerate()
        .map(|(index, anchor)| (anchor.node, index as u32))
        .collect()
}

/// `span` as (innermost anchor's key, offset in it): position-free.
fn locate(parsed: &Parsed, span: Span) -> String {
    match parsed.anchors().innermost(span) {
        Some(index) => {
            let anchor = &parsed.anchors().list[index as usize];
            format!(
                "{:x}+{}..{}",
                anchor.key,
                span.start - anchor.span.start,
                span.end - anchor.span.start
            )
        }
        None => format!("@{}..{}", span.start, span.end),
    }
}

/// The call-graph facts (`solid_semantic::calls`) of each dirty function anchor: its kind,
/// escape and rendering, the calls it makes (target anchors), and the Solid primitives it calls.
fn batch_calls(_: &Db, parsed: &Parsed, dirty: &[u32]) -> Vec<(u32, Option<FactView>)> {
    let by_node = anchor_of_node(parsed);
    parsed
        .with(|module, facts, _, _| {
            let imports = parsed
                .imports
                .get_or_init(|| solid_semantic::Imports::find(&module.program));
            let calls = parsed.calls.get_or_init(|| {
                solid_semantic::Calls::find(
                    &module.program,
                    &facts.scoping,
                    imports,
                    solid_semantic::calls::Host::SOLID,
                )
            });
            let key_of = |id: solid_semantic::calls::FnId| -> String {
                calls
                    .get(id)
                    .node
                    .and_then(|node| by_node.get(&node))
                    .map_or_else(
                        || format!("{:?}", calls.get(id).kind),
                        |&index| format!("{:x}", parsed.anchors().list[index as usize].key),
                    )
            };
            dirty
                .iter()
                .map(|&index| {
                    let anchor = &parsed.anchors().list[index as usize];
                    let Some(id) = calls.function(anchor.node) else {
                        return (index, None);
                    };
                    let info = calls.get(id);
                    let mut view = format!(
                        "{:?} escape={:?} rendered={:?} deferred={} hoisted={} derived={} opaque={}\n",
                        info.kind,
                        info.escape,
                        info.rendered,
                        info.deferred,
                        info.hoisted,
                        info.derived,
                        calls.opaque()
                    );
                    // Canonical order: the call tables iterate in module-wide order (node ids,
                    // hash maps), which an edit elsewhere reshuffles.
                    let mut lines: Vec<String> = Vec::new();
                    for site in calls.sites_from(id) {
                        lines.push(format!(
                            "  site {} -> {} {:?} certain={} props={}",
                            locate(parsed, site.span),
                            key_of(site.to),
                            site.kind,
                            site.certain,
                            site.props
                        ));
                    }
                    for (_, call) in calls.primitive_calls() {
                        if call.from != id {
                            continue;
                        }
                        let callbacks: Vec<String> = call
                            .callbacks
                            .iter()
                            .map(|(position, function)| format!("{position}:{}", key_of(*function)))
                            .collect();
                        lines.push(format!(
                            "  primitive {} {} proven={} args={} arity={:?} value_first={} callbacks={:?}",
                            call.primitive.name(),
                            locate(parsed, call.span),
                            call.proven,
                            call.arguments,
                            call.arity,
                            call.value_first,
                            callbacks
                        ));
                    }
                    lines.sort_unstable();
                    for line in lines {
                        view.push_str(&line);
                        view.push('\n');
                    }
                    (index, Some(Rc::from(view)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The constants (`solid_semantic::values`) of each dirty function anchor: the value of every
/// initializer and JSX expression it holds directly (not inside a nested function).
fn batch_values(_: &Db, parsed: &Parsed, dirty: &[u32]) -> Vec<(u32, Option<FactView>)> {
    let anchors = &parsed.anchors();
    let mut wanted = vec![false; anchors.list.len()];
    for &index in dirty {
        wanted[index as usize] = true;
    }
    let mut views: FxHashMap<u32, String> =
        dirty.iter().map(|&index| (index, String::new())).collect();
    parsed.with(|module, facts, _, _| {
        let imports = parsed
            .imports
            .get_or_init(|| solid_semantic::Imports::find(&module.program));
        let values = parsed.values.get_or_init(|| {
            solid_semantic::Values::find(&module.program, &facts.scoping, imports, None)
        });
        struct Collect<'c> {
            parsed: &'c Parsed,
            wanted: &'c [bool],
            views: &'c mut FxHashMap<u32, String>,
            values: &'c solid_semantic::Values,
            scoping: &'c oxc_semantic::Scoping,
            /// The function anchors open around the walk (innermost last).
            functions: Vec<Span>,
        }
        impl Collect<'_> {
            fn owner(&self, span: Span) -> Option<u32> {
                // The innermost function anchor around the node.
                let mut index = self.parsed.anchors().innermost(span)?;
                loop {
                    let anchor = &self.parsed.anchors().list[index as usize];
                    if anchor.kind == Kind::Function {
                        return Some(index);
                    }
                    if anchor.parent == crate::anchors::ROOT {
                        return None;
                    }
                    index = anchor.parent;
                }
            }

            fn record(&mut self, span: Span, value: String) {
                let Some(owner) = self.owner(span) else {
                    return;
                };
                if !self.wanted[owner as usize] {
                    return;
                }
                let base = self.parsed.anchors().list[owner as usize].span.start;
                let view = self.views.get_mut(&owner).expect("wanted");
                let _ = writeln!(view, "{}..{} {}", span.start - base, span.end - base, value);
            }
        }
        impl<'a> Visit<'a> for Collect<'_> {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                match kind {
                    AstKind::VariableDeclarator(declarator) => {
                        if let Some(init) = &declarator.init {
                            let value = format!("{:?}", self.values.of(self.scoping, init));
                            self.record(declarator.span, value);
                        }
                    }
                    AstKind::JSXExpressionContainer(container) => {
                        let value = format!(
                            "{:?}",
                            self.values.of_jsx(self.scoping, &container.expression)
                        );
                        self.record(container.span, value);
                    }
                    _ => {}
                }
                let _ = &self.functions;
            }
        }
        let mut collect = Collect {
            parsed,
            wanted: &wanted,
            views: &mut views,
            values,
            scoping: &facts.scoping,
            functions: Vec::new(),
        };
        collect.visit_program(&module.program);
    });
    let mut out: Vec<(u32, Option<FactView>)> = views
        .into_iter()
        .map(|(index, view)| (index, Some(Rc::from(view))))
        .collect();
    out.sort_unstable_by_key(|(index, _)| *index);
    out
}

/// The render facts (`solid_plan::effective`) of one native element, in the four DOM/SSR
/// modes, spans relative to the element. Reads the parse (exact; cut off by value).
fn render_of(db: &Db, key: &Key) -> Option<FactView> {
    let parsed = db.parsed.get(db, &()).0.clone();
    let index = *parsed.anchors().by_key.get(key)?;
    let anchor = &parsed.anchors().list[index as usize];
    if anchor.kind != Kind::Element || !parsed.ensure_plans() {
        return None;
    }
    parsed.with(|_, _, plans, _| {
        let plans = plans?;
        let facts = parsed
            .render
            .get_or_init(|| Some(solid_plan::effective::RenderFacts::without_options(plans)))
            .as_ref()?;
        use solid_plan::effective::Mode;
        let mut view = String::new();
        for mode in [
            Mode::Dom,
            Mode::DomHydratable,
            Mode::Ssr,
            Mode::SsrHydratable,
        ] {
            let effective = facts.effective(plans, anchor.node, mode)?;
            let _ = writeln!(
                view,
                "{mode:?} emitted={:?} in_root={:?} verdicts={:?}\n{:?}",
                facts.emitted(plans, anchor.node, mode),
                facts.in_root_tree(plans, anchor.node, mode),
                facts.verdicts(plans, anchor.node, mode),
                effective
            );
        }
        Some(Rc::from(relativize(&view, anchor.span.start)))
    })?
}

/// `Span { start: a, end: b }` in a debug string, made relative to `base` (absolute when before
/// it).
fn relativize(text: &str, base: u32) -> String {
    const OPEN: &str = "Span { start: ";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        out.push_str(&rest[..at + OPEN.len()]);
        rest = &rest[at + OPEN.len()..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let start: u32 = rest[..digits].parse().unwrap_or(0);
        rest = &rest[digits..];
        let Some(end_at) = rest.find("end: ") else {
            break;
        };
        let tail = &rest[end_at + 5..];
        let end_digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        let end: u32 = tail[..end_digits].parse().unwrap_or(0);
        if start >= base {
            let _ = write!(out, "+{}, end: +{}", start - base, end - base);
        } else {
            let _ = write!(out, "{start}, end: {end}");
        }
        rest = &tail[end_digits..];
    }
    out.push_str(rest);
    out
}

/// What [`Doc::diagnostics`] would report with every anchor recomputed: for tests.
pub fn span_of(diagnostic: &Diagnostic) -> Span {
    diagnostic.span
}

#[allow(dead_code)]
fn _assert_spans(span: Span) -> Span {
    span.span()
}
