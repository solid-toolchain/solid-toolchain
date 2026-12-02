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
//! `jsconfig*.json` under the workspace roots, widened to the repository or package-manager
//! workspace that holds them ([`search_root`]: a monorepo package's sibling may include its
//! files), in hidden directories too (`.storybook/tsconfig.json`), skipping `node_modules`,
//! `.git` and what `.gitignore` ignores; those in the searched roots' ancestor directories; and
//! every project they reference. A program is one of them, less the bases: a config another one
//! `extends` and none references (`tsconfig.base.json`), which TypeScript builds only when named
//! on the command line. A `tsconfig.json` or `jsconfig.json` is never a base: `tsc -p <dir>` and
//! editors open it by default.
//!
//! Known unchecked is a proof, so it is answered only when no program can check the file: no
//! config checks JavaScript, every config read, and no base checks JavaScript (a base checks
//! the files its own `include` names when `tsc -p` is pointed at it). A config that fails to
//! load (a missing `extends`, a cycle, a package's `"tsconfig"` field) still makes a program
//! for TypeScript, so it leaves every file it could hold unknown. Left unknown too, by design: a
//! config with another name that a build passes to `tsc -p`, a config outside the searched
//! roots and their ancestors or in an ignored directory, and `noCheck` (not read).

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use oxc_resolver::{ExtendsField, ResolverGeneric, TsConfig};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::js_config;
use crate::resolver::WorkspaceFs;

/// What [`discover`] found.
pub(crate) struct Programs {
    /// The configs that check JavaScript: effective `checkJs` and `allowJs`, not a solution
    /// (which includes no file itself).
    pub checking: Vec<Arc<TsConfig>>,
    /// Per directory (or `files` entry) a checking program's files can lie in ([`bases`]),
    /// folded as paths compare ([`js_config::fold`]): the programs to ask, so a file asks only
    /// the programs whose bases are among its ancestors.
    index: FxHashMap<String, Vec<usize>>,
    /// Whether every checking program's files (its `include` patterns' fixed prefixes, its
    /// `files`, or its directory) lie under the roots: then a host holding the roots' files
    /// holds every file such a program can start from.
    pub held: bool,
    /// Whether "no program checks it" cannot be proven even with no checking program: a config
    /// failed to load, or a base (no program by default) checks JavaScript.
    pub uncertain: bool,
    /// Every config file the programs were read from, through relative `extends` (normalized,
    /// existing or not): an edit or creation of one may change them ([`Programs::reads`]).
    inputs: FxHashSet<String>,
}

/// Whether `name` is a config file name the programs are read from (`tsconfig*.json`,
/// `jsconfig*.json`).
pub fn is_config_name(name: &str) -> bool {
    (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json")
}

/// Where the configs of a workspace at `root` are searched: the nearest ancestor (or `root`)
/// that is a repository's root (`.git`), else the nearest that is a package manager's
/// workspace root (`pnpm-workspace.yaml`, `lerna.json`, a `package.json` with `workspaces`),
/// else `root`. A sibling package's config there may include or import the root's files (Vite's
/// `searchForWorkspaceRoot` widens the same way).
pub(crate) fn search_root(root: &Path) -> PathBuf {
    let mut workspace = None;
    for directory in root.ancestors() {
        if directory.join(".git").exists() {
            return directory.to_owned();
        }
        if workspace.is_none() && is_workspace_root(directory) {
            workspace = Some(directory.to_owned());
        }
    }
    workspace.unwrap_or_else(|| root.to_owned())
}

fn is_workspace_root(directory: &Path) -> bool {
    directory.join("pnpm-workspace.yaml").is_file()
        || directory.join("lerna.json").is_file()
        || std::fs::read_to_string(directory.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|manifest| manifest.get("workspaces").is_some())
}

/// The config files under `root` (see the module documentation), less those under `skip`.
pub(crate) fn walk_configs(root: &Path, skip: Option<&Path>, found: &mut Vec<PathBuf>) {
    walk_configs_in(std::slice::from_ref(&root.to_owned()), skip, found);
}

/// [`walk_configs`] under each of `roots`, in one walk.
fn walk_configs_in(roots: &[PathBuf], skip: Option<&Path>, found: &mut Vec<PathBuf>) {
    let Some((first, rest)) = roots.split_first() else {
        return;
    };
    let skip = skip.map(Path::to_owned);
    let mut builder = ignore::WalkBuilder::new(first);
    for root in rest {
        builder.add(root);
    }
    let walk = builder
        .require_git(false)
        .hidden(false)
        .filter_entry(move |entry| {
            entry.file_name() != "node_modules"
                && entry.file_name() != ".git"
                && skip.as_deref().is_none_or(|skip| entry.path() != skip)
        })
        .build();
    for entry in walk.flatten() {
        if entry.file_type().is_some_and(|kind| kind.is_file())
            && entry.file_name().to_str().is_some_and(is_config_name)
        {
            found.push(entry.into_path());
        }
    }
}

/// The programs of the workspace at `roots` (see the module documentation); `walked`, the
/// config files under them when the host walked them already, and `unwalked`, the directories
/// its walk did not enter (hidden ones). A config another one extends
/// (by a relative path) and no one references is a base (`tsconfig.base.json`), not a program,
/// unless it is a `tsconfig.json` or `jsconfig.json`.
pub(crate) fn discover(
    oxc: &ResolverGeneric<WorkspaceFs>,
    roots: &[PathBuf],
    walked: Option<&[PathBuf]>,
    unwalked: &[PathBuf],
) -> Programs {
    let mut paths: Vec<PathBuf> = walked.map(<[PathBuf]>::to_vec).unwrap_or_default();
    walk_configs_in(unwalked, None, &mut paths);
    let mut searched: Vec<PathBuf> = Vec::new();
    for root in roots {
        let search = search_root(root);
        if walked.is_none() {
            walk_configs(&search, None, &mut paths);
        } else if search != *root {
            // The host walked `root`: the rest of the searched root.
            walk_configs(&search, Some(root), &mut paths);
        }
        searched.push(search);
    }
    searched.sort();
    searched.dedup();
    for search in &searched {
        // The searched roots' ancestors: a monorepo's config above the checked directory.
        for directory in search.ancestors().skip(1) {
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
    let mut inputs: FxHashSet<String> = FxHashSet::default();
    let mut read: FxHashSet<PathBuf> = FxHashSet::default();
    let mut uncertain = false;
    // Read on every core: a monorepo holds hundreds.
    let loaded = crate::parallel_map(&paths, |path| oxc.resolve_tsconfig(path));
    let mut queue: Vec<Arc<TsConfig>> = Vec::new();
    for (path, loaded) in paths.iter().zip(loaded) {
        match loaded {
            Ok(config) => queue.push(config),
            // Gone since the walk: no config.
            Err(_) if !path.is_file() => {}
            // TypeScript still builds a program from it (reporting the error), so what it
            // holds is not known; its extended files are what fixing it edits.
            Err(_) => {
                uncertain = true;
                extends_chain(path, &mut inputs, &mut read);
            }
        }
    }
    while let Some(config) = queue.pop() {
        if !seen.insert(config.path().to_owned()) {
            continue;
        }
        queue.extend(config.references_resolved.iter().cloned());
        configs.push(config);
    }
    configs.sort_by(|a, b| a.path().cmp(b.path()));
    let normalized = |path: &Path| solid_project::normalize_path(&path.to_string_lossy());
    let mut extended: FxHashSet<String> = FxHashSet::default();
    for config in &configs {
        inputs.insert(normalized(config.path()));
        let specifiers: Vec<&str> = match &config.extends {
            Some(ExtendsField::Single(specifier)) => vec![specifier.as_str()],
            Some(ExtendsField::Multiple(specifiers)) => {
                specifiers.iter().map(String::as_str).collect()
            }
            None => Vec::new(),
        };
        for specifier in specifiers {
            if !(specifier.starts_with('.') || specifier.starts_with('/')) {
                // A package's config, under `node_modules`.
                continue;
            }
            let path = extended_path(config.directory(), specifier);
            extends_chain(&path, &mut inputs, &mut read);
            extended.insert(normalized(&path));
        }
    }
    let referenced: FxHashSet<String> = configs
        .iter()
        .flat_map(|config| config.references_resolved.iter())
        .map(|reference| normalized(reference.path()))
        .collect();
    let mut checking: Vec<Arc<TsConfig>> = Vec::new();
    for config in configs {
        let checks = config.compiler_options.check_js == Some(true)
            && js_config::allows_js(&config)
            && !js_config::is_solution(&config);
        if !checks {
            continue;
        }
        let path = normalized(config.path());
        let default_name = config
            .path()
            .file_name()
            .is_some_and(|name| name == "tsconfig.json" || name == "jsconfig.json");
        if !extended.contains(&path) || referenced.contains(&path) || default_name {
            checking.push(config);
        } else {
            // A base that checks JavaScript: `tsc -p` on it checks what it includes.
            uncertain = true;
        }
    }
    let bases: Vec<Vec<PathBuf>> = checking.iter().map(|config| bases(config)).collect();
    let held = bases
        .iter()
        .all(|bases| bases.iter().all(|base| under(base, roots)));
    let mut index: FxHashMap<String, Vec<usize>> = FxHashMap::default();
    for (program, bases) in bases.iter().enumerate() {
        for base in bases {
            let programs = index.entry(key(base)).or_default();
            if programs.last() != Some(&program) {
                programs.push(program);
            }
        }
    }
    Programs {
        checking,
        index,
        held,
        uncertain,
        inputs,
    }
}

impl Programs {
    /// Whether a checking program includes `path` itself (a root of it): the programs whose
    /// files can lie there (a [`bases`] entry among `path` and its ancestors) asked, each by
    /// its `include`/`exclude` globs. One map lookup per ancestor, whatever the programs.
    pub(crate) fn includes(&self, path: &Path) -> bool {
        if self.checking.is_empty() {
            return false;
        }
        let mut asked: Vec<usize> = Vec::new();
        for ancestor in path.ancestors() {
            let Some(programs) = self.index.get(&key(ancestor)) else {
                continue;
            };
            for &program in programs {
                if asked.contains(&program) {
                    continue;
                }
                asked.push(program);
                if js_config::includes(&self.checking[program], path) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether the programs were read from the file at `path` (normalized): a config, or a
    /// file one `extends`, existing or not.
    pub(crate) fn reads(&self, path: &str) -> bool {
        self.inputs.contains(path)
    }
}

/// The index key of a path: lexically normalized, folded as paths compare.
fn key(path: &Path) -> String {
    js_config::fold(lexical(path).to_string_lossy())
        .trim_end_matches(['/', '\\'])
        .to_owned()
}

/// `path` with its `.` and `..` segments resolved lexically (an `include` of `../shared`).
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The file an `extends` specifier relative to `directory` names: as written when it ends in
/// `.json` or exists, else with `.json` added.
fn extended_path(directory: &Path, specifier: &str) -> PathBuf {
    let path = lexical(&directory.join(specifier));
    if path
        .extension()
        .is_some_and(|extension| extension == "json")
        || path.is_file()
    {
        path
    } else {
        path.with_added_extension("json")
    }
}

/// `config` and the files it extends by relative paths, transitively, into `inputs`
/// (normalized; a file that does not exist too: creating it changes the programs).
fn extends_chain(config: &Path, inputs: &mut FxHashSet<String>, read: &mut FxHashSet<PathBuf>) {
    if !read.insert(config.to_owned()) {
        return;
    }
    inputs.insert(solid_project::normalize_path(&config.to_string_lossy()));
    let Ok(mut text) = std::fs::read_to_string(config) else {
        return;
    };
    if json_strip_comments::strip(&mut text).is_err() {
        return;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let specifiers: Vec<String> = match value.get("extends") {
        Some(serde_json::Value::String(one)) => vec![one.clone()],
        Some(serde_json::Value::Array(many)) => many
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let directory = config.parent().unwrap_or(Path::new("/"));
    for specifier in specifiers {
        if specifier.starts_with('.') || specifier.starts_with('/') {
            extends_chain(&extended_path(directory, &specifier), inputs, read);
        }
    }
}

/// The directories (or files) a config's files can lie in: each `include` pattern up to its
/// first wildcard segment, each `files` entry, or the config's directory when it has neither.
fn bases(config: &TsConfig) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = config
        .files
        .iter()
        .flatten()
        .map(|file| lexical(file))
        .collect();
    match &config.include {
        Some(patterns) => bases.extend(
            patterns
                .iter()
                .map(|pattern| lexical(&fixed_prefix(pattern))),
        ),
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
    roots
        .iter()
        .any(|root| js_config::path_starts_with(path, root))
}
