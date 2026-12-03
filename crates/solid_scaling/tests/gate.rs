//! The scaling gate by the exact meters (`solid-scaling work`): every case of the catalog linear,
//! or pinned and within its pin, by counters and by allocations; no pin left on a linear case;
//! and every count the same when measured twice (determinism, on this machine). The counter
//! meter's build only: `coverage/cargo test -p solid_scaling --release`.

#[test]
#[cfg_attr(
    not(solid_scaling),
    ignore = "the counter meter's build: crates/solid_scaling/coverage/cargo test -p solid_scaling --release"
)]
fn every_case_is_linear_or_pinned() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_solid-scaling"))
        .args(["work", "--twice"])
        .output()
        .expect("solid-scaling runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The gate's summary lines, in the test's output.
    eprint!("{stderr}");
    assert!(
        output.status.success(),
        "the scaling gate fails (solid-scaling work --report <file> writes the report)"
    );
}
