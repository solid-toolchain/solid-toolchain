//! The type layer's universe (`Resolver::program_configs`, ARCHITECTURE.md D12): every config of
//! the workspace whose `extends` chain may set `checkJs`, whatever its name, and whether those
//! are all the programs that can check a file (the search complete and certain). The type layer
//! opens their projects to answer `Ask::Checked`; with `complete`, a file none of them holds is
//! proven unchecked. Each layout's checking configs were confirmed with `typescript@7.0.2`
//! (`tsc -p <config> --noEmit`, a JavaScript file counted checked when it reports TS2339 there).

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;
mod support;

use solid_project::Resolver;
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const BAD: &str = "const n = 1; n.foo;\nexport {};\n";
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");

/// A layout's files (`path`, `text`).
type Files<'a> = Vec<(&'a str, &'a str)>;

/// A named layout and what it expects.
type Case<'a, T> = (&'a str, Files<'a>, T);

/// A measured layout: its name, its `n`, and how to write it at a size.
type Layout = (&'static str, usize, fn(usize) -> Vec<(String, String)>);

/// The universe of a repository holding `files` (`.git` added unless `git` is false): the
/// configs relative to the root, and whether it is complete.
fn universe(files: &[(&str, &str)], git: bool) -> Option<(Vec<String>, bool)> {
    let mut all = files.to_vec();
    if git {
        all.push(GIT);
    }
    let fixture = Fixture::new(&all);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![fixture.root.clone()]);
    let configs = resolver.program_configs()?;
    let prefix = format!("{}/", fixture.path(""));
    let prefix = prefix.trim_end_matches('/').to_owned() + "/";
    Some((
        configs
            .configs
            .iter()
            .map(|config| config.strip_prefix(&prefix).unwrap_or(config).to_owned())
            .collect(),
        configs.complete,
    ))
}

fn names(list: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = list.iter().map(|name| (*name).to_owned()).collect();
    names.sort();
    names
}

/// Every layout of the coverage gaps (gate2-pr32 §1): the configs a checking program can be
/// opened from are listed, whatever their name, through `extends` and `references`, and only
/// those whose chain may set `checkJs`.
#[test]
fn every_config_that_may_check_is_listed() {
    let cases: Vec<Case<'_, Vec<&str>>> = vec![
        (
            "a sibling directory's program",
            vec![
                (
                    "app/tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
                ),
                ("app/src/main.js", "import '../../lib/util.js';\n"),
                ("lib/util.js", BAD),
            ],
            vec!["app/tsconfig.json"],
        ),
        (
            "a solution's referenced projects (tsc: a checks, b does not)",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./packages/a" }, { "path": "./packages/b" }] }"#,
                ),
                (
                    "packages/a/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
                ),
                (
                    "packages/b/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true }, "include": ["src"] }"#,
                ),
                ("packages/a/src/x.js", BAD),
                ("packages/b/src/y.js", BAD),
            ],
            vec!["packages/a/tsconfig.json"],
        ),
        (
            "a named tsconfig.app.json",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.node.json" }] }"#,
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
                ),
                (
                    "tsconfig.node.json",
                    r#"{ "compilerOptions": { "composite": true }, "include": ["vite.config.js"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec!["tsconfig.app.json"],
        ),
        (
            "a base's checkJs: the base and every config extending it, any name",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false }, "include": ["src"] }"#,
                ),
                (
                    "project.json",
                    r#"{ "extends": "./base.json", "include": ["src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec!["base.json", "project.json", "tsconfig.json"],
        ),
        (
            "a hidden directory's config",
            vec![
                (
                    ".config/tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["../src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![".config/tsconfig.json"],
        ),
        (
            "a gitignored directory's config",
            vec![
                (".gitignore", "invisible/\n"),
                (
                    "invisible/tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["../src"] }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["other"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec!["invisible/tsconfig.json", "tsconfig.json"],
        ),
        (
            "a jsconfig.json",
            vec![
                (
                    "jsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true } }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec!["jsconfig.json"],
        ),
        (
            "no config sets checkJs",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true }, "include": ["src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![],
        ),
    ];
    for (name, files, expected) in cases {
        let (configs, complete) = universe(&files, true).expect(name);
        assert_eq!(configs, names(&expected), "{name}");
        assert!(complete, "{name}: complete");
    }
}

/// A package base shared by several configs (sol-pr42 P1): each config keeps its own edge to
/// the package, whichever reached it first. `tsc -p a/tsconfig.app.json` and `tsc -p
/// b/tsconfig.app.json` (typescript@7.0.2) both report TS2339 in their source.
#[test]
fn a_shared_package_base_lists_every_consumer() {
    let files: Files<'_> = vec![
        (
            "a/tsconfig.app.json",
            r#"{ "extends": "@cfg/base/base.json", "include": ["src"] }"#,
        ),
        (
            "b/tsconfig.app.json",
            r#"{ "extends": "@cfg/base/base.json", "include": ["src"] }"#,
        ),
        ("a/src/a.js", BAD),
        ("b/src/b.js", BAD),
        (
            "node_modules/@cfg/base/package.json",
            r#"{ "name": "@cfg/base" }"#,
        ),
        (
            "node_modules/@cfg/base/base.json",
            r#"{ "extends": "@cfg/leaf/base.json" }"#,
        ),
        (
            "node_modules/@cfg/leaf/package.json",
            r#"{ "name": "@cfg/leaf" }"#,
        ),
        (
            "node_modules/@cfg/leaf/base.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
    ];
    // Repeated: the order the consumers are read in must not matter.
    for _ in 0..8 {
        let (configs, _) = universe(&files, true).expect("a universe");
        for app in ["a/tsconfig.app.json", "b/tsconfig.app.json"] {
            assert!(configs.contains(&app.to_owned()), "{app} in {configs:?}");
        }
    }
}

/// The universe is complete only where the coverage's own proof of unchecked would be (the
/// search complete) and every file was read with certainty and sets `checkJs` only in its
/// options: else a program it does not list may check a file, and nothing is proven unchecked.
#[test]
fn a_doubt_leaves_the_universe_incomplete() {
    let checking = (
        "tsconfig.json",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
    );
    let cases: Vec<Case<'_, bool>> = vec![
        (
            "no repository root",
            vec![checking, ("src/a.js", BAD)],
            false,
        ),
        (
            "a script's --checkJs",
            vec![
                checking,
                (
                    "package.json",
                    r#"{ "scripts": { "lint": "tsc --checkJs --allowJs -p other.json" } }"#,
                ),
            ],
            true,
        ),
        (
            "a script's project path that is not plain",
            vec![
                checking,
                (
                    "package.json",
                    r#"{ "scripts": { "lint": "tsc -p $CONFIG" } }"#,
                ),
            ],
            true,
        ),
        (
            "a config with duplicate keys",
            vec![
                checking,
                (
                    "other.json",
                    r#"{ "compilerOptions": { "checkJs": false }, "compilerOptions": { "checkJs": true } }"#,
                ),
            ],
            true,
        ),
        (
            "a config that is not UTF-8",
            vec![
                checking,
                (
                    "latin.json",
                    "{ \"compilerOptions\": { \"checkJs\": true, \"x\": \"\u{e9}\" } }",
                ),
            ],
            true,
        ),
        (
            "an extends package not installed",
            vec![
                checking,
                ("other/tsconfig.json", r#"{ "extends": "@missing/base" }"#),
            ],
            true,
        ),
    ];
    for (name, files, git) in cases {
        let fixture_files: Vec<(&str, &str)> = files.clone();
        if name == "a config that is not UTF-8" {
            // Written as Latin-1 below.
            let mut all = fixture_files.clone();
            all.push(GIT);
            let fixture = Fixture::new(&all);
            std::fs::write(
                fixture.root.join("latin.json"),
                b"{ \"compilerOptions\": { \"checkJs\": true, \"x\": \"\xE9\" } }",
            )
            .unwrap();
            let resolver = NodeResolver::new(ResolveOptions::default());
            resolver.set_workspace(vec![fixture.root.clone()]);
            let configs = resolver.program_configs().expect(name);
            assert!(!configs.complete, "{name}");
            continue;
        }
        let (_, complete) = universe(&fixture_files, git).expect(name);
        assert!(!complete, "{name}: incomplete");
    }
}

/// Without a workspace (`--no-resolve`, a bare compile) or with resolution off, there is no
/// universe: the type layer proves nothing unchecked.
#[test]
fn no_workspace_no_universe() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
    ]);
    let resolver = NodeResolver::new(ResolveOptions::default());
    assert!(resolver.program_configs().is_none(), "no workspace");
    let off = NodeResolver::new(ResolveOptions {
        enabled: false,
        ..ResolveOptions::default()
    });
    off.set_workspace(vec![fixture.root.clone()]);
    assert!(off.program_configs().is_none(), "resolution off");
}

/// The universe follows the configs: an edit that sets or drops `checkJs` (of any JSON file),
/// one creating a config, and one in a skipped cache's tag, read again. A file in a skipped
/// cache is never decided by it.
#[test]
fn the_universe_follows_config_events() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true }, "include": ["src"] }"#,
        ),
        ("src/a.js", BAD),
    ]);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![fixture.root.clone()]);
    let first = resolver.program_configs().unwrap();
    assert!(first.configs.is_empty() && first.complete);
    // Kept while nothing changes: the same read.
    assert_eq!(resolver.program_configs().unwrap().digest, first.digest);
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
    );
    assert!(resolver.reads_config(&fixture.path("tsconfig.json")));
    resolver.invalidate(&[&fixture.path("tsconfig.json")]);
    let second = resolver.program_configs().unwrap();
    assert_eq!(second.configs, [fixture.path("tsconfig.json")]);
    assert_ne!(second.digest, first.digest);
    // A config of another name created.
    fixture.write(
        "tools/project.json",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
    );
    assert!(resolver.reads_config(&fixture.path("tools/project.json")));
    resolver.invalidate(&[&fixture.path("tools/project.json")]);
    let third = resolver.program_configs().unwrap();
    assert_eq!(third.configs.len(), 2, "{:?}", third.configs);
    // A JSON file that says nothing changes nothing.
    fixture.write("data.json", r#"{ "name": "x" }"#);
    assert!(!resolver.reads_config(&fixture.path("data.json")));
    // A cache directory: its configs unread, its files undecided.
    fixture.write(
        "target/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    );
    fixture.write(".gitignore", "target/\n");
    resolver.invalidate(&[
        &fixture.path(".gitignore"),
        &fixture.path("target/CACHEDIR.TAG"),
    ]);
    let fourth = resolver.program_configs().unwrap();
    assert!(fourth.complete);
    assert!(!fourth.decides(&fixture.path("target/gen/a.js")));
    assert!(fourth.decides(&fixture.path("src/a.js")));
    assert!(!fourth.decides(&fixture.path("node_modules/p/a.js")));
}

/// The universe is read only when asked: the coverage's own questions never read it, and a
/// question about JavaScript coverage does not either.
#[test]
fn the_universe_is_read_only_when_asked() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
        ),
        (".gitignore", "hidden/\n"),
        (
            "hidden/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["../other"] }"#,
        ),
        ("src/a.js", BAD),
        ("other/b.js", BAD),
    ]);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![fixture.root.clone()]);
    // The coverage's own read stops at the first checking config the ignore rules leave.
    let _ = resolver.js_programs(&fixture.path("other/b.js"));
    // The universe reads everything, the ignored directory included.
    let configs = resolver.program_configs().unwrap();
    assert_eq!(
        configs.configs,
        [
            fixture.path("hidden/tsconfig.json"),
            fixture.path("tsconfig.json")
        ]
    );
}

/// The universe's read grows linearly in the configs, in an `extends` chain's length and in a
/// `references` chain's length (each file and edge read once; the chains' `checkJs` memoized
/// over the `extends` graph, iteratively, with a depth and cycle guard). Counted work
/// (`solid_kernel::work`: each config read, each file-system probe and each step of the
/// chains), never timed.
#[test]
fn the_universe_scales_linearly() {
    let layouts: [Layout; 6] = [
        ("configs sharing one package base", 250, |n| {
            let mut files: Vec<(String, String)> = (0..n)
                .map(|at| {
                    (
                        format!("packages/p{at}/tsconfig.json"),
                        r#"{ "extends": "@cfg/base/tsconfig.json", "include": ["src"] }"#
                            .to_owned(),
                    )
                })
                .collect();
            files.push((
                "node_modules/@cfg/base/package.json".to_owned(),
                r#"{ "name": "@cfg/base" }"#.to_owned(),
            ));
            // The package holds as many configs as there are consumers.
            files.extend((0..n).map(|at| {
                (
                    format!("node_modules/@cfg/base/c{at}.json"),
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned(),
                )
            }));
            files.push((
                "node_modules/@cfg/base/tsconfig.json".to_owned(),
                r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned(),
            ));
            files
        }),
        ("configs (one package each)", 250, |n| {
            (0..n)
                .map(|at| {
                    (
                        format!("packages/p{at}/tsconfig.json"),
                        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#.to_owned(),
                    )
                })
                .collect()
        }),
        ("an `extends` chain's length", 250, |n| {
            (0..n)
                .map(|at| {
                    let text = if at + 1 == n {
                        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned()
                    } else {
                        format!(r#"{{ "extends": "./c{}.json" }}"#, at + 1)
                    };
                    (format!("c{at}.json"), text)
                })
                .collect()
        }),
        // #158: each config's `paths` targets checked against every base at once (a target
        // against each `baseUrl` read was the square of the configs).
        (
            "configs each with a `baseUrl` and climbing `paths`",
            250,
            |n| {
                (0..n)
                .map(|at| {
                    (
                        format!("packages/p{at}/tsconfig.json"),
                        format!(
                            r#"{{ "compilerOptions": {{ "checkJs": true, "baseUrl": ".", "paths": {{ "@s{at}/*": ["../shared/s{at}/*"], "@t/*": ["./src/*"] }} }}, "include": ["src"] }}"#
                        ),
                    )
                })
                .collect()
            },
        ),
        // #158: every other file of the search keyed by its path (a declaration file by its
        // bytes too), once.
        (
            "modules and declaration files the host does not load",
            250,
            |n| {
                let mut files = vec![(
                "tsconfig.json".to_owned(),
                r#"{ "compilerOptions": { "allowJs": true, "checkJs": true }, "include": ["src"] }"#
                    .to_owned(),
            )];
                files.extend((0..n).flat_map(|at| {
                    [
                        (format!("src/m{at}.mjs"), "export {};\n".to_owned()),
                        (format!("types/t{at}.d.ts"), "export {};\n".to_owned()),
                    ]
                }));
                files
            },
        ),
        ("a `references` chain's length", 250, |n| {
            (0..n)
                .map(|at| {
                    let text = if at + 1 == n {
                        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned()
                    } else {
                        format!(
                            r#"{{ "files": [], "references": [{{ "path": "../r{}" }}] }}"#,
                            at + 1
                        )
                    };
                    (format!("r{at}/tsconfig.json"), text)
                })
                .collect()
        }),
    ];
    for (name, n, make) in layouts {
        scaling::assert_linear(
            &format!("the universe, {name}"),
            n,
            |count| {
                let files = make(count);
                let all: Vec<(&str, &str)> = files
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .chain(std::iter::once(GIT))
                    .collect();
                Fixture::new(&all)
            },
            |fixture| {
                let resolver = NodeResolver::new(ResolveOptions::default());
                resolver.set_workspace(vec![fixture.root.clone()]);
                assert!(resolver.program_configs().is_some());
            },
        );
    }
}

/// The programs (`ProgramConfigs::programs`) and those the builds type-check
/// (`ProgramConfigs::run`) of a repository holding `files`, relative to its root.
fn run_and_programs(files: &[(&str, &str)]) -> (Option<Vec<String>>, Vec<String>) {
    let mut all = files.to_vec();
    all.push(GIT);
    let fixture = Fixture::new(&all);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![fixture.root.clone()]);
    let configs = resolver.program_configs().expect("a universe");
    let prefix = format!("{}/", fixture.path("").trim_end_matches('/'));
    let strip = |list: &[String]| -> Vec<String> {
        list.iter()
            .map(|config| config.strip_prefix(&prefix).unwrap_or(config).to_owned())
            .collect()
    };
    (configs.run.as_deref().map(strip), strip(&configs.programs))
}

/// #103: the configs a `package.json`'s scripts type-check, read as a shell splits them, and
/// the programs a file can be held by: no `package.json` (an escape in a script once made it
/// one, holding every file with no `jsx`), no path a script names that is no file
/// (`tsc -b && echo ok` once listed `echo` and `ok`).
#[test]
fn the_configs_the_scripts_build_are_the_run_set() {
    const PLAIN: &str = r#"{ "compilerOptions": { "strict": true }, "include": ["src"] }"#;
    const SOLUTION: &str = r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.node.json" }] }"#;
    let manifest =
        |script: &str| format!(r#"{{ "name": "app", "scripts": {{ "tc": "{script}" }} }}"#);
    let cases: Vec<(String, Files<'_>, Option<Vec<&str>>)> = vec![
        (manifest("tsc -b && echo ok"), vec![("tsconfig.json", PLAIN)], Some(vec!["tsconfig.json"])),
        (manifest("tsc --noEmit && echo ok"), vec![("tsconfig.json", PLAIN)], Some(vec!["tsconfig.json"])),
        // No script runs a compiler: what the build checks is not told.
        (manifest("vite build"), vec![("tsconfig.json", PLAIN)], None),
        (
            manifest("npm run x && tsc -p tsconfig.app.json"),
            vec![("tsconfig.json", PLAIN), ("tsconfig.app.json", PLAIN)],
            Some(vec!["tsconfig.app.json"]),
        ),
        (
            manifest("tsc -b tsconfig.app.json tsconfig.node.json"),
            vec![("tsconfig.json", PLAIN), ("tsconfig.app.json", PLAIN), ("tsconfig.node.json", PLAIN)],
            Some(vec!["tsconfig.app.json", "tsconfig.node.json"]),
        ),
        // smail: a solution built with its references; `pnpm run "/^dev:.*/"` runs no compiler.
        (
            r#"{ "name": "app", "scripts": { "dev": "pnpm run \"/^dev:.*/\"", "typecheck": "tsc -b && pnpm --filter w run typecheck" } }"#.to_owned(),
            vec![("tsconfig.json", SOLUTION), ("tsconfig.app.json", PLAIN), ("tsconfig.node.json", PLAIN)],
            Some(vec!["tsconfig.app.json", "tsconfig.json", "tsconfig.node.json"]),
        ),
        // A plain `tsc` in a package builds the nearest `tsconfig.json` upward.
        (
            r#"{ "name": "root", "scripts": { "typecheck": "pnpm --filter=@x/* --recursive typecheck" } }"#.to_owned(),
            vec![
                ("tsconfig.json", PLAIN),
                ("apps/web/package.json", r#"{ "name": "@x/web", "scripts": { "typecheck": "tsc --noEmit --skipLibCheck" } }"#),
                ("apps/web/tsconfig.json", PLAIN),
                ("apps/lib/package.json", r#"{ "name": "@x/lib", "scripts": { "build": "tsc" } }"#),
            ],
            Some(vec!["apps/web/tsconfig.json", "tsconfig.json"]),
        ),
        // Unsure: the compiler runs elsewhere, a path may expand, a task runner names one.
        (manifest("cd apps && tsc"), vec![("tsconfig.json", PLAIN)], None),
        (manifest("tsc -p $CONFIG"), vec![("tsconfig.json", PLAIN)], None),
        (
            manifest("vite build"),
            vec![("tsconfig.json", PLAIN), ("project.json", r#"{ "targets": { "tc": { "executor": "@nx/js:tsc" } } }"#)],
            None,
        ),
    ];
    for (manifest, configs, expected) in cases {
        let mut files = vec![("package.json", manifest.as_str())];
        files.extend(configs);
        let (run, programs) = run_and_programs(&files);
        assert_eq!(run, expected.map(|list| names(&list)), "{manifest}");
        assert!(
            programs.iter().all(|program| program.contains("tsconfig")),
            "{manifest}: {programs:?}"
        );
    }
}
