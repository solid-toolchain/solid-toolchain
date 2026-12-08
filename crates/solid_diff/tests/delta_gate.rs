//! `scripts/delta-gate.sh`'s handling of each side's reporter (`tests/checks.rs`), end to end on
//! a fixture repository: its commits hold the gate's scripts and a `checks.rs` that names itself
//! and the report variables it reads, and a stub `cargo` first on the `PATH` writes the reports
//! the variables ask for (one diagnostic, whose message names the reporter that ran) and logs
//! what each side ran. No side is built: what is measured is which reporter each side runs and
//! which passes the gate asks of it.
//!
//! - A side whose checks.rs writes the client-host report but predates the hydration passes
//!   keeps its own checks.rs, and the run leaves the hydration passes out with a warning: the
//!   output is byte for byte `--no-hydration`'s (#370).
//! - A side whose checks.rs predates the client-host report runs this checkout's, with the
//!   hydration passes.
//! - A side that writes no hydration report fails the run with a message naming
//!   `--no-hydration`, which measures it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts");

/// The stub: the reporter's name is `checks.rs`'s `// reporter: <name>` line; a reporter with
/// `BROKEN` writes no hydration report.
const CARGO: &str = r#"#!/usr/bin/env bash
set -euo pipefail
checks=crates/solid_diff/tests/checks.rs
who=$(sed -n 's,^// reporter: ,,p' "$checks")
echo "$who ${SOLID_DIFF_CHECKS_HYDRATABLE_REPORT:+hydration}" >> "$STUB_CARGO_LOG"
entry() { printf 'fixtures/a.tsx:1:1 solid/rule\n  reported by the %s reporter\n  > x\n  span 1:1-1:2\n' "$who"; }
entry > "$SOLID_DIFF_CHECKS_REPORT"
if [ -n "${SOLID_DIFF_CHECKS_CLIENT_REPORT:-}" ]; then entry > "$SOLID_DIFF_CHECKS_CLIENT_REPORT"; fi
if [ -n "${SOLID_DIFF_CHECKS_HYDRATABLE_REPORT:-}" ]; then
  if grep -q BROKEN "$checks"; then echo "the hydration passes panicked" >&2; exit 101; fi
  entry > "$SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT"
  entry > "$SOLID_DIFF_CHECKS_HYDRATABLE_REPORT"
fi
"#;

/// A reporter of each format: `client` and `hydration` say which report variables it reads.
fn reporter(name: &str, client: bool, hydration: bool) -> String {
    let mut text = format!("// reporter: {name}\n");
    if client {
        text.push_str("// SOLID_DIFF_CHECKS_CLIENT_REPORT\n");
    }
    if hydration {
        text.push_str(
            "// SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT SOLID_DIFF_CHECKS_HYDRATABLE_REPORT\n",
        );
    }
    text
}

struct Fixture {
    dir: PathBuf,
    repo: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let cargo = bin.join("cargo");
        std::fs::write(&cargo, CARGO).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let scripts = repo.join("crates/solid_diff/scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        for script in ["delta-gate.sh", "delta-gate.mjs"] {
            std::fs::copy(Path::new(SCRIPTS).join(script), scripts.join(script)).unwrap();
        }
        let write = |path: &str, text: &str| {
            let path = repo.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "crates/solid_check/tests/rule.rs",
            "const SOURCE: &str = \"<div class={props.a} />\";\n",
        );
        write(
            "crates/solid_fuzz/fixes/fix.tsx",
            "export const A = () => <div />;\n",
        );
        let fixture = Fixture { dir, repo, bin };
        fixture.git(&["init", "--quiet", "--initial-branch", "main"]);
        fixture
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::iter::once(self.bin.clone()).chain(std::env::split_paths(&path)),
        )
        .unwrap();
        command
            .current_dir(&self.repo)
            .env("PATH", path)
            .env("STUB_CARGO_LOG", self.dir.join("cargo.log"))
            // The fixture's git alone: no user hook, template or signing.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "gate")
            .env("GIT_AUTHOR_EMAIL", "gate@example.invalid")
            .env("GIT_COMMITTER_NAME", "gate")
            .env("GIT_COMMITTER_EMAIL", "gate@example.invalid");
        command
    }

    fn git(&self, args: &[&str]) -> String {
        let output = self.command("git").args(args).output().expect("run git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// A commit whose checks.rs is `checks`; its hash.
    fn commit(&self, checks: &str) -> String {
        let path = self.repo.join("crates/solid_diff/tests/checks.rs");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, checks).unwrap();
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", "side"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// The gate on `base` and `head` (the fixtures only, a directory per `run`), and what the
    /// stub logged of it: one line per side run, `<reporter> [hydration]`.
    fn gate(&self, run: &str, base: &str, head: &str, more: &[&str]) -> (Output, Vec<String>) {
        let log = self.dir.join("cargo.log");
        let _ = std::fs::remove_file(&log);
        let output = self
            .command("bash")
            .arg("crates/solid_diff/scripts/delta-gate.sh")
            .args(["--base", base, "--head", head, "--only", "fixtures"])
            .arg("--dir")
            .arg(self.dir.join(run))
            .args(more)
            .output()
            .expect("run the gate");
        let log = std::fs::read_to_string(log).unwrap_or_default();
        (
            output,
            log.lines().map(|line| line.trim().to_owned()).collect(),
        )
    }
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

/// A base whose checks.rs has the client-host report but not the hydration passes': it runs its
/// own checks.rs (not this checkout's), neither side is asked the hydration passes, the gate
/// warns, and its output is byte for byte `--no-hydration`'s.
#[test]
fn base_before_the_hydration_passes_runs_its_own_reporter_without_them() {
    let fixture = Fixture::new("delta-gate-sides-pre-hydration");
    let base = fixture.commit(&reporter("base", true, false));
    let head = fixture.commit(&reporter("head", true, true));
    let (with, with_log) = fixture.gate("default", &base, &head, &[]);
    let stderr = text(&with.stderr);
    assert!(with.status.success(), "{stderr}");
    assert_eq!(with_log, ["base", "head"], "{stderr}");
    assert!(
        stderr.contains(&format!(
            "warning: the base's checks.rs ({}) predates the hydration passes: they are off for this run (as with --no-hydration)",
            &base[..12]
        )),
        "{stderr}"
    );
    assert!(stderr.contains("hydration passes off"), "{stderr}");
    let (without, without_log) = fixture.gate("no-hydration", &base, &head, &["--no-hydration"]);
    assert!(without.status.success(), "{}", text(&without.stderr));
    assert_eq!(without_log, ["base", "head"]);
    assert_eq!(text(&with.stdout), text(&without.stdout));
    let stdout = text(&with.stdout);
    // The base's own reporter's message against the head's, in each pass: rows that this
    // checkout's reporter run on the base would have hidden.
    assert!(
        stdout.starts_with("2 changed row(s) over compile (fixtures); client-host (fixtures)."),
        "{stdout}"
    );
    assert!(
        stdout.contains("| reported by the base reporter | reported by the head reporter | changed message | compile |"),
        "{stdout}"
    );
    assert!(!stdout.contains("### Hydration passes"), "{stdout}");
    // The head too: the same when only the head predates them.
    let (swapped, log) = fixture.gate("swapped", &head, &base, &[]);
    let stderr = text(&swapped.stderr);
    assert!(swapped.status.success(), "{stderr}");
    assert_eq!(log, ["head", "base"]);
    assert!(stderr.contains("warning: the head's checks.rs"), "{stderr}");
}

/// A base whose checks.rs predates the client-host report runs this checkout's checks.rs, and
/// the hydration passes run on both sides.
#[test]
fn base_before_the_client_host_report_runs_this_checkouts_reporter() {
    let fixture = Fixture::new("delta-gate-sides-pre-client");
    let base = fixture.commit(&reporter("old", false, false));
    let head = fixture.commit(&reporter("head", true, true));
    let (output, log) = fixture.gate("default", &base, &head, &[]);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(log, ["head hydration", "head hydration"], "{stderr}");
    assert!(
        stderr.contains("base's checks.rs predates the report's format"),
        "{stderr}"
    );
    assert!(!stderr.contains("warning"), "{stderr}");
    let stdout = text(&output.stdout);
    assert!(stdout.starts_with("0 changed row(s)"), "{stdout}");
    assert!(stdout.contains("### Hydration passes"), "{stdout}");
}

/// A side whose hydration passes write no report: the run fails, naming `--no-hydration`, and
/// `--no-hydration` measures it.
#[test]
fn a_side_without_hydration_reports_names_no_hydration() {
    let fixture = Fixture::new("delta-gate-sides-broken");
    let base = fixture.commit(&reporter("base", true, true));
    let head = fixture.commit(&format!("{}// BROKEN\n", reporter("head", true, true)));
    let (output, _) = fixture.gate("default", &base, &head, &[]);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!("the head ({}) wrote no report", &head[..12])),
        "{stderr}"
    );
    assert!(
        stderr.contains("--no-hydration leaves them out"),
        "{stderr}"
    );
    let (output, log) = fixture.gate("no-hydration", &base, &head, &["--no-hydration"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(log, ["base", "head"]);
}
