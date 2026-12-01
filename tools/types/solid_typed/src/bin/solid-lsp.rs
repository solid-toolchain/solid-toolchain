//! `solid-lsp` with the type layer linked (tsrs in process, ARCHITECTURE.md D12). See
//! `crates/solid_lsp/README.md`.

fn main() -> std::process::ExitCode {
    solid_types_tsrs::link();
    solid_lsp::main()
}
