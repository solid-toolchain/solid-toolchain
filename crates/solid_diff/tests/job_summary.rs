//! `scripts/job-summary.sh`, the delta gate workflow's job summary (`delta-gate.yml`): each
//! section's share of rows, and an exit status of 0 however long the gate's output is (the
//! workflow's step runs under `bash -euo pipefail`, and copies the artifact's TSVs after it).

use std::fmt::Write as _;
use std::process::Command;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/job-summary.sh");

/// The gate's stdout: `first` rows, then the hydration section with `hydration` rows when given.
fn output(first: usize, hydration: Option<usize>) -> String {
    let mut text = String::new();
    for row in 0..first {
        writeln!(
            text,
            "| first/{row}.tsx | solid/rule | {} | — | lost report | compile |",
            "m".repeat(120)
        )
        .unwrap();
    }
    if let Some(rows) = hydration {
        text.push_str("\n### Hydration passes: hydration unknown and `hydratable: true`\n\n");
        for row in 0..rows {
            writeln!(
                text,
                "| hydration/{row}.tsx | solid/rule | — | — | lost report | hydratable |"
            )
            .unwrap();
        }
    }
    text
}

/// The script's stdout on `text`, run as the workflow runs its step; panics on a failure.
fn summary(name: &str, text: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("job-summary");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, text).unwrap();
    let output = Command::new("bash")
        .args([
            "-euo",
            "pipefail",
            "-c",
            r#""$0" "$1" > "$2.out"; echo copied"#,
        ])
        .arg(SCRIPT)
        .arg(&file)
        .arg(&file)
        .output()
        .expect("run bash");
    assert!(
        output.status.success() && output.stdout == b"copied\n",
        "{name}: {:?}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(dir.join(format!("{name}.out"))).unwrap()
}

#[test]
fn short_output_is_whole() {
    // A blank line of its own before the hydration section (where the first is cut, it has none).
    let text = output(3, Some(2));
    assert_eq!(
        summary("short", &text),
        text.replace("\n\n### Hydration", "\n\n\n### Hydration")
    );
    let text = output(3, None);
    assert_eq!(summary("no-hydration", &text), text);
}

/// A first section far past its share (more than a pipe's buffer past it): the step still
/// succeeds (no `head` closing a pipe on a writer under `pipefail`: exit 141, the artifact's
/// TSVs never copied), with 800 lines of it, then the hydration section's 400.
#[test]
fn long_output_is_cut_per_section_and_succeeds() {
    let text = output(20_000, Some(20_000));
    let summary = summary("long", &text);
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(lines.len(), 800 + 1 + 400, "{}", &summary[..200]);
    assert!(lines[799].starts_with("| first/799.tsx"), "{}", lines[799]);
    assert_eq!(lines[800], "");
    assert!(
        lines[801].starts_with("### Hydration passes"),
        "{}",
        lines[801]
    );
    assert!(
        lines[1200].starts_with("| hydration/397.tsx"),
        "{}",
        lines[1200]
    );
}
