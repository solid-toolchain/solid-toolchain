//! The protocol loop: one thread owns the store (`solid_project::Project`), the open documents
//! (an overlay over the disk state) and what was last published; a background thread reads the
//! workspace (`crate::loader`).
//!
//! Edits are applied to the overlay as they arrive and reach the store at the next *flush*:
//! when no message is waiting, or before a request is answered. A burst of keystrokes is one
//! store update. Each update's dirty set (after D8's summary cutoff) names the only files whose
//! results can have changed; of those, the files whose converted diagnostics differ from what
//! was last published are published again, and nothing else.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, never, select, unbounded};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOptions, CodeActionOrCommand, CodeActionParams,
    CodeActionProviderCapability, DiagnosticRelatedInformation, DiagnosticSeverity,
    DidChangeConfigurationParams, DidChangeTextDocumentParams, DidChangeWatchedFilesParams,
    DidChangeWatchedFilesRegistrationOptions, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, FileChangeType, FileEvent, FileSystemWatcher, GlobPattern, Hover,
    HoverContents, HoverParams, HoverProviderCapability, InitializeParams, InitializeResult,
    InlayHint, InlayHintLabel, InlayHintParams, InlayHintTooltip, Location, MarkupContent,
    MarkupKind, MessageType, NumberOrString, OneOf, OptionalVersionedTextDocumentIdentifier,
    PrepareRenameResponse, PublishDiagnosticsParams, Range, Registration, RegistrationParams,
    RenameOptions, RenameParams, ServerCapabilities, ServerInfo, ShowMessageParams,
    TextDocumentEdit, TextDocumentPositionParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextDocumentSyncOptions, TextEdit, Uri, WatchKind, WorkspaceEdit,
};
use serde_json::{Value, json};
use solid_cache::DiskCache;
use solid_compile::facts::{Analysis, Evaluation};
use solid_kernel::{Diagnostic, Severity, Suggestion};
use solid_project::query::target;
use solid_project::{
    Binding, Contents, FileId, Imported, Project, Resolved, Resolver, Target, Update,
};
use solid_resolve::{NodeResolver, Packages, ResolveOptions, Source};

use crate::describe;
use crate::document::{LineIndex, apply_change};
use crate::loader::{self, Loaded, checked_file, in_node_modules};
use crate::rename::Renames;
use crate::settings::{self, CONFIG_FILE, Settings};
use crate::syntax::{self, BindingKind};
use crate::uri;

type Error = Box<dyn std::error::Error + Send + Sync>;

/// The code action kind of "fix everything Solid can fix in this file" (`editor.codeActionsOnSave`).
pub const FIX_ALL: &str = "source.fixAll.solid";

/// Runs the server on `connection` until the client shuts it down.
pub fn run(connection: &Connection) -> Result<(), Error> {
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(params)?;
    let result = InitializeResult {
        capabilities: capabilities(),
        server_info: Some(ServerInfo {
            name: "solid-lsp".to_owned(),
            version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        }),
    };
    connection.initialize_finish(id, serde_json::to_value(result)?)?;
    let mut server = Server::new(connection.sender.clone(), &params);
    server.start();
    let result = server.main_loop(connection);
    // What this session computed, for the next start.
    server.flush_cache(true);
    result
}

fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Options(
            TextDocumentSyncOptions {
                open_close: Some(true),
                change: Some(TextDocumentSyncKind::INCREMENTAL),
                ..TextDocumentSyncOptions::default()
            },
        )),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::new(FIX_ALL)]),
            // A "fix all" action's edit is computed when it is chosen (`codeAction/resolve`),
            // for a client that resolves edits.
            resolve_provider: Some(true),
            ..CodeActionOptions::default()
        })),
        inlay_hint_provider: Some(OneOf::Left(true)),
        // Only for the `.tsrx` renames TypeScript cannot spell (`rename.rs`); `null` elsewhere.
        rename_provider: cfg!(feature = "tsrx").then_some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        ..ServerCapabilities::default()
    }
}

struct Doc {
    uri: Uri,
    version: i32,
    text: String,
    /// What a hover and a related-information lookup read of this version's syntax, built on
    /// the first ask (one load: for a `.tsrx` file, one lowering) and dropped on the next change.
    bindings: std::sync::OnceLock<Option<Arc<syntax::Bindings>>>,
    /// The bindings whose rename this server answers, built on the first rename request and
    /// dropped on the next change.
    renames: Option<Arc<Renames>>,
}

#[derive(Default)]
struct Client {
    watch_registration: bool,
    document_changes: bool,
    inlay_refresh: bool,
    /// The client resolves a code action's `edit` (`codeAction/resolve`).
    resolve_edit: bool,
}

#[derive(Default)]
struct Stats {
    started: Option<Instant>,
    /// From `initialized` to the background load's end.
    background: Option<Duration>,
    background_files: usize,
    /// Of those, the files given by their digest (metadata unchanged since last read).
    background_unread: usize,
    first_diagnostics: Option<Duration>,
    flushes: u64,
    last_flush: Duration,
    /// Hover tables built ([`syntax::Bindings`]): one per open document version asked.
    binding_tables: std::sync::atomic::AtomicU64,
    rename_tables: u64,
}

pub struct Server {
    sender: Sender<Message>,
    project: Project<NodeResolver>,
    /// The packages' modules (and workspace files outside the roots) loaded for their
    /// summaries: never checked or published.
    packages: Packages,
    /// The resolver's options, to rebuild it when the configuration changes them.
    resolve: ResolveOptions,
    /// What the settings attested of the editor's inferred project when the resolver was
    /// built: a change rebuilds it, as a change of `resolve` does.
    inferred: solid_project::InferredProject,
    roots: Vec<String>,
    settings: Settings,
    /// Whether the notices of a degraded project were shown ([`Server::notices`]), once per
    /// session: the configs' search with no boundary, and a program's file the server does not
    /// hold. Kept here, not with the type pass, which a `types` toggle recreates.
    noticed_coverage: bool,
    noticed_unseen: bool,
    /// The files logged as left unchecked for a `staticMarker` or `builtIns` the project does
    /// not attest (W4), each once per session.
    logged_unchecked: HashSet<String>,
    client: Client,
    docs: HashMap<String, Doc>,
    /// Open documents edited since the last flush.
    pending: BTreeSet<String>,
    /// Files whose unresolved imports may name files on disk the store does not hold yet.
    probe: BTreeSet<String>,
    /// An edit removed edges: packages may have lost their last importer.
    prune: bool,
    /// Files whose diagnostics may have changed.
    affected: BTreeSet<String>,
    published: HashMap<String, Vec<lsp_types::Diagnostic>>,
    loader: Receiver<Loaded>,
    /// Starts the background load, once the open documents have their first diagnostics.
    go: Option<Sender<()>>,
    next_id: u64,
    stats: Stats,
    /// The persistent cache (`settings.cache`), shared by the store and the packages.
    cache: Option<Arc<DiskCache>>,
    /// The type layer's worker and the debounced second pass (D12).
    types: crate::types::Types,
    /// A background load was started and has not ended or failed.
    background_load: bool,
}

impl Server {
    fn new(sender: Sender<Message>, params: &InitializeParams) -> Server {
        let workspace = params.capabilities.workspace.as_ref();
        let client = Client {
            watch_registration: workspace
                .and_then(|workspace| workspace.did_change_watched_files)
                .and_then(|watch| watch.dynamic_registration)
                .unwrap_or(false),
            document_changes: workspace
                .and_then(|workspace| workspace.workspace_edit.as_ref())
                .and_then(|edit| edit.document_changes)
                .unwrap_or(false),
            inlay_refresh: workspace
                .and_then(|workspace| workspace.inlay_hint.as_ref())
                .and_then(|hints| hints.refresh_support)
                .unwrap_or(false),
            resolve_edit: params
                .capabilities
                .text_document
                .as_ref()
                .and_then(|text| text.code_action.as_ref())
                .and_then(|actions| actions.resolve_support.as_ref())
                .is_some_and(|support| support.properties.iter().any(|p| p == "edit")),
        };
        let settings = params
            .initialization_options
            .as_ref()
            .map(Settings::from_json)
            .unwrap_or_default();
        let roots = roots(params);
        let (checks, resolve, problems) = settings::configure(&roots, &settings);
        let types =
            crate::types::Types::new(roots.first().map(String::as_str).filter(|_| settings.types));
        let mut project = Project::with_checks(
            NodeResolver::new(resolve.clone())
                .with_observed_workspace(
                    config_roots(&roots),
                    observed_roots(&roots, client.watch_registration),
                )
                .with_inferred_project(settings.inferred_project()),
            checks,
        );
        // A `.tsrx` file's fixes are checked to load again (a lowering each) when a code action
        // shows them, not on every keystroke (ARCHITECTURE.md D11).
        project.set_fix_checks_on_request(true);
        let server = Server {
            sender,
            project,
            packages: Packages::new(),
            resolve,
            inferred: settings.inferred_project(),
            roots,
            settings,
            client,
            docs: HashMap::new(),
            noticed_coverage: false,
            noticed_unseen: false,
            logged_unchecked: HashSet::new(),
            pending: BTreeSet::new(),
            probe: BTreeSet::new(),
            prune: false,
            affected: BTreeSet::new(),
            published: HashMap::new(),
            loader: never(),
            go: None,
            next_id: 0,
            stats: Stats::default(),
            cache: None,
            types,
            background_load: false,
        };
        for problem in problems {
            server.show(MessageType::WARNING, problem);
        }
        let mut server = server;
        // A file the background load gave by its digest is read when something needs its text
        // (an open document's text never comes from here: it is the editor's).
        server
            .project
            .set_reader(Some(Arc::new(|path: &str| loader::read(path))));
        server.configure_cache();
        server
    }

    /// Opens (or closes) the persistent cache as the settings say: the first workspace
    /// folder's pack (`solid_cache::DiskCache::for_root`), read once now; batch loads (the
    /// open documents' closures, the background load, a configuration change) take each
    /// unchanged file's results from it; keystrokes never touch it.
    fn configure_cache(&mut self) {
        let wanted = self.settings.cache && !self.roots.is_empty();
        if wanted == self.cache.is_some() {
            return;
        }
        self.flush_cache(true);
        self.cache = if wanted {
            DiskCache::for_root(Path::new(&self.roots[0])).map(Arc::new)
        } else {
            None
        };
        let store = self
            .cache
            .clone()
            .map(|cache| cache as Arc<dyn solid_project::cache::Store>);
        self.project.set_store(store.clone());
        self.packages.set_store(store);
    }

    /// Writes what the cache gained to its pack: on a background thread (after the background
    /// load), or now (`wait`, at exit).
    fn flush_cache(&self, wait: bool) {
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let flush = move || {
            if let Err(error) = cache.flush() {
                eprintln!("solid-lsp: cache {}: {error}", cache.path().display());
            }
        };
        if wait {
            flush();
        } else {
            std::thread::spawn(flush);
        }
    }

    /// After `initialized`: watch the workspace's files and start the background load.
    fn start(&mut self) {
        self.stats.started = Some(Instant::now());
        if self.client.watch_registration {
            let options = DidChangeWatchedFilesRegistrationOptions {
                watchers: [
                    "**/*.{js,jsx,ts,tsx,tsrx}".to_owned(),
                    // Module files the project does not hold, beside one a constant is read
                    // through (`Project::disk_changed`).
                    "**/*.{mjs,cjs,mts,cts}".to_owned(),
                    // An app's page, which the build fact reads its client entries from.
                    "**/*.html".to_owned(),
                    // What the root's program scan reads beyond modules and manifests
                    // (`installs::program_scan`): stylesheets, pages, images, the files of
                    // style tools.
                    "**/*.{css,scss,sass,less,styl,stylus,pcss,postcss,htm,vue,svelte,astro,mdx}"
                        .to_owned(),
                    "**/*.{png,jpg,jpeg,gif,webp,avif,svg,bmp,ico}".to_owned(),
                    "**/{.postcssrc*,postcss.config.*,tailwind.config.*,uno.config.*,unocss.config.*,windi.config.*,panda.config.*,twind.config.*}"
                        .to_owned(),
                    format!("**/{CONFIG_FILE}"),
                    // `package.json`, `tsconfig*.json`, `jsconfig*.json`, and any JSON file
                    // (a TypeScript config of any name), with the workspace markers.
                    "**/*.json".to_owned(),
                    // The other files the coverage reads (`solid_resolve::is_json_name`) and
                    // its markers.
                    "**/*.{jsonc,json5}".to_owned(),
                    "**/{tsconfig,jsconfig}*".to_owned(),
                    "**/{pnpm-workspace.yaml,lerna.json,.gitignore,.ignore,CACHEDIR.TAG}"
                        .to_owned(),
                    "**/{pnpm-lock.yaml,package-lock.json,yarn.lock,bun.lock,bun.lockb}".to_owned(),
                ]
                .into_iter()
                .map(|glob| FileSystemWatcher {
                    glob_pattern: GlobPattern::String(glob),
                    kind: None,
                })
                // Every creation and removal, for directories: a folder moved into or out of
                // the workspace is one event, for the folder (its configs change the coverage).
                .chain([FileSystemWatcher {
                    glob_pattern: GlobPattern::String("**/*".to_owned()),
                    kind: Some(WatchKind::Create | WatchKind::Delete),
                }])
                .collect(),
            };
            let params = RegistrationParams {
                registrations: vec![Registration {
                    id: "solid-lsp/watch".to_owned(),
                    method: "workspace/didChangeWatchedFiles".to_owned(),
                    register_options: Some(serde_json::to_value(options).expect("serializable")),
                }],
            };
            self.request_client("client/registerCapability", params);
        }
        if std::env::var_os("SOLID_LSP_NO_BACKGROUND_LOAD").is_none() && !self.roots.is_empty() {
            let (sender, receiver) = unbounded();
            let (go, wait) = unbounded();
            loader::spawn(self.roots.clone(), self.cache.clone(), wait, sender);
            self.loader = receiver;
            self.go = Some(go);
            self.background_load = true;
        }
    }

    fn main_loop(&mut self, connection: &Connection) -> Result<(), Error> {
        loop {
            let loader = self.loader.clone();
            let replies = self.types.replies.clone();
            let timer = if self.types.in_flight.is_none() {
                self.types.timer.clone()
            } else {
                never()
            };
            select! {
                recv(connection.receiver) -> message => {
                    let Ok(message) = message else {
                        return Ok(());
                    };
                    match message {
                        Message::Request(request) => {
                            if connection.handle_shutdown(&request)? {
                                return Ok(());
                            }
                            self.flush();
                            let response = self.request(request);
                            self.send(Message::Response(response));
                        }
                        Message::Notification(notification) => self.notification(notification),
                        Message::Response(_) => {}
                    }
                }
                recv(loader) -> loaded => match loaded {
                    Ok(loaded) => self.loaded(loaded),
                    Err(_) => {
                        self.loader = never();
                        if self.background_load && self.stats.background.is_none() {
                            // The loader is gone without its end: the type pass waits no more.
                            self.background_load = false;
                            self.schedule_types();
                        }
                    }
                },
                recv(replies) -> reply => {
                    if let Ok(reply) = reply {
                        self.typed(reply);
                    }
                }
                recv(timer) -> _ => self.type_pass(),
            }
            if connection.receiver.is_empty() {
                self.flush();
            }
        }
    }

    // ---- messages ----------------------------------------------------------------------

    fn request(&mut self, request: Request) -> Response {
        fn params<P: serde::de::DeserializeOwned>(value: Value) -> Result<P, String> {
            serde_json::from_value(value).map_err(|error| error.to_string())
        }
        let id = request.id;
        let result = match request.method.as_str() {
            "textDocument/hover" => params(request.params).map(|params| json!(self.hover(params))),
            "textDocument/codeAction" => {
                params(request.params).map(|params| json!(self.code_actions(params)))
            }
            "codeAction/resolve" => {
                params(request.params).map(|action| json!(self.resolve_code_action(action)))
            }
            "textDocument/inlayHint" => {
                params(request.params).map(|params| json!(self.inlay_hints(params)))
            }
            "textDocument/prepareRename" => {
                params(request.params).map(|params| json!(self.prepare_rename(params)))
            }
            "textDocument/rename" => params(request.params)
                .and_then(|params| self.rename(params))
                .map(|edit| json!(edit)),
            "solid/status" => Ok(self.status()),
            method => {
                return Response::new_err(
                    id,
                    ErrorCode::MethodNotFound as i32,
                    format!("solid-lsp does not handle {method}"),
                );
            }
        };
        match result {
            Ok(value) => Response::new_ok(id, value),
            Err(error) => Response::new_err(id, ErrorCode::InvalidParams as i32, error),
        }
    }

    fn notification(&mut self, notification: Notification) {
        fn params<P: serde::de::DeserializeOwned>(value: Value) -> Option<P> {
            serde_json::from_value(value).ok()
        }
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                if let Some(params) = params::<DidOpenTextDocumentParams>(notification.params) {
                    self.open(params);
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = params::<DidChangeTextDocumentParams>(notification.params) {
                    self.change(params);
                }
            }
            "textDocument/didClose" => {
                if let Some(params) = params::<DidCloseTextDocumentParams>(notification.params)
                    && let Some(path) = uri::to_path(&params.text_document.uri)
                {
                    self.close(&path);
                }
            }
            "workspace/didChangeWatchedFiles" => {
                if let Some(params) = params::<DidChangeWatchedFilesParams>(notification.params) {
                    self.watched(params);
                }
            }
            "workspace/didChangeConfiguration" => {
                if let Some(params) = params::<DidChangeConfigurationParams>(notification.params) {
                    let settings = Settings::from_json(&params.settings);
                    if settings.types != self.settings.types {
                        self.types = crate::types::Types::new(
                            self.roots
                                .first()
                                .map(String::as_str)
                                .filter(|_| settings.types),
                        );
                        // Back to the facts alone, or ask everything again.
                        let _ = self.project.set_type_env(u128::from(settings.types));
                        self.affect_all();
                    }
                    if settings != self.settings {
                        let hints = settings.inlay_hints != self.settings.inlay_hints;
                        let scope = settings.workspace_diagnostics
                            != self.settings.workspace_diagnostics
                            || settings.tsrx_compile_errors != self.settings.tsrx_compile_errors;
                        self.settings = settings;
                        self.configure_cache();
                        self.reload_checks(false);
                        if scope {
                            self.affected.extend(self.published.keys().cloned());
                        }
                        if hints && self.client.inlay_refresh {
                            self.request_client("workspace/inlayHint/refresh", Value::Null);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, params: DidOpenTextDocumentParams) {
        let document = params.text_document;
        let Some(path) = uri::to_path(&document.uri) else {
            return;
        };
        if !accepts(&path) {
            return;
        }
        self.docs.insert(
            path.clone(),
            Doc {
                uri: document.uri,
                version: document.version,
                text: document.text,
                bindings: std::sync::OnceLock::new(),
                renames: None,
            },
        );
        self.pending.insert(path.clone());
        self.probe.insert(path);
        // Its type questions are asked as soon as its facts are published.
        self.types.urgent = true;
    }

    fn change(&mut self, params: DidChangeTextDocumentParams) {
        let Some(path) = uri::to_path(&params.text_document.uri) else {
            return;
        };
        let Some(doc) = self.docs.get_mut(&path) else {
            return;
        };
        for change in params.content_changes {
            apply_change(&mut doc.text, change);
        }
        doc.version = params.text_document.version;
        doc.bindings = std::sync::OnceLock::new();
        doc.renames = None;
        self.pending.insert(path);
    }

    /// The disk state replaces the overlay: the file's text on disk, or no file.
    fn close(&mut self, path: &str) {
        let Some(doc) = self.docs.remove(path) else {
            return;
        };
        self.pending.remove(path);
        self.affected.insert(path.to_owned());
        match loader::read(path) {
            Some(text) if text != doc.text => {
                let update = self.project.update(path, &text);
                self.absorb(&update);
            }
            Some(_) => {}
            None => self.remove(path),
        }
    }

    fn watched(&mut self, params: DidChangeWatchedFilesParams) {
        let mut reload = false;
        // Resolution configs edited, and whether one was created or deleted.
        let mut configs: Vec<String> = Vec::new();
        let mut configs_moved = false;
        // Module files and manifests created, edited or removed that may lie beside a file a
        // constant is read through (`Project::disk_changed`, after the other changes).
        let mut beside: Vec<String> = Vec::new();
        // A folder created or moved in is one event (the `**/*` watcher), and a client's own
        // watcher may miss what was written in a new directory before it watched it (inotify):
        // its files, read from the disk, go through as if each had its own creation
        // (`solid_project::directory_files`); one reported twice is read the same.
        let mut changes = Vec::with_capacity(params.changes.len());
        for change in params.changes {
            let folder = (change.typ == FileChangeType::CREATED)
                .then(|| uri::to_path(&change.uri))
                .flatten()
                .filter(|path| {
                    !in_node_modules(path)
                        && !path.split('/').any(|part| part == ".git")
                        // Not a link: the walk (`compile::sole_vite_app`) follows none.
                        && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
                });
            changes.push(change);
            if let Some(folder) = folder {
                changes.extend(
                    solid_project::directory_files(Path::new(&folder))
                        .into_iter()
                        .filter_map(|file| file.to_str().map(uri::from_path))
                        .map(|uri| FileEvent::new(uri, FileChangeType::CREATED)),
                );
            }
        }
        for change in changes {
            let Some(path) = uri::to_path(&change.uri) else {
                continue;
            };
            // And, for the build fact, an `index.html` edited and any file created or removed
            // (one of an app's public directory may now shadow a page's script):
            // `Project::disk_changed` reads each for what it may move.
            if !in_node_modules(&path)
                && (change.typ != FileChangeType::CHANGED
                    || path.rsplit('/').next().is_some_and(|name| {
                        name == "package.json"
                            || [
                                ".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".mts", ".cts",
                                ".tsrx", ".html",
                            ]
                            .iter()
                            .any(|extension| name.ends_with(extension))
                    }))
            {
                beside.push(path.clone());
            }
            // A folder removed or moved out (one event: gone, one with no extension) may have
            // held an input of the walk: the configs are read again, which rechecks nothing
            // unless the checks they give differ.
            let folder_gone = change.typ == FileChangeType::DELETED
                && !in_node_modules(&path)
                && Path::new(&path).extension().is_none()
                && !Path::new(&path).exists()
                && self.roots.first().is_some_and(|root| {
                    path.starts_with(&format!("{}/", root.trim_end_matches('/')))
                });
            if folder_gone
                || self.is_config(&path)
                || self.program_moved(&path, change.typ != FileChangeType::CHANGED)
            {
                reload = true;
                // The Vite config is a module the project holds too: updated as one below.
                if path.ends_with(CONFIG_FILE) {
                    continue;
                }
            }
            if (!in_node_modules(&path)
                && path
                    .rsplit('/')
                    .next()
                    .is_some_and(solid_types::is_environment_file))
                || self.types.extends_to(&path)
            {
                // The type layer's environment: hashed again on the next pass, with the program
                // reading the file anew (a config whose options it merged).
                self.types.forget_environment();
                self.project.types_changed(&path);
            }
            let resolution = resolution_config(&path) && !in_node_modules(&path);
            // A file the coverage was read from, or one that can change it (a config of any
            // name, a JSON file that now names an option, a marker, a cache tag, a directory
            // moved in or out): decided again from scratch (`Resolver::reads_config`). A JSON
            // write that says nothing (a build's) is not.
            let program = self.project.graph().resolver().reads_config(&path);
            if resolution || program {
                configs_moved |= resolution && change.typ != FileChangeType::CHANGED;
                configs.push(path);
                continue;
            }
            if path.ends_with(".json") || solid_resolve::is_program_input(&path) {
                // Watched for the configs alone.
                continue;
            }
            if !checked_file(&path)
                && !(change.typ == FileChangeType::DELETED && {
                    let prefix = format!("{path}/");
                    let graph = self.project.graph();
                    graph.files().any(|file| {
                        graph
                            .path(file)
                            .is_some_and(|file| file.starts_with(&prefix))
                    })
                })
            {
                // Created or removed (the `**/*` watcher), not a project file nor a directory
                // that held one.
                continue;
            }
            if in_node_modules(&path) || self.docs.contains_key(&path) {
                continue;
            }
            if change.typ != FileChangeType::CHANGED {
                // The set of files is part of the type layer's environment.
                self.types.forget_environment();
            }
            if change.typ == FileChangeType::DELETED {
                if self.project.graph().file(&path).is_some() {
                    self.remove(&path);
                } else {
                    // A directory: every file under it.
                    let prefix = format!("{path}/");
                    let under: Vec<String> = self
                        .project
                        .graph()
                        .files()
                        .filter_map(|file| self.project.graph().path(file))
                        .filter(|file| file.starts_with(&prefix))
                        .map(str::to_owned)
                        .collect();
                    for file in under {
                        self.remove(&file);
                    }
                }
            } else if checked_file(&path)
                && let Some(text) = loader::read(&path)
            {
                // The type layer may have read another text (or none) at this path.
                self.project.types_changed(&path);
                let update = self.project.update(&path, &text);
                self.absorb(&update);
                self.probe.insert(path);
            }
        }
        if !configs.is_empty() {
            let update = if configs_moved {
                // The type layer reads them too: the next batch has it read them again.
                for config in &configs {
                    self.project.types_changed(config);
                }
                self.project.resolve_all()
            } else {
                let paths: Vec<&str> = configs.iter().map(String::as_str).collect();
                self.project.invalidate(&paths)
            };
            self.absorb(&update);
        }
        // What the project does not hold (the files it holds went through `update` and
        // `remove`, which ask the same).
        let others: Vec<&str> = beside
            .iter()
            .map(String::as_str)
            .filter(|path| self.project.graph().file(path).is_none())
            .collect();
        if !others.is_empty() {
            let update = self.project.disk_changed(&others);
            self.absorb(&update);
        }
        if reload {
            // A file written that moves nothing (a manifest's other fields) checks nothing
            // again.
            self.reload_checks(true);
        }
        // A config edit alone dirties no file the flush publishes: the pass that gives the
        // project the new environment, or asks again what the edit made wait (an `extends` base
        // of any name: fable-pr50 E2, E2b), is scheduled here. Only then: scheduling restarts
        // the pass's debounce, so a stream of unrelated watched events would starve a waiting
        // pass (fable3-pr50 E3).
        if self.types.rehash || !configs.is_empty() {
            self.schedule_types();
        }
    }

    fn loaded(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::Batch(files) => {
                // A file the store already holds came from an editor or a newer event.
                let fresh: Vec<(String, Contents)> = files
                    .into_iter()
                    .filter(|(path, _)| {
                        self.project.graph().file(path).is_none() && !self.docs.contains_key(path)
                    })
                    .collect();
                if fresh.is_empty() {
                    return;
                }
                self.stats.background_files += fresh.len();
                self.stats.background_unread += fresh
                    .iter()
                    .filter(|(_, contents)| matches!(contents, Contents::Unread(_)))
                    .count();
                let paths: Vec<String> = fresh.iter().map(|(path, _)| path.clone()).collect();
                let update = self.project.update_many_contents(fresh);
                self.absorb(&update);
                // Their imports may name packages (or files) not loaded yet.
                self.probe.extend(paths);
            }
            Loaded::Done { files, elapsed } => {
                let total = self.stats.started.map(|started| started.elapsed());
                self.stats.background = total;
                eprintln!(
                    "solid-lsp: background load: {files} files walked and read in {:.1} ms, \
                     {} new in the store ({} unread), {} files in all, done {:.1} ms after start",
                    elapsed.as_secs_f64() * 1000.0,
                    self.stats.background_files,
                    self.stats.background_unread,
                    self.project.graph().len(),
                    total.unwrap_or_default().as_secs_f64() * 1000.0,
                );
                if self.settings.workspace_diagnostics {
                    self.affect_all();
                }
                self.flush_cache(false);
                // The store is whole: the type pass waited for it.
                self.schedule_types();
            }
        }
    }

    // ---- the store -----------------------------------------------------------------------

    /// Brings the store up to date with the overlay, loads what open documents import, and
    /// publishes what changed.
    fn flush(&mut self) {
        if self.pending.is_empty() && self.probe.is_empty() && self.affected.is_empty() {
            return;
        }
        let start = Instant::now();
        for path in std::mem::take(&mut self.pending) {
            self.affected.insert(path.clone());
            let Some(doc) = self.docs.get(&path) else {
                continue;
            };
            let update = self.project.update(&path, &doc.text);
            self.absorb(&update);
        }
        self.load_imports();
        for path in std::mem::take(&mut self.affected) {
            self.publish(&path);
        }
        if !self.docs.is_empty()
            && let Some(go) = self.go.take()
        {
            let _ = go.send(());
        }
        self.stats.flushes += 1;
        self.stats.last_flush = start.elapsed();
        self.notices();
        // The facts are published: the type pass follows once the edits pause (at once for a
        // document just opened).
        self.schedule_types();
    }

    /// Schedules the type pass if a file's questions wait for one.
    fn schedule_types(&mut self) {
        // Only for a document opened that asks something: an edit after it is debounced.
        if self.types.urgent && !self.open_wants_types() {
            self.types.urgent = false;
        }
        if !self.types.enabled() || !self.wants_types() {
            return;
        }
        if self.types.urgent {
            self.types.schedule_in(Duration::ZERO);
        } else if self.project.wants_types() || self.open_in_background() {
            self.types.schedule(true);
        } else {
            // Background files only: nothing was edited, no reason to wait.
            self.types.schedule_in(Duration::ZERO);
        }
    }

    /// Whether a pass would ask something: a file whose questions wait and that an open
    /// document is, or that `diagnostics.workspace` publishes.
    fn wants_types(&self) -> bool {
        self.types.rehash
            || self.project.wants_types()
            || (self.settings.workspace_diagnostics && !self.types.background.is_empty())
            || self.open_in_background()
    }

    /// Whether an open document waits among the background files (opened since).
    fn open_in_background(&self) -> bool {
        !self.types.background.is_empty()
            && self.docs.keys().any(|path| {
                self.project
                    .graph()
                    .file(path)
                    .is_some_and(|file| self.types.background.contains(&file))
            })
    }

    /// The type pass: what the rules ask goes to the worker in one batch (the open documents'
    /// texts as overlays); answers the disk cache holds are applied at once. The open
    /// documents' questions first, alone; the other files' only once none waits, and only
    /// those `diagnostics.workspace` publishes (`types.rs`).
    fn type_pass(&mut self) {
        self.types.schedule(false);
        if self.types.in_flight.is_some() || !self.types.enabled() {
            return;
        }
        let loading = self.background_loading();
        if loading {
            // An answer records its file's import closure, which must be whole. During the
            // background load only the open documents are asked, once their closures are
            // loaded ahead of the rest (`load_open_closures`); the other files wait for the
            // load's end (`loaded` schedules them). Meanwhile, the worker builds the open
            // documents' program and a thread hashes the environment.
            if self.project.wants_types() {
                self.types.start_environment(&self.roots);
            }
            if !self.open_wants_types() {
                return;
            }
            if !self.types.opened {
                let documents = self.overlays();
                self.types.open(documents);
            }
            self.load_open_closures();
        }
        // The environment's hash, from its thread: the main thread does not wait for it, the
        // pass runs again shortly.
        let Some(environment) = self.types.environment_ready(&self.roots) else {
            self.types.schedule_in(crate::types::ENVIRONMENT_POLL);
            return;
        };
        self.types.urgent = false;
        // The reset to the facts alone is published: the answers that follow may equal them
        // (fable-pr50 E1).
        let reset = self.project.set_type_env(environment);
        for file in reset {
            if let Some(path) = self.project.graph().path(file)
                && !self.packages.is_library(path)
            {
                self.affected.insert(path.to_owned());
            }
        }
        for path in std::mem::take(&mut self.affected) {
            self.publish(&path);
        }
        let graph = self.project.graph();
        let mut open: Vec<FileId> = if loading {
            let docs: Vec<FileId> = self
                .docs
                .keys()
                .filter_map(|path| graph.file(path))
                .collect();
            docs.into_iter()
                .filter(|&file| self.project.needs_types(file))
                .collect()
        } else {
            let wanted = self.project.types_wanted();
            self.types.background.extend(wanted);
            let graph = self.project.graph();
            self.docs
                .keys()
                .filter_map(|path| graph.file(path))
                .filter(|file| self.types.background.contains(file))
                .collect()
        };
        if loading && open.is_empty() {
            return;
        }
        let background = open.is_empty();
        if background {
            if self.settings.workspace_diagnostics {
                while open.len() < crate::types::BACKGROUND_BATCH
                    && let Some(file) = self.types.background.pop_first()
                {
                    if self.project.needs_types(file) {
                        open.push(file);
                    }
                }
            }
        } else {
            open.sort_unstable();
            for file in &open {
                self.types.background.remove(file);
            }
        }
        let mut batch = self.project.type_plan_files(open);
        self.types.passes += 1;
        self.types.from_cache += batch.from_cache;
        if batch.requests.is_empty() {
            let changed = self.project.apply_types(&batch, Ok(Default::default()));
            self.refined(&changed);
            self.schedule_types();
            return;
        }
        batch.overlays = self.overlays();
        if self.types.first_batch.is_none() {
            self.types.first_batch = Some(
                batch
                    .requests
                    .iter()
                    .map(|request| request.path.clone())
                    .collect(),
            );
        }
        self.types.background_batches += usize::from(background);
        self.types.send(batch);
    }

    /// Loads the open documents' import closures whole ahead of the background load, as their
    /// first type batch records them: the imports the closures deferred are worked out
    /// (`Project::resolve_type_closures`), the workspace files their imports of every kind
    /// name (type-only and dynamic imports too, which the facts' loads skip but a type reads
    /// through) are loaded as the background load would load them, and again until nothing
    /// changes. The files the background load brings later are none of theirs (it skips a
    /// file the store holds), so they leave the closures, and the answers recorded with them,
    /// as they are. What the closures name outside the workspace stays unloaded, as after the
    /// background load.
    fn load_open_closures(&mut self) {
        let started = Instant::now();
        let mut tried: HashSet<String> = HashSet::new();
        loop {
            let graph = self.project.graph();
            let open: Vec<FileId> = self
                .docs
                .keys()
                .filter_map(|path| graph.file(path))
                .collect();
            let updates = self.project.resolve_type_closures(&open);
            for update in &updates {
                self.absorb(update);
            }
            let graph = self.project.graph();
            let mut missing: Vec<String> = Vec::new();
            for file in self.project.closure_unloaded(&open) {
                if graph
                    .path(file)
                    .is_some_and(|path| self.packages.is_library(path))
                {
                    continue;
                }
                for (_, answer) in graph.unloaded(file) {
                    if graph.file(answer).is_none()
                        && !in_node_modules(answer)
                        && tried.insert(answer.to_owned())
                    {
                        missing.push(answer.to_owned());
                    }
                }
            }
            let files: Vec<(String, String)> = {
                let mut classify = classifier(&self.roots, &self.docs);
                missing
                    .into_iter()
                    .filter_map(|path| match classify(&path) {
                        Source::Project(text) => Some((path, text)),
                        Source::Library | Source::Skip => None,
                    })
                    .collect()
            };
            if updates.is_empty() && files.is_empty() {
                break;
            }
            if !files.is_empty() {
                self.probe
                    .extend(files.iter().map(|(path, _)| path.clone()));
                let update = self.project.update_many(
                    files
                        .iter()
                        .map(|(path, text)| (path.as_str(), text.as_str())),
                );
                self.absorb(&update);
            }
            // What the loaded files import for the facts (summaries, packages).
            self.load_imports();
        }
        self.types.closures_loaded += started.elapsed();
        for path in std::mem::take(&mut self.affected) {
            self.publish(&path);
        }
    }

    /// The open documents' texts, by path: what the type layer reads instead of the disk.
    fn overlays(&self) -> Vec<(String, Arc<str>)> {
        self.docs
            .iter()
            .map(|(path, doc)| (path.clone(), Arc::from(doc.text.as_str())))
            .collect()
    }

    /// Whether an open document's questions wait for answers.
    fn open_wants_types(&self) -> bool {
        let graph = self.project.graph();
        self.docs.keys().any(|path| {
            graph
                .file(path)
                .is_some_and(|file| self.project.needs_types(file))
        })
    }

    /// Whether the background load is still completing the store.
    fn background_loading(&self) -> bool {
        self.background_load && self.stats.background.is_none()
    }

    /// The worker's reply: applied (a reply to an edited text is dropped), the files whose
    /// results changed published again, and the next pass scheduled if more is wanted.
    fn typed(&mut self, (batch, reply, stats): crate::types::Reply) {
        if let Some(sent) = self.types.in_flight.take() {
            self.types.last = Some(sent.elapsed());
        }
        self.types.last_reply = self.stats.started.map(|started| started.elapsed());
        self.types.stats = stats;
        if let Err(error) = &reply
            && !self.types.noticed
        {
            self.types.noticed = true;
            self.show(
                MessageType::INFO,
                format!(
                    "solid-lsp: types unavailable ({error}): diagnostics from the compiler's facts only"
                ),
            );
        }
        let changed = self.project.apply_types(&batch, reply);
        self.refined(&changed);
        self.notices();
        self.schedule_types();
    }

    /// Tells the user once of what keeps the rules from proving what they report on (policy:
    /// a project is never degraded silently): the workspace's TypeScript programs cannot all be
    /// known (`solid_resolve::NodeResolver::coverage_notice`), or a program reads a file the
    /// server does not hold, whose edits it never hears (`solid_types::Stats::unseen`).
    fn notices(&mut self) {
        if !self.noticed_coverage
            && let Some(unbounded) = self.project.graph().resolver().coverage_notice()
            && let Some(checks) = self.project.checks()
        {
            self.noticed_coverage = true;
            if let Some(message) = checks.coverage_notice(&unbounded.why, &unbounded.remedy) {
                self.show(MessageType::INFO, message);
            }
        }
        if !self.noticed_unseen
            && let Some((config, file)) = &self.types.stats.unseen
        {
            self.noticed_unseen = true;
            let message = solid_project::types::unseen_notice(config, file);
            self.show(MessageType::INFO, message);
        }
    }

    fn refined(&mut self, changed: &[FileId]) {
        let graph = self.project.graph();
        let paths: Vec<String> = changed
            .iter()
            .filter_map(|&file| graph.path(file))
            .filter(|path| !self.packages.is_library(path))
            .map(str::to_owned)
            .collect();
        for path in paths {
            self.publish(&path);
        }
        if self.types.first_refined.is_none() && !self.docs.is_empty() {
            self.types.first_refined = self.stats.started.map(|started| started.elapsed());
        }
    }

    /// The dirty files may have new diagnostics; a file whose edges changed may import a file
    /// the store does not hold yet.
    fn absorb(&mut self, update: &Update) {
        let graph = self.project.graph();
        for &file in &update.dirty.files {
            if let Some(path) = graph.path(file)
                && !self.packages.is_library(path)
            {
                self.affected.insert(path.to_owned());
            }
        }
        self.prune |= update.change.removed.is_some()
            || update
                .change
                .edges
                .iter()
                .any(|diff| !diff.removed.is_empty());
        // Importers whose edges moved, and edited files that import something not loaded (a
        // body edit of a file whose imports are all loaded probes nothing).
        let roots = update
            .change
            .roots
            .iter()
            .copied()
            .filter(|&file| graph.unloaded(file).next().is_some());
        for file in update
            .change
            .edges
            .iter()
            .map(|diff| diff.importer)
            .chain(roots)
        {
            if let Some(path) = graph.path(file) {
                self.probe.insert(path.to_owned());
            }
        }
    }

    fn remove(&mut self, path: &str) {
        if let Some(update) = self.project.remove(path) {
            self.absorb(&update);
        }
        self.affected.insert(path.to_owned());
    }

    /// Loads what the probed files' imports resolve to and the store does not hold (the
    /// resolver's answers, `ModuleGraph::unloaded`), level by level, until the closure is in the
    /// store: a workspace file from disk as a project file (or, outside the workspace folders,
    /// as a summary only). An open document's first diagnostics see its dependencies' summaries
    /// without waiting for the background load. Then the packages' modules the cross-module
    /// rules' resolutions stepped through (`Packages::load_demanded`): only those are read,
    /// as summaries, so the first diagnostics are complete without reading the rest of the
    /// packages. Packages no project file reaches any more are dropped.
    fn load_imports(&mut self) {
        let probe = std::mem::take(&mut self.probe);
        let graph = self.project.graph();
        let from: Vec<FileId> = probe.iter().filter_map(|path| graph.file(path)).collect();
        let classify = classifier(&self.roots, &self.docs);
        let mut updates = if from.is_empty() {
            self.packages.load_demanded(&mut self.project, classify)
        } else {
            self.packages.load_lazy(&mut self.project, from, classify)
        };
        if std::mem::take(&mut self.prune) {
            updates.extend(self.packages.prune(&mut self.project));
        }
        for update in &updates {
            self.absorb(update);
        }
        // What those loads added was followed already; their removals were pruned.
        self.probe.clear();
        self.prune = false;
    }

    /// Reads the configuration again; with `when_changed`, rechecks nothing when the checks and
    /// the resolver it gives are the ones in use (the checks' equality covers every field,
    /// every rule's options included).
    fn reload_checks(&mut self, when_changed: bool) {
        let (checks, resolve, problems) = settings::configure(&self.roots, &self.settings);
        for problem in problems {
            self.show(MessageType::WARNING, problem);
        }
        let inferred = self.settings.inferred_project();
        if when_changed
            && resolve == self.resolve
            && inferred == self.inferred
            && self.project.checks() == Some(&checks)
        {
            return;
        }
        if resolve != self.resolve || inferred != self.inferred {
            let update = self.project.set_resolver(
                NodeResolver::new(resolve.clone())
                    .with_observed_workspace(
                        config_roots(&self.roots),
                        observed_roots(&self.roots, self.client.watch_registration),
                    )
                    .with_inferred_project(inferred),
            );
            self.resolve = resolve;
            self.inferred = inferred;
            self.absorb(&update);
            // Any import may now name a file to load.
            let graph = self.project.graph();
            let all: Vec<String> = graph
                .files()
                .filter_map(|file| graph.path(file))
                .map(str::to_owned)
                .collect();
            self.probe.extend(all);
        }
        self.project.set_checks(Some(checks));
        self.affect_all();
    }

    fn affect_all(&mut self) {
        let graph = self.project.graph();
        let paths: Vec<String> = graph
            .files()
            .filter_map(|file| graph.path(file))
            .map(str::to_owned)
            .collect();
        self.affected.extend(paths);
        self.affected.extend(self.published.keys().cloned());
    }

    /// The configuration files: the first root's `solid-check.json`, and any file in it that
    /// moves what the root's Vite config proves of Solid's compiles (`Config::with_vite`): a
    /// config of Vite or Vitest, a manifest, a workspace's marker, an ignore file, code naming
    /// Vite (a programmatic build), or its `.git`.
    fn is_config(&self, path: &str) -> bool {
        self.roots.first().is_some_and(|root| {
            path.strip_prefix(root.trim_end_matches('/'))
                .and_then(|rest| rest.strip_prefix('/'))
                .is_some_and(|rest| {
                    rest == CONFIG_FILE
                        // The repository the walk reads (`compile::repository`), created or
                        // removed.
                        || rest == ".git"
                        || (!in_node_modules(rest)
                            && (rest
                                .rsplit('/')
                                .next()
                                .is_some_and(solid_project::builds::compile::is_host_input)
                                || solid_project::builds::compile::code_names_host(
                                    std::path::Path::new(path),
                                )))
                })
        })
    }

    /// Whether a file event at `path` may move the first root's program scan
    /// (`installs::program_moved`: a stylesheet, a page, an image, a style tool's file, a
    /// manifest, a module created or removed or whose scan moved): the configuration is read
    /// again, which rechecks nothing unless the checks it gives differ.
    fn program_moved(&self, path: &str, created_or_removed: bool) -> bool {
        self.roots.first().is_some_and(|root| {
            let scan = self
                .project
                .checks()
                .and_then(|checks| checks.program.as_ref());
            solid_project::installs::program_moved(
                scan,
                Path::new(root),
                Path::new(path),
                created_or_removed,
            )
        })
    }

    fn analysis(&self, path: &str) -> Option<Arc<Analysis>> {
        let file = self.project.graph().file(path)?;
        self.project.analysis(file).cloned()
    }

    /// Whether `start..end` of `path` is code its front end generated (a `.tsrx` file's
    /// `@switch` case `===`, a `<Match>`): no hover or hint points there.
    fn generated(&self, path: &str, start: u32, end: u32) -> bool {
        self.project.graph().file(path).is_some_and(|file| {
            self.project
                .is_generated_span(file, solid_kernel::Span::new(start, end))
        })
    }

    /// The hover table of `text`, the text of `path`: an open document's is built once per
    /// version and kept; any other file's is built for the request.
    fn bindings(&self, path: &str, text: &str) -> Option<Arc<syntax::Bindings>> {
        let build = || {
            self.stats
                .binding_tables
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            syntax::Bindings::of(path, text).map(Arc::new)
        };
        if let Some(doc) = self.docs.get(path)
            && doc.text == text
        {
            return doc.bindings.get_or_init(build).clone();
        }
        build()
    }

    /// The renamable bindings of `text`, the text of `path`: an open document's are found once
    /// per version and kept; any other file's for the request.
    fn renames(&mut self, path: &str, text: &str) -> Arc<Renames> {
        if let Some(doc) = self.docs.get_mut(path)
            && doc.text == text
        {
            if doc.renames.is_none() {
                self.stats.rename_tables += 1;
                doc.renames = Some(Renames::of(path, text));
            }
            return doc.renames.clone().unwrap_or_default();
        }
        self.stats.rename_tables += 1;
        Renames::of(path, text)
    }

    /// `textDocument/prepareRename`: the identifier under the cursor when its rename is this
    /// server's (a `.tsrx` binding a shorthand attribute reads), else `null` (TypeScript's).
    fn prepare_rename(
        &mut self,
        params: TextDocumentPositionParams,
    ) -> Option<PrepareRenameResponse> {
        let path = uri::to_path(&params.text_document.uri)?;
        if !Renames::applies(&path) {
            return None;
        }
        let text = self.text(&path)?.to_owned();
        let index = LineIndex::new(&text);
        let offset = index.offset(&text, params.position);
        let span = self.renames(&path, &text).at(offset)?;
        Some(PrepareRenameResponse::Range(
            index.range(&text, span.start, span.end),
        ))
    }

    /// `textDocument/rename`: the edits of a rename [`Server::prepare_rename`] accepts, against
    /// the document's version; `null` anywhere else.
    fn rename(&mut self, params: RenameParams) -> Result<Option<WorkspaceEdit>, String> {
        let position = params.text_document_position;
        let Some(path) = uri::to_path(&position.text_document.uri) else {
            return Ok(None);
        };
        if !Renames::applies(&path) {
            return Ok(None);
        }
        let Some(text) = self.text(&path).map(str::to_owned) else {
            return Ok(None);
        };
        let index = LineIndex::new(&text);
        let offset = index.offset(&text, position.position);
        let Some(edits) = self.renames(&path, &text).edits(offset, &params.new_name) else {
            return Ok(None);
        };
        let suggestion = Suggestion::new("Rename", edits?);
        Ok(Some(self.workspace_edit(
            &path,
            &text,
            &index,
            [&suggestion],
        )))
    }

    /// The text requests answer about: the open document's, or the store's.
    fn text(&self, path: &str) -> Option<&str> {
        if let Some(doc) = self.docs.get(path) {
            return Some(&doc.text);
        }
        let file = self.project.graph().file(path)?;
        self.project.text(file)
    }

    fn uri(&self, path: &str) -> Uri {
        self.docs
            .get(path)
            .map_or_else(|| uri::from_path(path), |doc| doc.uri.clone())
    }

    // ---- diagnostics ---------------------------------------------------------------------

    fn publish(&mut self, path: &str) {
        let open = self.docs.get(path);
        let in_scope = open.is_some()
            || (self.settings.workspace_diagnostics && self.project.graph().file(path).is_some());
        let diagnostics = if in_scope {
            self.diagnostics(path)
        } else {
            Vec::new()
        };
        // A quiet file is not a clean one where the rules left it unchecked (W4): said in the
        // log, once per file.
        if in_scope
            && let Some(file) = self.project.graph().file(path)
            && let unattested = self.project.unattested(file)
            && unattested != solid_project::Unattested::No
            && self.logged_unchecked.insert(path.to_owned())
        {
            // The marker's case names the comment that may be the marker (W4).
            if let solid_project::Unattested::Marker(comment) = unattested
                && let Some(text) = self.project.text(file)
                && let Some(excerpt) = solid_project::marker_excerpt(text, comment)
            {
                let (line, column) =
                    solid_kernel::location::Lines::new(text).line_column(text, comment.start);
                eprintln!(
                    "solid-lsp: {path}:{line}:{} not checked: {}",
                    column + 1,
                    solid_project::marker_reason(&excerpt)
                );
            } else {
                eprintln!(
                    "solid-lsp: {path} not checked: a comment where Solid reads a static marker, or an unbound component tag, means what the build's `staticMarker` or `builtIns` says, which nothing attests (state them in solid-check.json)"
                );
            }
        }
        let changed = match self.published.get(path) {
            Some(previous) => *previous != diagnostics,
            // An open document gets its first (possibly empty) set.
            None => !diagnostics.is_empty() || open.is_some(),
        };
        if !changed {
            return;
        }
        if open.is_some() && self.stats.first_diagnostics.is_none() {
            self.stats.first_diagnostics = self.stats.started.map(|started| started.elapsed());
        }
        let params = PublishDiagnosticsParams {
            uri: self.uri(path),
            diagnostics: diagnostics.clone(),
            version: open.map(|doc| doc.version),
        };
        self.notify("textDocument/publishDiagnostics", params);
        if in_scope {
            self.published.insert(path.to_owned(), diagnostics);
        } else {
            self.published.remove(path);
        }
    }

    /// A file's diagnostics in the protocol's form: positions in UTF-16, the rule id as the
    /// code, and for a cross-module rule the declaration it read in the other module.
    fn diagnostics(&self, path: &str) -> Vec<lsp_types::Diagnostic> {
        let Some(file) = self.project.graph().file(path) else {
            return Vec::new();
        };
        // No text read (a file the background load did not read) for nothing to locate.
        if self.project.diagnostics(file).is_empty() {
            return Vec::new();
        }
        let Some(text) = self.project.text(file) else {
            return Vec::new();
        };
        let index = LineIndex::new(text);
        // A `.tsrx` file's compile errors come from its content mapper in the editor
        // (`settings.tsrx_compile_errors`); only the rules' diagnostics are ours to publish.
        let rules_only = !self.settings.tsrx_compile_errors && path.ends_with(".tsrx");
        let rule_ids = if rules_only {
            solid_project::config::rule_ids()
        } else {
            Vec::new()
        };
        self.project
            .diagnostics(file)
            .into_iter()
            .filter(|diagnostic| {
                !rules_only || rule_ids.iter().any(|(id, _)| *id == diagnostic.code)
            })
            .map(|diagnostic| {
                let related = self.related(file, diagnostic);
                convert(text, &index, diagnostic, related)
            })
            .collect()
    }

    /// For a cross-module rule's diagnostic: where the export it resolved is declared.
    fn related(
        &self,
        file: FileId,
        diagnostic: &Diagnostic,
    ) -> Option<Vec<DiagnosticRelatedInformation>> {
        let found =
            self.project.uses(file).iter().find(|found| {
                found.span == diagnostic.span && found.rule.id() == diagnostic.code
            })?;
        let Resolved::Export {
            file: origin,
            name,
            kind,
        } = self.project.resolve_import(
            file,
            &found.specifier,
            &Imported::Name(found.imported.clone()),
        )
        else {
            return None;
        };
        let path = self.project.graph().path(origin)?;
        // A package's module is held as a summary only: its text is on disk.
        let read;
        let text = match self.text(path) {
            Some(text) => text,
            None => {
                read = loader::read(path)?;
                read.as_str()
            }
        };
        let (start, end) = self.bindings(path, text)?.export(&name)?;
        let index = LineIndex::new(text);
        Some(vec![DiagnosticRelatedInformation {
            location: Location {
                uri: self.uri(path),
                range: index.range(text, start, end),
            },
            message: format!("`{name}` is declared here as a {}", kind.as_str()),
        }])
    }

    // ---- requests ------------------------------------------------------------------------

    fn hover(&mut self, params: HoverParams) -> Option<Hover> {
        let position = params.text_document_position_params;
        let path = uri::to_path(&position.text_document.uri)?;
        let text = self.text(&path)?.to_owned();
        let index = LineIndex::new(&text);
        let offset = index.offset(&text, position.position);
        let mut sections = Vec::new();
        let mut range: Option<(u32, u32)> = None;

        if let Some(analysis) = self.analysis(&path) {
            let tag = analysis.element_at(offset).filter(|element| {
                element.tag_range.is_some_and(|tag| {
                    tag.start <= offset
                        && offset <= tag.end
                        && !self.generated(&path, tag.start, tag.end)
                })
            });
            let expression = analysis.expression_at(offset).filter(|expression| {
                !self.generated(&path, expression.range.start, expression.range.end)
            });
            if let Some(element) = tag {
                sections.push(describe::element(element));
                range = element.tag_range.map(|tag| (tag.start, tag.end));
            } else if let Some(expression) = expression {
                let element = analysis.elements.get(expression.element);
                sections.push(describe::expression(expression, &text, element));
                range = Some((expression.range.start, expression.range.end));
            }
        }

        if let Some(file) = self.project.graph().file(&path)
            && let Some(binding) = self
                .bindings(&path, &text)
                .and_then(|bindings| bindings.at(offset))
        {
            let section = match &binding.kind {
                BindingKind::Import {
                    specifier,
                    imported,
                } => {
                    // What the answer steps through, worked out and read now.
                    let (resolved, updates) = self.packages.resolve_import(
                        &mut self.project,
                        file,
                        specifier,
                        imported,
                        classifier(&self.roots, &self.docs),
                    );
                    for update in &updates {
                        self.absorb(update);
                    }
                    let origin = match &resolved {
                        Resolved::Export { file: origin, .. } => {
                            self.project.graph().path(*origin).map(|origin| {
                                (
                                    relative(&path, origin),
                                    self.uri(origin).as_str().to_owned(),
                                )
                            })
                        }
                        _ => None,
                    };
                    let via = self.chain(file, &path, specifier, imported);
                    Some(describe::import(
                        &binding.local,
                        specifier,
                        imported,
                        &resolved,
                        origin
                            .as_ref()
                            .map(|(path, link)| (path.as_str(), link.as_str())),
                        &via,
                    ))
                }
                BindingKind::Local => self
                    .project
                    .summary(file)
                    .and_then(|summary| summary.export(&binding.local))
                    .and_then(|export| match export.binding {
                        Binding::Local(kind) => Some(describe::local_export(&binding.local, kind)),
                        _ => None,
                    }),
            };
            if let Some(section) = section {
                sections.push(section);
                range = Some((binding.start, binding.end));
            }
        }

        if sections.is_empty() {
            return None;
        }
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: sections.join("\n\n---\n\n"),
            }),
            range: range.map(|(start, end)| index.range(&text, start, end)),
        })
    }

    /// The files an import's explicit re-exports and stars pass through before the module that
    /// declares it, as paths from the importer (for the hover; the resolution itself is
    /// `resolve_import`'s).
    fn chain(&self, file: FileId, path: &str, specifier: &str, imported: &Imported) -> Vec<String> {
        let graph = self.project.graph();
        let Imported::Name(name) = imported else {
            return Vec::new();
        };
        let mut name = name.clone();
        let mut current = target(graph, file, specifier);
        let mut via = Vec::new();
        for _ in 0..32 {
            let Target::File(next) = current else {
                break;
            };
            let Some(summary) = self.project.summary(next) else {
                break;
            };
            let here = relative(path, graph.path(next).unwrap_or(""));
            match summary.export(&name).map(|export| &export.binding) {
                Some(Binding::ReExport {
                    specifier,
                    imported: Imported::Name(imported),
                }) => {
                    via.push(here);
                    current = target(graph, next, specifier);
                    name = imported.clone();
                }
                Some(_) => break,
                None => {
                    let star = summary.stars().iter().find(|star| {
                        matches!(
                            target(graph, next, star),
                            Target::File(from) if self.project.resolve_export(from, &name).kind().is_some()
                        )
                    });
                    let Some(star) = star else {
                        break;
                    };
                    via.push(format!("{here} (export *)"));
                    current = target(graph, next, star);
                }
            }
        }
        via
    }

    /// The quick fixes of the diagnostics in the range, each offered only once checked
    /// (`Project::fixes`: a `.tsrx` fix must load again as TSRX), and the "fix all" actions:
    /// per rule (with two fixes or more) and the file's (`source.fixAll.solid`). For a client
    /// that resolves edits, a "fix all" action's edit is computed when it is chosen
    /// ([`Server::resolve_code_action`]), so listing actions checks only the range's fixes.
    fn code_actions(&mut self, params: CodeActionParams) -> Vec<CodeActionOrCommand> {
        let Some(path) = uri::to_path(&params.text_document.uri) else {
            return Vec::new();
        };
        let Some(file) = self.project.graph().file(&path) else {
            return Vec::new();
        };
        let Some(text) = self.project.text(file) else {
            return Vec::new();
        };
        let index = LineIndex::new(text);
        let diagnostics = self.project.diagnostics(file);
        let only = params.context.only.as_deref();
        let wants = |kind: &str| {
            only.is_none_or(|only| {
                only.iter().any(|wanted| {
                    kind == wanted.as_str() || kind.starts_with(&format!("{}.", wanted.as_str()))
                })
            })
        };
        let mut actions = Vec::new();
        if wants(CodeActionKind::QUICKFIX.as_str()) {
            let in_range: Vec<&Diagnostic> = diagnostics
                .iter()
                .copied()
                .filter(|diagnostic| {
                    !diagnostic.suggestions.is_empty()
                        && overlaps(
                            index.range(text, diagnostic.span.start, diagnostic.span.end),
                            params.range,
                        )
                })
                .collect();
            let fixes = self.project.fixes_of(file, &in_range);
            let mut rules: Vec<&'static str> = Vec::new();
            for (diagnostic, fixes) in in_range.iter().zip(&fixes) {
                if fixes.is_empty() {
                    continue;
                }
                let converted = convert(text, &index, diagnostic, None);
                for (position, suggestion) in fixes.iter().enumerate() {
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: suggestion.message.clone(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        diagnostics: Some(vec![converted.clone()]),
                        edit: Some(self.workspace_edit(&path, text, &index, [*suggestion])),
                        is_preferred: Some(position == 0),
                        ..CodeAction::default()
                    }));
                }
                if !rules.contains(&diagnostic.code) {
                    rules.push(diagnostic.code);
                }
            }
            for rule in rules {
                if let Some(action) =
                    self.fix_all(file, &path, text, &index, Some(rule), &diagnostics)
                {
                    actions.push(CodeActionOrCommand::CodeAction(action));
                }
            }
        }
        if only.is_some()
            && wants(FIX_ALL)
            && let Some(action) = self.fix_all(file, &path, text, &index, None, &diagnostics)
        {
            actions.push(CodeActionOrCommand::CodeAction(action));
        }
        actions
    }

    /// A "fix all" action: of `rule`'s diagnostics (offered with two fixes or more), or of every
    /// diagnostic (`None`, `source.fixAll.solid`), each diagnostic's first fix. For a client
    /// that resolves edits, it carries what [`Server::resolve_code_action`] needs instead of
    /// its edit, and is offered when that many diagnostics have a fix not yet checked; else the
    /// fixes are checked now.
    fn fix_all(
        &self,
        file: FileId,
        path: &str,
        text: &str,
        index: &LineIndex,
        rule: Option<&'static str>,
        diagnostics: &[&Diagnostic],
    ) -> Option<CodeAction> {
        let (title, kind, least) = match rule {
            Some(rule) => (
                format!("Fix all `{rule}` problems in this file"),
                CodeActionKind::QUICKFIX,
                2,
            ),
            None => (
                "Fix all Solid problems in this file".to_owned(),
                CodeActionKind::new(FIX_ALL),
                1,
            ),
        };
        let candidates: Vec<&Diagnostic> = diagnostics
            .iter()
            .copied()
            .filter(|diagnostic| {
                rule.is_none_or(|rule| diagnostic.code == rule)
                    && !diagnostic.suggestions.is_empty()
            })
            .collect();
        if candidates.len() < least {
            return None;
        }
        let mut action = CodeAction {
            title,
            kind: Some(kind),
            ..CodeAction::default()
        };
        if self.client.resolve_edit {
            action.data = Some(json!({
                "uri": self.uri(path).as_str(),
                "version": self.docs.get(path).map(|doc| doc.version),
                "rule": rule,
            }));
            return Some(action);
        }
        let fixes = self.first_fixes(file, &candidates);
        if fixes.len() < least {
            return None;
        }
        action.edit = Some(self.workspace_edit(path, text, index, fixes));
        Some(action)
    }

    /// Each of `diagnostics`' first fix a tool may offer (`Project::fixes_of`).
    fn first_fixes<'d>(&self, file: FileId, diagnostics: &[&'d Diagnostic]) -> Vec<&'d Suggestion> {
        self.project
            .fixes_of(file, diagnostics)
            .into_iter()
            .filter_map(|fixes| fixes.into_iter().next())
            .collect()
    }

    /// A "fix all" action's edit ([`Server::fix_all`]), its fixes checked now; the action
    /// unchanged (no edit) when its document changed since it was listed, or it is not ours.
    fn resolve_code_action(&mut self, mut action: CodeAction) -> CodeAction {
        let Some(data) = action.data.as_ref() else {
            return action;
        };
        let Some(path) = data["uri"]
            .as_str()
            .and_then(|text| text.parse::<Uri>().ok())
            .and_then(|uri| uri::to_path(&uri))
        else {
            return action;
        };
        let version = data["version"].as_i64();
        let rule = data["rule"].as_str().map(str::to_owned);
        if version != self.docs.get(&path).map(|doc| i64::from(doc.version)) {
            return action;
        }
        let Some(file) = self.project.graph().file(&path) else {
            return action;
        };
        let Some(text) = self.project.text(file) else {
            return action;
        };
        let index = LineIndex::new(text);
        let diagnostics: Vec<&Diagnostic> = self
            .project
            .diagnostics(file)
            .into_iter()
            .filter(|diagnostic| rule.as_deref().is_none_or(|rule| diagnostic.code == rule))
            .collect();
        let fixes = self.first_fixes(file, &diagnostics);
        action.edit = Some(self.workspace_edit(&path, text, &index, fixes));
        action
    }

    /// One edit applying `suggestions` together ([`together`]), against the document's
    /// version.
    fn workspace_edit<'s>(
        &self,
        path: &str,
        text: &str,
        index: &LineIndex,
        suggestions: impl IntoIterator<Item = &'s Suggestion>,
    ) -> WorkspaceEdit {
        let mut edits: Vec<TextEdit> = together(path, text, suggestions)
            .into_iter()
            .map(|edit| TextEdit {
                range: index.range(text, edit.span.start, edit.span.end),
                new_text: edit.replacement.clone(),
            })
            .collect();
        edits.sort_by_key(|edit| (edit.range.start.line, edit.range.start.character));
        let uri = self.uri(path);
        if self.client.document_changes {
            WorkspaceEdit {
                document_changes: Some(lsp_types::DocumentChanges::Edits(vec![TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier {
                        uri,
                        version: self.docs.get(path).map(|doc| doc.version),
                    },
                    edits: edits.into_iter().map(OneOf::Left).collect(),
                }])),
                ..WorkspaceEdit::default()
            }
        } else {
            WorkspaceEdit {
                changes: Some([(uri, edits)].into_iter().collect()),
                ..WorkspaceEdit::default()
            }
        }
    }

    /// With `solid.inlayHints.reactivity`: after each reactive JSX expression, how the compiled
    /// code evaluates it.
    fn inlay_hints(&mut self, params: InlayHintParams) -> Vec<InlayHint> {
        if !self.settings.inlay_hints {
            return Vec::new();
        }
        let Some(path) = uri::to_path(&params.text_document.uri) else {
            return Vec::new();
        };
        let (Some(analysis), Some(text)) = (self.analysis(&path), self.text(&path)) else {
            return Vec::new();
        };
        let index = LineIndex::new(text);
        let start = index.offset(text, params.range.start);
        let end = index.offset(text, params.range.end);
        // No hint on what a front end generated, and its copies of one authored expression (a
        // `.tsrx` `@switch` discriminant, once per case) are one hint.
        let file = self.project.graph().file(&path);
        let mut seen = std::collections::HashSet::new();
        analysis
            .expressions
            .iter()
            .filter(|fact| fact.range.start >= start && fact.range.end <= end)
            .filter(|fact| fact.reactive && !fact.marked)
            .filter(|fact| {
                !file.is_some_and(|file| {
                    self.project.is_generated_span(
                        file,
                        solid_kernel::Span::new(fact.range.start, fact.range.end),
                    )
                })
            })
            .filter_map(|fact| {
                let (label, tooltip) = match fact.evaluation {
                    Evaluation::Effect => ("effect", "re-evaluated in a render effect"),
                    Evaluation::Getter => {
                        ("getter", "passed as a getter: tracked where it is read")
                    }
                    Evaluation::Memo => ("memo", "behind a memo"),
                    Evaluation::Once => (
                        "once",
                        "reactive, but evaluated once (untracked): later changes are not seen",
                    ),
                    _ => return None,
                };
                if !seen.insert((fact.range.start, fact.range.end, label)) {
                    return None;
                }
                Some(InlayHint {
                    position: index.position(text, fact.range.end),
                    label: InlayHintLabel::String(label.to_owned()),
                    kind: None,
                    text_edits: None,
                    tooltip: Some(InlayHintTooltip::String(format!("Solid: {tooltip}"))),
                    padding_left: Some(true),
                    padding_right: None,
                    data: None,
                })
            })
            .collect()
    }

    /// `solid/status`: the store's size and the server's timings (tests and benchmarks read it).
    fn status(&self) -> Value {
        let ms =
            |duration: Option<Duration>| duration.map(|duration| duration.as_secs_f64() * 1000.0);
        json!({
            "files": self.project.graph().len() - self.packages.len(),
            "packageModules": self.packages.len(),
            "open": self.docs.len(),
            "backgroundLoaded": self.stats.background.is_some(),
            "backgroundFiles": self.stats.background_files,
            "backgroundUnread": self.stats.background_unread,
            "backgroundMs": ms(self.stats.background),
            "firstDiagnosticsMs": ms(self.stats.first_diagnostics),
            "flushes": self.stats.flushes,
            "bindingTables": self
                .stats
                .binding_tables
                .load(std::sync::atomic::Ordering::Relaxed),
            "renameTables": self.stats.rename_tables,
            // Fixes checked to load again (a `.tsrx` fix, when a code action shows it).
            "fixLoads": self.project.fix_loads(),
            "lastFlushMs": ms(Some(self.stats.last_flush)),
            "types": {
                "enabled": self.types.enabled(),
                "started": self.types.stats.started,
                "passes": self.types.passes,
                "inFlight": self.types.in_flight.is_some(),
                "wanted": self.wants_types(),
                "background": self.types.background.len(),
                "backgroundBatches": self.types.background_batches,
                "firstBatch": self.types.first_batch,
                "questions": self.types.stats.questions,
                "files": self.types.stats.files,
                "fromCache": self.types.from_cache,
                "skipped": self.types.stats.skipped,
                "startMs": self.types.stats.started.then_some(self.types.stats.start.as_secs_f64() * 1000.0),
                "busyMs": self.types.stats.busy.as_secs_f64() * 1000.0,
                "lastPassMs": ms(self.types.last),
                "firstRefinedMs": ms(self.types.first_refined),
                "lastReplyMs": ms(self.types.last_reply),
                "closuresLoadedMs": self.types.closures_loaded.as_secs_f64() * 1000.0,
            },
            "cache": self.cache.as_ref().map(|cache| {
                let (hits, misses) = cache.hits_and_misses();
                json!({ "path": cache.path(), "hits": hits, "misses": misses })
            }),
        })
    }

    // ---- output ----------------------------------------------------------------------------

    fn send(&self, message: Message) {
        let _ = self.sender.send(message);
    }

    fn notify(&self, method: &str, params: impl serde::Serialize) {
        self.send(Message::Notification(Notification::new(
            method.to_owned(),
            params,
        )));
    }

    fn request_client(&mut self, method: &str, params: impl serde::Serialize) {
        self.next_id += 1;
        let id = RequestId::from(format!("solid-lsp/{}", self.next_id));
        self.send(Message::Request(Request::new(
            id,
            method.to_owned(),
            params,
        )));
    }

    fn show(&self, typ: MessageType, message: String) {
        eprintln!("solid-lsp: {message}");
        self.notify(
            "window/showMessage",
            ShowMessageParams {
                typ,
                message: format!("Solid: {message}"),
            },
        );
    }
}

/// Whether the server takes a document of this path.
/// A file whose edit changes how imports resolve.
fn resolution_config(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "package.json"
        || ((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
            && name.ends_with(".json"))
}

fn accepts(path: &str) -> bool {
    checked_file(path)
}

#[allow(deprecated)]
fn roots(params: &InitializeParams) -> Vec<String> {
    if let Some(folders) = &params.workspace_folders
        && !folders.is_empty()
    {
        return folders
            .iter()
            .filter_map(|folder| uri::to_path(&folder.uri))
            .collect();
    }
    params
        .root_uri
        .as_ref()
        .and_then(uri::to_path)
        .into_iter()
        .collect()
}

fn convert(
    text: &str,
    index: &LineIndex,
    diagnostic: &Diagnostic,
    related: Option<Vec<DiagnosticRelatedInformation>>,
) -> lsp_types::Diagnostic {
    lsp_types::Diagnostic {
        range: index.range(text, diagnostic.span.start, diagnostic.span.end),
        severity: Some(match diagnostic.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
        }),
        code: Some(NumberOrString::String(diagnostic.code.to_owned())),
        source: Some("solid".to_owned()),
        message: diagnostic.message.clone(),
        related_information: related,
        ..lsp_types::Diagnostic::default()
    }
}

/// Whether two edits' byte ranges cannot be applied together: they overlap, or one inserts
/// at a point the other touches (the order of the two would be ambiguous).
/// The edits applying `suggestions` to `text` (the document at `path`) together, skipping any
/// suggestion whose edits overlap an earlier one's (each is applied whole or not at all). An
/// edit identical to one already taken (two fixes adding the same import) is shared: written
/// once, and no overlap. Of the rest, a suggestion that would change, with the others, what the
/// file says only at its start (a `// @ts-nocheck` brought before the first token by two
/// removals, a string made a directive: `solid_syntax::head`, issue #57) is skipped too: the
/// next pass offers it again, checked against the text this one leaves.
fn together<'s>(
    path: &str,
    text: &str,
    suggestions: impl IntoIterator<Item = &'s Suggestion>,
) -> Vec<&'s solid_kernel::Edit> {
    let mut taken: Vec<&solid_kernel::Edit> = Vec::new();
    let mut chosen: Vec<&Suggestion> = Vec::new();
    for suggestion in suggestions {
        let clashes = suggestion.edits.iter().any(|edit| {
            let (start, end) = (edit.span.start, edit.span.end);
            taken.iter().any(|&taken| {
                taken != edit && clash((start, end), (taken.span.start, taken.span.end))
            })
        });
        if clashes {
            continue;
        }
        taken.extend(&suggestion.edits);
        chosen.push(suggestion);
    }
    // One fix keeps the head itself (`solid_check::fix`).
    if chosen.len() > 1 {
        let keep =
            solid_syntax::head::keep_head(text, solid_syntax::lenient_source_type(path), &chosen);
        chosen = chosen
            .into_iter()
            .zip(keep)
            .filter_map(|(suggestion, keep)| keep.then_some(suggestion))
            .collect();
    }
    let mut edits: Vec<&solid_kernel::Edit> = Vec::new();
    for edit in chosen.into_iter().flat_map(|suggestion| &suggestion.edits) {
        if !edits.contains(&edit) {
            edits.push(edit);
        }
    }
    edits
}

fn clash((start, end): (u32, u32), (a, b): (u32, u32)) -> bool {
    if start == end || a == b {
        a <= end && start <= b
    } else {
        start < b && a < end
    }
}

fn overlaps(a: Range, b: Range) -> bool {
    let key = |position: lsp_types::Position| (position.line, position.character);
    key(a.start) <= key(b.end) && key(b.start) <= key(a.end)
}

/// `to` as a path from `from`'s directory (`./state.ts`, `../lib/a.ts`).
fn relative(from: &str, to: &str) -> String {
    let directory = from.rfind('/').map_or("", |slash| &from[..slash.max(1)]);
    let path = solid_kernel::location::relative_path(Some(directory), to);
    if path.starts_with("..") {
        path
    } else {
        format!("./{path}")
    }
}

/// What to do with a file a question needs that the store does not hold: a workspace file is
/// read from disk and checked, a file outside the workspace folders summarized only, an open
/// document (it is in the store through its overlay) or another kind of file left alone.
fn classifier<'a>(
    roots: &'a [String],
    docs: &'a HashMap<String, Doc>,
) -> impl FnMut(&str) -> Source + 'a {
    move |path: &str| {
        if !checked_file(path) || docs.contains_key(path) {
            return Source::Skip;
        }
        let inside = roots
            .iter()
            .any(|root| path.starts_with(&format!("{}/", root.trim_end_matches('/'))));
        if !inside {
            return Source::Library;
        }
        loader::read(path).map_or(Source::Skip, Source::Project)
    }
}

/// The workspace folders, as the resolver reads the configs under them (the coverage fact).
fn config_roots(roots: &[String]) -> Vec<std::path::PathBuf> {
    roots.iter().map(std::path::PathBuf::from).collect()
}

/// The directories the server hears every file event under: its folders when the client
/// registers its file watchers ([`Server::start`]), else none. A client that cannot report a
/// config's edit leaves the coverage that needs observation unknown, never stale.
fn observed_roots(roots: &[String], watch_registration: bool) -> Vec<std::path::PathBuf> {
    if watch_registration {
        config_roots(roots)
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solid_kernel::{Edit, Span};

    fn remove(source: &str, text: &str) -> Suggestion {
        let start = source.find(text).expect("in the source") as u32;
        Suggestion::new(
            "Remove it",
            vec![Edit::new(Span::new(start, start + text.len() as u32), "")],
        )
    }

    fn fixed(path: &str, source: &str, suggestions: &[Suggestion]) -> String {
        let edits = together(path, source, suggestions);
        let mut out = String::new();
        let mut at = 0;
        for edit in edits {
            out.push_str(&source[at..edit.span.start as usize]);
            out.push_str(&edit.replacement);
            at = edit.span.end as usize;
        }
        out + &source[at..]
    }

    /// Issue #57: "fix all" applies its fixes in one edit; two removals that together bring a
    /// pragma before the first token (or make a string a directive) leave the second for the
    /// next pass.
    #[test]
    fn fix_all_never_moves_a_positional_pragma_or_directive() {
        for (path, pragma) in [
            ("a.ts", "// @ts-nocheck"),
            ("a.js", "// @ts-check"),
            ("a.tsx", "/** @jsxImportSource preact */"),
            ("a.ts", "/// <reference types=\"vite/client\" />"),
            ("a.ts", "\"use client\";"),
        ] {
            let source = format!("foo(1);\nfoo(2);\n{pragma}\nbar(3);\nbaz(4);\n");
            let fixes = [
                remove(&source, "foo(1);\n"),
                remove(&source, "foo(2);\n"),
                remove(&source, "baz(4);\n"),
            ];
            assert_eq!(
                fixed(path, &source, &fixes),
                format!("foo(2);\n{pragma}\nbar(3);\n"),
                "{path}: {pragma}"
            );
        }
        // Where the result keeps the file's start, every fix at once.
        let source = "foo(1);\nfoo(2);\nfoo(3);\n// @ts-nocheck\nbar();\n";
        let fixes = [remove(source, "foo(1);\n"), remove(source, "foo(2);\n")];
        assert_eq!(
            fixed("a.ts", source, &fixes),
            "foo(3);\n// @ts-nocheck\nbar();\n"
        );
    }
}
