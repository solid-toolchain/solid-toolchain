//! `solid-lsp` without a type layer: the rules decide from the compiler's facts alone. The
//! binary with tsrs linked is built by the types workspace (`tools/types`, ARCHITECTURE.md
//! D12). See the crate README.

fn main() -> std::process::ExitCode {
    solid_lsp::main()
}
