//! The programs that judge a file for `Ask::Rejected` against the real checker (#103): a file
//! is judged by its default project and the programs the workspace's builds type-check
//! (`ProgramConfigs::run`, read from the `package.json` scripts), never by a config no build
//! runs. Each layout is a real app's shape, reduced:
//! - smail (`bcd543d`): a solution `tsconfig.json` (`files: []`, references to an app config
//!   with `jsx` and a node config without), `"typecheck": "tsc -b && pnpm --filter … run
//!   typecheck"` and `"dev": "pnpm run \"/^dev:.*/\""` (whose escapes once made the
//!   `package.json` itself a program, holding every file with no `jsx`);
//! - the minimal trigger: a plain `tsconfig.json` and `"tc": "tsc -b && echo ok"` (`echo` and
//!   `ok` were read as configs to build);
//! - codeimage (`bba0b86`): a catch-all root `tsconfig.json` (no `include`, no `jsx`) that no
//!   script runs, holding a global `JSX` the app's program does not (codeimage's root picks up
//!   React's: TS2322 on the attribute there), an app config extending it with `jsx`, its
//!   package's `tsc --noEmit --skipLibCheck`, and an `.oxlintrc.json` with an escape.
//!
//! In each, `tsc` (7.0.2: `tsc -b`, or `tsc --noEmit` in the app) accepts the probe
//! (`innerHTML={props.html}`: the rule reports) and rejects `innerHTML={1}` (TS2322: the rule is
//! silent, never a duplicate of TypeScript's error). Where a script does run the catch-all
//! config (`tsc --noEmit` at the root: TS17004 on the probe), it judges the file and the rule is
//! silent; where what a script runs cannot be told (`cd apps/web && tsc`), every program judges.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const PROBE: &str =
    "export const v = (props: { html: string }) => <div innerHTML={props.html} />;\n";
const REJECTED: &str = "export const w = () => <div innerHTML={1} />;\n";

const APP: &str = r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true } "#;

/// The repository's installed package `name` (`packages/compiler/node_modules`), resolved.
fn installed(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/compiler/node_modules")
        .join(name);
    std::fs::canonicalize(&path).unwrap_or_else(|_| {
        panic!(
            "{} is not installed: run `pnpm install --frozen-lockfile` at the repository root",
            path.display()
        )
    })
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::windows::fs::symlink_dir(target, at).unwrap();
}

/// What `solid/no-innerhtml` reports in each of `asked` (paths relative to the root) of a
/// repository holding `files`, with Solid's types installed at its root, and the oracle's
/// unknown answers.
fn reports(name: &str, files: &[(&str, &str)], asked: &[&str]) -> (Vec<usize>, usize) {
    let root = std::env::temp_dir().join(format!(
        "solid-types-programs-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    let mut sources: Vec<(String, String)> = Vec::new();
    for (path, text) in files {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, text).unwrap();
        if [".ts", ".tsx"]
            .iter()
            .any(|extension| path.ends_with(extension))
        {
            sources.push((at.to_string_lossy().into_owned(), (*text).to_owned()));
        }
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/no-innerhtml").expect("the rule");
    let mut project = Project::with_checks(
        resolver,
        Checks {
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                ..Checks::default_render()
            },
            rules: vec![RuleSetting::new(rule, Severity::Error)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(sources);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{name}: {reply:?}");
    project.apply_types(&batch, reply);
    let shown = asked
        .iter()
        .map(|path| {
            let path = root.join(path).to_string_lossy().into_owned();
            let file = project.graph().file(&path).unwrap();
            project.diagnostics(file).len()
        })
        .collect();
    let unknown = oracle.stats.unknown;
    if std::env::var_os("SOLID_KEEP_SCRATCH").is_some() {
        eprintln!("kept: {}", root.display());
    } else {
        let _ = std::fs::remove_dir_all(&root);
    }
    (shown, unknown)
}

#[test]
fn a_solution_with_chained_scripts_judges_by_its_app_config() {
    let app = format!(r#"{APP}, "include": ["app"] }}"#);
    let files = [
        (
            "package.json",
            r#"{
  "name": "smail-like",
  "private": true,
  "scripts": {
    "dev": "pnpm run \"/^dev:.*/\"",
    "dev:web": "vite",
    "typecheck": "tsc -b && pnpm --filter worker run typecheck",
    "check": "pnpm run typecheck && pnpm run lint"
  }
}"#,
        ),
        (
            "tsconfig.json",
            r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.node.json" }] }"#,
        ),
        ("tsconfig.app.json", &app),
        (
            "tsconfig.node.json",
            r#"{ "compilerOptions": { "strict": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "types": [] }, "include": ["vite.config.ts", "vite"] }"#,
        ),
        ("vite.config.ts", "export default {};\n"),
        ("vite/plugin.ts", "export const plugin = 1;\n"),
        (
            "worker/package.json",
            r#"{ "name": "worker", "scripts": { "typecheck": "pnpm run cf-typegen && tsc -p tsconfig.json", "migrate:local": "node d1.mjs migrate --local" } }"#,
        ),
        (
            "worker/tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "types": [] }, "include": ["src"] }"#,
        ),
        ("worker/src/index.ts", "export const worker = 1;\n"),
        ("app/zprobe/p.tsx", PROBE),
        ("app/zprobe/q.tsx", REJECTED),
    ];
    let (shown, unknown) = reports("smail", &files, &["app/zprobe/p.tsx", "app/zprobe/q.tsx"]);
    assert_eq!(shown, [1, 0]);
    assert_eq!(unknown, 0);
}

#[test]
fn a_build_chained_with_another_command_builds_the_root_config() {
    let config = format!(r#"{APP}, "include": ["src"] }}"#);
    for script in [
        "tsc -b && echo ok",
        "tsc -b",
        "tsc --noEmit && echo ok",
        "npm run x && tsc -p tsconfig.json",
        r#"tsc -p \"tsconfig.json\""#,
    ] {
        let manifest = format!(r#"{{ "name": "plain", "scripts": {{ "tc": "{script}" }} }}"#);
        let files = [
            ("package.json", manifest.as_str()),
            ("tsconfig.json", config.as_str()),
            ("src/p.tsx", PROBE),
            ("src/q.tsx", REJECTED),
        ];
        let (shown, unknown) = reports("plain", &files, &["src/p.tsx", "src/q.tsx"]);
        assert_eq!(shown, [1, 0], "{script}");
        assert_eq!(unknown, 0, "{script}");
    }
}

/// codeimage's layout: the root config holds every file and has no `jsx`.
fn catch_all(root_scripts: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "package.json",
            format!(r#"{{ "name": "codeimage-like", "private": true, "scripts": {root_scripts} }}"#),
        ),
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "target": "ESNext", "module": "ESNext", "moduleResolution": "bundler", "skipLibCheck": true }, "exclude": ["**/node_modules"] }"#.to_owned(),
        ),
        // A global `JSX` only the root program holds (codeimage's root program picks up React's
        // through `@types`): there TypeScript rejects the attribute itself (TS2322).
        (
            "types/global.d.ts",
            "declare namespace JSX { interface IntrinsicElements { div: { className?: string } } }\n".to_owned(),
        ),
        (
            ".oxlintrc.json",
            r#"{ "ignorePatterns": ["dist\\.*"], "rules": {} }"#.to_owned(),
        ),
        (
            "apps/web/package.json",
            r#"{ "name": "@x/web", "scripts": { "typecheck": "tsc --noEmit --skipLibCheck", "dev": "vite --host" } }"#.to_owned(),
        ),
        (
            "apps/web/tsconfig.json",
            r#"{ "extends": "../../tsconfig.json", "compilerOptions": { "jsx": "preserve", "jsxImportSource": "@solidjs/web", "noEmit": true }, "include": ["./src/**/*"] }"#.to_owned(),
        ),
        ("apps/web/src/p.tsx", PROBE.to_owned()),
        ("apps/web/src/q.tsx", REJECTED.to_owned()),
    ]
}

fn catch_all_reports(name: &str, root_scripts: &str) -> (Vec<usize>, usize) {
    let files = catch_all(root_scripts);
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    reports(name, &files, &["apps/web/src/p.tsx", "apps/web/src/q.tsx"])
}

#[test]
fn a_catch_all_root_config_no_build_runs_does_not_veto() {
    let (shown, unknown) = catch_all_reports(
        "catch-all",
        r#"{ "typecheck": "pnpm --filter='@x/*' --recursive --parallel typecheck", "dev": "pnpm --filter=@x/web dev" }"#,
    );
    assert_eq!(shown, [1, 0]);
    assert_eq!(unknown, 0);
}

#[test]
fn a_catch_all_root_config_a_script_runs_judges() {
    // `tsc --noEmit` at the root builds the catch-all config: TS2322 on the attribute.
    let (shown, _) = catch_all_reports("catch-all-run", r#"{ "check": "tsc --noEmit" }"#);
    assert_eq!(shown, [0, 0]);
}

#[test]
fn a_compiler_run_elsewhere_leaves_every_program_judging() {
    // Where the compiler runs is not the script's directory: every program holding the file
    // judges it, the root's included.
    let (shown, _) = catch_all_reports(
        "catch-all-cd",
        r#"{ "check": "cd apps/web && tsc --noEmit" }"#,
    );
    assert_eq!(shown, [0, 0]);
}

/// A probe a strict program rejects (TS2322: `string | null` is no `string | undefined`) and a
/// loose one accepts.
const NULLABLE: &str =
    "export const v = (props: { html: string | null }) => <div innerHTML={props.html} />;\n";

const OPTIONS: &str = r#""noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true"#;

/// The review's layout (#108): in `directory`, a loose `tsconfig.json` (the default project:
/// accepts [`NULLABLE`]) and a `tsconfig.strict.json` (rejects it), and `package.json`s.
fn loose_and_strict(directory: &str, manifests: &[(&str, String)]) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = manifests
        .iter()
        .map(|(path, text)| ((*path).to_owned(), text.clone()))
        .collect();
    for (name, strict) in [("tsconfig.json", false), ("tsconfig.strict.json", true)] {
        files.push((
            format!("{directory}{name}"),
            format!(r#"{{ "compilerOptions": {{ "strict": {strict}, {OPTIONS} }}, "include": ["src"] }}"#),
        ));
    }
    files.push((format!("{directory}src/p.tsx"), NULLABLE.to_owned()));
    files
}

fn loose_and_strict_reports(
    name: &str,
    directory: &str,
    manifests: &[(&str, String)],
) -> (Vec<usize>, usize) {
    let files = loose_and_strict(directory, manifests);
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    reports(name, &files, &[&format!("{directory}src/p.tsx")])
}

fn scripts(scripts: &[(&str, &str)]) -> String {
    let scripts: Vec<String> = scripts
        .iter()
        .map(|(name, script)| format!("{name:?}: {script:?}"))
        .collect();
    format!(
        r#"{{ "name": "web", "scripts": {{ {} }} }}"#,
        scripts.join(", ")
    )
}

#[test]
fn a_strict_config_no_script_runs_does_not_veto() {
    // The control: only the loose default runs, and accepts.
    let manifest = scripts(&[("tc", "tsc --noEmit")]);
    let (shown, unknown) =
        loose_and_strict_reports("strict-unrun", "", &[("package.json", manifest)]);
    assert_eq!(shown, [1]);
    assert_eq!(unknown, 0);
}

#[test]
fn every_way_a_script_runs_the_strict_config_vetoes() {
    // Each runs `tsconfig.strict.json` (or may): it rejects the probe, the rule is silent.
    for (index, run) in [
        // A build takes every word that is no option, wherever it sits.
        &[("tc", "tsc -b --verbose tsconfig.strict.json")][..],
        &[("tc", "tsc -b --force tsconfig.strict.json")],
        &[("tc", "tsc -p tsconfig.strict.json --noEmit --pretty")],
        &[("tc", "tsc --noEmit --project=tsconfig.strict.json")],
        // A compiler inside a quoted argument.
        &[
            ("a", "tsc --noEmit"),
            ("b", "concurrently \"tsc -p tsconfig.strict.json\" \"vite\""),
        ],
        &[
            ("a", "tsc --noEmit"),
            ("b", "sh -c \"tsc -p tsconfig.strict.json\""),
        ],
        &[
            ("a", "tsc --noEmit"),
            ("b", "sh -c 'tsc -p tsconfig.strict.json'"),
        ],
        &[
            ("a", "tsc --noEmit"),
            ("b", "tsc-watch --onSuccess \"tsc -p tsconfig.strict.json\""),
        ],
        // `cmd.exe` strips the `^`.
        &[("a", "tsc --noEmit"), ("b", "tsc -p tsconfig.strict.json^")],
    ]
    .into_iter()
    .enumerate()
    {
        let manifest = scripts(run);
        let (shown, _) = loose_and_strict_reports(
            &format!("strict-run-{index}"),
            "",
            &[("package.json", manifest)],
        );
        assert_eq!(shown, [0], "{run:?}");
    }
}

#[test]
fn a_runner_that_moves_the_compiler_leaves_every_program_judging() {
    // The root's script runs the compiler in `packages/web`, where `tsconfig.strict.json` is:
    // missing from the root, never ignored.
    for (index, script) in [
        "yarn workspace web tsc -p tsconfig.strict.json",
        "lerna exec -- tsc -p tsconfig.strict.json",
        "yarn workspaces foreach -A exec tsc -p tsconfig.strict.json",
        "nx exec -- tsc -p tsconfig.strict.json",
        "some-runner tsc -p tsconfig.strict.json",
    ]
    .into_iter()
    .enumerate()
    {
        let root = format!(
            r#"{{ "name": "root", "private": true, "workspaces": ["packages/*"], "scripts": {{ "tc": {script:?} }} }}"#
        );
        let (shown, _) = loose_and_strict_reports(
            &format!("strict-moved-{index}"),
            "packages/web/",
            &[
                ("package.json", root),
                (
                    "packages/web/package.json",
                    r#"{ "name": "web" }"#.to_owned(),
                ),
            ],
        );
        assert_eq!(shown, [0], "{script}");
    }
    // The control: the package's own `tsc --noEmit` runs the loose default alone.
    let (shown, _) = loose_and_strict_reports(
        "strict-moved-control",
        "packages/web/",
        &[
            (
                "package.json",
                r#"{ "name": "root", "private": true, "workspaces": ["packages/*"] }"#.to_owned(),
            ),
            (
                "packages/web/package.json",
                scripts(&[("tc", "tsc --noEmit")]),
            ),
        ],
    );
    assert_eq!(shown, [1]);
}
