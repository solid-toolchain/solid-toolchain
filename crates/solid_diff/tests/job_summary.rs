//! `scripts/job-summary.sh`, the delta gate workflow's job summary (`delta-gate.yml`): each
//! section's share of rows and its per-rule summary's own share, and an exit status of 0 however
//! long the gate's output is (the workflow's step runs under `bash -euo pipefail`, and copies the
//! artifact's TSVs after it).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/job-summary.sh");
const GATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/delta-gate.mjs");

fn dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("job-summary");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The script's stdout on `text`, run as the workflow runs its step; panics on a failure.
fn summary(name: &str, text: &str) -> String {
    let dir = dir();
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

/// The gate's stdout (`delta-gate.mjs diff`) where the base reports, and the head does not,
/// `rows` diagnostics in the first section and `hydration` in each hydration pass, spread over
/// `rules` rules: one lost-report row each, and a per-rule summary line per rule (and pass).
fn gate_output(name: &str, rows: usize, hydration: usize, rules: usize, message: &str) -> String {
    let dir = dir().join("gate").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let report = |count: usize| {
        let mut text = String::new();
        for at in 0..count {
            writeln!(
                text,
                "fixtures/{at}.tsx:1:1 solid/rule-{}\n  {message}\n  > x\n  span 1:1-1:2",
                at % rules
            )
            .unwrap();
        }
        text
    };
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::write(&path, text).unwrap();
        path
    };
    let empty = write("empty.txt", "");
    let mut command = Command::new("node");
    command
        .arg(GATE)
        .arg("diff")
        .arg(write("compile.txt", &report(rows)))
        .arg(&empty)
        .arg(dir.join("delta"))
        .args(["--sets", "fixtures"]);
    let hydrated = write("hydration.txt", &report(hydration));
    for pass in ["hydration-unknown", "hydratable"] {
        command
            .arg(format!("--{pass}-base"))
            .arg(&hydrated)
            .arg(format!("--{pass}-head"))
            .arg(&empty);
    }
    command.args(["--hydration-sets", "fixtures"]);
    let output = command.output().expect("run node");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// A short output is whole: each per-rule summary in a code block (its columns are aligned with
/// spaces), every other line as the gate prints it.
#[test]
fn short_output_is_whole() {
    let text = "\
2 changed row(s) over compile (fixtures).

| rule | kind | pass | rows |
|---|---|---|---:|
| solid/a | lost report | compile | 2 |

| file | rule | base | head | kind | pass |
|---|---|---|---|---|---|
| a.tsx | solid/a | x | — | lost report | compile |
| b.tsx | solid/a | x | — | lost report | compile |

Per rule (compile (fixtures)): 1 of 1 rule row(s) changed; reports lost 2, gained 0; fixes lost 0, gained 0 (* marks a changed row).
rule     set       pass     reports base
solid/a  fixtures  compile             2  *

### Hydration passes: hydration unknown and `hydratable: true` (the `compile` pass's is `hydratable: false`)

0 changed row(s) over hydration-unknown (fixtures); hydratable (fixtures).


Per rule (hydration-unknown (fixtures); hydratable (fixtures)): 0 of 0 rule row(s) changed; reports lost 0, gained 0; fixes lost 0, gained 0 (* marks a changed row).
rule  set  pass  reports base
";
    // The text, with each summary's table in a code block.
    let expected = text
        .replace("row).\nrule", "row).\n\n```text\nrule")
        .replace("2  *\n", "2  *\n```\n")
        .replace(
            "rule  set  pass  reports base\n",
            "rule  set  pass  reports base\n```\n",
        );
    assert_eq!(summary("short", text), expected);
    // The gate's own output, a section with no row and none of its summary's lines moved.
    let text = gate_output("short-gate", 2, 0, 1, &"m".repeat(120));
    let whole = summary("short-gate", &text);
    assert_eq!(whole.matches("```text\n").count(), 2, "{whole}");
    assert!(!whole.contains("more line(s)"), "{whole}");
    assert_eq!(
        whole.replace("```text\n", "").replace("```\n", ""),
        text.replace("row).\n", "row).\n\n"),
        "{whole}"
    );
    // An output with no summary (a gate before it had one): its lines as they are.
    let text = "1 changed row(s) over compile (fixtures).\n\n| a | b |\n|---|---|\n| x | y |\n";
    assert_eq!(summary("no-summary", text), text);
}

#[test]
fn markdown_cells_truncate_at_code_point_boundaries() {
    let prefix = format!("{}😀", "x".repeat(136));
    let output = gate_output("cell-over-limit", 1, 0, 1, &format!("{prefix}abcd"));
    assert!(output.contains(&format!("| {prefix}… | — |")), "{output}");
    let output = gate_output("cell-at-limit", 1, 0, 1, &format!("{prefix}abc"));
    assert!(output.contains(&format!("| {prefix}abc | — |")), "{output}");
}

/// The gate's output with both sections far past their shares (more than a pipe's buffer past
/// them), and summaries longer than theirs: the step still succeeds (no `head` closing a pipe on
/// a writer under `pipefail`: exit 141, the artifact's TSVs never copied), and each section
/// keeps its first rows (800, then 400 for the hydration section), then its per-rule summary's
/// first 300 lines: a section longer than its share keeps its summary (#370).
#[test]
fn long_output_keeps_each_summary_and_succeeds() {
    let text = gate_output("long-gate", 20_000, 10_000, 400, &"m".repeat(120));
    let summary = summary("long", &text);
    let lines: Vec<&str> = summary.lines().collect();
    let starts = |at: usize, prefix: &str| {
        assert!(lines[at].starts_with(prefix), "line {at}: {}", lines[at]);
    };
    // The first section: its first 800 lines (the count table and the rows), the cut's note,
    // then its summary: the first 300 of its 401 lines, in a code block, and the cut's note.
    starts(0, "20000 changed row(s) over compile");
    assert_eq!(lines[800], "");
    starts(801, "… 19608 more line(s) of this section");
    starts(
        803,
        "Per rule (compile (fixtures)): 400 of 400 rule row(s) changed",
    );
    assert_eq!(lines[805], "```text");
    starts(806, "rule ");
    starts(807, "solid/rule-0 ");
    assert_eq!(lines[806 + 300], "```");
    starts(806 + 302, "… 101 more line(s) of this summary");
    // The hydration section, under its heading: its 400 lines, its summary (two passes: 801
    // lines, 300 kept).
    starts(1110, "### Hydration passes");
    starts(1112, "20000 changed row(s) over hydration-unknown");
    starts(1110 + 400, "|");
    assert_eq!(lines[1511], "");
    starts(1512, "… 20409 more line(s) of this section");
    starts(
        1514,
        "Per rule (hydration-unknown (fixtures); hydratable (fixtures)): 800 of 800",
    );
    assert_eq!(lines[1516], "```text");
    assert_eq!(lines[1517 + 300], "```");
    starts(1819, "… 501 more line(s) of this summary");
    assert_eq!(lines.len(), 1820);
    assert!(summary.len() < 1024 * 1024, "{} bytes", summary.len());
}

#[test]
fn multibyte_output_fits_the_byte_limit_and_keeps_each_summary() {
    let base = "界".repeat(137);
    let head = "語".repeat(137);
    let file = "路".repeat(100);
    let rows = |pass: &str, count| {
        format!(
            "| fixtures/{file}.tsx | solid/a | {base}… | {head}… | changed message | {pass} |\n"
        )
        .repeat(count)
    };
    let text = format!(
        "1200 changed row(s) over compile (fixtures).\n\n{}\n\
         Per rule (compile):\nsolid/a  fixtures  compile\n\n\
         ### Hydration passes\n\n600 changed row(s) over hydratable (fixtures).\n\n{}\n\
         Per rule (hydratable):\nsolid/a  fixtures  hydratable\n",
        rows("compile", 1200),
        rows("hydratable", 600),
    );
    // Reading the result as a String also checks that every retained line is valid UTF-8.
    let summary = summary("multibyte", &text);
    assert!(summary.len() < 1024 * 1024, "{} bytes", summary.len());
    assert!(summary.contains(&rows("compile", 1)));
    assert!(summary.contains(&rows("hydratable", 1)));
    assert!(summary.contains("### Hydration passes\n"));
    assert!(summary.contains("```text\nsolid/a  fixtures  compile\n```"));
    assert!(summary.contains("```text\nsolid/a  fixtures  hydratable\n```"));
    assert_eq!(summary.matches("more line(s) of this section").count(), 2);
}

/// Each per-rule summary has a byte budget of its own (200 KiB), the hydration section's rows
/// theirs (200 KiB): with every share at its line count, long multibyte lines would otherwise
/// pass the 1 MiB limit (rows 400 KiB + 400 KiB, summaries 2 × 300 lines of 1 KiB).
#[test]
fn multibyte_summaries_fit_their_byte_budget() {
    let cell = "界".repeat(137);
    let rows = |pass: &str, count| {
        format!("| fixtures/a.tsx | solid/a | {cell}… | {cell}… | changed message | {pass} |\n")
            .repeat(count)
    };
    let summary_lines =
        |pass: &str| format!("solid/{}  fixtures  {pass}\n", "語".repeat(340)).repeat(300);
    let text = format!(
        "1200 changed row(s) over compile (fixtures).\n\n{}\n\
         Per rule (compile):\n{}\n\
         ### Hydration passes\n\n600 changed row(s) over hydratable (fixtures).\n\n{}\n\
         Per rule (hydratable):\n{}",
        rows("compile", 1200),
        summary_lines("compile"),
        rows("hydratable", 600),
        summary_lines("hydratable"),
    );
    let summary = summary("multibyte-summaries", &text);
    assert!(summary.len() < 1024 * 1024, "{} bytes", summary.len());
    assert_eq!(summary.matches("more line(s) of this section").count(), 2);
    assert_eq!(summary.matches("more line(s) of this summary").count(), 2);
    assert!(summary.contains("### Hydration passes\n"));
    assert!(summary.contains("```text\nsolid/語"));
}

/// The corpus verdicts (#391), last: a share of their own (150 lines, 16 KiB), after a first
/// section long enough to be cut, so the verdict gate's failures stay in the summary; with the
/// multibyte sections above at their budgets, the whole stays under 1 MiB.
#[test]
fn the_corpus_verdicts_have_a_share_of_their_own() {
    let cell = "界".repeat(137);
    let rows = format!("| fixtures/a.tsx | solid/a | {cell}… | — | lost report | compile |\n")
        .repeat(1200);
    let summary_lines = format!("solid/{}  fixtures  compile\n", "語".repeat(340)).repeat(300);
    let failures = "- solid/reactivity (compile) +1 at app@c/a.tsx:1:1: a report at a site the ledger marks FALSE\n"
        .repeat(400);
    let text = format!(
        "1200 changed row(s) over compile (fixtures).\n\n{rows}\nPer rule (compile):\n{summary_lines}\n\
         ### Hydration passes\n\n1200 changed row(s) over hydratable (fixtures).\n\n{rows}\n\
         Per rule (hydratable):\n{summary_lines}\n\
         ### Corpus verdicts (packages/compiler/corpus/verdicts.tsv)\n\nThe verdict gate FAILS: 400 report(s) gained where the ledger forbids it:\n\n{failures}"
    );
    let summary = summary("verdicts", &text);
    assert!(summary.len() < 1024 * 1024, "{} bytes", summary.len());
    let verdicts = &summary[summary
        .find("### Corpus verdicts")
        .expect("the verdicts' heading")..];
    assert!(
        verdicts.contains("The verdict gate FAILS: 400 report(s)"),
        "{verdicts}"
    );
    assert_eq!(
        verdicts.matches("\n- solid/reactivity").count(),
        147,
        "{verdicts}"
    );
    assert!(
        verdicts.ends_with("… 253 more line(s) of this section in the `delta-gate` artifact.\n"),
        "{verdicts}"
    );
}
