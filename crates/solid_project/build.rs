//! `SOLID_PROJECT_BUILD_ID` (`cache::BUILD_ID`): a hash of the sources of the crates a file's
//! cached results depend on and of `Cargo.lock`, so a persistent cache never serves an entry
//! another build computed. Every crate of the workspace counts except those known to sit above
//! the project host (they read its results and cannot change them): a new crate counts until
//! it is listed here, which only costs a rebuild.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Crates above the project host, or beside it with no effect on its results.
const DOWNSTREAM: &[&str] = &[
    "solid_cache",
    "solid_check_cli",
    "solid_diff",
    "solid_fuzz",
    "solid_lsp",
    "solid_resolve",
    "solid_tsrx_mapper",
    "solid_tsrx_mapper_shim",
];

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let crates = manifest.parent().expect("crates/").to_owned();
    let workspace = crates.parent().expect("the workspace").to_owned();
    let mut inputs: Vec<PathBuf> = Vec::new();
    let lock = workspace.join("Cargo.lock");
    if lock.is_file() {
        println!("cargo:rerun-if-changed={}", lock.display());
        inputs.push(lock);
    }
    let mut members: Vec<PathBuf> = std::fs::read_dir(&crates)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    members.sort();
    for member in members {
        let name = member
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if DOWNSTREAM.contains(&name) || !member.join("Cargo.toml").is_file() {
            continue;
        }
        for watched in [
            member.join("Cargo.toml"),
            member.join("src"),
            member.join("build.rs"),
        ] {
            if watched.exists() {
                println!("cargo:rerun-if-changed={}", watched.display());
            }
        }
        inputs.push(member.join("Cargo.toml"));
        files(&member.join("src"), &mut inputs);
        if member.join("build.rs").is_file() {
            inputs.push(member.join("build.rs"));
        }
    }
    inputs.sort();
    // SipHash with fixed keys: deterministic for a given compiler, which is part of a build.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::env::var("CARGO_PKG_VERSION")
        .unwrap_or_default()
        .hash(&mut hasher);
    for input in &inputs {
        input
            .strip_prefix(&workspace)
            .unwrap_or(input)
            .to_string_lossy()
            .replace('\\', "/")
            .hash(&mut hasher);
        std::fs::read(input).unwrap_or_default().hash(&mut hasher);
    }
    println!(
        "cargo:rustc-env=SOLID_PROJECT_BUILD_ID={:016x}-{}",
        hasher.finish(),
        inputs.len()
    );
}
