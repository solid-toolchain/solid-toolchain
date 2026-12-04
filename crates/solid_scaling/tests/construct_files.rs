//! The constructs added one file each (`src/shapes/*.rs`, collected by `build.rs`): formatted,
//! since `cargo fmt` does not reach modules declared by generated code.

use std::path::Path;
use std::process::Command;

/// `rustfmt --check` on every file under `src/shapes/`. `SOLID_FORMAT_SHAPES=1` formats them.
#[test]
fn construct_files_are_formatted() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shapes");
    let mut files: Vec<_> = std::fs::read_dir(&directory)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect();
    if files.is_empty() {
        return;
    }
    files.sort();
    let mut command = Command::new(std::env::var_os("RUSTFMT").unwrap_or_else(|| "rustfmt".into()));
    command.args(["--edition", "2024"]);
    if std::env::var_os("SOLID_FORMAT_SHAPES").is_none() {
        command.arg("--check");
    }
    let output = command.args(&files).output().expect("rustfmt runs");
    assert!(
        output.status.success(),
        "construct files not formatted: `SOLID_FORMAT_SHAPES=1 cargo test -p solid_scaling --test construct_files`\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
