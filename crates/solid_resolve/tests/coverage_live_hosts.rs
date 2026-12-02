//! Review fixes round 6 (rev4-pr38): what a live host (`--watch`, the language server, a Vite
//! dev server) cannot hear stays unknown or is checked again on each question, and the reads
//! the unchecked proof rests on hold for TypeScript 7's spellings. Each "checks" below was
//! recorded with `typescript@7.0.2` (`tsc -p <config> --noEmit`, TS18048 in the file; rev4-pr38
//! p03–p08, p13, w2, w4, w5).

mod support;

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

/// A resolver of a live host observing the fixture's root.
fn live(fixture: &Fixture) -> NodeResolver {
    let root = fixture.root.clone();
    NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![root.clone()], vec![root])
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
