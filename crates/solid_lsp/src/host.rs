//! The server's own watch of what the first root's Vite config proves of Solid's compiles
//! (`Config::with_vite`, `solid_project::builds::live`): the walk behind it reads the whole
//! repository and the directories above the root, which the client's watchers (the workspace
//! folders' `**/*`) do not report, nor what a client's exclusions hide (`node_modules`, where
//! the plugin is installed). Held only while the root has a Vite config to read; what it
//! proves is kept only while every directory it names is watched ([`HostWatch::whole`]).

use std::path::{Path, PathBuf};

use crossbeam_channel::Sender;
use notify::{RecursiveMode, Watcher};
use solid_project::builds::live::{Change, Inputs};

/// A file event from the server's own watcher.
pub type Event = notify::Result<notify::Event>;

pub struct HostWatch {
    pub inputs: Inputs,
    /// The repository, whole.
    watcher: notify::RecommendedWatcher,
    /// Each directory above it, alone, apart: FSEvents hears all the machine writes below
    /// them and may drop events under load (`Inputs::above`), which only compares what they
    /// hold again ([`Inputs::stamp_above`]).
    above: notify::RecommendedWatcher,
    whole_watched: Option<PathBuf>,
    above_watched: Vec<PathBuf>,
    /// What the directories above held when the configuration was last read.
    above_stamp: u64,
    /// Every directory the inputs name is watched.
    pub whole: bool,
}

/// The info of a drop above the repository.
const ABOVE_DROPPED: &str = "solid-lsp: events dropped above";

impl HostWatch {
    /// The watch of `root`'s inputs, its events sent to `events`; `None` when the platform
    /// gives no watcher.
    fn new(root: &Path, events: &Sender<Event>) -> Option<HostWatch> {
        // No open events (inotify reports them, and the walk a reload runs opens files: its
        // own reads would be heard), as `solid-check --watch`.
        let config = || {
            notify::Config::default()
                .with_event_kinds(notify::EventKindMask::CORE | notify::EventKindMask::ACCESS_CLOSE)
        };
        let sender = events.clone();
        let watcher = notify::RecommendedWatcher::new(
            move |event| {
                let _ = sender.send(event);
            },
            config(),
        )
        .ok()?;
        let sender = events.clone();
        let above = notify::RecommendedWatcher::new(
            move |event: Event| {
                let event = match event {
                    Ok(event) if event.need_rescan() => {
                        Ok(notify::Event::new(notify::EventKind::Other).set_info(ABOVE_DROPPED))
                    }
                    event => event,
                };
                let _ = sender.send(event);
            },
            config(),
        )
        .ok()?;
        let inputs = Inputs::new(root);
        let mut watch = HostWatch {
            above_stamp: inputs.stamp_above(),
            inputs,
            watcher,
            above,
            whole_watched: None,
            above_watched: Vec::new(),
            whole: false,
        };
        watch.rewatch();
        Some(watch)
    }

    /// Watches what the inputs name, in place of what was watched.
    fn rewatch(&mut self) {
        self.whole = true;
        let wanted = self.inputs.whole().to_owned();
        if self.whole_watched.as_ref() != Some(&wanted) {
            if let Some(old) = self.whole_watched.take() {
                let _ = self.watcher.unwatch(&old);
            }
            if self
                .watcher
                .watch(&wanted, RecursiveMode::Recursive)
                .is_ok()
            {
                self.whole_watched = Some(wanted);
            } else {
                self.whole = false;
            }
        }
        let wanted = self.inputs.above();
        for old in self
            .above_watched
            .iter()
            .filter(|old| !wanted.contains(old))
        {
            let _ = self.above.unwatch(old);
        }
        let mut now = Vec::new();
        for directory in wanted {
            if self.above_watched.contains(&directory)
                || self
                    .above
                    .watch(&directory, RecursiveMode::NonRecursive)
                    .is_ok()
            {
                now.push(directory);
            } else {
                self.whole = false;
            }
        }
        self.above_watched = now;
    }

    /// Whether `event` may move what the root's Vite config proves.
    pub fn moves(&mut self, event: &notify::Event) -> bool {
        if event.info() == Some(ABOVE_DROPPED) {
            return self.inputs.stamp_above() != self.above_stamp;
        }
        let change = if event.need_rescan() {
            Change::Rescan
        } else {
            match event.kind {
                notify::EventKind::Create(_) => Change::Created,
                notify::EventKind::Remove(kind) => Change::Removed {
                    folder: kind == notify::event::RemoveKind::Folder,
                },
                notify::EventKind::Modify(notify::event::ModifyKind::Name(_)) => Change::Renamed,
                _ => Change::Written,
            }
        };
        if change == Change::Rescan {
            // Dropped in the repository: anything there may have moved.
            return self
                .inputs
                .moves(self.inputs.root().to_owned().as_path(), change);
        }
        let mut moves = false;
        for path in &event.paths {
            moves |= self.inputs.moves(path, change);
        }
        moves
    }
}

/// The watch `root`'s Vite config needs, from `previous` (kept while it holds), and whether
/// what the config proves may be read: no Vite config there (nothing to prove, and one created
/// is read once its watch began), or one whose every input is watched.
pub fn watch(
    root: Option<&str>,
    previous: Option<HostWatch>,
    events: &Sender<Event>,
) -> (Option<HostWatch>, bool) {
    let Some(root) = root
        .map(Path::new)
        .filter(|root| solid_project::builds::live::holds_vite_config(root))
    else {
        // A config created after this look is not read until its watch began.
        return (None, false);
    };
    let mut watch = match previous {
        Some(mut watch) if !watch.inputs.stale() => {
            if !watch.whole {
                watch.rewatch();
            }
            Some(watch)
        }
        Some(mut watch) => {
            watch.inputs = Inputs::new(root);
            watch.rewatch();
            Some(watch)
        }
        None => HostWatch::new(root, events),
    };
    // Stamped before the configuration is read: a change between the two is read again on
    // the next drop.
    if let Some(watch) = &mut watch {
        watch.above_stamp = watch.inputs.stamp_above();
    }
    let whole = watch.as_ref().is_some_and(|watch| watch.whole);
    (watch, whole)
}
