//! The config that owns a JavaScript file (`.js`, `.jsx`, `.mjs`, `.cjs`), as TypeScript
//! decides it: `allowJs` defaults to `checkJs`.
//!
//! TypeScript (5.x and 7) reads `allowJs` as `allowJs ?? checkJs`, on the options after
//! `extends` merging, and a `jsconfig.json` as `allowJs ?? true`. A config with `checkJs: true`
//! and no `allowJs` therefore includes its JavaScript files, and checks them. `oxc_resolver`'s
//! discovery (`find_tsconfig`, 11.24) counts a JavaScript file only under an explicit
//! `allowJs: true`, so for such a config it found no config, or an ancestor's with `allowJs`,
//! and `Resolver::checks_js` answered `false` for files TypeScript checks.
//!
//! The choice: for a JavaScript file, [`owner`] walks the directories itself and asks, of each
//! `tsconfig.json` `oxc_resolver` loads (its parse, `extends` merging, `${configDir}` and
//! `references` kept as they are), whether the config includes the file with TypeScript's
//! effective `allowJs`; its include, exclude and `files` matching mirrors `oxc_resolver`'s,
//! which TypeScript files keep using. Making `oxc_resolver` see the effective value instead
//! (rewriting each config as `WorkspaceFs` reads it) cannot be exact: the default is decided on
//! the merged options, and a per-file rewrite either hides a base's explicit `allowJs` from a
//! child that sets only `checkJs`, or a child's `checkJs: false` from the base's `allowJs`.
//!
//! Where TypeScript and `oxc_resolver` differ besides the default, for JavaScript files only
//! (the files this module answers), TypeScript wins:
//! - under an effective `allowJs: false` a JavaScript file is in no program, even when `files`
//!   names it (tsc reports TS6504 and leaves it out);
//! - without an `exclude`, the `outDir` and `declarationDir` are excluded.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oxc_resolver::{ResolveError, ResolverGeneric, TsConfig};

use crate::resolver::WorkspaceFs;

/// `.js`, `.jsx`, `.mjs`, `.cjs`: the files `allowJs` admits.
pub(crate) fn is_js_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension, "js" | "jsx" | "mjs" | "cjs"))
}

/// `allowJs` as TypeScript reads it: `allowJs ?? checkJs` (`jsconfig.json`: `allowJs ?? true`).
pub(crate) fn allows_js(config: &TsConfig) -> bool {
    let options = &config.compiler_options;
    let jsconfig = config
        .path()
        .file_name()
        .is_some_and(|name| name == "jsconfig.json");
    options
        .allow_js
        .or(options.check_js.filter(|_| !jsconfig))
        .unwrap_or(jsconfig)
}

/// The nearest `tsconfig.json` that includes the JavaScript file `path` (directly, or through
/// a reference, which then answers), as `oxc_resolver`'s `find_tsconfig` walks, with
/// TypeScript's `allowJs` default.
/// `has_tsconfig` answers whether a directory holds a `tsconfig.json` (the caller memoizes it).
pub(crate) fn owner(
    oxc: &ResolverGeneric<WorkspaceFs>,
    path: &Path,
    has_tsconfig: impl Fn(&Path) -> bool,
) -> Result<Option<Arc<TsConfig>>, ResolveError> {
    if !path.is_absolute() || crate::in_node_modules(&path.to_string_lossy()) {
        return Ok(None);
    }
    let mut directory = path.parent();
    while let Some(current) = directory {
        if has_tsconfig(current) {
            match oxc.resolve_tsconfig(current.join("tsconfig.json")) {
                Ok(config) => {
                    if let Some(reference) = config
                        .references_resolved
                        .iter()
                        .find(|reference| includes(reference, path))
                    {
                        return Ok(Some(Arc::clone(reference)));
                    }
                    if !is_solution(&config) && includes(&config, path) {
                        return Ok(Some(config));
                    }
                }
                // An unreadable config is skipped, as `find_tsconfig` skips it.
                Err(ResolveError::TsconfigLoadFailed { source, .. })
                    if matches!(*source, ResolveError::IOError(_)) => {}
                Err(error) => return Err(error),
            }
        }
        directory = current.parent();
    }
    Ok(None)
}

/// `references` with explicitly empty `files` and `include`: owns no file itself.
pub(crate) fn is_solution(config: &TsConfig) -> bool {
    !config.references_resolved.is_empty()
        && matches!(config.files.as_deref(), Some([]))
        && matches!(config.include.as_deref(), Some([]))
}

/// Whether `config` includes the JavaScript file `path`: `files`, then `include` (default
/// `**/*`) less `exclude` (default: `outDir` and `declarationDir`), under its effective
/// `allowJs`.
pub(crate) fn includes(config: &TsConfig, path: &Path) -> bool {
    if !allows_js(config) {
        return false;
    }
    if config
        .files
        .as_ref()
        .is_some_and(|files| files.iter().any(|file| same_path(file, path)))
    {
        return true;
    }
    // The default `include` is `**/*`.
    let default = [config.directory().join("**/*")];
    let included = match &config.include {
        Some(patterns) => matches_any(patterns.iter().map(|p| p.as_path()), path, Usage::Include),
        None if config.files.is_none() => {
            matches_any(default.iter().map(PathBuf::as_path), path, Usage::Include)
        }
        None => false,
    };
    if !included {
        return false;
    }
    match &config.exclude {
        Some(patterns) => !matches_any(patterns.iter().map(|p| p.as_path()), path, Usage::Exclude),
        None => {
            let options = &config.compiler_options;
            ![&options.out_dir, &options.declaration_dir]
                .into_iter()
                .flatten()
                .any(|directory| matches_any([directory.as_path()], path, Usage::Exclude))
        }
    }
}

/// Which list a pattern is from: TypeScript's wildcards in `include` skip names starting with
/// `.` and the package directories (`node_modules`, `bower_components`, `jspm_packages`), and in
/// `exclude` match them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Usage {
    Include,
    Exclude,
}

/// TypeScript's `include`/`exclude` match (`getSubPatternFromSpec`): a pattern whose last
/// segment has no `.`, `*` or `?` is a directory (`/**/*` appended); `**` is any number of
/// directories, `*` and `?` match within a segment, and everything else (`[`, `{`) is literal.
/// Its extension gate on wildcard patterns admits JavaScript here, since the file is one and
/// the config allows it. Where it errs, an `include` matches less and an `exclude` more, so a
/// file is never taken as included when TypeScript leaves it out.
fn matches_any<'a>(
    patterns: impl IntoIterator<Item = &'a Path>,
    path: &Path,
    usage: Usage,
) -> bool {
    let path = fold(forward_slashes(path.to_string_lossy()));
    let path: Vec<&str> = path.split('/').collect();
    patterns.into_iter().any(|pattern| {
        let pattern = fold(forward_slashes(pattern.to_string_lossy()));
        let pattern = pattern.trim_end_matches('/');
        let mut segments: Vec<&str> = Vec::new();
        for segment in pattern.split('/') {
            match segment {
                "." => {}
                ".." if segments.len() > 1 => {
                    segments.pop();
                }
                other => segments.push(other),
            }
        }
        let last = segments.last().copied().unwrap_or("");
        if !last.contains(['.', '*', '?']) {
            segments.extend(["**", "*"]);
        }
        glob(&segments, &path, usage)
    })
}

/// Whether the path's segments match the pattern's ([`matches_any`]).
fn glob(pattern: &[&str], path: &[&str], usage: Usage) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => {
            for skip in 0..=path.len() {
                if skip > 0 && usage == Usage::Include && skipped_by_wildcard(path[skip - 1]) {
                    return false;
                }
                if glob(rest, &path[skip..], usage) {
                    return true;
                }
            }
            false
        }
        Some((segment, rest)) => {
            let Some((name, tail)) = path.split_first() else {
                return false;
            };
            if usage == Usage::Include
                && segment.contains(['*', '?'])
                && skipped_by_wildcard(name)
                && !segment.starts_with('.')
            {
                return false;
            }
            segment_matches(segment, name) && glob(rest, tail, usage)
        }
    }
}

/// A name an `include` wildcard does not match: hidden, or a package directory.
fn skipped_by_wildcard(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "bower_components" | "jspm_packages")
}

/// `*` and `?` within one segment, everything else literal.
fn segment_matches(pattern: &str, name: &str) -> bool {
    let mut pattern = pattern.chars();
    match pattern.next() {
        None => name.is_empty(),
        Some('*') => {
            let rest = pattern.as_str();
            name.char_indices()
                .map(|(at, _)| at)
                .chain([name.len()])
                .any(|at| segment_matches(rest, &name[at..]))
        }
        Some(wanted) => {
            let mut name = name.chars();
            name.next()
                .is_some_and(|found| wanted == '?' || found == wanted)
                && segment_matches(pattern.as_str(), name.as_str())
        }
    }
}

/// Whether the file system compares names without case, as TypeScript's
/// `useCaseSensitiveFileNames` is `false` on macOS and Windows: there an `include` of `Src`
/// holds `src/a.js`. Folding where the file system does tell case apart only adds inclusions,
/// which never makes a file known unchecked.
pub(crate) const CASE_INSENSITIVE: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// `text` as paths compare on this platform ([`CASE_INSENSITIVE`]): lower-cased there.
pub(crate) fn fold(text: Cow<'_, str>) -> Cow<'_, str> {
    if CASE_INSENSITIVE && text.chars().any(char::is_uppercase) {
        Cow::Owned(text.to_lowercase())
    } else {
        text
    }
}

/// `a == b`, as paths compare on this platform ([`fold`]).
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (CASE_INSENSITIVE && fold(a.to_string_lossy()) == fold(b.to_string_lossy()))
}

/// `path.starts_with(directory)`, as paths compare on this platform ([`fold`]).
pub(crate) fn path_starts_with(path: &Path, directory: &Path) -> bool {
    if path.starts_with(directory) {
        return true;
    }
    if !CASE_INSENSITIVE {
        return false;
    }
    let mut path = path.components();
    directory.components().all(|component| {
        path.next().is_some_and(|other| {
            fold(component.as_os_str().to_string_lossy())
                == fold(other.as_os_str().to_string_lossy())
        })
    })
}

fn forward_slashes(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.contains('\\') {
        Cow::Owned(text.replace('\\', "/"))
    } else {
        text
    }
}
