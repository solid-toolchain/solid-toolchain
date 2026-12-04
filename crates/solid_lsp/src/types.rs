//! The type pass of the language server (ARCHITECTURE.md D12): diagnostics are published from
//! the compiler's facts first, then a debounced background pass answers the rules' type
//! questions and the files whose results the answers change are published again.
//!
//! The type layer (`solid_types`: tsrs's API in process, linked by the binary the types
//! workspace builds, `tools/types`) lives on a worker thread, so a keystroke never waits for it; the main thread only plans a batch
//! (`Project::type_plan`, after the debounce) and applies the reply (`Project::apply_types`),
//! which drops answers to a text edited since. The session is created on the first batch that
//! asks something. One batch is in flight at a time; edits meanwhile schedule the next.
//!
//! Open documents first: a pass asks for the open documents' questions alone whenever one of
//! them waits (the first one right after a document is opened, without the debounce), so the
//! first batch opens only the programs the open documents belong to and their answers never
//! wait behind the rest of the project's. The other files that wait are kept in
//! [`Types::background`] and asked [`BACKGROUND_BATCH`] files at a time once no open document
//! waits, and only when `diagnostics.workspace` publishes them; otherwise when one is opened.
//!
//! Building the program is most of the first batch's time, whatever it asks. So as soon as an
//! open document's facts ask something, the worker opens the session and a snapshot with the
//! open documents ([`Job::Open`]), and the environment's hash is computed on a thread of its
//! own ([`Types::start_environment`]), both while the background load completes the store; the
//! first batch is planned when the load is done (each answer records its import closure, which
//! must be whole: the store's, as before) and only asks.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, at, never, unbounded};
use solid_project::{FileId, TypeBatch, TypeOracle, TypeReply};
use solid_types::{Stats, TsrsOracle};

/// The quiet time after the last flush before the type pass runs.
pub const DEBOUNCE: Duration = Duration::from_millis(60);

/// How soon a pass that found the environment's hash still being computed runs again.
pub const ENVIRONMENT_POLL: Duration = Duration::from_millis(2);

/// The most files a background batch asks (files no open document is): an open document's
/// pass waits at most for one of these.
pub const BACKGROUND_BATCH: usize = 32;

/// What the worker sends back: the batch, the oracle's reply, its stats after it.
pub type Reply = (TypeBatch, Result<TypeReply, String>, Stats);

/// What the worker is handed.
pub enum Job {
    /// Open the session and a snapshot with these documents (no reply: a failure is kept and
    /// answers the next batch).
    Open(Vec<(String, std::sync::Arc<str>)>),
    Batch(TypeBatch),
}

pub struct Types {
    sender: Option<Sender<Job>>,
    pub replies: Receiver<Reply>,
    /// A batch the worker is answering.
    pub in_flight: Option<Instant>,
    /// When the next pass runs (the debounce), if one is wanted ([`Types::schedule`]).
    pub due: Option<Instant>,
    /// Fires at `due` (never without one).
    pub timer: Receiver<Instant>,
    /// The environment's hash, computed for the first pass (and again after a file it hashes
    /// changed).
    environment: Option<u128>,
    /// The files the configs' `extends` chains reach that the last hash read (normalized
    /// paths; `solid_resolve::extended_configs`: a `./base.json` whose `strict` a program
    /// merges): an edit to one forgets the hash, as one to a file named as a config does.
    extended: Vec<String>,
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
    /// Files whose questions wait but that no open document is: asked once no open document
    /// waits (with `diagnostics.workspace`), or when opened. Checked again when planned.
    pub background: BTreeSet<FileId>,
    /// A document was opened: its first pass runs without the debounce.
    pub urgent: bool,
    /// The files of the first batch sent to the worker, and the background batches sent.
    pub first_batch: Option<Vec<String>>,
    pub background_batches: usize,
    /// From `initialized` to the last reply applied.
    pub last_reply: Option<Duration>,
    /// The open documents' snapshot was requested ([`Job::Open`]).
    pub opened: bool,
    /// The environment's hash, being computed ([`Types::start_environment`]).
    environment_job: Option<Receiver<(u128, Vec<String>)>>,
    /// Time spent loading the open documents' closures ahead of the background load.
    pub closures_loaded: Duration,
    /// Whether the project was given an environment's hash ([`Types::environment_ready`]).
    applied: bool,
    /// A file the environment hashes changed after the project was given one: a pass runs to
    /// give it the new hash, whether or not a file's questions wait (fable-pr50 E2).
    pub rehash: bool,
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
            let (sender, batches) = unbounded::<Job>();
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
            extended: Vec::new(),
            identity,
            noticed: false,
            stats: Stats::default(),
            from_cache: 0,
            passes: 0,
            last: None,
            first_refined: None,
            background: BTreeSet::new(),
            urgent: false,
            first_batch: None,
            background_batches: 0,
            last_reply: None,
            opened: false,
            environment_job: None,
            closures_loaded: Duration::ZERO,
            applied: false,
            rehash: false,
        }
    }

    /// Runs the next pass [`DEBOUNCE`] from now (a later flush pushes it back), or never.
    pub fn schedule(&mut self, wanted: bool) {
        if wanted {
            self.schedule_in(DEBOUNCE);
        } else {
            self.due = None;
            self.timer = never();
        }
    }

    /// Runs the next pass `delay` from now: an earlier time than the one set wins, a later one
    /// pushes it back only when it moves by more than a few milliseconds (a burst of
    /// keystrokes does not make a timer each).
    pub fn schedule_in(&mut self, delay: Duration) {
        let due = Instant::now() + delay;
        if self
            .due
            .is_none_or(|current| due < current || due > current + Duration::from_millis(5))
        {
            self.due = Some(due);
            self.timer = at(due);
        }
    }

    pub fn enabled(&self) -> bool {
        self.sender.is_some()
    }

    /// Hands `batch` to the worker.
    pub fn send(&mut self, batch: TypeBatch) {
        if let Some(sender) = &self.sender
            && sender.send(Job::Batch(batch)).is_ok()
        {
            self.in_flight = Some(Instant::now());
        }
    }

    /// Has the worker open the session and a snapshot with `documents`, once.
    pub fn open(&mut self, documents: Vec<(String, std::sync::Arc<str>)>) {
        if self.opened {
            return;
        }
        self.opened = true;
        if let Some(sender) = &self.sender {
            let _ = sender.send(Job::Open(documents));
        }
    }

    /// Starts computing the environment's hash of the project at `roots` on a thread (unless
    /// it is known or being computed).
    pub fn start_environment(&mut self, roots: &[String]) {
        if self.environment.is_some() || self.environment_job.is_some() {
            return;
        }
        let (sender, receiver) = unbounded();
        let roots = roots.to_vec();
        let identity = self.identity.clone();
        let spawned = std::thread::Builder::new()
            .name("solid-lsp environment".to_owned())
            .spawn(move || {
                let _ = sender.send(environment(&identity, &roots));
            });
        if spawned.is_ok() {
            self.environment_job = Some(receiver);
        }
    }

    /// The environment's hash if known, or once its thread is done; `None` while it is being
    /// computed (started if it was not): the caller tries again rather than wait.
    /// The caller gives it to the project: [`Types::rehash`] is cleared.
    pub fn environment_ready(&mut self, roots: &[String]) -> Option<u128> {
        let environment = if self.environment.is_some() {
            self.environment
        } else {
            if self.environment_job.is_none() {
                self.start_environment(roots);
            }
            match self.environment_job.as_ref().map(Receiver::try_recv) {
                Some(Ok((environment, extended))) => {
                    self.environment_job = None;
                    self.environment = Some(environment);
                    self.extended = extended;
                    self.environment
                }
                Some(Err(crossbeam_channel::TryRecvError::Empty)) => None,
                // No thread: computed here.
                _ => Some(self.environment(roots)),
            }
        };
        if environment.is_some() {
            self.applied = true;
            self.rehash = false;
        }
        environment
    }

    /// The environment's hash: known, or waited for if being computed, or computed now.
    pub fn environment(&mut self, roots: &[String]) -> u128 {
        if let Some(environment) = self.environment {
            return environment;
        }
        let (environment, extended) = self
            .environment_job
            .take()
            .and_then(|job| job.recv().ok())
            .unwrap_or_else(|| environment(&self.identity, roots));
        self.environment = Some(environment);
        self.extended = extended;
        environment
    }

    /// Whether `path` (normalized) is a file a config's `extends` chain reaches that the hash
    /// read ([`Types::forget_environment`] on its edit).
    pub fn extends_to(&self, path: &str) -> bool {
        self.extended.iter().any(|known| known == path)
    }

    /// A file the environment hashes changed: computed again for the next pass, which runs
    /// once the project was given a hash ([`Types::rehash`]).
    pub fn forget_environment(&mut self) {
        self.environment = None;
        self.environment_job = None;
        self.rehash |= self.applied;
    }
}

/// The environment's hash of the project at `roots` (D12), and the files the configs'
/// `extends` chains reach beyond those named as configs (hashed too: normalized paths).
fn environment(identity: &str, roots: &[String]) -> (u128, Vec<String>) {
    let (mut files, sources) = environment_files(roots);
    let mut extended = solid_resolve::extended_configs(&files);
    extended.retain(|path| !files.contains(path));
    files.extend(extended.iter().cloned());
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let hash = solid_types::environment(identity, &files, &sources);
    let extended = extended
        .iter()
        .map(|path| solid_project::normalize_path(&path.to_string_lossy()))
        .collect();
    (hash, extended)
}

fn work(mut oracle: Option<TsrsOracle>, jobs: &Receiver<Job>, replies: &Sender<Reply>) {
    for job in jobs {
        let batch = match job {
            Job::Open(documents) => {
                if let Some(oracle) = &mut oracle {
                    let _ = oracle.open(&documents);
                }
                continue;
            }
            Job::Batch(batch) => batch,
        };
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
    let Some((first, rest)) = roots.split_first() else {
        return (Vec::new(), Vec::new());
    };
    let found = std::sync::Mutex::new((Vec::new(), Vec::new()));
    let mut builder = ignore::WalkBuilder::new(first);
    for root in rest {
        builder.add(root);
    }
    // On every core, as the background load walks (the hash sorts what it is given).
    builder
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules")
        .build_parallel()
        .run(|| {
            Box::new(|entry| {
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                {
                    let path = entry.path().to_string_lossy();
                    if crate::loader::checked_file(&path) {
                        let path = solid_project::normalize_path(&path);
                        found.lock().expect("not poisoned").1.push(path);
                    } else if entry
                        .file_name()
                        .to_str()
                        .is_some_and(solid_types::is_environment_file)
                    {
                        found
                            .lock()
                            .expect("not poisoned")
                            .0
                            .push(entry.into_path());
                    }
                }
                ignore::WalkState::Continue
            })
        });
    let (mut files, mut sources) = found.into_inner().expect("not poisoned");
    files.sort_unstable();
    files.dedup();
    sources.sort_unstable();
    sources.dedup();
    (files, sources)
}
