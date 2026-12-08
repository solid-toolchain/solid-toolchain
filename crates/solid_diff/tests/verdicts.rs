//! The delta gate's corpus verdict ledger (#391; `scripts/delta-gate.mjs`'s `verdictSection`,
//! `packages/compiler/corpus/verdicts.tsv`): `delta-gate.mjs diff --verdicts --corpus` over
//! hand-written reports of a two-file corpus. A gained report at a FALSE site fails the gate, and
//! so does an unaudited one in a rule with FALSE rows; a lost report prints its verdict's count
//! (precision gained for FALSE), and nothing else fails it: a lost report, a gained fix, a
//! report that moves along its line, a TRUE site, a rule without FALSE rows. The checked-in
//! ledger is read too: it is well formed, and holds the audits' 93 FALSE rows and #389's, and
//! the FN audit's 15 typed-pass rows. The typed corpus pass (`--typed-base`/`--typed-head`) is
//! read against the same ledger.

use std::path::{Path, PathBuf};
use std::process::Output;

const GATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/delta-gate.mjs");
const LEDGER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packages/compiler/corpus/verdicts.tsv"
);
const PREFIX: &str = "packages/compiler/corpus/.cache/";

/// The corpus: `app@<commit>/a.tsx`, whose third line holds a FALSE site (`const A = ({ id }`)
/// and a fifth a TRUE one; `app@<commit>/b.tsx`, unaudited.
const A_TSX: &str = "import { x } from \"x\";\n\nconst A = ({ id }) => <i id={id} />;\n\nconst B = ({ on }) => <b onClick={on} />;\n";
const B_TSX: &str = "export const C = ({ c }) => <u>{c}</u>;\n";

const HEADER: &str = "rule\tfile\tanchor\tverdict\tfix\tcause\tnote\n";
/// The ledger: `A`'s destructure FALSE, `B`'s TRUE, and a style rule with TRUE rows only.
fn ledger() -> String {
    format!(
        "# a comment\n{HEADER}\
         solid/no-destructure\tapp/a.tsx\tconst A = ({{ id }}\tFALSE\t\tR1\tfixed per instance\n\
         solid/no-destructure\tapp/a.tsx\tconst B = ({{ on }}\tTRUE\t\t\tcalled in a handler\n\
         solid/style-prop\tapp/a.tsx\tconst B = ({{ on }}\tTRUE\tSAFE\t\tstyle\n"
    )
}

/// One report entry at `line:column` to the end of `{ … }` on that line, in `commit`'s copy.
fn entry(commit: &str, file: &str, rule: &str, line: usize, column: usize, fix: bool) -> String {
    let text = if file == "a.tsx" { A_TSX } else { B_TSX };
    let source = text.lines().nth(line - 1).unwrap();
    let end = source.find('}').unwrap() + 2;
    let mut out = format!(
        "{PREFIX}app@{commit}/{file}:{line}:{column} {rule}\n  a message\n  > {}\n  span {line}:{column}-{line}:{end}\n",
        &source[column - 1..end - 1]
    );
    if fix {
        out.push_str(&format!(
            "  fix a fix\n    edit {line}:{column}-{line}:{end} \"x\"\n"
        ));
    }
    out
}

struct Run {
    output: Output,
    stdout: String,
    dir: PathBuf,
}

/// `delta-gate.mjs diff` over `base` and `head` (compile pass), the corpus at commit `commit`.
fn gate(name: &str, base: &str, head: &str, ledger: &str, commit: &str) -> Run {
    gate_with(name, base, head, ledger, None, commit)
}

/// `gate`, with the base's ledger (`--base-verdicts`) when given.
fn gate_with(
    name: &str,
    base: &str,
    head: &str,
    ledger: &str,
    base_ledger: Option<&str>,
    commit: &str,
) -> Run {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("verdicts")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let corpus = dir.join("corpus");
    let app = corpus.join(format!("app@{commit}"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("a.tsx"), A_TSX).unwrap();
    std::fs::write(app.join("b.tsx"), B_TSX).unwrap();
    std::fs::write(dir.join("base.txt"), base).unwrap();
    std::fs::write(dir.join("head.txt"), head).unwrap();
    std::fs::write(dir.join("verdicts.tsv"), ledger).unwrap();
    let mut command = std::process::Command::new("node");
    if let Some(base_ledger) = base_ledger {
        std::fs::write(dir.join("verdicts.base.tsv"), base_ledger).unwrap();
    }
    let output = command
        .arg(GATE)
        .arg("diff")
        .arg(dir.join("base.txt"))
        .arg(dir.join("head.txt"))
        .arg(dir.join("delta"))
        .args(["--sets", "corpus", "--verdicts"])
        .arg(dir.join("verdicts.tsv"))
        .arg("--corpus")
        .arg(&corpus)
        .args(
            base_ledger
                .map(|_| vec!["--base-verdicts".into(), dir.join("verdicts.base.tsv")])
                .unwrap_or_default(),
        )
        .output()
        .expect("run node");
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    Run {
        output,
        stdout,
        dir,
    }
}

fn status(run: &Run) -> Option<i32> {
    run.output.status.code()
}

fn stderr(run: &Run) -> String {
    String::from_utf8_lossy(&run.output.stderr).into_owned()
}

const ND: &str = "solid/no-destructure";

/// A synthetic gain at the FALSE site fails the gate, naming the site and the ledger's row.
#[test]
fn a_gained_report_at_a_false_site_fails() {
    let base = entry("c1", "a.tsx", ND, 5, 11, false);
    let head = format!("{}{base}", entry("c1", "a.tsx", ND, 3, 11, false));
    let run = gate("gained-false", &base, &head, &ledger(), "c1");
    assert_eq!(status(&run), Some(3), "{}{}", run.stdout, stderr(&run));
    assert!(
        run.stdout.contains(
            "- solid/no-destructure (compile) +1 at app@c1/a.tsx:3:11: a report at a site the ledger marks FALSE (R1; verdicts.tsv:3)"
        ),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("The verdict gate FAILS: 1 report(s)"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains(
            "| solid/no-destructure | compile | 0 | 0 | 0 | 0 | 0 | **1** | 0 | 0 | 0 | 0 |"
        ),
        "{}",
        run.stdout
    );
}

/// A lost FALSE report prints its gain (one FALSE lost), and passes; so does a lost TRUE one.
#[test]
fn a_lost_false_report_prints_its_gain() {
    let base = format!(
        "{}{}",
        entry("c1", "a.tsx", ND, 3, 11, false),
        entry("c1", "a.tsx", ND, 5, 11, false)
    );
    let run = gate("lost-false", &base, "", &ledger(), "c1");
    assert_eq!(status(&run), Some(0), "{}{}", run.stdout, stderr(&run));
    assert!(
        run.stdout
            .contains("Ledger rows removed (compile): solid/no-destructure 1 FALSE, 1 TRUE."),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains(
            "| solid/no-destructure | compile | **1** | **1** | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |"
        ),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("The verdict gate passes"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("2 of 3 found on the base's compile pass"),
        "{}",
        run.stdout
    );
    let tsv = std::fs::read_to_string(run.dir.join("delta.verdicts.tsv")).unwrap();
    assert!(
        tsv.contains("solid/no-destructure\tcompile\t1\t1\t0\t0\t0\t0\t0\t0\t0\t0\n"),
        "{tsv}"
    );
}

/// A gained report with no verdict fails in a rule with FALSE rows, not in one without.
#[test]
fn an_unaudited_gain_fails_only_in_a_rule_with_false_rows() {
    let run = gate(
        "unaudited",
        "",
        &entry("c1", "b.tsx", ND, 1, 18, false),
        &ledger(),
        "c1",
    );
    assert_eq!(status(&run), Some(3), "{}", run.stdout);
    assert!(
        run.stdout
            .contains("a report with no verdict, in a rule with FALSE rows"),
        "{}",
        run.stdout
    );
    let head = entry("c1", "b.tsx", "solid/style-prop", 1, 18, false);
    let run = gate("unaudited-no-false", "", &head, &ledger(), "c1");
    assert_eq!(status(&run), Some(0), "{}", run.stdout);
    assert!(
        run.stdout.contains("The verdict gate passes"),
        "{}",
        run.stdout
    );
}

/// What never fails: a gain at a TRUE site, a gained fix at a FALSE site, a FALSE report that
/// moves along its line (lost and gained at one key: it nets out), and the corpus at another
/// commit (the key has no commit).
#[test]
fn true_sites_fixes_moves_and_bumps_never_fail() {
    let true_site = entry("c2", "a.tsx", ND, 5, 11, false);
    let run = gate("true-site", "", &true_site, &ledger(), "c2");
    assert_eq!(status(&run), Some(0), "{}", run.stdout);
    let base = entry("c2", "a.tsx", ND, 3, 11, false);
    let head = entry("c2", "a.tsx", ND, 3, 11, true);
    let run = gate("fix-only", &base, &head, &ledger(), "c2");
    assert_eq!(status(&run), Some(0), "{}", run.stdout);
    assert!(
        run.stdout.contains("No corpus report was lost or gained."),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("1 of 3 found"), "{}", run.stdout);
    // The same site, its start a column further: lost and gained at one anchor.
    let moved = entry("c2", "a.tsx", ND, 3, 1, false);
    let run = gate("moved", &base, &moved, &ledger(), "c2");
    assert_eq!(status(&run), Some(0), "{}", run.stdout);
    assert!(
        run.stdout.contains("No corpus report was lost or gained."),
        "{}",
        run.stdout
    );
}

/// A ledger whose one site has two verdicts, or a cell out of the format, is refused.
#[test]
fn a_malformed_ledger_is_refused() {
    let conflicting = format!(
        "{}{ND}\tapp/a.tsx\tconst A = ({{ id }}\tTRUE\t\t\tsecond opinion\n",
        ledger()
    );
    let run = gate("conflict", "", "", &conflicting, "c1");
    // A failure of the script, not a verdict (3): delta-gate.sh tells them apart.
    assert_eq!(status(&run), Some(1));
    assert!(
        stderr(&run).contains("FALSE at line 3 and TRUE here for one site"),
        "{}",
        stderr(&run)
    );
    for (name, row) in [
        (
            "verdict",
            format!("{ND}\tapp/a.tsx\tconst A\tWRONG\t\t\t\n"),
        ),
        ("anchor", format!("{ND}\tapp/a.tsx\tconst  A\tTRUE\t\t\t\n")),
        ("file", format!("{ND}\tapp@c1/a.tsx\tconst A\tTRUE\t\t\t\n")),
        ("cells", format!("{ND}\tapp/a.tsx\tconst A\tTRUE\n")),
    ] {
        let run = gate(
            &format!("malformed-{name}"),
            "",
            "",
            &format!("{}{row}", ledger()),
            "c1",
        );
        assert_eq!(status(&run), Some(1), "{name}: {}", run.stdout);
    }
}

/// The gate reads the head's ledger: a head that turns its own FALSE row TRUE passes, but the
/// section names the edit (and a removed row) against the base's ledger.
#[test]
fn a_head_that_edits_the_ledger_is_named() {
    let base_ledger = ledger();
    let head_ledger = base_ledger
        .replace("FALSE\t\tR1\tfixed per instance", "TRUE\t\t\tre-audited")
        .replace(
            "solid/style-prop\tapp/a.tsx\tconst B = ({ on }\tTRUE\tSAFE\t\tstyle\n",
            "",
        );
    assert_ne!(head_ledger, base_ledger);
    let head = entry("c1", "a.tsx", ND, 3, 11, false);
    let run = gate_with(
        "edited-ledger",
        "",
        &head,
        &head_ledger,
        Some(&base_ledger),
        "c1",
    );
    assert_eq!(status(&run), Some(0), "{}{}", run.stdout, stderr(&run));
    assert!(
        run.stdout
            .contains("The head's ledger removes or changes 2 row(s) of the base's"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("- solid/no-destructure `app/a.tsx` `const A = ({ id }`: FALSE → TRUE"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("- solid/style-prop `app/a.tsx` `const B = ({ on }`: TRUE ×1 removed"),
        "{}",
        run.stdout
    );
    // The same ledger on both sides: nothing named.
    let run = gate_with(
        "same-ledger",
        "",
        "",
        &base_ledger,
        Some(&base_ledger),
        "c1",
    );
    assert!(!run.stdout.contains("The head's ledger"), "{}", run.stdout);
}

/// The checked-in ledger reads (well formed, one verdict per site) and holds the audits' FALSE
/// rows: reactivity 18, components-return-once 23, no-destructure 38 (22 of the first audit, 15
/// of the ledger-complete audit: R4 10, S1 4, R3 1; and the setup-only destructure the owner
/// ruled FALSE, #389), prefer-for 15.
#[test]
fn the_checked_in_ledger_is_well_formed() {
    let ledger = std::fs::read_to_string(LEDGER).unwrap();
    let run = gate("checked-in", "", "", &ledger, "c1");
    assert_eq!(status(&run), Some(0), "{}{}", run.stdout, stderr(&run));
    assert!(run.stdout.contains("94 FALSE"), "{}", run.stdout);
    let mut false_rows = std::collections::BTreeMap::new();
    for line in ledger.lines().filter(|line| !line.starts_with('#')).skip(1) {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells[3] == "FALSE" {
            *false_rows.entry(cells[0]).or_insert(0) += 1;
        }
    }
    assert_eq!(
        false_rows.into_iter().collect::<Vec<_>>(),
        [
            ("solid/components-return-once", 23),
            ("solid/no-destructure", 38),
            ("solid/prefer-for", 15),
            ("solid/reactivity", 18),
        ]
    );
}

/// The typed corpus pass alone (`--sets typed`, `--typed-base`/`--typed-head`, no compile
/// reports): the ledger reads its reports as corpus reports. A gain unaudited in a rule with
/// FALSE rows fails, labelled `typed-project`; the base's reports with no row are counted per
/// pass; and a base report with no row that the head keeps fails nothing.
#[test]
fn the_typed_pass_is_read_against_the_ledger() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("verdicts")
        .join("typed");
    let _ = std::fs::remove_dir_all(&dir);
    let corpus = dir.join("corpus");
    let app = corpus.join("app@c1");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("a.tsx"), A_TSX).unwrap();
    std::fs::write(app.join("b.tsx"), B_TSX).unwrap();
    std::fs::write(dir.join("verdicts.tsv"), ledger()).unwrap();
    let run = |name: &str, base: &str, head: &str| {
        std::fs::write(dir.join(format!("{name}.base.txt")), base).unwrap();
        std::fs::write(dir.join(format!("{name}.head.txt")), head).unwrap();
        let output = std::process::Command::new("node")
            .arg(GATE)
            .args(["diff", "-", "-"])
            .arg(dir.join(name))
            .args(["--sets", "typed", "--typed-base"])
            .arg(dir.join(format!("{name}.base.txt")))
            .arg("--typed-head")
            .arg(dir.join(format!("{name}.head.txt")))
            .arg("--verdicts")
            .arg(dir.join("verdicts.tsv"))
            .arg("--corpus")
            .arg(&corpus)
            .output()
            .expect("run node");
        let stdout = String::from_utf8(output.stdout.clone()).unwrap();
        Run {
            output,
            stdout,
            dir: dir.clone(),
        }
    };
    // b.tsx's report has no row: kept on both sides, it is counted and passes.
    let unaudited = entry("c1", "b.tsx", ND, 1, 18, false);
    let kept = run("kept", &unaudited, &unaudited);
    assert_eq!(status(&kept), Some(0), "{}{}", kept.stdout, stderr(&kept));
    assert!(
        kept.stdout
            .contains("0 changed row(s) over typed-project (corpus)."),
        "{}",
        kept.stdout
    );
    assert!(
        kept.stdout
            .contains("The base's corpus reports with no ledger row, per pass: typed-project 1."),
        "{}",
        kept.stdout
    );
    assert!(
        kept.stdout.contains("on the base's typed-project pass"),
        "{}",
        kept.stdout
    );
    // Gained by the head: it fails, labelled by the pass.
    let gained = run("gained", "", &unaudited);
    assert_eq!(
        status(&gained),
        Some(3),
        "{}{}",
        gained.stdout,
        stderr(&gained)
    );
    assert!(
        gained.stdout.contains(
            "- solid/no-destructure (typed-project) +1 at app@c1/b.tsx:1:18: a report with no verdict, in a rule with FALSE rows"
        ),
        "{}",
        gained.stdout
    );
    let summary = std::fs::read_to_string(dir.join("gained.summary.tsv")).unwrap();
    assert!(
        summary.contains("solid/no-destructure\tcorpus\ttyped-project\t0\t1\t0\t1\t"),
        "{summary}"
    );
}

/// The ledger's rows for the typed pass's own reports (the FN audit's 15, all TRUE).
#[test]
fn the_ledger_holds_the_typed_pass_rows() {
    let ledger = std::fs::read_to_string(LEDGER).unwrap();
    let typed: Vec<&str> = ledger
        .lines()
        .filter(|line| line.ends_with("(FN audit 84021153a)"))
        .collect();
    assert_eq!(typed.len(), 15, "{typed:#?}");
    assert!(
        typed
            .iter()
            .all(|line| line.split('\t').nth(3) == Some("TRUE"))
    );
    // The typed pass's own check finds them by this note.
    assert!(typed.iter().all(|line| {
        line.split('\t')
            .nth(6)
            .is_some_and(|note| note.starts_with("typed pass only"))
    }));
    assert_eq!(
        typed
            .iter()
            .filter(|line| line.starts_with("solid/no-innerhtml\t"))
            .count(),
        10
    );
}

/// `delta-gate.mjs diff` over two typed-pass reports alone (`--sets typed`), against `ledger`.
fn typed_gate(name: &str, base: &str, head: &str, ledger: &str) -> Run {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("verdicts")
        .join("typed-health")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let app = dir.join("corpus").join("app@c1");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("a.tsx"), A_TSX).unwrap();
    std::fs::write(app.join("b.tsx"), B_TSX).unwrap();
    std::fs::write(dir.join("base.txt"), base).unwrap();
    std::fs::write(dir.join("head.txt"), head).unwrap();
    std::fs::write(dir.join("verdicts.tsv"), ledger).unwrap();
    let output = std::process::Command::new("node")
        .arg(GATE)
        .args(["diff", "-", "-"])
        .arg(dir.join("delta"))
        .args(["--sets", "typed", "--typed-base"])
        .arg(dir.join("base.txt"))
        .arg("--typed-head")
        .arg(dir.join("head.txt"))
        .arg("--verdicts")
        .arg(dir.join("verdicts.tsv"))
        .arg("--corpus")
        .arg(dir.join("corpus"))
        .output()
        .expect("run node");
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    Run {
        output,
        stdout,
        dir,
    }
}

/// The typed pass's own check, on the head alone, so a base equal to the head hides nothing: a
/// ledger row only the type layer reports (`typed pass only` in its note) must be reported by
/// the head (none of them reported: the type layer resolved nothing, and the gate fails even
/// when the base agrees), and a project the head could not check that the base did fails.
#[test]
fn the_typed_pass_fails_when_it_compares_nothing() {
    let ledger = format!(
        "{}solid/no-destructure\tapp/b.tsx\texport const C = ({{ c }}\tTRUE\t\t\ttyped pass only: a test row\n",
        ledger()
    );
    let typed_row = entry("c1", "b.tsx", ND, 1, 18, false);
    let unchecked = format!(
        "{PREFIX}app@c1:1:1 (unchecked)\n  solid-check failed: exit 101: panic\n  > \n  span 1:1-1:1\n"
    );

    // Reported on both sides: it passes, and the counts are printed.
    let ok = typed_gate("ok", &typed_row, &typed_row, &ledger);
    assert_eq!(status(&ok), Some(0), "{}{}", ok.stdout, stderr(&ok));
    assert!(
        ok.stdout
            .contains("found by the typed pass: base 1 of 1, head 1 of 1."),
        "{}",
        ok.stdout
    );

    // Reported on neither side (base == head): it fails.
    let vacuous = typed_gate("vacuous", "", "", &ledger);
    assert_eq!(
        status(&vacuous),
        Some(3),
        "{}{}",
        vacuous.stdout,
        stderr(&vacuous)
    );
    assert!(
        vacuous
            .stdout
            .contains("The typed pass FAILS its own check")
            && vacuous
                .stdout
                .contains("reports none of the ledger's 1 typed-only row(s)"),
        "{}",
        vacuous.stdout
    );

    // A project the head could not check, the base did: it fails, naming the project.
    let crashed = typed_gate(
        "crashed",
        &typed_row,
        &format!("{unchecked}{typed_row}"),
        &ledger,
    );
    assert_eq!(
        status(&crashed),
        Some(3),
        "{}{}",
        crashed.stdout,
        stderr(&crashed)
    );
    assert!(
        crashed
            .stdout
            .contains("- app@c1: the head's solid-check could not check it, the base's did"),
        "{}",
        crashed.stdout
    );

    // Left unchecked on both sides: named, not failed (the base's own state).
    let both = format!("{unchecked}{typed_row}");
    let kept = typed_gate("kept-unchecked", &both, &both, &ledger);
    assert_eq!(status(&kept), Some(0), "{}{}", kept.stdout, stderr(&kept));
    assert!(
        kept.stdout
            .contains("The head's typed pass left 1 project(s) unchecked: app@c1."),
        "{}",
        kept.stdout
    );
}
