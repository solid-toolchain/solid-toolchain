//! `solid-check` without a type layer: the rules decide from the compiler's facts alone (a run
//! that asks a type question says so once). The binary with tsrs linked is built by the types
//! workspace (`tools/types`, ARCHITECTURE.md D12). See the crate README.

fn main() -> std::process::ExitCode {
    solid_check_cli::main()
}
