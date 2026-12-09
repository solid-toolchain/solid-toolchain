//! `solid-check` with the type layer linked (tsrs in process, ARCHITECTURE.md D12). See
//! `crates/solid_check_cli/README.md`.

// mimalloc in place of the system allocator: a typed run of the corpus takes 5 to 6% less time
// and 10% fewer instructions (#238). Only the binary: the harnesses that link this crate's
// library (solid_scaling's meter) keep their own allocator. Not on wasm.
#[cfg(not(target_family = "wasm"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> std::process::ExitCode {
    solid_types_tsrs::link();
    solid_check_cli::main()
}
