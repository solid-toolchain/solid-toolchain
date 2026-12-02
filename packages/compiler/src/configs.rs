//! The project's TypeScript configuration as the lint rules read it: whether TypeScript checks a
//! JavaScript file (the coverage fact, `solid_semantic::host::TypeScope`), from the workspace's
//! configs (`solid_resolve::NodeResolver`, as `solid-check` and the language server read them).
//! The Vite plugin passes the answer as `transform`'s `checkJs`, and the dev project's
//! cross-module rules read it from here. Neither holds the workspace's import graph, so a file
//! only a checking program's import can bring in is of unknown coverage here.

use std::sync::LazyLock;

use napi_derive::napi;
use solid_project::{JsPrograms, Resolver};
use solid_resolve::NodeResolver;

/// One reader for the process: the configs it parsed are kept until [`invalidate_configs`].
static CONFIGS: LazyLock<NodeResolver> = LazyLock::new(NodeResolver::default);

/// What the configs say of the TypeScript programs that may check the JavaScript file at
/// `path` with no pragma (`solid_project::JsPrograms`); `Unknown` for any other file.
pub(crate) fn js_programs_at(path: &str) -> JsPrograms {
    let path = solid_project::normalize_path(path);
    if solid_project::is_javascript(&path) {
        match CONFIGS.js_programs(&path) {
            // Another caller reads the configs: this per-file answer waits for them.
            JsPrograms::Pending => {
                CONFIGS.settle_programs();
                CONFIGS.js_programs(&path)
            }
            answer => answer,
        }
    } else {
        JsPrograms::Unknown
    }
}

/// Whether TypeScript checks the JavaScript file at `path` with no pragma, as a host that does
/// not hold the import graph can tell: `Some(true)` when a program with `checkJs` (the config
/// that includes it, or any of the workspace's: [`set_config_roots`]) includes it,
/// `Some(false)` when no program of the workspace checks JavaScript, `None` otherwise (a
/// checking program's import may reach it, or the workspace is not known).
pub(crate) fn checks_js_at(path: &str) -> Option<bool> {
    match js_programs_at(path) {
        JsPrograms::Checked => Some(true),
        JsPrograms::Unchecked => Some(false),
        JsPrograms::Imported | JsPrograms::Unknown | JsPrograms::Pending => None,
    }
}

/// Whether TypeScript checks the JavaScript file at `path` with no pragma: `true` when a
/// program with `checkJs` includes it (`allowJs` defaulting to `checkJs`, as TypeScript reads
/// it), `false` when no config of the workspace ([`set_config_roots`]) checks JavaScript, and
/// `null` when it cannot be told (a checking program's imports may reach the file, no
/// workspace was given, or it is not a JavaScript file). `transform`'s `checkJs` takes it.
#[napi(js_name = "checksJs")]
pub fn checks_js(path: String) -> Option<bool> {
    checks_js_at(&path)
}

/// The directories whose configs (`tsconfig*.json`, `jsconfig*.json`, and those of their
/// ancestors) are the workspace's TypeScript programs, for [`checks_js`]: a Vite workspace
/// root. Read again on the next question.
#[napi(js_name = "setConfigRoots")]
pub fn set_config_roots(roots: Vec<String>) {
    CONFIGS.set_workspace(roots.into_iter().map(std::path::PathBuf::from).collect());
}

/// Files changed on disk: when one is JSON (a config, or a file one `extends`), every config
/// is read again on the next [`checks_js`].
#[napi(js_name = "invalidateConfigs")]
pub fn invalidate_configs(paths: Vec<String>) {
    if paths.iter().any(|path| path.ends_with(".json")) {
        CONFIGS.invalidate_all();
    }
}
