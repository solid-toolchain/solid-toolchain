use std::cell::Cell;

use super::*;

/// A toy database: `text` inputs, `len` = text length, `parity` = len % 2 (cutoff), `report`
/// reads `parity` and counts its runs.
struct Db {
    runtime: Runtime,
    text: InputTable<u32, String>,
    len: MemoTable<Db, u32, usize>,
    parity: MemoTable<Db, u32, usize>,
    report: MemoTable<Db, u32, String>,
    report_runs: Cell<u32>,
}

impl Database for Db {
    fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    fn table(&self, table: TableId) -> &dyn Table<Self> {
        match table {
            0 => &self.text,
            1 => &self.len,
            2 => &self.parity,
            _ => &self.report,
        }
    }
}

fn db(runtime: Runtime) -> Db {
    Db {
        runtime,
        text: InputTable::new(0, "text"),
        len: MemoTable::new(1, "len", |db: &Db, key| db.text.get(db, key).len()),
        parity: MemoTable::new(2, "parity", |db: &Db, key| *db.len.get(db, key) % 2),
        report: MemoTable::new(3, "report", |db: &Db, key| {
            db.report_runs.set(db.report_runs.get() + 1);
            format!("parity {}", db.parity.get(db, key))
        }),
        report_runs: Cell::new(0),
    }
}

#[test]
fn early_cutoff_stops_propagation() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "ab".into());
    assert_eq!(*db.report.get(&db, &0), "parity 0");
    assert_eq!(db.report_runs.get(), 1);
    // Same parity: len and parity recompute, report is verified, not rerun.
    db.text.set(&db.runtime, 0, "abcd".into());
    assert_eq!(*db.report.get(&db, &0), "parity 0");
    assert_eq!(db.report_runs.get(), 1);
    assert_eq!(db.parity.stats().cutoff, 1);
    // Parity changes: report reruns.
    db.text.set(&db.runtime, 0, "abc".into());
    assert_eq!(*db.report.get(&db, &0), "parity 1");
    assert_eq!(db.report_runs.get(), 2);
}

#[test]
fn equal_input_starts_no_revision() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "ab".into());
    let revision = db.runtime.revision();
    assert!(!db.text.set(&db.runtime, 0, "ab".into()));
    assert_eq!(db.runtime.revision(), revision);
}

#[test]
fn independent_keys_are_not_recomputed() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "a".into());
    db.text.set(&db.runtime, 1, "bb".into());
    db.report.get(&db, &0);
    db.report.get(&db, &1);
    let before = db.len.stats();
    db.text.set(&db.runtime, 0, "aaa".into());
    db.report.get(&db, &0);
    db.report.get(&db, &1);
    let delta = db.len.stats().since(before);
    assert_eq!(delta.executed, 1);
    assert_eq!(delta.reused, 1);
}

#[test]
fn eviction_keeps_answers() {
    let db = db(Runtime::new());
    db.report.set_capacity(4);
    for key in 0..20 {
        db.text.set(&db.runtime, key, "x".repeat(key as usize));
    }
    for key in 0..20 {
        assert_eq!(*db.report.get(&db, &key), format!("parity {}", key % 2));
    }
    assert!(db.report.stats().values <= 4);
    assert!(db.report.stats().evicted > 0);
    db.text.set(&db.runtime, 3, "yyyy".into());
    for key in 0..20 {
        let parity = if key == 3 { 0 } else { key % 2 };
        assert_eq!(*db.report.get(&db, &key), format!("parity {parity}"));
    }
}

#[test]
fn retained_slots_read_as_changed() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "ab".into());
    db.report.get(&db, &0);
    db.parity.retain(|_| false);
    db.text.set(&db.runtime, 9, "unrelated".into());
    let runs = db.report_runs.get();
    db.report.get(&db, &0);
    assert_eq!(db.report_runs.get(), runs + 1);
}

#[test]
fn untracked_mode_recomputes_each_revision() {
    let db = db(Runtime::untracked_mode());
    db.text.set(&db.runtime, 0, "ab".into());
    db.report.get(&db, &0);
    db.report.get(&db, &0);
    assert_eq!(db.report_runs.get(), 1);
    db.text.set(&db.runtime, 0, "abcd".into());
    db.report.get(&db, &0);
    assert_eq!(db.report_runs.get(), 2);
}

#[test]
fn batched_insert_and_peek() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "ab".into());
    assert!(db.report.peek_valid(&db, &0).is_none());
    let (value, deps) = db
        .runtime
        .capture(|| format!("parity {}", db.parity.get(&db, &0)));
    db.report.insert(&db, &0, value, deps);
    assert_eq!(
        db.report.peek_valid(&db, &0).as_deref().map(String::as_str),
        Some("parity 0")
    );
    db.text.set(&db.runtime, 0, "abcd".into());
    assert!(db.report.peek_valid(&db, &0).is_some(), "cut off at parity");
    db.text.set(&db.runtime, 0, "abc".into());
    assert!(db.report.peek_valid(&db, &0).is_none());
}

#[test]
fn set_all_starts_one_revision() {
    let db = db(Runtime::new());
    db.text.set(&db.runtime, 0, "ab".into());
    db.text.set(&db.runtime, 1, "a".into());
    db.report.get(&db, &0);
    db.report.get(&db, &1);
    let revision = db.runtime.revision();
    let changed = db.text.set_all(
        &db.runtime,
        [
            (0, "ab".to_string()),
            (1, "abc".to_string()),
            (2, "x".to_string()),
        ],
    );
    assert_eq!(changed, 2);
    assert_eq!(db.runtime.revision().0, revision.0 + 1);
    let runs = db.report_runs.get();
    db.report.get(&db, &0);
    assert_eq!(db.report_runs.get(), runs, "key 0 unchanged");
    db.report.get(&db, &1);
    assert_eq!(
        db.report_runs.get(),
        runs,
        "key 1: parity unchanged, cut off"
    );
    assert_eq!(db.text.set_all(&db.runtime, [(2, "x".to_string())]), 0);
    assert_eq!(db.runtime.revision().0, revision.0 + 1);
}
