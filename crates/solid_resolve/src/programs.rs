//! The TypeScript programs of a workspace that check JavaScript, for the coverage fact
//! (`solid_project::JsPrograms`, ARCHITECTURE.md D12): which configs exist, which of them check
//! JavaScript files, and whether their files all lie in the workspace the host holds.
//!
//! TypeScript checks a JavaScript file with no pragma when a program holding it has an
//! effective `checkJs` (and so `allowJs`, which defaults to it: [`crate::js_config`]). A program
//! holds the files its config includes and every file their imports reach. The nearest config
//! (`Resolver::checks_js` before this) answers only the first half, and only for the config an
//! ancestor search finds: a sibling directory's `tsconfig.app.json`, a referenced project, or a
//! checked file importing the JavaScript file are invisible to it, so it can say "checked" but
//! never "unchecked".
//!
//! [`discover`] reads every config the host can know of: each `tsconfig*.json` and
//! `jsconfig*.json` under the workspace roots (a walk that respects `.gitignore` and skips
//! `node_modules`, as the tools' own file walk does), those in the roots' ancestor directories,
//! and every project they reference. A program is one of them, less the bases: a config another
//! one `extends` and none references (`tsconfig.base.json`), which TypeScript builds only when
//! named on the command line. What is
//! left unknown, by design: a config with another name that a build passes to `tsc -p`, a
//! config outside the workspace and its ancestors, and `noCheck` (not read).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oxc_resolver::{ExtendsField, ResolverGeneric, TsConfig};
use rustc_hash::FxHashSet;

use crate::js_config;
use crate::resolver::WorkspaceFs;

/// What [`discover`] found.
pub(crate) struct Programs {
    /// The configs that check JavaScript: effective `checkJs` and `allowJs`, not a solution
    /// (which includes no file itself).
    pub checking: Vec<Arc<TsConfig>>,
    /// Per checking program: where its files can lie ([`bases`]).
    pub bases: Vec<Vec<PathBuf>>,
    /// Whether every checking program's files (its `include` patterns' fixed prefixes, its
    /// `files`, or its directory) lie under the roots: then a host holding the roots' files
    /// holds every file such a program can start from.
    pub held: bool,
}

/// Whether `name` is a config file name the programs are read from (`tsconfig*.json`,
/// `jsconfig*.json`).
pub fn is_config_name(name: &str) -> bool {
    (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json")
}

/// The programs of the workspace at `roots` (see the module documentation); `walked`, the
/// config files under them when the host walked them already. A config another one extends
/// (by a relative path) and no one references is a base (`tsconfig.base.json`), not a program.
pub(crate) fn discover(
    oxc: &ResolverGeneric<WorkspaceFs>,
    roots: &[PathBuf],
    walked: Option<&[PathBuf]>,
) -> Programs {
    let mut paths: Vec<PathBuf> = walked.map(<[PathBuf]>::to_vec).unwrap_or_default();
    for root in roots {
        if walked.is_none() {
            let walk = ignore::WalkBuilder::new(root)
                .require_git(false)
                .filter_entry(|entry| entry.file_name() != "node_modules")
                .build();
            for entry in walk.flatten() {
                if entry.file_type().is_some_and(|kind| kind.is_file())
                    && entry.file_name().to_str().is_some_and(is_config_name)
                {
                    paths.push(entry.into_path());
                }
            }
        }
        // The roots' ancestors: a monorepo's config above the checked directory.
        for directory in root.ancestors().skip(1) {
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_name().to_str().is_some_and(is_config_name)
                    && entry.file_type().is_ok_and(|kind| kind.is_file())
                {
                    paths.push(entry.path());
                }
            }
        }
    }
    paths.sort();
    paths.dedup();
    let mut seen: FxHashSet<PathBuf> = FxHashSet::default();
    let mut configs: Vec<Arc<TsConfig>> = Vec::new();
    // Read on every core: a monorepo holds hundreds.
    let mut queue: Vec<Arc<TsConfig>> =
        crate::parallel_map(&paths, |path| oxc.resolve_tsconfig(path).ok())
            .into_iter()
            .flatten()
            .collect();
    while let Some(config) = queue.pop() {
        if !seen.insert(config.path().to_owned()) {
            continue;
        }
        queue.extend(config.references_resolved.iter().cloned());
        configs.push(config);
    }
    configs.sort_by(|a, b| a.path().cmp(b.path()));
    let normalized = |path: &Path| solid_project::normalize_path(&path.to_string_lossy());
    let extended: FxHashSet<String> = configs
        .iter()
        .flat_map(|config| {
            let specifiers: Vec<&str> = match &config.extends {
                Some(ExtendsField::Single(specifier)) => vec![specifier.as_str()],
                Some(ExtendsField::Multiple(specifiers)) => {
                    specifiers.iter().map(String::as_str).collect()
                }
                None => Vec::new(),
            };
            specifiers
                .into_iter()
                .filter(|specifier| specifier.starts_with('.'))
                .map(|specifier| {
                    let path = config.directory().join(specifier);
                    let path = if path
                        .extension()
                        .is_some_and(|extension| extension == "json")
                    {
                        path
                    } else {
                        path.with_added_extension("json")
                    };
                    normalized(&path)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let referenced: FxHashSet<String> = configs
        .iter()
        .flat_map(|config| config.references_resolved.iter())
        .map(|reference| normalized(reference.path()))
        .collect();
    let checking: Vec<Arc<TsConfig>> = configs
        .into_iter()
        .filter(|config| {
            let path = normalized(config.path());
            (!extended.contains(&path) || referenced.contains(&path))
                && config.compiler_options.check_js == Some(true)
                && js_config::allows_js(config)
                && !js_config::is_solution(config)
        })
        .collect();
    let bases: Vec<Vec<PathBuf>> = checking.iter().map(|config| bases(config)).collect();
    let held = bases
        .iter()
        .all(|bases| bases.iter().all(|base| under(base, roots)));
    Programs {
        checking,
        bases,
        held,
    }
}

impl Programs {
    /// Whether a checking program includes `path` itself (a root of it): the configs whose
    /// files can lie there (their [`bases`]) asked, each by its `include`/`exclude` globs.
    pub(crate) fn includes(&self, path: &Path) -> bool {
        self.checking
            .iter()
            .zip(&self.bases)
            .any(|(config, bases)| {
                bases.iter().any(|base| path.starts_with(base)) && js_config::includes(config, path)
            })
    }
}

/// The directories (or files) a config's files can lie in: each `include` pattern up to its
/// first wildcard segment, each `files` entry, or the config's directory when it has neither.
fn bases(config: &TsConfig) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = config.files.iter().flatten().cloned().collect();
    match &config.include {
        Some(patterns) => bases.extend(patterns.iter().map(|pattern| fixed_prefix(pattern))),
        None if config.files.is_none() => bases.push(config.directory().to_owned()),
        None => {}
    }
    bases
}

/// `pattern` up to (not including) its first segment with a wildcard.
fn fixed_prefix(pattern: &Path) -> PathBuf {
    let mut prefix = PathBuf::new();
    for component in pattern.components() {
        if component
            .as_os_str()
            .to_str()
            .is_some_and(|segment| segment.contains(['*', '?', '[', '{']))
        {
            break;
        }
        prefix.push(component);
    }
    prefix
}

fn under(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}
