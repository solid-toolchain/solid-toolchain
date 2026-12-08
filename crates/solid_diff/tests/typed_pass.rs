//! The delta gate's typed corpus pass (`scripts/delta-gate.mjs`'s `typed-projects` and `typed`;
//! `delta-gate.sh --only typed`), on a hand-made corpus and a stub `solid-check` (a shell script
//! that answers `--list-rules`, logs its arguments and prints canned JSON), so nothing is built:
//!
//! - `typed-projects` copies each complete checkout without `.git` and `node_modules`, links
//!   Solid's three packages, gives it an empty `.git`, keeps a copy across runs and removes the
//!   copy of a checkout the corpus no longer holds;
//! - `typed` runs the binary in each project with every shipped rule the preset leaves off on,
//!   and writes checks.rs's report format keyed as the corpus: byte columns (a multi-byte
//!   character before a report), the span, fixes and edits; only the files under the source's
//!   `include` prefixes and outside skipped directories; an `(unchecked-files)` line per project,
//!   and `(unchecked)` for a project the binary could not check.

use std::path::{Path, PathBuf};
use std::process::Command;

const GATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/delta-gate.mjs");
const PREFIX: &str = "packages/compiler/corpus/.cache/";

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("typed-pass")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn node(args: &[&Path]) -> std::process::Output {
    let output = Command::new("node")
        .arg(GATE)
        .args(args)
        .output()
        .expect("run node");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// A corpus of `app@c1` (complete: `src/a.tsx`, `dist/b.tsx`, `.git/`, `node_modules/x/`),
/// `lib@c2` (complete, `src/l.tsx`) and `partial@c3` (no `.corpus-complete`), and Solid's
/// packages in a `node_modules`.
fn corpus(root: &Path) -> (PathBuf, PathBuf) {
    let corpus = root.join("corpus");
    write(&corpus.join("app@c1/.corpus-complete"), "");
    write(&corpus.join("app@c1/src/a.tsx"), A_TSX);
    write(&corpus.join("app@c1/dist/b.tsx"), A_TSX);
    write(&corpus.join("app@c1/.git/HEAD"), "ref");
    write(&corpus.join("app@c1/node_modules/x/index.js"), "");
    write(&corpus.join("lib@c2/.corpus-complete"), "");
    write(&corpus.join("lib@c2/src/l.tsx"), "export {};\n");
    write(&corpus.join("partial@c3/src/p.tsx"), "export {};\n");
    let modules = root.join("node_modules");
    for package in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        write(&modules.join(package).join("package.json"), "{}");
    }
    (corpus, modules)
}

/// `é` (two bytes) before the report on its line: its column counts bytes, as checks.rs's
/// report does.
const A_TSX: &str = "// a\nconst é = <div innerHTML={h} />;\n";

#[test]
fn typed_projects_copies_links_and_prunes() {
    let root = dir("projects");
    let (corpus, modules) = corpus(&root);
    let out = root.join("out");
    write(&out.join("old@c0/.git/typed-project"), "");
    node(&[
        Path::new("typed-projects"),
        &corpus,
        &out,
        Path::new("--node-modules"),
        &modules,
    ]);
    let app = out.join("app@c1");
    assert!(app.join("src/a.tsx").is_file());
    assert!(app.join(".git").is_dir() && !app.join(".git/HEAD").exists());
    assert!(!app.join("node_modules/x").exists());
    for package in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        let link = app.join("node_modules").join(package);
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert!(link.join("package.json").is_file());
    }
    assert!(out.join("lib@c2/src/l.tsx").is_file());
    assert!(!out.join("partial@c3").exists(), "an incomplete checkout");
    assert!(
        !out.join("old@c0").exists(),
        "a checkout the corpus no longer holds"
    );
    // Kept on a second run: a file written in the copy stays; Solid is linked again from the
    // `node_modules` given now (a reinstall that moved it leaves no dangling link).
    write(&app.join("marker"), "");
    let moved = root.join("node_modules-moved");
    std::fs::rename(&modules, &moved).unwrap();
    assert!(!app.join("node_modules/solid-js/package.json").exists());
    let output = node(&[
        Path::new("typed-projects"),
        &corpus,
        &out,
        Path::new("--node-modules"),
        &moved,
    ]);
    assert!(app.join("marker").exists());
    for package in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        assert!(
            app.join("node_modules")
                .join(package)
                .join("package.json")
                .is_file()
        );
    }
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("0 made, 2 kept"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The stub: `--list-rules` lists a shipped rule on in the preset, one off in it (`-`) and one
/// not shipped; a check logs its arguments, and prints `$PWD/answer.json` (exit 1, as with an
/// error reported) or fails (exit 2) where there is none.
const STUB: &str = r#"#!/usr/bin/env bash
if [ "$1" = --list-rules ]; then
  cat <<'LIST'
rule                     rec   ts    v2    v2-strict status
solid/on-rule            error error error error     a rule on in every preset
solid/off-rule           -     -     -     -         a shipped rule the preset leaves out
solid/unshipped          off   off   off   off       not shipped: future (off in every preset)
LIST
  exit 0
fi
echo "$PWD $*" >> "$STUB_LOG"
if [ -e answer.json ]; then cat answer.json; exit 1; fi
echo "cannot read the project" >&2
exit 2
"#;

#[test]
fn typed_writes_the_corpus_report() {
    let root = dir("typed");
    let (corpus, modules) = corpus(&root);
    let out = root.join("out");
    node(&[
        Path::new("typed-projects"),
        &corpus,
        &out,
        Path::new("--node-modules"),
        &modules,
    ]);
    let bin = root.join("solid-check");
    write(&bin, STUB);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // `dist/b.tsx` is a skipped directory, `other/c.tsx` outside `include`.
    let start = A_TSX.find("<div").unwrap();
    let attribute = A_TSX.find("innerHTML").unwrap();
    let end = A_TSX.find(" />").unwrap() + 3;
    write(
        &out.join("app@c1/answer.json"),
        &format!(
            r#"{{"files":[
              {{"path":"src/a.tsx","diagnostics":[
                {{"rule":"solid/no-innerhtml","message":"a\nmessage","start":{attribute},"end":{end},"suggestions":[
                  {{"message":"remove it","edits":[{{"start":{start},"end":{end},"replacement":"<div />"}}]}}]}}]}},
              {{"path":"dist/b.tsx","diagnostics":[{{"rule":"solid/x","message":"m","start":0,"end":1,"suggestions":[]}}]}},
              {{"path":"other/c.tsx","diagnostics":[{{"rule":"solid/x","message":"m","start":0,"end":1,"suggestions":[]}}]}}
            ],"checked":3,"unchecked":1}}"#
        ),
    );
    let sources = root.join("sources.json");
    write(
        &sources,
        r#"{"sources":[{"name":"app","include":["src","dist"]},{"name":"lib","include":[""]}]}"#,
    );
    let report = root.join("report.txt");
    let log = root.join("stub.log");
    let output = Command::new("node")
        .arg(GATE)
        .arg("typed")
        .arg(&bin)
        .arg(&out)
        .arg(&report)
        .arg("--sources")
        .arg(&sources)
        .env("STUB_LOG", &log)
        .output()
        .expect("run node");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = std::fs::read_to_string(&report).unwrap();
    let app = format!("{PREFIX}app@c1");
    let lib = format!("{PREFIX}lib@c2");
    // `é` is two bytes: the attribute's column is its byte offset in the line, plus one.
    let column = attribute - A_TSX.find('\n').unwrap();
    let start_column = start - A_TSX.find('\n').unwrap();
    let end_column = end - A_TSX.find('\n').unwrap();
    assert_eq!(
        report,
        format!(
            "{app}:1:1 (unchecked-files)\n  1 of 3 files left unchecked (an unattested staticMarker or builtIns)\n  > \n  span 1:1-1:1\n\
             {app}/src/a.tsx:2:{column} solid/no-innerhtml\n  a\\nmessage\n  > innerHTML={{h}} />\n  span 2:{column}-2:{end_column}\n\
             \x20 fix remove it\n    edit 2:{start_column}-2:{end_column} \"<div />\"\n\
             {lib}:1:1 (unchecked)\n  solid-check failed: exit 2: cannot read the project\n  > \n  span 1:1-1:1\n"
        )
    );
    // Every shipped rule the preset leaves off is turned on; the config is the gate's.
    let log = std::fs::read_to_string(&log).unwrap();
    let line = log.lines().next().unwrap();
    assert!(
        line.contains(". --format json --no-cache --config "),
        "{line}"
    );
    assert!(line.ends_with("--rule solid/off-rule=warn"), "{line}");
    assert!(
        !log.contains("unshipped") && !log.contains("on-rule"),
        "{log}"
    );
    assert_eq!(log.lines().count(), 2, "{log}");
}
