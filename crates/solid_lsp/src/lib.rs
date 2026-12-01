//! `solid-lsp`: a Solid language server that runs beside the TypeScript server (it does not do
//! types), built on the project host (`solid_project`, ARCHITECTURE.md D10). See the crate
//! README for the design, the features and the numbers.
//!
//! Layers: [`server`] owns the protocol loop and the store; [`loader`] reads the workspace;
//! [`document`] and [`uri`] convert positions and paths; [`settings`] reads the configuration;
//! [`syntax`] answers per-request syntax questions; [`describe`] writes hovers.

pub mod describe;
pub mod document;
pub mod loader;
pub mod server;
pub mod settings;
pub mod syntax;
pub mod uri;

pub use server::run;

/// Serves over stdin/stdout until the client exits.
pub fn run_stdio() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (connection, io_threads) = lsp_server::Connection::stdio();
    run(&connection)?;
    drop(connection);
    io_threads.join()?;
    Ok(())
}
