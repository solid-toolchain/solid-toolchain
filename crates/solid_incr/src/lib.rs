//! A minimal incremental computation engine (research PoC, `docs/research/fine-grained-incremental.md`).
//!
//! The model is Solid's own, applied to the toolchain: **inputs** are signals (a file's text, a
//! configuration), **memos** are derived values recomputed lazily when something they read
//! changed, and an unchanged result stops propagation (**early cutoff**). It is the red-green
//! algorithm of salsa (rust-analyzer, ty) and Adapton's demand-driven change propagation, cut to
//! what a single-threaded per-document host needs:
//!
//! - **Revisions.** Every input write that changes a value bumps the runtime's revision.
//! - **Recorded dependencies.** A memo's computation runs inside a frame; every input or memo it
//!   reads through [`InputTable::get`] / [`MemoTable::get`] is recorded as a [`Dep`].
//! - **Lazy pull and deep verification.** A memo is only brought up to date when something asks
//!   for it. Asked in a later revision, it first verifies its recorded dependencies (recursively
//!   bringing memo dependencies up to date, which may recompute them); if none changed after the
//!   revision it was verified at, the old value is reused without running its computation.
//! - **Early cutoff.** A recomputed value equal (`Eq`) to the old one keeps its `changed_at`, so
//!   the memos that read it are verified, not recomputed.
//! - **Untracked reads.** [`Runtime::untracked`] reads without recording: the escape hatch for a
//!   "firewall" memo whose soundness is argued from its other dependencies (salsa's
//!   `untracked_read`). The Solid layer uses it to read the per-revision parse from per-anchor
//!   memos, keyed instead by the anchor's content and context hashes.
//! - **Batched values.** [`MemoTable::peek_valid`] and [`MemoTable::insert`] let a host find
//!   which memos must recompute and fill them from one batched computation (one walk of the
//!   tree for every dirty anchor) with the same cutoff and dependency bookkeeping.
//! - **Tracking off.** [`Runtime::untracked_mode`]: no frames, no dependencies, every memo
//!   recomputed once per revision: a one-shot build pays a hash-map insert per memo.
//! - **Bounded memory.** [`MemoTable::set_capacity`]: least-recently-used values are evicted
//!   (dependency metadata kept, so dependents still verify; an evicted memo whose dependencies
//!   did not change is recomputed on demand and keeps its `changed_at`, by determinism).
//!   [`MemoTable::retain`] drops whole slots (an anchor that no longer exists); a dependency on
//!   a dropped slot reads as changed (slot generations).
//!
//! Single-threaded by design (`Cell`/`RefCell`, `Rc`): one engine per document, as the hosts
//! already keep one store entry per file. Nothing here recurses on input nesting: verification
//! recurses on the *query* graph's depth (a handful of layers), never on the syntax tree.

use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;

use rustc_hash::FxHashMap;

/// A table's index in its database ([`Database::table`]).
pub type TableId = u16;

/// A revision of the inputs: bumped by every input write that changes a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Revision(pub u64);

/// One recorded read: a slot of a table, at a generation (a dropped and reused slot is a
/// different dependency).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dep {
    pub table: TableId,
    pub slot: u32,
    pub generation: u32,
}

/// What a database gives the engine: its runtime, and its tables by id (to verify a
/// dependency without knowing its types).
pub trait Database {
    fn runtime(&self) -> &Runtime;
    fn table(&self, table: TableId) -> &dyn Table<Self>;
}

/// A table seen from a dependency: whether a slot's value changed after a revision (bringing a
/// memo up to date first).
pub trait Table<D: ?Sized> {
    fn changed_after(&self, db: &D, slot: u32, generation: u32, after: Revision) -> bool;
    fn name(&self) -> &'static str;
    fn stats(&self) -> Stats;
}

/// Counters of one table, cumulated since it was made ([`Stats::since`] for a delta).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Computations run.
    pub executed: u64,
    /// Computations whose value equalled the previous one (early cutoff).
    pub cutoff: u64,
    /// Values reused in a later revision after verifying their dependencies, without running
    /// the computation.
    pub reused: u64,
    /// Reads of a value already verified in the current revision.
    pub hits: u64,
    /// Values evicted by the capacity bound.
    pub evicted: u64,
    /// Values filled from outside ([`MemoTable::insert`]); counted in `executed` too.
    pub inserted: u64,
    /// Live slots (with or without value) now.
    pub slots: u64,
    /// Slots holding a value now.
    pub values: u64,
}

impl Stats {
    /// The counters accumulated since `before` (the gauges, `slots` and `values`, as now).
    pub fn since(self, before: Stats) -> Stats {
        Stats {
            executed: self.executed - before.executed,
            cutoff: self.cutoff - before.cutoff,
            reused: self.reused - before.reused,
            hits: self.hits - before.hits,
            evicted: self.evicted - before.evicted,
            inserted: self.inserted - before.inserted,
            slots: self.slots,
            values: self.values,
        }
    }
}

#[derive(Default)]
struct Counters {
    executed: Cell<u64>,
    cutoff: Cell<u64>,
    reused: Cell<u64>,
    hits: Cell<u64>,
    evicted: Cell<u64>,
    inserted: Cell<u64>,
}

fn bump(cell: &Cell<u64>) {
    cell.set(cell.get() + 1);
}

/// The revision counter and the stack of dependency frames.
pub struct Runtime {
    revision: Cell<u64>,
    tracking: bool,
    frames: RefCell<Vec<Vec<Dep>>>,
    tick: Cell<u64>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    /// A runtime that records dependencies.
    pub fn new() -> Self {
        Self {
            revision: Cell::new(1),
            tracking: true,
            frames: RefCell::new(Vec::new()),
            tick: Cell::new(0),
        }
    }

    /// A runtime with tracking off: memos are computed at most once per revision and keep no
    /// dependencies (a later revision recomputes all of them). For one-shot builds.
    pub fn untracked_mode() -> Self {
        Self {
            tracking: false,
            ..Self::new()
        }
    }

    pub fn tracking(&self) -> bool {
        self.tracking
    }

    pub fn revision(&self) -> Revision {
        Revision(self.revision.get())
    }

    fn next_revision(&self) -> u64 {
        let next = self.revision.get() + 1;
        self.revision.set(next);
        next
    }

    fn touch(&self) -> u64 {
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        tick
    }

    fn record(&self, dep: Dep) {
        if !self.tracking {
            return;
        }
        if let Some(top) = self.frames.borrow_mut().last_mut() {
            top.push(dep);
        }
    }

    fn push_frame(&self) {
        if self.tracking {
            self.frames.borrow_mut().push(Vec::new());
        }
    }

    fn pop_frame(&self) -> Vec<Dep> {
        if !self.tracking {
            return Vec::new();
        }
        let mut deps = self.frames.borrow_mut().pop().expect("a frame");
        // Few deps per memo: a sort and dedup keeps verification linear in distinct reads.
        deps.sort_unstable_by_key(|dep| (dep.table, dep.slot, dep.generation));
        deps.dedup();
        deps
    }

    /// Runs `read` without recording what it reads in the enclosing memo.
    pub fn untracked<R>(&self, read: impl FnOnce() -> R) -> R {
        self.push_frame();
        let result = read();
        self.pop_frame();
        result
    }

    /// Runs `read` and returns what it read, for a value filled from outside
    /// ([`MemoTable::insert`]).
    pub fn capture<R>(&self, read: impl FnOnce() -> R) -> (R, Vec<Dep>) {
        self.push_frame();
        let result = read();
        (result, self.pop_frame())
    }
}

struct InputSlot<V> {
    value: Rc<V>,
    changed_at: u64,
}

/// A table of inputs: values set from outside; reading one records it.
pub struct InputTable<K, V> {
    id: TableId,
    name: &'static str,
    map: RefCell<FxHashMap<K, u32>>,
    slots: RefCell<Vec<InputSlot<V>>>,
    counters: Counters,
}

impl<K: Hash + Eq + Clone, V: PartialEq> InputTable<K, V> {
    pub fn new(id: TableId, name: &'static str) -> Self {
        Self {
            id,
            name,
            map: RefCell::default(),
            slots: RefCell::default(),
            counters: Counters::default(),
        }
    }

    /// Sets `key` to `value`. A new revision starts only when the value changed; returns
    /// whether it did.
    pub fn set(&self, runtime: &Runtime, key: K, value: V) -> bool {
        let mut map = self.map.borrow_mut();
        let mut slots = self.slots.borrow_mut();
        match map.get(&key) {
            Some(&slot) => {
                let slot = &mut slots[slot as usize];
                if *slot.value == value {
                    return false;
                }
                slot.value = Rc::new(value);
                slot.changed_at = runtime.next_revision();
            }
            None => {
                let changed_at = runtime.next_revision();
                map.insert(key, slots.len() as u32);
                slots.push(InputSlot {
                    value: Rc::new(value),
                    changed_at,
                });
            }
        }
        true
    }

    /// Sets many keys at once: one new revision for all the values that changed (none when
    /// none did). Returns how many changed.
    pub fn set_all(&self, runtime: &Runtime, values: impl IntoIterator<Item = (K, V)>) -> usize {
        let mut map = self.map.borrow_mut();
        let mut slots = self.slots.borrow_mut();
        let mut changed: Vec<u32> = Vec::new();
        let mut same = 0u64;
        for (key, value) in values {
            match map.get(&key) {
                Some(&slot) => {
                    let entry = &mut slots[slot as usize];
                    if *entry.value != value {
                        entry.value = Rc::new(value);
                        changed.push(slot);
                    } else {
                        same += 1;
                    }
                }
                None => {
                    let slot = slots.len() as u32;
                    map.insert(key, slot);
                    slots.push(InputSlot {
                        value: Rc::new(value),
                        changed_at: 0,
                    });
                    changed.push(slot);
                }
            }
        }
        // Counted as a memo would be: changed values "executed", equal ones "cut off".
        self.counters
            .executed
            .set(self.counters.executed.get() + changed.len() as u64);
        self.counters.cutoff.set(self.counters.cutoff.get() + same);
        if !changed.is_empty() {
            let revision = runtime.next_revision();
            for slot in &changed {
                slots[*slot as usize].changed_at = revision;
            }
        }
        changed.len()
    }

    /// Whether `key` was ever set.
    pub fn contains(&self, key: &K) -> bool {
        self.map.borrow().contains_key(key)
    }

    /// The value of `key`, recording the read. Panics when it was never set.
    pub fn get<D: Database + ?Sized>(&self, db: &D, key: &K) -> Rc<V> {
        let slot = *self.map.borrow().get(key).expect("input set");
        db.runtime().record(Dep {
            table: self.id,
            slot,
            generation: 0,
        });
        bump(&self.counters.hits);
        self.slots.borrow()[slot as usize].value.clone()
    }
}

impl<D: ?Sized, K, V> Table<D> for InputTable<K, V> {
    fn changed_after(&self, _: &D, slot: u32, _: u32, after: Revision) -> bool {
        self.slots.borrow()[slot as usize].changed_at > after.0
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn stats(&self) -> Stats {
        let slots = self.slots.borrow().len() as u64;
        Stats {
            hits: self.counters.hits.get(),
            executed: self.counters.executed.get(),
            cutoff: self.counters.cutoff.get(),
            slots,
            values: slots,
            ..Stats::default()
        }
    }
}

struct MemoSlot<K, V> {
    key: K,
    generation: u32,
    alive: bool,
    value: Option<Rc<V>>,
    /// Whether the slot was ever computed (it has `changed_at` and `deps` even when its value
    /// was evicted).
    computed: bool,
    changed_at: u64,
    verified_at: u64,
    deps: Rc<[Dep]>,
    last_used: u64,
    running: bool,
}

/// A table of memos: `compute(db, key)`, brought up to date lazily, with early cutoff.
pub struct MemoTable<D: ?Sized, K, V> {
    id: TableId,
    name: &'static str,
    compute: fn(&D, &K) -> V,
    map: RefCell<FxHashMap<K, u32>>,
    slots: RefCell<Vec<MemoSlot<K, V>>>,
    free: RefCell<Vec<u32>>,
    capacity: Cell<usize>,
    live_values: Cell<usize>,
    counters: Counters,
}

/// What [`MemoTable::verify`] found.
enum Verified<V> {
    /// Up to date, with its value.
    Value(Rc<V>),
    /// Its dependencies did not change but its value was evicted: recompute, keep `changed_at`.
    Evicted,
    /// Never computed, or a dependency changed.
    Stale,
}

impl<D: Database + ?Sized, K: Hash + Eq + Clone, V: Eq> MemoTable<D, K, V> {
    pub fn new(id: TableId, name: &'static str, compute: fn(&D, &K) -> V) -> Self {
        Self {
            id,
            name,
            compute,
            map: RefCell::default(),
            slots: RefCell::default(),
            free: RefCell::default(),
            capacity: Cell::new(0),
            live_values: Cell::new(0),
            counters: Counters::default(),
        }
    }

    /// At most `capacity` values kept (0: unbounded); the least recently used are evicted.
    pub fn set_capacity(&self, capacity: usize) {
        self.capacity.set(capacity);
        self.enforce_capacity();
    }

    fn slot_for(&self, key: &K) -> u32 {
        if let Some(&slot) = self.map.borrow().get(key) {
            return slot;
        }
        let mut slots = self.slots.borrow_mut();
        let fresh = |generation| MemoSlot {
            key: key.clone(),
            generation,
            alive: true,
            value: None,
            computed: false,
            changed_at: 0,
            verified_at: 0,
            deps: Rc::from([]),
            last_used: 0,
            running: false,
        };
        let slot = match self.free.borrow_mut().pop() {
            Some(slot) => {
                let generation = slots[slot as usize].generation + 1;
                slots[slot as usize] = fresh(generation);
                slot
            }
            None => {
                slots.push(fresh(0));
                (slots.len() - 1) as u32
            }
        };
        self.map.borrow_mut().insert(key.clone(), slot);
        slot
    }

    fn dep(&self, slot: u32) -> Dep {
        Dep {
            table: self.id,
            slot,
            generation: self.slots.borrow()[slot as usize].generation,
        }
    }

    /// The value of `key`, brought up to date, recording the read.
    pub fn get(&self, db: &D, key: &K) -> Rc<V> {
        let slot = self.slot_for(key);
        let value = self.ensure(db, slot);
        db.runtime().record(self.dep(slot));
        value
    }

    /// The value of `key` if it is up to date without running its computation (its
    /// dependencies verified, memos among them brought up to date); `None` when it must be
    /// recomputed. Records nothing.
    pub fn peek_valid(&self, db: &D, key: &K) -> Option<Rc<V>> {
        let runtime = db.runtime();
        if !runtime.tracking() {
            let slot = *self.map.borrow().get(key)?;
            let slots = self.slots.borrow();
            let slot = &slots[slot as usize];
            return (slot.verified_at == runtime.revision().0)
                .then(|| slot.value.clone())
                .flatten();
        }
        let slot = *self.map.borrow().get(key)?;
        match runtime.untracked(|| self.verify(db, slot)) {
            Verified::Value(value) => Some(value),
            Verified::Evicted | Verified::Stale => None,
        }
    }

    /// Fills `key` with a value computed outside (a batch), which read `deps`: early cutoff
    /// against the previous value as for a computation. Returns the stored value.
    pub fn insert(&self, db: &D, key: &K, value: V, deps: Vec<Dep>) -> Rc<V> {
        let slot = self.slot_for(key);
        bump(&self.counters.inserted);
        self.store(db.runtime(), slot, value, deps, false)
    }

    /// Drops every slot whose key `keep` refuses: values, dependencies and all. A memo that
    /// read a dropped slot sees it changed.
    pub fn retain(&self, mut keep: impl FnMut(&K) -> bool) {
        let mut map = self.map.borrow_mut();
        let mut slots = self.slots.borrow_mut();
        let mut free = self.free.borrow_mut();
        map.retain(|key, &mut slot| {
            if keep(key) {
                return true;
            }
            let slot_ref = &mut slots[slot as usize];
            if slot_ref.value.take().is_some() {
                self.live_values.set(self.live_values.get() - 1);
            }
            slot_ref.alive = false;
            slot_ref.deps = Rc::from([]);
            free.push(slot);
            false
        });
    }

    /// Brings `slot` up to date and returns its value.
    fn ensure(&self, db: &D, slot: u32) -> Rc<V> {
        let runtime = db.runtime();
        let keep_changed_at = match self.verify(db, slot) {
            Verified::Value(value) => return value,
            Verified::Evicted => true,
            Verified::Stale => false,
        };
        let key = {
            let mut slots = self.slots.borrow_mut();
            let slot = &mut slots[slot as usize];
            assert!(!slot.running, "cycle in memo {}", self.name);
            slot.running = true;
            slot.key.clone()
        };
        runtime.push_frame();
        let value = (self.compute)(db, &key);
        let deps = runtime.pop_frame();
        self.slots.borrow_mut()[slot as usize].running = false;
        self.store(runtime, slot, value, deps, keep_changed_at)
    }

    /// Whether the value can be reused at the current revision; verifies (and so may
    /// recompute) the memos it depends on.
    fn verify(&self, db: &D, slot: u32) -> Verified<V> {
        let runtime = db.runtime();
        let now = runtime.revision().0;
        let (verified_at, deps) = {
            let mut slots = self.slots.borrow_mut();
            let entry = &mut slots[slot as usize];
            if !entry.computed {
                return Verified::Stale;
            }
            if entry.verified_at == now {
                if let Some(value) = &entry.value {
                    entry.last_used = runtime.touch();
                    bump(&self.counters.hits);
                    return Verified::Value(value.clone());
                }
                return Verified::Evicted;
            }
            if !runtime.tracking() {
                return Verified::Stale;
            }
            (entry.verified_at, entry.deps.clone())
        };
        for dep in deps.iter() {
            if db.table(dep.table).changed_after(
                db,
                dep.slot,
                dep.generation,
                Revision(verified_at),
            ) {
                return Verified::Stale;
            }
        }
        let mut slots = self.slots.borrow_mut();
        let entry = &mut slots[slot as usize];
        entry.verified_at = now;
        match &entry.value {
            Some(value) => {
                entry.last_used = runtime.touch();
                bump(&self.counters.reused);
                Verified::Value(value.clone())
            }
            None => Verified::Evicted,
        }
    }

    fn store(
        &self,
        runtime: &Runtime,
        slot: u32,
        value: V,
        deps: Vec<Dep>,
        keep_changed_at: bool,
    ) -> Rc<V> {
        let now = runtime.revision().0;
        bump(&self.counters.executed);
        let stored = {
            let mut slots = self.slots.borrow_mut();
            let entry = &mut slots[slot as usize];
            let same = entry.value.as_deref() == Some(&value);
            let value = if same {
                bump(&self.counters.cutoff);
                entry.value.clone().expect("same")
            } else {
                if !keep_changed_at || !entry.computed {
                    entry.changed_at = now;
                }
                if entry.value.is_none() {
                    self.live_values.set(self.live_values.get() + 1);
                }
                let value = Rc::new(value);
                entry.value = Some(value.clone());
                value
            };
            entry.computed = true;
            entry.verified_at = now;
            entry.deps = Rc::from(deps);
            entry.last_used = runtime.touch();
            value
        };
        self.enforce_capacity();
        stored
    }

    fn enforce_capacity(&self) {
        let capacity = self.capacity.get();
        if capacity == 0 || self.live_values.get() <= capacity {
            return;
        }
        // Evict down to three quarters, least recently used first: amortized O(1) per store.
        let target = capacity * 3 / 4;
        let mut slots = self.slots.borrow_mut();
        let mut held: Vec<(u64, usize)> = slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.value.is_some() && !slot.running)
            .map(|(index, slot)| (slot.last_used, index))
            .collect();
        held.sort_unstable();
        let excess = self.live_values.get().saturating_sub(target);
        for &(_, index) in held.iter().take(excess) {
            slots[index].value = None;
            bump(&self.counters.evicted);
            self.live_values.set(self.live_values.get() - 1);
        }
    }

    /// Every live key (for a host's own bookkeeping).
    pub fn keys(&self) -> Vec<K> {
        self.map.borrow().keys().cloned().collect()
    }
}

impl<D: Database + ?Sized, K: Hash + Eq + Clone, V: Eq> Table<D> for MemoTable<D, K, V> {
    fn changed_after(&self, db: &D, slot: u32, generation: u32, after: Revision) -> bool {
        {
            let slots = self.slots.borrow();
            let entry = &slots[slot as usize];
            if !entry.alive || entry.generation != generation {
                return true;
            }
        }
        // Brought up to date (recomputed if a dependency changed), then compared.
        match self.verify(db, slot) {
            Verified::Value(_) => {}
            Verified::Evicted | Verified::Stale => {
                db.runtime().untracked(|| self.ensure(db, slot));
            }
        }
        self.slots.borrow()[slot as usize].changed_at > after.0
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn stats(&self) -> Stats {
        let slots = self.map.borrow().len() as u64;
        Stats {
            executed: self.counters.executed.get(),
            cutoff: self.counters.cutoff.get(),
            reused: self.counters.reused.get(),
            hits: self.counters.hits.get(),
            evicted: self.counters.evicted.get(),
            inserted: self.counters.inserted.get(),
            slots,
            values: self.live_values.get() as u64,
        }
    }
}

#[cfg(test)]
mod tests;
