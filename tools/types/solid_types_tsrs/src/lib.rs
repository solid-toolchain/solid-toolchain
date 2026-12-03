//! The type layer's backend (ARCHITECTURE.md D12): tsrs's `tsrs_api::Session`, the handler
//! `tsrs --api` serves, linked in process as `solid_types`' [`ApiClient`]. No process, no IPC,
//! no internal checker API: only the documented methods, through `handle_request`.
//!
//! This crate is the only one that depends on tsrs, and it lives in the types workspace
//! (`tools/types`), whose lockfile alone holds tsrs's exact pins. A binary links it with
//! [`link`] before anything asks a type question.

use std::sync::Arc;

use serde_json::Value;
use solid_types::{ApiClient, Backend, TsrsOracle};

/// The tsrs release linked in (the npm package `packages/tsrx-mapper` pins, and the git
/// revision of the API crates in `tools/types/Cargo.toml`): part of every cached answer's key.
pub const TSRS_VERSION: &str = "7.1.0-beta.tsrs9";

/// This backend: the in-process client, named by the tsrs release.
pub const BACKEND: Backend = Backend {
    identity: concat!("tsrs ", "7.1.0-beta.tsrs9"),
    connect: InProcess::open,
};

/// Links the in-process type layer into this binary (`solid_types::link`).
pub fn link() {
    solid_types::link(BACKEND);
}

/// An oracle for the project at `cwd` over the in-process client (without linking it).
pub fn oracle(cwd: impl Into<String>) -> TsrsOracle {
    TsrsOracle::new(cwd, BACKEND.identity, Box::new(BACKEND.connect))
}

/// The in-process client: tsrs's `tsrs_api::Session` (the handler `tsrs --api` serves), over
/// the bundled standard library and the real file system.
pub struct InProcess {
    session: Arc<tsrs_api::Session>,
}

impl InProcess {
    /// A session whose current directory is `cwd`.
    pub fn new(cwd: &str) -> Self {
        use tsrs_vfs::{FS, bundled, osvfs};
        let fs: Arc<dyn FS> = Arc::new(bundled::wrap_fs(osvfs::fs()));
        let mut options =
            tsrs_api::SessionOptions::new(cwd.to_owned(), bundled::default_lib_path(), fs, false);
        // `.tsrx` files: the content mapper a `tsconfig`'s `contentMappers` names, served in
        // process ([`TsrxSpawner`]); no other mapper and no process runs.
        options.run_external_code = true;
        options.content_mapper_spawner = Some(Arc::new(TsrxSpawner));
        Self {
            session: tsrs_api::Session::new(options),
        }
    }

    /// [`Backend::connect`]: this client for `cwd`.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the signature of Backend::connect"
    )]
    fn open(cwd: &str) -> Result<Box<dyn ApiClient>, String> {
        Ok(Box::new(Self::new(cwd)))
    }
}

impl ApiClient for InProcess {
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        use tsrs_api::{Handler, Response};
        let bytes = if params.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(params).map_err(|error| error.to_string())?
        };
        match self.session.handle_request(method, &bytes) {
            Ok(Response::Json(json)) => serde_json::from_str(&json).map_err(|e| e.to_string()),
            Ok(Response::Binary(_)) => Err(format!("{method}: a binary response")),
            Err(error) => Err(format!("{method}: {error}")),
        }
    }
}

impl Drop for InProcess {
    fn drop(&mut self) {
        self.session.close();
    }
}

/// The npm package of the `.tsrx` content mapper (`packages/tsrx-mapper`): the one mapper the
/// session runs, and in process.
pub const TSRX_MAPPER_PACKAGE: &str = "@yumemi-thomas/solid-toolchain-tsrx-mapper";

/// The session's content-mapper spawner: a `tsconfig` whose `contentMappers` names
/// [`TSRX_MAPPER_PACKAGE`] (the setup that type-checks `.tsrx` with tsrs, the package's
/// README) gets `solid_tsrx_mapper::TsrxMapper`, this build's, served on a thread over an
/// in-memory pipe, as tsrs's own tests serve theirs: the program reads `.tsrx` files as the
/// mapper's virtual TSX, and the oracle maps the questions' positions into it. The installed
/// package is identified by its `package.json` name in the directory tsrs resolved; its binary
/// is never started. Any other mapper is refused (tsrs then reports its files unreadable): the
/// type layer runs no external code.
struct TsrxSpawner;

impl tsrs_contentmapper::Spawner for TsrxSpawner {
    fn spawn(
        &self,
        command: &[String],
        dir: &str,
        _stderr: Option<Box<dyn std::io::Write + Send>>,
    ) -> Result<tsrs_ipc::ReadWriteCloser, String> {
        if !is_tsrx_mapper(dir) {
            return Err(format!(
                "{}: the type layer runs only the .tsrx content mapper ({TSRX_MAPPER_PACKAGE}), in process",
                command.first().map_or("", String::as_str)
            ));
        }
        let (client, server) = tsrs_ipc::pipe().map_err(|error| error.to_string())?;
        std::thread::Builder::new()
            .name("solid-tsrx-mapper".to_owned())
            .spawn(move || {
                let tsrs_ipc::ReadWriteCloser {
                    reader,
                    writer,
                    closer,
                } = server;
                let mapper = solid_tsrx_mapper::TsrxMapper::new();
                let _ = ts_content_mapper::serve(
                    &mapper,
                    std::io::BufReader::new(reader),
                    writer,
                    ts_content_mapper::ServeOptions::default(),
                );
                let _ = closer.close();
            })
            .map_err(|error| error.to_string())?;
        Ok(client)
    }
}

/// Whether the package in `dir` is [`TSRX_MAPPER_PACKAGE`] (by its `package.json` name).
fn is_tsrx_mapper(dir: &str) -> bool {
    std::fs::read_to_string(std::path::Path::new(dir).join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|manifest| {
            manifest.get("name").and_then(Value::as_str) == Some(TSRX_MAPPER_PACKAGE)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinned_version_is_the_locked_one() {
        assert_eq!(BACKEND.identity, format!("tsrs {TSRS_VERSION}"));
        let lock = include_str!("../../Cargo.lock");
        let at = lock
            .find("name = \"tsrs_api\"")
            .expect("tsrs_api in tools/types/Cargo.lock");
        assert!(
            lock[at..].lines().nth(1).unwrap().contains(TSRS_VERSION),
            "TSRS_VERSION is not the locked tsrs_api"
        );
    }
}
