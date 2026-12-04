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
        // A live host's configs outside what it observes, edited: decided again (compared at
        // most once per refresh window: a question costs no file-system call within it).
        CONFIGS.refresh_programs();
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
/// `Some(false)` when no JSON file of the workspace's repository sets `checkJs` and the
/// search was complete, `None` otherwise (a checking program's import may reach it, or the
/// workspace is not known).
pub(crate) fn checks_js_at(path: &str) -> Option<bool> {
    match js_programs_at(path) {
        JsPrograms::Checked => Some(true),
        JsPrograms::Unchecked => Some(false),
        JsPrograms::Imported | JsPrograms::Unknown | JsPrograms::Pending => None,
    }
}

/// Whether TypeScript checks the JavaScript file at `path` with no pragma: `true` when a
/// program with `checkJs` includes it (`allowJs` defaulting to `checkJs`, as TypeScript reads
/// it), `false` when no JSON file of the workspace's repository ([`set_config_roots`]) sets
/// `checkJs` and the search was complete, and `null` when it cannot be told (a checking program's imports may reach the file, no
/// workspace was given, or it is not a JavaScript file). `transform`'s `checkJs` takes it.
#[napi(js_name = "checksJs")]
pub fn checks_js(path: String) -> Option<bool> {
    checks_js_at(&path)
}

/// The directories whose configs are the workspace's TypeScript programs, for [`checks_js`]: a
/// Vite workspace root. `observed`: for a live host (a dev server), the directories whose file
/// events it passes to [`invalidate_configs`]; JavaScript is then known unchecked only when the
/// configs' search lies under them, and what was read outside them is checked for edits at
/// most once per refresh window (`solid_resolve::REFRESH_WINDOW`), off the asking thread while
/// questions keep coming. A watching build passes `[]`: it hears no config's edit. Read again
/// on the next question.
#[napi(js_name = "setConfigRoots")]
pub fn set_config_roots(roots: Vec<String>, observed: Option<Vec<String>>) {
    let paths = |dirs: Vec<String>| dirs.into_iter().map(std::path::PathBuf::from).collect();
    CONFIGS.set_observed_workspace(paths(roots), observed.map(paths));
}

/// [`set_config_roots`] for a harness that attests each root's repository stands alone: no
/// config above it includes its files (`solid_resolve::NodeResolver::set_standalone_workspace`).
/// Its answers are then those of the same repository checked out anywhere, a worktree nested in
/// another checkout included. Not for a host: `tsc` stops at no repository's root.
#[doc(hidden)]
pub fn set_standalone_config_roots(roots: Vec<String>) {
    CONFIGS.set_standalone_workspace(roots.into_iter().map(std::path::PathBuf::from).collect());
}

/// Reads the workspace's configs ([`set_config_roots`]) on a thread of their own, for a host
/// that knows it will ask (a dev server or build with lint rules, at its start): the first
/// [`checks_js`] then waits only for what is left of the read, not for all of it. The answers
/// are the same: a read under way when a config's event arrives, or the roots change, is
/// dropped ([`invalidate_configs`]). Nothing when no workspace was given.
#[napi(js_name = "prefetchConfigs")]
pub fn prefetch_configs() {
    std::thread::spawn(|| CONFIGS.prefetch_programs());
}

/// Files or directories changed on disk: when one can change what the configs say (a config,
/// a file one extends, a JSON file that now names an option, a workspace marker, a cache tag,
/// a directory moved in or out: `Resolver::reads_config`), the configs are read again on the
/// next [`checks_js`]; whether they will be. A JSON write that says nothing (a build's output)
/// changes nothing.
#[napi(js_name = "invalidateConfigs")]
pub fn invalidate_configs(paths: Vec<String>) -> bool {
    let paths: Vec<String> = paths
        .iter()
        .map(|path| solid_project::normalize_path(path))
        .collect();
    // Each looked at first, as a watching host does (a directory moved in or out).
    let heard = paths
        .iter()
        .fold(false, |heard, path| CONFIGS.reads_config(path) | heard);
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    CONFIGS.invalidate_changed(&paths) || heard
}
