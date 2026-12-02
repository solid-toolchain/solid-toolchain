//! Review fixes round 6 (rev4-pr38): what a live host (`--watch`, the language server, a Vite
//! dev server) cannot hear stays unknown or is checked again on each question, and the reads
//! the unchecked proof rests on hold for TypeScript 7's spellings. Each "checks" below was
//! recorded with `typescript@7.0.2` (`tsc -p <config> --noEmit`, TS18048 in the file; rev4-pr38
//! p03–p08, p13, w2, w4, w5).

mod support;

use std::time::Duration;

use solid_project::{JsPrograms, Resolver};
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const BAD: &str = "export function dup() { let unassigned; return unassigned.toFixed(); }\n";
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");
const CHECKING: &str = r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["src"] }"#;
const PLAIN: &str = r#"{ "compilerOptions": { "noEmit": true }, "include": ["src"] }"#;

/// The answer for `src/x.js` of a one-shot resolver over the fixture's root.
fn answer(fixture: &Fixture) -> JsPrograms {
    NodeResolver::new(ResolveOptions::default())
        .with_workspace(vec![fixture.root.clone()])
        .js_programs(&fixture.path("src/x.js"))
}

/// A resolver of a live host observing the fixture's root, comparing what it cannot hear on
/// every question (no refresh window: each step below edits, then asks at once).
fn live(fixture: &Fixture) -> NodeResolver {
    let root = fixture.root.clone();
    NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![root.clone()], vec![root])
        .with_refresh_window(Duration::ZERO)
}

/// The live answer for `src/x.js`, after the check a host makes before each update or
/// question (`refresh_programs`).
fn ask(resolver: &NodeResolver, fixture: &Fixture) -> JsPrograms {
    resolver.refresh_programs();
    resolver.js_programs(&fixture.path("src/x.js"))
}

/// L1a: an `extends` package that is not installed (a fresh clone before `pnpm install`): the
/// host cannot hear it arrive (no client reports `node_modules` events), so the search is
/// incomplete, never unchecked. Installed and setting nothing, it proves unchecked again.
#[test]
fn a_missing_extends_package_is_unknown() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "extends": "@late/cfg/tsconfig.json", "include": ["src"] }"#,
        ),
        ("src/x.js", BAD),
    ]);
    assert_ne!(answer(&fixture), JsPrograms::Unchecked);
    let resolver = live(&fixture);
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    // Installed, checking: never unchecked, with no event heard.
    fixture.write(
        "node_modules/@late/cfg/package.json",
        r#"{ "name": "@late/cfg" }"#,
    );
    fixture.write("node_modules/@late/cfg/tsconfig.json", CHECKING);
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    // Installed and plain: proven unchecked.
    fixture.write("node_modules/@late/cfg/tsconfig.json", PLAIN);
    assert_eq!(answer(&fixture), JsPrograms::Unchecked);
}

/// L1b: pnpm retargets a base package's link (`pnpm update`), and `package.json` is
/// unchanged. The link's target is checked on each question, and the lockfile is an input.
#[test]
fn a_retargeted_package_link_decides_again() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "extends": "@cfg/base/tsconfig.json", "include": ["src"] }"#,
        ),
        ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
        ("src/x.js", BAD),
        (
            "node_modules/.pnpm/@cfg+base@1/node_modules/@cfg/base/package.json",
            r#"{ "name": "@cfg/base", "version": "1.0.0" }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+base@1/node_modules/@cfg/base/tsconfig.json",
            r#"{ "compilerOptions": { "noEmit": true } }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+base@2/node_modules/@cfg/base/package.json",
            r#"{ "name": "@cfg/base", "version": "2.0.0" }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+base@2/node_modules/@cfg/base/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
        (
            "node_modules/@cfg/base",
            "@link ../.pnpm/@cfg+base@1/node_modules/@cfg/base",
        ),
    ]);
    let resolver = live(&fixture);
    assert_eq!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    // The lockfile is heard (the language server watches it; `--watch` and Vite see it).
    assert!(resolver.reads_config(&fixture.path("pnpm-lock.yaml")));
    for lockfile in ["package-lock.json", "yarn.lock", "bun.lock", "bun.lockb"] {
        assert!(resolver.reads_config(&fixture.path(lockfile)), "{lockfile}");
    }
    // The link retargeted, with no event: decided again on the next question.
    fixture.write(
        "node_modules/@cfg/base",
        "@link ../.pnpm/@cfg+base@2/node_modules/@cfg/base",
    );
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    // And back.
    fixture.write(
        "node_modules/@cfg/base",
        "@link ../.pnpm/@cfg+base@1/node_modules/@cfg/base",
    );
    assert_eq!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    // A file created in the package (the `extends` target appearing): decided again.
    fixture.write(
        "tsconfig.json",
        r#"{ "extends": "@cfg/base/strict.json", "include": ["src"] }"#,
    );
    let resolver = live(&fixture);
    assert_eq!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    fixture.write(
        "node_modules/.pnpm/@cfg+base@1/node_modules/@cfg/base/strict.json",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
    );
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
}

/// F4 (w2): `"extends": "./base"` while neither `base` nor `base.json` exists; a file named
/// `base` (no extension) created then is heard, and TypeScript reads it.
#[test]
fn an_extensionless_base_created_is_heard() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "extends": "./base", "include": ["src"] }"#,
        ),
        ("src/x.js", BAD),
    ]);
    let resolver = live(&fixture);
    assert_eq!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    fixture.write(
        "base",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
    );
    let base = fixture.path("base");
    assert!(resolver.reads_config(&base));
    resolver.invalidate(&[base.as_str()]);
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
}

/// F1 (p03–p05): TypeScript 7's scanner decodes escapes JSON does not have in a key (`\s`,
/// `\x4A`, a line continuation): such a key may spell `checkJs`.
#[test]
fn escapes_in_keys_are_never_unchecked() {
    for key in ["checkJ\\s", "check\\x4As", "check\\\nJs", "check\\u004As"] {
        let config = format!(
            r#"{{ "compilerOptions": {{ "allowJs": true, "{key}": true, "noEmit": true }}, "include": ["src"] }}"#
        );
        // Under a name the prefilter would otherwise skip (it names no option in plain text).
        let fixture = Fixture::new(&[GIT, ("cfg/data.json", &config), ("src/x.js", BAD)]);
        assert_ne!(answer(&fixture), JsPrograms::Unchecked, "{key:?}");
    }
    // An escape JSON has, in a value that names nothing: still unchecked.
    let fixture = Fixture::new(&[
        GIT,
        ("locales/en.json", r#"{ "greeting": "Hello\nworld é" }"#),
        ("tsconfig.json", PLAIN),
        ("src/x.js", BAD),
    ]);
    assert_eq!(answer(&fixture), JsPrograms::Unchecked);
}

/// F2, F3 (p06–p08, p13): the spellings TypeScript's command line takes: single-dash long
/// options (`-checkJs`, `-project`), any number of dashes (`--p`), a response file (`@file`),
/// and a path with an escape (`ts\ cfg`, not plain).
#[test]
fn script_spellings_are_followed() {
    for (script, files) in [
        ("tsc -checkJs -allowJs -noEmit src/x.js", vec![]),
        ("tsc -check\\u004as -allowJs -noEmit src/x.js", vec![]),
        ("tsc --p cfg/ts.cfg", vec![("cfg/ts.cfg", CHECKING)]),
        ("tsc -project cfg/ts.cfg", vec![("cfg/ts.cfg", CHECKING)]),
        ("tsc -PROJECT cfg/ts.cfg", vec![("cfg/ts.cfg", CHECKING)]),
        ("tsc ---build cfg/ts.cfg", vec![("cfg/ts.cfg", CHECKING)]),
        (
            "tsc @tsc.args",
            vec![("tsc.args", "--checkJs --allowJs --noEmit src/x.js\n")],
        ),
        ("tsc -p cfg/ts\\\\ cfg", vec![("cfg/ts cfg", CHECKING)]),
    ] {
        let manifest = format!(r#"{{ "name": "app", "scripts": {{ "typecheck": "{script}" }} }}"#);
        let mut all = vec![GIT, ("package.json", manifest.as_str()), ("src/x.js", BAD)];
        all.extend(files);
        let fixture = Fixture::new(&all);
        assert_ne!(answer(&fixture), JsPrograms::Unchecked, "{script}");
    }
    // A package name after `--filter` is no response file: still unchecked.
    for script in [
        "pnpm --filter @scope/app build",
        "npx @biomejs/biome check .",
    ] {
        let manifest = format!(r#"{{ "name": "app", "scripts": {{ "go": "{script}" }} }}"#);
        let fixture = Fixture::new(&[GIT, ("package.json", &manifest), ("src/x.js", BAD)]);
        assert_eq!(answer(&fixture), JsPrograms::Unchecked, "{script}");
    }
    // A response file created while watching is heard.
    let fixture = Fixture::new(&[
        GIT,
        (
            "package.json",
            r#"{ "name": "app", "scripts": { "typecheck": "tsc @tsc.args" } }"#,
        ),
        ("src/x.js", BAD),
    ]);
    let resolver = live(&fixture);
    assert_eq!(ask(&resolver, &fixture), JsPrograms::Unchecked);
    fixture.write("tsc.args", "--checkJs --allowJs src/x.js\n");
    let args = fixture.path("tsc.args");
    assert!(resolver.reads_config(&args));
    resolver.invalidate(&[args.as_str()]);
    assert_ne!(ask(&resolver, &fixture), JsPrograms::Unchecked);
}

/// rev5-pr38 P1: a live host's checks of what it cannot hear (here a config created in an
/// ancestor of the observed repository) are throttled: within the refresh window of the last
/// check the answer is that check's, and the first question after the window sees the edit.
#[test]
fn what_a_live_host_cannot_hear_is_checked_once_per_window() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let x = fixture.path("repo/src/x.js");
    let host = |window: Duration| {
        NodeResolver::new(ResolveOptions::default())
            .with_observed_workspace(vec![repo.clone()], vec![repo.clone()])
            .with_refresh_window(window)
    };
    let ask = |resolver: &NodeResolver| {
        resolver.refresh_programs();
        resolver.js_programs(&x)
    };
    let held = host(Duration::from_secs(3600));
    let short = host(Duration::from_millis(100));
    assert_eq!(ask(&held), JsPrograms::Unchecked);
    assert_eq!(ask(&short), JsPrograms::Unchecked);
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    // Within the window: the last check's answer, not a new comparison per question.
    assert!(!held.refresh_programs());
    assert_eq!(ask(&held), JsPrograms::Unchecked);
    // Past it: compared again, and the config is read.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ask(&short), JsPrograms::Checked);
}

/// rev5-pr38 P1: an ancestor directory is listed again only when its times moved. Once they
/// are settled (older than the file system's granularity) an unchanged directory costs one
/// `stat`; a config created there moves them, and on Unix setting its modification time back
/// still moves its status-change time, so the creation is never missed.
#[test]
fn an_ancestor_listed_by_its_times_still_hears_a_creation() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let x = fixture.path("repo/src/x.js");
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![repo.clone()], vec![repo])
        .with_refresh_window(Duration::ZERO);
    let ask = || {
        resolver.refresh_programs();
        resolver.js_programs(&x)
    };
    assert_eq!(ask(), JsPrograms::Unchecked);
    // Let the fixture's directories settle, then check twice: listed once, kept by times.
    std::thread::sleep(Duration::from_millis(3_200));
    assert_eq!(ask(), JsPrograms::Unchecked);
    assert_eq!(ask(), JsPrograms::Unchecked);
    #[cfg(unix)]
    let before = std::fs::metadata(&fixture.root)
        .unwrap()
        .modified()
        .unwrap();
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    #[cfg(unix)]
    std::fs::File::open(&fixture.root)
        .unwrap()
        .set_modified(before)
        .unwrap();
    assert_eq!(ask(), JsPrograms::Checked);
    fixture.remove("tsconfig.json");
    assert_eq!(ask(), JsPrograms::Unchecked);
}

/// rev5-pr38 P1: while a live host asks, a keeper compares off its thread every half window,
/// so a change is known before the window ends: here a question within the window of the last
/// comparison on the host's thread already sees the config created in the ancestor.
#[test]
fn the_keeper_sees_a_change_within_the_window() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let x = fixture.path("repo/src/x.js");
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![repo.clone()], vec![repo])
        .with_refresh_window(Duration::from_secs(4));
    let ask = || {
        resolver.refresh_programs();
        resolver.js_programs(&x)
    };
    // The first question reads the programs; the next starts the keeper.
    assert_eq!(ask(), JsPrograms::Unchecked);
    assert_eq!(ask(), JsPrograms::Unchecked);
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    // The keeper compares at 2 s; the window of the read ends at 4 s.
    std::thread::sleep(Duration::from_millis(3_000));
    assert!(resolver.refresh_programs());
    assert_eq!(resolver.js_programs(&x), JsPrograms::Checked);
}

/// rev5-pr38 P1: `--watch` begins the comparison at a batch's first event
/// (`NodeResolver::begin_refresh`); the update waits for it and answers with it.
#[test]
fn a_comparison_begun_at_the_batch_start_answers_the_update() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let x = fixture.path("repo/src/x.js");
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![repo.clone()], vec![repo])
        .with_refresh_window(Duration::from_millis(50));
    assert_eq!(resolver.js_programs(&x), JsPrograms::Unchecked);
    // Nothing read yet, then nothing changed: a begun comparison answers fresh.
    std::thread::sleep(Duration::from_millis(100));
    resolver.begin_refresh();
    assert!(!resolver.refresh_programs());
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    std::thread::sleep(Duration::from_millis(100));
    resolver.begin_refresh();
    assert!(resolver.refresh_programs());
    assert_eq!(resolver.js_programs(&x), JsPrograms::Checked);
}

/// rev6-pr38 W1: a comparison begun at a batch the host then skipped (a `.css` save) does not
/// answer a later update: begun longer than the window ago, it is compared again.
#[test]
fn a_comparison_begun_long_ago_does_not_answer_the_update() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let x = fixture.path("repo/src/x.js");
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![repo.clone()], vec![repo])
        .with_refresh_window(Duration::from_millis(50));
    assert_eq!(resolver.js_programs(&x), JsPrograms::Unchecked);
    std::thread::sleep(Duration::from_millis(100));
    // The skipped batch begins a comparison nothing waits for.
    resolver.begin_refresh();
    std::thread::sleep(Duration::from_millis(100));
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    assert!(resolver.refresh_programs());
    assert_eq!(resolver.js_programs(&x), JsPrograms::Checked);
}
