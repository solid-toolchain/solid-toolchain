//! The project's TypeScript configuration as the lint rules read it: whether TypeScript checks a
//! JavaScript file (`checkJs`), from the `tsconfig.json` (or `jsconfig.json`) that includes it,
//! through its `extends` (`solid_resolve::NodeResolver`, as `solid-check` and the language
//! server read it). The Vite plugin passes the answer as `transform`'s `checkJs`, and the dev
//! project's cross-module rules read it from here.

use std::sync::LazyLock;

use napi_derive::napi;
use solid_project::Resolver;
use solid_resolve::NodeResolver;

/// One reader for the process: the configs it parsed are kept until [`invalidate_configs`].
static CONFIGS: LazyLock<NodeResolver> = LazyLock::new(NodeResolver::default);

/// Whether TypeScript checks the JavaScript file at `path` (`.js`, `.jsx`, `.mjs`, `.cjs`) with
/// no pragma: the `checkJs` of the config that includes it. `false` for any other file and in
/// `node_modules`.
pub(crate) fn checks_js_at(path: &str) -> bool {
    let path = solid_project::normalize_path(path);
    solid_project::is_javascript(&path) && CONFIGS.checks_js(&path)
}

/// Whether TypeScript checks the JavaScript file at `path` with no pragma: the `checkJs` of the
/// `tsconfig.json` (or `jsconfig.json`) that includes it, through its `extends` (`allowJs`
/// defaulting to `checkJs`, as TypeScript reads it). `false` for a file that is not JavaScript.
#[napi(js_name = "checksJs")]
pub fn checks_js(path: String) -> bool {
    checks_js_at(&path)
}

/// Files changed on disk: when one is JSON (a config, or a file one `extends`), every config
/// is read again on the next [`checks_js`].
#[napi(js_name = "invalidateConfigs")]
pub fn invalidate_configs(paths: Vec<String>) {
    if paths.iter().any(|path| path.ends_with(".json")) {
        CONFIGS.invalidate_all();
    }
}
