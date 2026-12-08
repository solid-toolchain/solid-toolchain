//! The delta gate's `project` pass (#337): `solid-check` (the command line's own code,
//! `solid_check_cli::main_with`, without the type layer) over small installed fixture projects,
//! so the facts a project host alone attests (a Vite config read whole: M4's attested defaults,
//! `hydratable`, M13's options, a workspace's apps) move rows of their own.
//!
//! The projects are `crates/solid_diff/projects/` (`fixtures.json` lists them; each receives a
//! copy of `_shared/` where it says). Each one is checked as a project of its own, outside any
//! repository: copied to a fresh directory (`SOLID_DIFF_PROJECTS_DIR`, default the system's
//! temporary directory), given a repository root of its own (a `.git` directory: the Vite
//! reader reads a config only inside one repository), and installed: every dependency of every
//! `package.json` in it is linked into that package's `node_modules`, a version from the
//! repository's pnpm store (`node_modules/.pnpm` of `pnpm install --frozen-lockfile` at the
//! repository's root, or `SOLID_DIFF_PROJECTS_STORE`), a `workspace:` one to the package of
//! that name in the project, as pnpm lays them out. A version the store lacks fails the test:
//! the reader reads the installed plugin's own `package.json`, so a missing install would
//! leave every pass vacuous.
//!
//! - **Golden.** `projects.golden`: one line per diagnostic, `<project>/<path>:<line>:<column>
//!   <rule> m:<message hash> f:<fixes hash>` (`f:-` without a fix), and one line per project
//!   counting the files the rules left unchecked for an unattested `staticMarker`/`builtIns`
//!   (`<project> (unchecked-files) <n>`). `SOLID_DIFF_UPDATE_PROJECTS=1` rewrites it.
//! - **Report.** `SOLID_DIFF_PROJECTS_REPORT=<file>` writes the delta gate's report
//!   (`checks.rs`'s format, keyed `projects/<project>/<path>`; the unchecked count as a
//!   `(unchecked-files)` pseudo-rule at `projects/<project>:1:1`, a run that fails as
//!   `(unchecked)`).
//!
//! Ignored by default (it needs the repository's pnpm install, which the required CI's Rust
//! shards do not run): `cargo nextest run -p solid_diff --test projects --run-ignored all`.
//! The delta gate (`scripts/delta-gate.sh`, set `projects`) runs it on both sides.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const CHILD: &str = "SOLID_DIFF_PROJECTS_CHILD";
const PROJECTS_REPORT: &str = "SOLID_DIFF_PROJECTS_REPORT";

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn delta_gate_uses_the_projects_report_variable() {
    let gate = std::fs::read_to_string(manifest_dir().join("scripts/delta-gate.sh"))
        .expect("read delta-gate.sh");
    assert!(
        gate.contains(&format!("export {PROJECTS_REPORT}=")),
        "delta-gate.sh must export {PROJECTS_REPORT}"
    );
}

/// The fixture projects' sources: `SOLID_DIFF_PROJECTS` (the delta gate passes the head's to
/// both sides), else this checkout's.
fn fixtures() -> PathBuf {
    std::env::var_os("SOLID_DIFF_PROJECTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir().join("projects"))
}

/// The pnpm store the projects' packages are linked from.
fn store() -> PathBuf {
    let store = std::env::var_os("SOLID_DIFF_PROJECTS_STORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir().join("../../node_modules/.pnpm"));
    assert!(
        store.is_dir(),
        "no pnpm store at {} (`pnpm install --frozen-lockfile` at the repository's root, or SOLID_DIFF_PROJECTS_STORE)",
        store.display()
    );
    std::fs::canonicalize(store).unwrap()
}

/// The installed package `name` at exactly `version` in `store`.
fn package(store: &Path, name: &str, version: &str) -> PathBuf {
    let prefix = format!("{}@{version}", name.replace('/', "+"));
    let mut entries: Vec<PathBuf> = std::fs::read_dir(store)
        .unwrap()
        .flatten()
        .filter(|entry| {
            let entry = entry.file_name();
            let entry = entry.to_string_lossy();
            entry
                .strip_prefix(&prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        })
        .map(|entry| entry.path().join("node_modules").join(name))
        .filter(|path| path.join("package.json").is_file())
        .collect();
    entries.sort();
    let found = entries.into_iter().next().unwrap_or_else(|| {
        panic!(
            "{name}@{version} is not installed in {} (a fixture's dependency must be one the repository's lockfile installs)",
            store.display()
        )
    });
    std::fs::canonicalize(found).unwrap()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "node_modules" {
                copy_tree(&path, &target);
            }
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// Every `package.json` under `root` (`node_modules` left out), sorted.
fn manifests(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != "node_modules" && entry.file_name() != ".git" {
                    walk(&path, out);
                }
            } else if entry.file_name() == "package.json" {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out.sort();
    out
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Links every dependency of every package of the project at `root` into its `node_modules`.
fn install(root: &Path, store: &Path) {
    let manifests = manifests(root);
    let packages: Vec<(String, PathBuf)> = manifests
        .iter()
        .filter_map(|manifest| {
            let name = read_json(manifest).get("name")?.as_str()?.to_owned();
            Some((name, manifest.parent().unwrap().to_owned()))
        })
        .collect();
    for manifest in &manifests {
        let json = read_json(manifest);
        let directory = manifest.parent().unwrap();
        for field in ["dependencies", "devDependencies"] {
            let Some(dependencies) = json.get(field).and_then(Value::as_object) else {
                continue;
            };
            for (name, spec) in dependencies {
                let spec = spec.as_str().expect("a version string");
                let target = if spec.starts_with("workspace:") {
                    packages
                        .iter()
                        .find(|(package, _)| package == name)
                        .unwrap_or_else(|| {
                            panic!("no workspace package {name} in {}", root.display())
                        })
                        .1
                        .clone()
                } else {
                    package(store, name, spec)
                };
                let link = directory.join("node_modules").join(name);
                std::fs::create_dir_all(link.parent().unwrap()).unwrap();
                if link.symlink_metadata().is_err() {
                    symlink(&target, &link);
                }
            }
        }
    }
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn symlink(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_dir(target, link).unwrap();
}

/// The project `name`, materialized under `out`: its sources, `_shared/` where it says, a
/// repository root, its install.
fn materialize(name: &str, spec: &Value, out: &Path, store: &Path) -> PathBuf {
    let fixtures = fixtures();
    let root = out.join(name);
    let _ = std::fs::remove_dir_all(&root);
    copy_tree(&fixtures.join(name), &root);
    for shared in spec
        .get("shared")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        copy_tree(
            &fixtures.join("_shared"),
            &root.join(shared.as_str().unwrap()),
        );
    }
    std::fs::create_dir_all(root.join(".git")).unwrap();
    install(&root, store);
    std::fs::canonicalize(root).unwrap()
}

/// `solid-check <root> --format json --no-cache`, in a child process (this test binary again,
/// [`solid_check_child`]): its JSON, or its error output.
fn solid_check(root: &Path) -> Result<Value, String> {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "solid_check_child",
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            "-q",
        ])
        .env(CHILD, root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    stdout
        .lines()
        .find(|line| line.starts_with("{\"") || line.starts_with('{'))
        .and_then(|line| serde_json::from_str(line).ok())
        .filter(|_| output.status.success())
        .ok_or_else(|| {
            format!("{}{stderr}", stdout.trim())
                .trim()
                .replace('\n', "\\n")
        })
}

/// The child: runs the command line on `SOLID_DIFF_PROJECTS_CHILD` and exits (`2` when it
/// could not run), before the test harness prints anything after it.
#[test]
#[ignore = "the child process of projects_over_fixtures"]
fn solid_check_child() {
    let Some(root) = std::env::var_os(CHILD) else {
        return;
    };
    let code = solid_check_cli::main_with([
        root.to_string_lossy().into_owned(),
        "--format".to_owned(),
        "json".to_owned(),
        "--no-cache".to_owned(),
    ]);
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    std::process::exit(if code == std::process::ExitCode::from(2) {
        2
    } else {
        0
    });
}

/// A byte offset's 1-based line and column (bytes), as checks.rs's report counts them.
fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1;
    (line, column)
}

/// FNV-1a, 32 bits: the golden's hashes.
fn hash(text: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

#[test]
#[ignore = "needs the repository's pnpm install; run with --run-ignored all (the delta gate does)"]
fn projects_over_fixtures() {
    let store = store();
    let list = read_json(&fixtures().join("fixtures.json"));
    let out = std::env::var_os("SOLID_DIFF_PROJECTS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("solid-diff-projects-{}", std::process::id()))
        });
    std::fs::create_dir_all(&out).unwrap();
    let out = std::fs::canonicalize(out).unwrap();
    // The projects stand alone: no repository nor workspace above them.
    assert!(
        !out.ancestors()
            .any(|directory| directory.join(".git").exists()
                || directory.join("pnpm-workspace.yaml").exists()),
        "{} lies in a repository or a workspace: the projects would not stand alone (SOLID_DIFF_PROJECTS_DIR)",
        out.display()
    );
    let mut golden = String::new();
    let mut report = String::new();
    for (name, spec) in list.as_object().unwrap() {
        if name.starts_with('/') {
            continue;
        }
        let root = materialize(name, spec, &out, &store);
        let key = format!("projects/{name}");
        let json = match solid_check(&root) {
            Ok(json) => json,
            Err(error) => {
                let _ = writeln!(golden, "{name} (unchecked) {}", hash(&error));
                let _ = writeln!(
                    report,
                    "{key}:1:1 (unchecked)\n  solid-check failed: {error}\n  > \n  span 1:1-1:1"
                );
                continue;
            }
        };
        let unchecked = json["unchecked"].as_u64().unwrap_or(0);
        let checked = json["checked"].as_u64().unwrap_or(0);
        let _ = writeln!(golden, "{name} (unchecked-files) {unchecked} of {checked}");
        let _ = writeln!(
            report,
            "{key}:1:1 (unchecked-files)\n  {unchecked} of {checked} files left unchecked (an unattested staticMarker or builtIns)\n  > \n  span 1:1-1:1"
        );
        for file in json["files"].as_array().unwrap() {
            let path = file["path"].as_str().unwrap();
            let source = std::fs::read_to_string(root.join(path)).unwrap_or_default();
            for diagnostic in file["diagnostics"].as_array().unwrap() {
                let rule = diagnostic["rule"].as_str().unwrap();
                let message = diagnostic["message"].as_str().unwrap().replace('\n', "\\n");
                let start = diagnostic["start"].as_u64().unwrap() as usize;
                let end = diagnostic["end"].as_u64().unwrap() as usize;
                let (line, column) = line_column(&source, start);
                let (end_line, end_column) = line_column(&source, end);
                let snippet = source
                    .get(start..end.max(start))
                    .and_then(|text| text.lines().next())
                    .unwrap_or("");
                let _ = writeln!(
                    report,
                    "{key}/{path}:{line}:{column} {rule}\n  {message}\n  > {snippet}\n  span {line}:{column}-{end_line}:{end_column}"
                );
                let mut fixes = String::new();
                for suggestion in diagnostic["suggestions"].as_array().unwrap() {
                    let message = suggestion["message"].as_str().unwrap().replace('\n', "\\n");
                    let _ = writeln!(report, "  fix {message}");
                    let _ = writeln!(fixes, "{message}");
                    for edit in suggestion["edits"].as_array().unwrap() {
                        let (line, column) =
                            line_column(&source, edit["start"].as_u64().unwrap() as usize);
                        let (end_line, end_column) =
                            line_column(&source, edit["end"].as_u64().unwrap() as usize);
                        let replacement = edit["replacement"].as_str().unwrap();
                        let _ = writeln!(
                            report,
                            "    edit {line}:{column}-{end_line}:{end_column} {replacement:?}"
                        );
                        let _ = writeln!(
                            fixes,
                            "{line}:{column}-{end_line}:{end_column} {replacement:?}"
                        );
                    }
                }
                let fixes = if fixes.is_empty() {
                    "-".to_owned()
                } else {
                    hash(&fixes)
                };
                let _ = writeln!(
                    golden,
                    "{name}/{path}:{line}:{column} {rule} m:{} f:{fixes}",
                    hash(&message)
                );
            }
        }
    }
    if std::env::var_os("SOLID_DIFF_PROJECTS_DIR").is_none() {
        let _ = std::fs::remove_dir_all(&out);
    }
    let report_path = std::env::var_os(PROJECTS_REPORT);
    if let Some(path) = &report_path {
        std::fs::write(path, &report).expect("write the project report");
    }
    let path = manifest_dir().join("projects.golden");
    if std::env::var_os("SOLID_DIFF_UPDATE_PROJECTS").is_some() {
        std::fs::write(&path, &golden).expect("write projects.golden");
        return;
    }
    // The delta gate runs the head's fixtures on both sides: only its report counts there.
    if report_path.is_some() {
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == golden,
        "the project pass's diagnostics moved (review them; SOLID_DIFF_UPDATE_PROJECTS=1 rewrites projects.golden):\n--- expected\n{expected}\n+++ actual\n{golden}"
    );
}
