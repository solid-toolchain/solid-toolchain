//! The type pass (ARCHITECTURE.md D12): after the load (and after each `--watch` edit), the
//! rules' type questions that wait for answers go to the type layer in one batch, and the files
//! whose results the answers change are reported with them. On by default, `--no-types` turns
//! it off. The type layer (`solid_types`: tsrs's API in process, linked by the binary the types
//! workspace builds, `tools/types`) is created on the first batch that asks something: a
//! project whose rules ask nothing, or whose answers all come from the disk cache, never
//! creates it. If it is missing, fails or times out, the
//! results are the compiler's facts alone, with one notice on stderr.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use solid_project::{FileId, TypeBatch, TypeOracle, TypeReply};
use solid_types::{Stats, TsrsOracle};

use crate::Loaded;

/// How long a batch may take before the type layer is given up (`SOLID_CHECK_TYPES_TIMEOUT_MS`).
fn timeout() -> Duration {
    std::env::var("SOLID_CHECK_TYPES_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(Duration::from_secs(120), Duration::from_millis)
}

pub(crate) struct Types {
    enabled: bool,
    /// The oracle, while it has not failed; it lives on its own thread during a batch.
    oracle: Option<TsrsOracle>,
    /// The configuration files the walk found that the answers depend on
    /// ([`solid_types::environment`]).
    environment: Vec<PathBuf>,
    /// The files their `extends` chains reach (`solid_resolve::extended_configs`: a
    /// `./base.json` whose `strict` the program merges), found when the environment is hashed.
    extended: Vec<PathBuf>,
    /// Set when the environment must be hashed again.
    environment_dirty: bool,
    /// Whether it was hashed once (answers may depend on it).
    hashed: bool,
    /// Whether the fallback notice was printed.
    noticed: bool,
    /// Whether the notices of a degraded project were printed ([`Types::notices`]): the
    /// configs' search with no boundary, and (`--watch`) a program's file the walk does not
    /// hold.
    noticed_coverage: bool,
    noticed_unseen: bool,
    /// The last stats the oracle reported, and the questions answered from the disk cache.
    pub stats: Stats,
    pub from_cache: usize,
    pub time: Duration,
}

impl Types {
    pub fn new(enabled: bool, root: &Path, environment: Vec<PathBuf>) -> Self {
        let oracle = if enabled {
            TsrsOracle::linked(root.to_string_lossy().into_owned())
        } else {
            None
        };
        Self {
            enabled,
            oracle,
            environment,
            extended: Vec::new(),
            environment_dirty: true,
            hashed: false,
            noticed: false,
            noticed_coverage: false,
            noticed_unseen: false,
            stats: Stats::default(),
            from_cache: 0,
            time: Duration::ZERO,
        }
    }

    /// A configuration file changed, or a source file was added or removed (`--watch`): the
    /// answers' environment is hashed again.
    pub fn environment_changed(&mut self, path: &Path) {
        if !self.environment.iter().any(|known| known == path) {
            self.environment.push(path.to_owned());
        }
        self.environment_dirty = true;
    }

    /// Whether the environment holds `path` as a file a config's `extends` chain reaches (an
    /// edit to it: [`Types::environment_changed`]).
    pub fn extends_to(&self, path: &Path) -> bool {
        self.extended.iter().any(|known| known == path)
    }

    /// A source file was added or removed: the environment holds the set of files.
    pub fn files_changed(&mut self) {
        self.environment_dirty = true;
    }

    fn notice(&mut self, why: &str) {
        if !self.noticed {
            self.noticed = true;
            eprintln!(
                "solid-check: types unavailable ({why}): results from the compiler's facts only"
            );
        }
    }

    /// Tells the user once of what keeps the rules from proving what they report on, whether
    /// or not types are on (policy: a project is never degraded silently):
    /// - the workspace's TypeScript programs cannot all be known
    ///   (`solid_resolve::NodeResolver::coverage_notice`: no repository holds the root, the
    ///   repository lies inside another one, or the root is reached through a symbolic link);
    /// - while watching, a program reads a file the walk does not hold, whose edits are never
    ///   heard ([`solid_types::Stats::unseen`]).
    pub fn notices(&mut self, loaded: &Loaded) {
        if !self.noticed_coverage
            && let Some(unbounded) = loaded.project.graph().resolver().coverage_notice()
            && let Some(checks) = loaded.project.checks()
        {
            self.noticed_coverage = true;
            if let Some(notice) = checks.coverage_notice(&unbounded.why, &unbounded.remedy) {
                eprintln!("solid-check: note: {notice}");
            }
        }
        if !self.noticed_unseen
            && let Some((config, file)) = &self.stats.unseen
        {
            self.noticed_unseen = true;
            eprintln!(
                "solid-check: note: {}",
                solid_project::types::unseen_notice(config, file)
            );
        }
    }

    /// Answers what the project's rules ask; the files whose results changed.
    pub fn pass(&mut self, loaded: &mut Loaded) -> Vec<FileId> {
        let mut changed = Vec::new();
        if !self.enabled {
            return changed;
        }
        let started = Instant::now();
        // A batch's deferred imports and the packages they name can change the cross-module
        // rules' cases, which may ask more: a few rounds settle it.
        for _ in 0..4 {
            // The environment first once it was hashed: a config edit alone makes every answer
            // stale (rev-pr42 B2), whether or not a file waits for answers yet. Before any
            // answer, only a pass that asks hashes it.
            if self.environment_dirty && (self.hashed || loaded.project.wants_types()) {
                let identity = self
                    .oracle
                    .as_ref()
                    .map_or_else(|| "none".to_owned(), TypeOracle::identity);
                let files: Vec<&str> = loaded
                    .files()
                    .filter_map(|file| loaded.project.graph().path(file))
                    .collect();
                self.extended = solid_resolve::extended_configs(&self.environment);
                self.extended
                    .retain(|path| !self.environment.iter().any(|known| known == path));
                let hashed: Vec<PathBuf> = self
                    .environment
                    .iter()
                    .chain(&self.extended)
                    .cloned()
                    .collect();
                let environment = solid_types::environment(&identity, &hashed, &files);
                // What the reset changes is reported too: the answer that follows may restore
                // nothing (fable-pr50 E1).
                changed.extend(loaded.project.set_type_env(environment));
                self.environment_dirty = false;
                self.hashed = true;
            }
            if !loaded.project.wants_types() {
                break;
            }
            let batch = loaded.project.type_plan();
            self.from_cache += batch.from_cache;
            let reply = if batch.requests.is_empty() {
                Ok(TypeReply::default())
            } else {
                self.answer(&batch)
            };
            changed.extend(loaded.project.apply_types(&batch, reply));
            let asked: Vec<FileId> = batch.requests.iter().map(|request| request.file).collect();
            changed.extend(loaded.complete(asked));
        }
        self.time += started.elapsed();
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
        let Some(mut oracle) = self.oracle.take() else {
            let why = if solid_types::linked().is_some() {
                "the type layer failed earlier"
            } else {
                "this build has no type layer"
            };
            self.notice(why);
            return Err(why.to_owned());
        };
        // On a thread of its own, so a batch that hangs is given up after the timeout.
        let (sender, receiver) = mpsc::channel();
        let owned = batch.clone();
        let spawned = std::thread::Builder::new()
            .name("solid-check types".to_owned())
            .spawn(move || {
                let reply = oracle.answer(&owned);
                let _ = sender.send((oracle, reply));
            });
        if let Err(error) = spawned {
            let why = format!("thread: {error}");
            self.notice(&why);
            return Err(why);
        }
        match receiver.recv_timeout(timeout()) {
            Ok((oracle, reply)) => {
                self.stats = oracle.stats.clone();
                if let Err(error) = &reply {
                    self.notice(error);
                } else {
                    self.oracle = Some(oracle);
                }
                reply
            }
            Err(_) => {
                let why = format!("no answer within {} ms", timeout().as_millis());
                self.notice(&why);
                Err(why)
            }
        }
    }

    /// The `--timings` line.
    pub fn timings(&self) -> String {
        if !self.enabled {
            return "types off".to_owned();
        }
        let stats = &self.stats;
        format!(
            "types {:.1} ms: {} questions asked in {} files ({} yes, {} no, {} unknown; {} from cache, {} skipped by the signature cutoff), {} fixes verified in {:.1} ms ({} break, {} change declarations, {} not shown, {} over budget), session {}",
            crate::ms(self.time),
            stats.questions,
            stats.files,
            stats.yes,
            stats.no,
            stats.unknown,
            self.from_cache,
            stats.skipped,
            stats.verified,
            crate::ms(stats.verify_time),
            stats.breaks,
            stats.surface,
            stats.verify_skipped,
            stats.verify_over_budget,
            if stats.started {
                format!(
                    "started in {:.1} ms, busy {:.1} ms",
                    crate::ms(stats.start),
                    crate::ms(stats.busy)
                )
            } else {
                "not started".to_owned()
            }
        )
    }
}
