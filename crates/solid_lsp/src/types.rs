//! The type pass of the language server (ARCHITECTURE.md D12): diagnostics are published from
//! the compiler's facts first, then a debounced background pass answers the rules' type
//! questions and the files whose results the answers change are published again.
//!
//! The type layer (`solid_types`: tsrs's API in process, linked by the binary the types
//! workspace builds, `tools/types`) lives on a worker thread, so a keystroke never waits for it; the main thread only plans a batch
//! (`Project::type_plan`, after the debounce) and applies the reply (`Project::apply_types`),
//! which drops answers to a text edited since. The session is created on the first batch that
//! asks something. One batch is in flight at a time; edits meanwhile schedule the next.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, at, never, unbounded};
use solid_project::{TypeBatch, TypeOracle, TypeReply};
use solid_types::{Stats, TsrsOracle};

/// The quiet time after the last flush before the type pass runs.
pub const DEBOUNCE: Duration = Duration::from_millis(60);

/// What the worker sends back: the batch, the oracle's reply, its stats after it.
pub type Reply = (TypeBatch, Result<TypeReply, String>, Stats);

pub struct Types {
    sender: Option<Sender<TypeBatch>>,
    pub replies: Receiver<Reply>,
    /// A batch the worker is answering.
    pub in_flight: Option<Instant>,
    /// When the next pass runs (the debounce), if one is wanted ([`Types::schedule`]).
    pub due: Option<Instant>,
    /// Fires at `due` (never without one).
    pub timer: Receiver<Instant>,
    /// The environment's hash is computed on the first pass.
    pub environment: Option<u128>,
    pub identity: String,
    /// Whether the unavailable notice was shown.
    pub noticed: bool,
    pub stats: Stats,
    /// Questions taken from the disk cache, batches planned, the last pass's round trip.
    pub from_cache: usize,
    pub passes: usize,
    pub last: Option<Duration>,
    /// From `initialized` to the first type-refined publication.
    pub first_refined: Option<Duration>,
}

impl Types {
    /// The worker for the project at `root` (`None`: types off).
    pub fn new(root: Option<&str>) -> Types {
        let (reply_sender, replies) = unbounded();
        let mut identity = "none".to_owned();
        let sender = root.map(|root| {
            let oracle = TsrsOracle::linked(root.to_owned());
            if let Some(oracle) = &oracle {
                identity = oracle.identity();
            }
            let (sender, batches) = unbounded::<TypeBatch>();
            std::thread::Builder::new()
                .name("solid-lsp types".to_owned())
                .spawn(move || work(oracle, &batches, &reply_sender))
                .expect("spawn the type worker");
            sender
        });
        Types {
            sender,
            replies,
            in_flight: None,
            due: None,
            timer: never(),
            environment: None,
            identity,
            noticed: false,
            stats: Stats::default(),
            from_cache: 0,
            passes: 0,
            last: None,
            first_refined: None,
        }
    }

    /// Runs the next pass [`DEBOUNCE`] from now (a later flush pushes it back), or never.
    pub fn schedule(&mut self, wanted: bool) {
        if wanted {
            let due = Instant::now() + DEBOUNCE;
            // Pushed back only when it moves by more than a few milliseconds: a burst of
            // keystrokes does not make a timer each.
            if self
                .due
                .is_none_or(|current| due > current + Duration::from_millis(5))
            {
                self.due = Some(due);
                self.timer = at(due);
            }
        } else {
            self.due = None;
            self.timer = never();
        }
    }

    pub fn enabled(&self) -> bool {
        self.sender.is_some()
    }

    /// Hands `batch` to the worker.
    pub fn send(&mut self, batch: TypeBatch) {
        if let Some(sender) = &self.sender
            && sender.send(batch).is_ok()
        {
            self.in_flight = Some(Instant::now());
        }
    }
}

fn work(mut oracle: Option<TsrsOracle>, batches: &Receiver<TypeBatch>, replies: &Sender<Reply>) {
    for batch in batches {
        let reply = match &mut oracle {
            Some(oracle) => oracle.answer(&batch),
            None => Err("this build has no type layer".to_owned()),
        };
        let stats = oracle
            .as_ref()
            .map(|oracle| oracle.stats.clone())
            .unwrap_or_default();
        if replies.send((batch, reply, stats)).is_err() {
            return;
        }
    }
}

/// The files the type layer's answers depend on under `roots` (configurations, lockfiles,
/// `.d.ts` files; `node_modules` skipped, ignore files respected), and the paths of the source
/// files the store checks (the set is part of the environment: the walk sees it whole, the
/// store only once the background load is done).
pub fn environment_files(roots: &[String]) -> (Vec<PathBuf>, Vec<String>) {
    let mut found = Vec::new();
    let mut sources = Vec::new();
    for root in roots {
        let walk = ignore::WalkBuilder::new(root)
            .require_git(false)
            .filter_entry(|entry| entry.file_name() != "node_modules")
            .build();
        for entry in walk.flatten() {
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.path().to_string_lossy();
            if crate::loader::checked_file(&path) {
                sources.push(solid_project::normalize_path(&path));
            } else if entry
                .file_name()
                .to_str()
                .is_some_and(solid_types::is_environment_file)
            {
                found.push(entry.into_path());
            }
        }
    }
    (found, sources)
}
