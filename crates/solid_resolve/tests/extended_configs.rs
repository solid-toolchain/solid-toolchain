//! `solid_resolve::extended_configs`: the files the `extends` chains of the configs a host
//! walked reach, whatever their names, which the type layer's environment hashes (issue #56:
//! `strict: false` merged over a `./base.json`, whose edit changes every answer).

mod support;

use std::path::PathBuf;

use support::Fixture;

fn reached(fixture: &Fixture, configs: &[&str]) -> Vec<String> {
    let configs: Vec<PathBuf> = configs
        .iter()
        .map(|config| fixture.root.join(config))
        .collect();
    solid_resolve::extended_configs(&configs)
        .iter()
        .map(|path| {
            path.strip_prefix(&fixture.root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn relative_chains_of_any_name_are_followed() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "extends": ["./base.json", "./configs/extra"], "compilerOptions": { "strict": false } }"#,
        ),
        // Comments and a trailing comma, as TypeScript reads them.
        (
            "base.json",
            "{\n  // the shared options\n  \"extends\": \"./configs/root.json\",\n  \"compilerOptions\": { \"strict\": true, },\n}\n",
        ),
        // `./configs/extra`: `.json` added.
        ("configs/extra.json", r#"{ "compilerOptions": {} }"#),
        // A cycle back to the start: read once.
        ("configs/root.json", r#"{ "extends": "../tsconfig.json" }"#),
        (
            "unrelated.json",
            r#"{ "compilerOptions": { "strict": true } }"#,
        ),
    ]);
    assert_eq!(
        reached(&fixture, &["tsconfig.json"]),
        ["base.json", "configs/extra.json", "configs/root.json"]
    );
    // Only configs start a chain (a `.d.ts`, a lockfile, any other JSON: nothing).
    assert!(reached(&fixture, &["base.json", "unrelated.json"]).is_empty());
}

#[test]
fn a_workspace_package_s_configs_are_followed_an_installed_one_s_are_not() {
    let fixture = Fixture::new(&[
        (
            "apps/web/tsconfig.json",
            r#"{ "extends": ["@w/config/strict.json", "@installed/config"] }"#,
        ),
        // The workspace package, linked into `node_modules`: its real directory is outside.
        ("packages/config/package.json", r#"{ "name": "@w/config" }"#),
        (
            "packages/config/strict.json",
            r#"{ "compilerOptions": { "strict": true } }"#,
        ),
        ("node_modules/@w/config", "@link ../../packages/config"),
        // An installed package: the lockfile stands for it.
        (
            "node_modules/@installed/config/tsconfig.json",
            r#"{ "compilerOptions": { "strict": true } }"#,
        ),
    ]);
    assert_eq!(
        reached(&fixture, &["apps/web/tsconfig.json"]),
        [
            "packages/config/package.json",
            "packages/config/strict.json"
        ]
    );
}
