//! `solid-tsrx-mapper-shim`: shipped as `bin/solid-tsrx-mapper.exe` in the `.tsrx` mapper
//! package (`packages/tsrx-mapper`), the file tsrs starts on Windows for
//! `"exec": ["./bin/solid-tsrx-mapper"]` (Rust's `Command` tries `<path>.exe` first there; Go's
//! `exec.LookPath`, in tsgo, tries `PATHEXT`). macOS and Linux run the `sh` script of the same
//! name instead; this does the same, and also builds and runs there, which is how it is tested.
//!
//! It starts, with this process's arguments and stdio:
//! 1. `SOLID_TSRX_MAPPER_BINARY`, when set;
//! 2. the platform package `@yumemi-thomas/solid-toolchain-tsrx-mapper-<platform>`
//!    (`win32-x64-msvc`; `darwin-*`, `linux-*-{gnu,musl}` off Windows) next to the package (npm,
//!    pnpm, yarn, bun) or in its own `node_modules` (npm, nested); the build's own architecture
//!    first, then the other ones of the same OS (an x64 shim emulated on Windows on Arm starts
//!    the arm64 binary the package manager picked), on Linux gnu before musl;
//! 3. `node <package>/launcher.mjs` (an unknown platform, a build in the repository).
//!
//! Unix replaces this process (`exec`). Windows has no `exec`: the binary runs as a child that
//! inherits the stdio handles, so frames pass between tsrs and it without a copy, and its exit
//! code becomes this process's.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

const BINARY: &str = if cfg!(windows) {
    "solid-tsrx-mapper.exe"
} else {
    "solid-tsrx-mapper"
};

/// The platform package suffixes for this OS, this build's architecture first (Linux: gnu,
/// then musl, the libc variants a package manager picks from; either runs).
fn platforms() -> Vec<String> {
    let (os, libcs): (&str, &[&str]) = match std::env::consts::OS {
        "windows" => ("win32", &["-msvc"]),
        "macos" => ("darwin", &[""]),
        "linux" => ("linux", &["-gnu", "-musl"]),
        _ => return Vec::new(),
    };
    let own = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => "",
    };
    let mut arches = vec![own];
    arches.extend(["x64", "arm64"].into_iter().filter(|arch| *arch != own));
    arches
        .into_iter()
        .filter(|arch| !arch.is_empty())
        .flat_map(|arch| libcs.iter().map(move |libc| format!("{os}-{arch}{libc}")))
        .collect()
}

/// The command to run: the override, a platform package's binary, or the Node launcher.
fn target(package: &Path) -> (PathBuf, Vec<OsString>) {
    if let Some(binary) =
        std::env::var_os("SOLID_TSRX_MAPPER_BINARY").filter(|value| !value.is_empty())
    {
        return (binary.into(), Vec::new());
    }
    for platform in platforms() {
        let name = format!("solid-toolchain-tsrx-mapper-{platform}");
        // No `..` or `/` in the joins: a canonical Windows path is `\\?\` (verbatim), where
        // neither is interpreted.
        let sibling = package.parent().map(|scope| scope.join(&name));
        let nested = package
            .join("node_modules")
            .join("@yumemi-thomas")
            .join(&name);
        for dir in sibling.into_iter().chain([nested]) {
            let binary = dir.join(BINARY);
            if binary.is_file() {
                return (binary, Vec::new());
            }
        }
    }
    ("node".into(), vec![package.join("launcher.mjs").into()])
}

fn main() {
    // bin/solid-tsrx-mapper.exe → the package directory, symlinks (pnpm) and junctions resolved,
    // so its parent is the real scope directory. (tsrs starts the shim in the package directory,
    // the fallback when the executable's path is unknown.)
    let package = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let (program, mut args) = target(&package);
    args.extend(std::env::args_os().skip(1));
    let mut command = Command::new(&program);
    command.args(args);
    #[cfg(unix)]
    let error = std::os::unix::process::CommandExt::exec(&mut command);
    #[cfg(not(unix))]
    let error = match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => error,
    };
    eprintln!(
        "solid-tsrx-mapper: cannot start {}: {error}",
        program.display()
    );
    std::process::exit(1);
}
