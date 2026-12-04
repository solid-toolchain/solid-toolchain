//! The registry `build.rs` collects from `src/rules/` (each rule module's `pub(crate) const
//! RULE`): in id order, one entry per id, and every collected file formatted (`cargo fmt` does not
//! reach modules declared by generated code).

use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn rules_are_in_id_order_without_duplicates() {
    let ids: Vec<&str> = solid_check::RULES
        .iter()
        .map(|check| check.rule())
        .collect();
    assert!(!ids.is_empty());
    for pair in ids.windows(2) {
        assert!(
            pair[0].to_lowercase() < pair[1].to_lowercase(),
            "`{}` before `{}`: name the module after the id (`src/rules/<id with _>.rs`)",
            pair[0],
            pair[1]
        );
    }
    for (meta, check) in solid_check::REGISTRY.iter().zip(solid_check::RULES) {
        assert_eq!(meta.check.rule(), check.rule());
        assert!(meta.check.rule().starts_with("solid/"));
        assert!(meta.check.description().len() > 10, "{}", meta.check.rule());
        assert!(
            solid_check::registered(meta.check.rule())
                .is_some_and(|found| std::ptr::eq(found, meta))
        );
    }
}

fn rust_files(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// `rustfmt --check` on every file under `src/rules/`. `SOLID_FORMAT_RULES=1` formats them.
#[test]
fn rule_files_are_formatted() {
    let rules = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rules");
    let mut files = Vec::new();
    rust_files(&rules, &mut files);
    files.sort();
    let write = std::env::var_os("SOLID_FORMAT_RULES").is_some();
    let mut command = Command::new(std::env::var_os("RUSTFMT").unwrap_or_else(|| "rustfmt".into()));
    command.args(["--edition", "2024"]);
    if !write {
        command.arg("--check");
    }
    let output = command.args(&files).output().expect("rustfmt runs");
    assert!(
        output.status.success(),
        "rule files not formatted: `SOLID_FORMAT_RULES=1 cargo test -p solid_check --test registry`\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
