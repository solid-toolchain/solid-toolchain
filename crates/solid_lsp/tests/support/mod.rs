//! A minimal LSP client over the `solid-lsp` binary's stdio, for the protocol tests and the
//! measurements.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Client {
    pub child: Child,
    stdin: ChildStdin,
    incoming: Receiver<Value>,
    /// Notifications received and not yet taken.
    pub notifications: VecDeque<Value>,
    next_id: i64,
    pub versions: std::collections::HashMap<String, i32>,
}

pub fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

impl Client {
    pub fn start(root: &Path, options: Value, env: &[(&str, &str)]) -> Client {
        Client::start_with(
            root,
            options,
            env,
            json!({ "publishDiagnostics": { "relatedInformation": true } }),
        )
    }

    /// [`Client::start`] with these `textDocument` client capabilities.
    pub fn start_with(
        root: &Path,
        options: Value,
        env: &[(&str, &str)],
        text_document: Value,
    ) -> Client {
        Client::start_capabilities(
            root,
            options,
            env,
            text_document,
            json!({
                "didChangeWatchedFiles": { "dynamicRegistration": true },
                "workspaceEdit": { "documentChanges": true },
                "inlayHint": { "refreshSupport": true },
            }),
        )
    }

    /// [`Client::start`] with these workspace folders (the first one the root).
    pub fn start_folders(roots: &[&Path], options: Value) -> Client {
        Client::launch(
            roots,
            options,
            &[],
            json!({ "publishDiagnostics": { "relatedInformation": true } }),
            json!({
                "didChangeWatchedFiles": { "dynamicRegistration": true },
                "workspaceEdit": { "documentChanges": true },
                "inlayHint": { "refreshSupport": true },
            }),
        )
    }

    /// [`Client::start_with`] with these `workspace` client capabilities too.
    pub fn start_capabilities(
        root: &Path,
        options: Value,
        env: &[(&str, &str)],
        text_document: Value,
        workspace: Value,
    ) -> Client {
        Client::launch(&[root], options, env, text_document, workspace)
    }

    fn launch(
        roots: &[&Path],
        options: Value,
        env: &[(&str, &str)],
        text_document: Value,
        workspace: Value,
    ) -> Client {
        let root = roots[0];
        let folders: Vec<Value> = roots
            .iter()
            .enumerate()
            .map(|(index, root)| json!({ "uri": uri(root), "name": format!("root{index}") }))
            .collect();
        // `SOLID_LSP_BENCH_BIN`: another build of the server (`tests/measure.rs` comparing two).
        let binary = std::env::var("SOLID_LSP_BENCH_BIN")
            .unwrap_or_else(|_| env!("CARGO_BIN_EXE_solid-lsp").to_owned());
        let mut command = Command::new(binary);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // The persistent cache in a directory of this test process (never the user's), unless
        // the caller chose one.
        if std::env::var_os("SOLID_CHECK_CACHE_DIR").is_none() {
            command.env(
                "SOLID_CHECK_CACHE_DIR",
                std::env::temp_dir().join(format!("solid-lsp-tests-cache-{}", std::process::id())),
            );
        }
        for (key, value) in env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("start solid-lsp");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, incoming) = channel();
        std::thread::spawn(move || {
            loop {
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if stdout.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("Content-Length: ") {
                        length = value.parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                stdout.read_exact(&mut body).unwrap();
                if sender.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let mut client = Client {
            child,
            stdin,
            incoming,
            notifications: VecDeque::new(),
            next_id: 0,
            versions: Default::default(),
        };
        client.request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": uri(root),
                "workspaceFolders": folders,
                "initializationOptions": options,
                "capabilities": {
                    "workspace": workspace,
                    "textDocument": text_document,
                },
            }),
        );
        client.notify("initialized", json!({}));
        client
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// The next message (answering the server's own requests on the way).
    fn receive(&mut self, deadline: Instant) -> Option<Value> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let message = match self.incoming.recv_timeout(left) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => panic!("solid-lsp exited"),
            };
            if message.get("method").is_some() && message.get("id").is_some() {
                let id = message["id"].clone();
                self.send(json!({ "jsonrpc": "2.0", "id": id, "result": null }));
                continue;
            }
            return Some(message);
        }
    }

    /// Sends a request and waits for its result; notifications on the way are kept.
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let message = self
                .receive(deadline)
                .unwrap_or_else(|| panic!("no answer to {method}"));
            if message.get("id") == Some(&json!(id)) {
                if let Some(error) = message.get("error") {
                    panic!("{method}: {error}");
                }
                return message["result"].clone();
            }
            self.notifications.push_back(message);
        }
    }

    /// Sends a request and waits for its answer: the result, or the error.
    pub fn try_request(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let message = self
                .receive(deadline)
                .unwrap_or_else(|| panic!("no answer to {method}"));
            if message.get("id") == Some(&json!(id)) {
                return match message.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(message["result"].clone()),
                };
            }
            self.notifications.push_back(message);
        }
    }

    /// Takes every notification received up to now: a request answered after an edit flushed
    /// it, so its publications are all here.
    pub fn take_published(&mut self) -> Vec<(String, Vec<Value>)> {
        self.request("solid/status", json!(null));
        let mut found = Vec::new();
        for message in std::mem::take(&mut self.notifications) {
            if message["method"] == "textDocument/publishDiagnostics" {
                found.push((
                    message["params"]["uri"].as_str().unwrap().to_owned(),
                    message["params"]["diagnostics"].as_array().unwrap().clone(),
                ));
            }
        }
        found
    }

    /// Waits for the diagnostics of `uri` (the next publication, or one already received).
    pub fn wait_diagnostics(&mut self, uri: &str) -> Vec<Value> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(index) = self.notifications.iter().position(|message| {
                message["method"] == "textDocument/publishDiagnostics"
                    && message["params"]["uri"] == uri
            }) {
                let message = self.notifications.remove(index).unwrap();
                return message["params"]["diagnostics"].as_array().unwrap().clone();
            }
            let message = self
                .receive(deadline)
                .unwrap_or_else(|| panic!("no diagnostics for {uri}"));
            self.notifications.push_back(message);
        }
    }

    pub fn open(&mut self, path: &Path, text: &str) {
        let language = match path.extension().and_then(|e| e.to_str()) {
            Some("tsx") => "typescriptreact",
            Some("jsx") => "javascriptreact",
            Some("tsrx") => "tsrx",
            Some("js") => "javascript",
            _ => "typescript",
        };
        self.versions.insert(uri(path), 1);
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": uri(path), "languageId": language, "version": 1, "text": text,
            }}),
        );
    }

    pub fn close(&mut self, path: &Path) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri(path) } }),
        );
    }

    /// One change event: `range` as `[[line, character], [line, character]]`, or the whole
    /// text when `None`.
    pub fn change(&mut self, path: &Path, range: Option<[[u32; 2]; 2]>, text: &str) {
        let version = self.versions.entry(uri(path)).or_insert(1);
        *version += 1;
        let version = *version;
        let change = match range {
            Some([[l1, c1], [l2, c2]]) => json!({
                "range": { "start": { "line": l1, "character": c1 }, "end": { "line": l2, "character": c2 } },
                "text": text,
            }),
            None => json!({ "text": text }),
        };
        self.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri(path), "version": version }, "contentChanges": [change] }),
        );
    }

    /// Waits for the background load's end.
    pub fn wait_loaded(&mut self) {
        let deadline = Instant::now() + TIMEOUT;
        while self.status()["backgroundLoaded"] != true {
            assert!(Instant::now() < deadline, "the background load never ended");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn status(&mut self) -> Value {
        self.request("solid/status", json!(null))
    }

    pub fn shutdown(mut self) {
        self.request("shutdown", json!(null));
        self.notify("exit", json!(null));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        panic!("solid-lsp did not exit");
    }
}

/// A scratch project directory, removed on drop.
pub struct Project {
    pub root: PathBuf,
}

impl Project {
    pub fn new(name: &str, files: &[(&str, &str)]) -> Project {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "solid-lsp-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // macOS: /var is /private/var; the server sees what the client sends, keep it real.
        let root = std::fs::canonicalize(root).unwrap();
        let project = Project { root };
        for (path, text) in files {
            project.write(path, text);
        }
        project
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.path(path)).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The rule ids of a publication.
pub fn codes(diagnostics: &[Value]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// Applies LSP text edits (`[{ range, newText }]`) to a text, as a client does.
pub fn apply_edits(text: &str, edits: &[Value]) -> String {
    let offset = |position: &Value| -> usize {
        let line = position["line"].as_u64().unwrap() as usize;
        let character = position["character"].as_u64().unwrap() as usize;
        let mut start = 0;
        for _ in 0..line {
            start += text[start..].find('\n').unwrap() + 1;
        }
        let mut units = 0;
        for (index, ch) in text[start..].char_indices() {
            if units >= character || ch == '\n' {
                return start + index;
            }
            units += ch.len_utf16();
        }
        text.len()
    };
    let mut edits: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|edit| {
            (
                offset(&edit["range"]["start"]),
                offset(&edit["range"]["end"]),
                edit["newText"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.0));
    let mut text = text.to_owned();
    for (start, end, replacement) in edits {
        text.replace_range(start..end, &replacement);
    }
    text
}
