//! `solid-lsp`: a Solid language server that runs beside the TypeScript server (it reports no
//! type errors; its rules ask tsrs's API, in process, what the facts cannot decide, D12), built
//! on the project host (`solid_project`, ARCHITECTURE.md D10). See the crate
//! README for the design, the features and the numbers.
//!
//! Layers: [`server`] owns the protocol loop and the store; [`loader`] reads the workspace;
//! [`document`] and [`uri`] convert positions and paths; [`settings`] reads the configuration;
//! [`syntax`] answers per-request syntax questions; [`describe`] writes hovers; [`types`] runs
//! the type pass.

pub mod describe;
pub mod document;
pub mod fine;
pub mod loader;
pub mod rename;
pub mod server;
pub mod settings;
pub mod syntax;
pub mod types;
pub mod uri;

pub use server::run;

use std::process::ExitCode;

/// Serves over stdin/stdout until the client exits.
pub fn run_stdio() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (connection, io_threads) = lsp_server::Connection::stdio();
    run(&connection)?;
    drop(connection);
    io_threads.join()?;
    Ok(())
}

/// The binary's entry (arguments, then the server over stdio): `solid-lsp` here, and the types
/// workspace's (`tools/types`), which links the type layer first.
pub fn main() -> ExitCode {
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("solid-lsp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--stdio" => {}
            _ => {
                println!(
                    "usage: solid-lsp [--stdio]\n\nThe Solid language server, over stdin and \
                     stdout (the only transport; `--stdio` is accepted for clients that pass it)."
                );
                return ExitCode::from(if matches!(arg.as_str(), "-h" | "--help") {
                    0
                } else {
                    2
                });
            }
        }
    }
    match run_stdio() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("solid-lsp: {error}");
            ExitCode::from(1)
        }
    }
}
