//! `solid-lsp`: the Solid language server over stdio. See the crate README.

use std::process::ExitCode;

fn main() -> ExitCode {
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
    match solid_lsp::run_stdio() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("solid-lsp: {error}");
            ExitCode::from(1)
        }
    }
}
