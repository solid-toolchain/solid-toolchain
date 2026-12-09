//! `solid-check` without a type layer: the rules decide from the compiler's facts alone (a run
//! that asks a type question says so once). The binary with tsrs linked is built by the types
//! workspace (`tools/types`, ARCHITECTURE.md D12). See the crate README.

// mimalloc in place of the system allocator: a typed run of the corpus takes 5 to 6% less time
// and 10% fewer instructions (#238). Only the binary: the harnesses that link this crate's
// library (solid_scaling's meter) keep their own allocator. Not on wasm.
#[cfg(not(target_family = "wasm"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> std::process::ExitCode {
    solid_check_cli::main()
}
