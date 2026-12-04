//! Review fixes round 5 (rev3-pr38): the proof that no config of the workspace sets `checkJs`
//! fails closed. A file the search cannot read with certainty (not UTF-8, duplicate keys, not
//! clean JSONC), a config `tsc -p` opens under another name (`tsconfig.jsonc`, an extensionless
//! `tsconfig`, a path a `package.json` script names), an `extends` reached through a pnpm
//! symbolic link or written with backslashes, all leave a JavaScript file's coverage unknown
//! rather than unchecked; and a live host decides it again after a directory event or a cache
//! tag's removal. Each "checks" below was recorded with `typescript@7.0.2` (`tsc -p <config>
//! --noEmit`, TS18048 in the file; rev3-pr38 n01–n12b, w02, w03).

mod support;

use std::path::PathBuf;

use solid_project::{Checks, JsPrograms, Project, Resolver, TypeScope};
use solid_resolve::{NodeResolver, ResolveOptions, WalkedJson};
use support::Fixture;

const BAD: &str = "export function dup() { let unassigned; return unassigned.toFixed(); }\n";
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");
const CHECKING: &str = r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["src"] }"#;
const PLAIN: &str = r#"{ "compilerOptions": { "noEmit": true }, "include": ["src"] }"#;
const CACHEDIR_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

/// The answer for `src/x.js` of a resolver over the fixture's root (the CLI's walk given too
/// when `walked`).
fn answer(fixture: &Fixture, walked: bool) -> JsPrograms {
    let resolver = NodeResolver::new(ResolveOptions::default());
    let resolver = if walked {
        resolver.with_walked_workspace(cli_walk(&fixture.root), None)
    } else {
        resolver.with_workspace(vec![fixture.root.clone()])
    };
    resolver.js_programs(&fixture.path("src/x.js"))
}

/// What `solid-check`'s own walk lists: every file the ignore rules leave whose name the
/// coverage reads ([`solid_resolve::is_json_name`]), less `node_modules`.
fn cli_walk(root: &std::path::Path) -> WalkedJson {
    let json = ignore::WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules")
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .filter(|entry| solid_resolve::is_json_name(entry.file_name()))
        .map(ignore::DirEntry::into_path)
        .collect();
    WalkedJson {
        root: root.to_owned(),
        json,
    }
}

/// Both hosts' answers (the CLI with its walk, the native ones without).
fn answers(fixture: &Fixture) -> [JsPrograms; 2] {
    [answer(fixture, false), answer(fixture, true)]
}

fn write_bytes(fixture: &Fixture, relative: &str, bytes: &[u8]) {
    let path = fixture.root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn utf16le(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

/// (1) A file not read with certainty: not UTF-8 (a UTF-16 save, one Latin-1 byte), duplicate
/// keys at any level, or not clean JSONC. Each names `checkJs`, so it may set it.
#[test]
fn an_uncertain_read_is_never_unchecked() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        // n04: Windows PowerShell 5's `>`.
        ("UTF-16LE with a BOM", utf16le(CHECKING)),
        (
            "UTF-16BE with a BOM",
            [0xFE, 0xFF]
                .into_iter()
                .chain(CHECKING.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
        ),
        // n05.
        (
            "a Latin-1 byte in a comment",
            [b"// caf\xe9\n".as_slice(), CHECKING.as_bytes()].concat(),
        ),
        // n07, n07b: TypeScript merges both objects.
        (
            "duplicate compilerOptions, checkJs first",
            br#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "compilerOptions": { "noEmit": true }, "include": ["src"] }"#.to_vec(),
        ),
        (
            "duplicate compilerOptions, checkJs last",
            br#"{ "compilerOptions": { "noEmit": true }, "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#.to_vec(),
        ),
        (
            "a duplicate key deeper down",
            br#"{ "compilerOptions": { "checkJs": false, "paths": { "a": ["x"], "a": ["y"] } }, "include": ["src"] }"#.to_vec(),
        ),
        (
            "keys equal in another case",
            br#"{ "compilerOptions": { "checkJs": false, "CHECKJS": true, "allowJs": true } }"#.to_vec(),
        ),
        (
            "not clean JSONC (TypeScript's parser reads it)",
            br#"{ "compilerOptions": { "checkJs": false }, "compilerOptions" { "checkJs": true } }"#.to_vec(),
        ),
    ];
    for (name, bytes) in cases {
        let fixture = Fixture::new(&[GIT, ("src/x.js", BAD)]);
        write_bytes(&fixture, "tsconfig.json", &bytes);
        for found in answers(&fixture) {
            assert_ne!(found, JsPrograms::Unchecked, "{name}");
        }
        // Under another name too: any JSON file of the repository is read.
        let fixture = Fixture::new(&[GIT, ("src/x.js", BAD)]);
        write_bytes(&fixture, "configs/project.json", &bytes);
        for found in answers(&fixture) {
            assert_ne!(found, JsPrograms::Unchecked, "{name} (project.json)");
        }
    }
    // A UTF-8 BOM is read (n06), and a clean file that sets nothing still proves unchecked.
    let fixture = Fixture::new(&[GIT, ("src/x.js", BAD)]);
    write_bytes(
        &fixture,
        "tsconfig.json",
        &[b"\xEF\xBB\xBF".as_slice(), PLAIN.as_bytes()].concat(),
    );
    assert_eq!(answers(&fixture), [JsPrograms::Unchecked; 2]);
    // Clean JSONC (comments, trailing commas: what editors write) is read, not uncertain.
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            "{\n  // The app.\n  \"extends\": \"./base.json\",\n  \"compilerOptions\": { \"checkJs\": false, /* off */ },\n  \"include\": [\"src\",],\n}\n",
        ),
        (
            "base.json",
            r#"{ "compilerOptions": { "strict": true, }, }"#,
        ),
        ("src/x.js", BAD),
    ]);
    assert_eq!(answers(&fixture), [JsPrograms::Unchecked; 2]);
}

/// (4) A config `tsc -p` opens under another name: `tsconfig.jsonc` (n01), an extensionless
/// `tsconfig` (n02), any `tsconfig*`/`jsconfig*` file; and a path a `package.json` script
/// passes to `-p`/`--project`/`-b` (n03).
#[test]
fn configs_of_other_names_are_read() {
    for name in [
        "tsconfig.jsonc",
        "tsconfig",
        "tsconfig.check",
        "jsconfig.json5",
        "configs/TSCONFIG.JSONC",
    ] {
        let fixture = Fixture::new(&[GIT, (name, CHECKING), ("src/x.js", BAD)]);
        for found in answers(&fixture) {
            assert_ne!(found, JsPrograms::Unchecked, "{name}");
        }
        // Setting nothing, it proves nothing checked.
        let fixture = Fixture::new(&[GIT, (name, PLAIN), ("src/x.js", BAD)]);
        assert_eq!(answers(&fixture), [JsPrograms::Unchecked; 2], "{name}");
    }
    for script in [
        "tsc -p configs/check.cfg",
        "tsc --noEmit --project configs/check.cfg",
        "tsc -b configs/check.cfg && vite build",
        "vue-tsc -p ./configs/check.cfg --noEmit",
        "tsc -p configs",
        // Double quotes around a path that expands nothing: the path.
        "tsc -p \\\"configs/check.cfg\\\"",
    ] {
        let manifest = format!(r#"{{ "name": "app", "scripts": {{ "typecheck": "{script}" }} }}"#);
        let fixture = Fixture::new(&[
            GIT,
            ("package.json", &manifest),
            ("configs/check.cfg", CHECKING),
            ("configs/tsconfig.json", CHECKING),
            ("src/x.js", BAD),
        ]);
        // `configs/tsconfig.json` is read anyway: remove it unless the script names the folder.
        if !script.ends_with("configs") {
            fixture.remove("configs/tsconfig.json");
        }
        for found in answers(&fixture) {
            assert_ne!(found, JsPrograms::Unchecked, "{script}");
        }
    }
    // A path the search cannot follow (a variable, a single quote `cmd.exe` keeps, a
    // substitution): it may name any file.
    for script in [
        "tsc -p $TSCONFIG",
        "tsc -p 'configs/x.cfg'",
        "tsc -p \\\"$DIR/x.cfg\\\"",
        "tsc --project=`pwd`/x",
    ] {
        let manifest = format!(r#"{{ "name": "app", "scripts": {{ "typecheck": "{script}" }} }}"#);
        let fixture = Fixture::new(&[GIT, ("package.json", &manifest), ("src/x.js", BAD)]);
        for found in answers(&fixture) {
            assert_ne!(found, JsPrograms::Unchecked, "{script}");
        }
    }
    // A script naming a config that sets nothing, or none at all: still unchecked.
    for script in ["tsc -p configs/plain.cfg", "vite build", "tsc --noEmit"] {
        let manifest = format!(r#"{{ "name": "app", "scripts": {{ "typecheck": "{script}" }} }}"#);
        let fixture = Fixture::new(&[
            GIT,
            ("package.json", &manifest),
            ("configs/plain.cfg", PLAIN),
            ("src/x.js", BAD),
        ]);
        assert_eq!(answers(&fixture), [JsPrograms::Unchecked; 2], "{script}");
    }
}

/// (2) n11, pnpm's strict layout: `@cfg/base` is a link into `.pnpm`, and its config extends
/// `@cfg/strict`, installed only beside it there. TypeScript resolves the second `extends`
/// from the real path.
#[test]
fn a_package_base_resolves_from_its_real_path() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "extends": "@cfg/base/tsconfig.json", "include": ["src"] }"#,
        ),
        ("src/x.js", BAD),
        (
            "node_modules/.pnpm/@cfg+base@1.0.0/node_modules/@cfg/base/package.json",
            r#"{ "name": "@cfg/base", "version": "1.0.0" }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+base@1.0.0/node_modules/@cfg/base/tsconfig.json",
            r#"{ "extends": "@cfg/strict/tsconfig.json", "compilerOptions": { "noEmit": true } }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+strict@1.0.0/node_modules/@cfg/strict/package.json",
            r#"{ "name": "@cfg/strict", "version": "1.0.0" }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+strict@1.0.0/node_modules/@cfg/strict/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
        (
            "node_modules/.pnpm/@cfg+base@1.0.0/node_modules/@cfg/strict",
            "@link ../../../@cfg+strict@1.0.0/node_modules/@cfg/strict",
        ),
        (
            "node_modules/@cfg/base",
            "@link ../.pnpm/@cfg+base@1.0.0/node_modules/@cfg/base",
        ),
    ]);
    for found in answers(&fixture) {
        assert_ne!(found, JsPrograms::Unchecked);
    }
}

/// (3) n12b: a relative `extends` written with backslashes, to a base outside the repository.
#[test]
fn a_backslash_extends_is_followed() {
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        (
            "repo/tsconfig.json",
            r#"{ "extends": "..\\out\\base.json", "include": ["src"] }"#,
        ),
        ("repo/src/x.js", BAD),
        (
            "out/base.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
    ]);
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_workspace(vec![fixture.root.join("repo")]);
    assert_ne!(
        resolver.js_programs(&fixture.path("repo/src/x.js")),
        JsPrograms::Unchecked
    );
    // The same base setting nothing: followed, still unchecked.
    fixture.write(
        "out/base.json",
        r#"{ "compilerOptions": { "noEmit": true } }"#,
    );
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_workspace(vec![fixture.root.join("repo")]);
    assert_eq!(
        resolver.js_programs(&fixture.path("repo/src/x.js")),
        JsPrograms::Unchecked
    );
}

/// (6) `CACHEDIR.TAG` marks a cache only with the specification's signature (c07, c03u), and
/// the CLI (with its walk) and the native hosts answer alike when the cache is not ignored.
#[test]
fn a_cache_needs_its_signature_and_hosts_agree() {
    let includer = r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["../src"] }"#;
    for tag in ["", "not a cache\n", CACHEDIR_TAG] {
        let fixture = Fixture::new(&[
            GIT,
            ("gen/CACHEDIR.TAG", tag),
            ("gen/tsconfig.json", includer),
            ("src/x.js", BAD),
        ]);
        let [native, cli] = answers(&fixture);
        assert_eq!(native, cli, "tag {tag:?}");
        assert_ne!(native, JsPrograms::Unchecked, "tag {tag:?}");
    }
    // Unsigned, its files are not inside a cache: a plain config there proves them unchecked.
    let fixture = Fixture::new(&[
        GIT,
        ("gen/CACHEDIR.TAG", ""),
        ("gen/tsconfig.json", PLAIN),
        ("gen/src/y.js", BAD),
        ("src/x.js", BAD),
    ]);
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    assert_eq!(
        resolver.js_programs(&fixture.path("gen/src/y.js")),
        JsPrograms::Unchecked
    );
}

/// A live project over the fixture's root, observing it (`--watch`, the language server).
fn live(fixture: &Fixture) -> Project<NodeResolver> {
    let root = fixture.root.clone();
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![root.clone()], vec![root])
        .with_refresh_window(std::time::Duration::ZERO);
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    project
}

/// Whether a host passes an event at `path` on ([`Resolver::reads_config`], the filter of
/// `--watch`, the language server and `invalidateConfigs`).
fn heard(project: &Project<NodeResolver>, path: &str) -> bool {
    project.graph().resolver().reads_config(path)
}

/// (5) w02: a directory holding a checking config moved into the tree (one event, for the
/// directory), then out again; w03: `CACHEDIR.TAG` removed and added back.
#[test]
fn a_directory_event_decides_again() {
    let fixture = Fixture::new(&[
        GIT,
        ("src/x.js", BAD),
        (
            "../stage-cfg/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["../src"] }"#,
        ),
    ]);
    let stage: PathBuf = fixture.root.join("../stage-cfg");
    let mut project = live(&fixture);
    let x = fixture.path("src/x.js");
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    let cfg = fixture.root.join("cfg");
    std::fs::rename(&stage, &cfg).unwrap();
    let event = cfg.to_string_lossy().into_owned();
    assert!(heard(&project, &event), "the moved directory is heard");
    project.invalidate(&[event.as_str()]);
    assert_ne!(project.programs(&x), TypeScope::Unchecked);
    std::fs::rename(&cfg, &stage).unwrap();
    assert!(heard(&project, &event), "the removed directory is heard");
    project.invalidate(&[event.as_str()]);
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    // A directory named like a source file (`vendor.js/`): still a directory.
    let vendor = fixture.root.join("vendor.js");
    std::fs::rename(&stage, &vendor).unwrap();
    let event = vendor.to_string_lossy().into_owned();
    assert!(
        heard(&project, &event),
        "the moved vendor.js directory is heard"
    );
    project.invalidate(&[event.as_str()]);
    assert_ne!(project.programs(&x), TypeScope::Unchecked);
    std::fs::rename(&vendor, &stage).unwrap();
    assert!(heard(&project, &event));
    project.invalidate(&[event.as_str()]);
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    let _ = std::fs::remove_dir_all(&stage);

    // w03: a tagged `gen/` whose config includes `../src`.
    let fixture = Fixture::new(&[
        GIT,
        ("src/x.js", BAD),
        ("gen/CACHEDIR.TAG", CACHEDIR_TAG),
        (
            "gen/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["../src"] }"#,
        ),
        (".gitignore", "gen/\n"),
    ]);
    let mut project = live(&fixture);
    let x = fixture.path("src/x.js");
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    let tag = fixture.path("gen/CACHEDIR.TAG");
    fixture.remove("gen/CACHEDIR.TAG");
    assert!(heard(&project, &tag));
    project.invalidate(&[tag.as_str()]);
    assert_ne!(project.programs(&x), TypeScope::Unchecked);
    fixture.write("gen/CACHEDIR.TAG", CACHEDIR_TAG);
    assert!(heard(&project, &tag));
    project.invalidate(&[tag.as_str()]);
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
}

/// (6) N3: a JSON write in a gitignored build directory that sets nothing before or after
/// (`.next/cache/*.json`) changes nothing the search read, so it is not heard and the programs
/// are not read again; one that starts naming `checkJs` is.
#[test]
fn an_inert_json_write_is_not_heard() {
    let fixture = Fixture::new(&[
        GIT,
        (".gitignore", ".next/\n"),
        (".next/cache/old.json", r#"{ "a": 1 }"#),
        ("src/x.js", BAD),
    ]);
    let mut project = live(&fixture);
    let x = fixture.path("src/x.js");
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    let resolver = project.graph().resolver();
    for (path, text) in [
        (".next/cache/old.json", r#"{ "a": 2 }"#),
        (".next/cache/new.json", r#"{ "b": 1 }"#),
        (".next/cache/new.json", r#"{ "b": 2 }"#),
    ] {
        fixture.write(path, text);
        assert!(!resolver.reads_config(&fixture.path(path)), "{path}");
    }
    // An empty directory created there: nothing in it to read.
    std::fs::create_dir_all(fixture.root.join(".next/cache/fresh")).unwrap();
    assert!(!resolver.reads_config(&fixture.path(".next/cache/fresh")));
    // A file the search skipped answers through it: proof that nothing was read again.
    fixture.write("tsconfig.json", CHECKING);
    project.invalidate(&[fixture.path(".next/cache/new.json").as_str()]);
    assert_eq!(project.programs(&x), TypeScope::Unchecked);
    // Naming `checkJs` now: heard, and decided again.
    fixture.write(
        ".next/cache/new.json",
        r#"{ "compilerOptions": { "checkJs": true } }"#,
    );
    let new = fixture.path(".next/cache/new.json");
    assert!(heard(&project, &new));
    project.invalidate(&[new.as_str()]);
    assert_ne!(project.programs(&x), TypeScope::Unchecked);
}

/// r08: a directory (or a file) the search cannot read may hold a config: never unchecked.
#[cfg(unix)]
#[test]
fn an_unreadable_directory_or_file_is_never_unchecked() {
    use std::os::unix::fs::PermissionsExt;
    let set = |path: &std::path::Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    for (unreadable, hidden) in [
        ("tools", false),
        ("tools", true),
        ("tools/tsconfig.json", false),
    ] {
        let fixture = Fixture::new(&[GIT, ("tools/tsconfig.json", PLAIN), ("src/x.js", BAD)]);
        if hidden {
            fixture.write(".gitignore", "tools/\n");
        }
        let path = fixture.root.join(unreadable);
        set(&path, 0o000);
        if std::fs::read_dir(&path).is_ok() || std::fs::read(&path).is_ok() {
            // Running as root: nothing is unreadable.
            set(&path, 0o755);
            return;
        }
        let found = answers(&fixture);
        set(&path, 0o755);
        for found in found {
            assert_ne!(
                found,
                JsPrograms::Unchecked,
                "{unreadable} (ignored: {hidden})"
            );
        }
    }
}
