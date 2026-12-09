//! The project facts the napi binding reads from `projectRoot`, as `solid-check` reads its
//! root's (one reader, `solid_project::config::Config::with_root_facts`): every case of
//! `host_facts_parity.json` checked through the binding's `check` with `projectRoot` gives what
//! the command line gives (`crates/solid_check_cli/tests/cli.rs` runs the same table through
//! the binary), and without it what a host that read nothing gives. The cases whose two
//! answers differ prove the facts reach the rule (a binding that dropped `projectRoot` fails
//! them).
#![cfg(feature = "node")]

use std::path::{Path, PathBuf};

use solidjs_compiler::{RenderOption, TransformOptions, invalidate_project_facts, rebuilt};

fn table() -> serde_json::Value {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/host_facts_parity.json"),
    )
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// A fresh directory with `files`.
fn layout(name: &str, files: &serde_json::Map<String, serde_json::Value>) -> PathBuf {
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = std::env::temp_dir().join(format!("napi-host-facts-{}-{slug}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text.as_str().unwrap()).unwrap();
    }
    dir
}

/// The rule's reports (`line:column`) for `module` under `dir`, through the binding's `check`.
fn reports(dir: &Path, module: &str, rule: &str, options: TransformOptions) -> Vec<String> {
    let filename = dir.join(module);
    let code = std::fs::read_to_string(&filename).unwrap();
    let options = TransformOptions {
        filename: Some(filename.to_str().unwrap().to_owned()),
        ..options
    };
    let json = rebuilt::check(
        &code,
        Some(options),
        Some(format!(r#"{{"{rule}":"warn"}}"#)),
    )
    .unwrap_or_else(|error| panic!("{module}: {error}"));
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|diagnostic| diagnostic["code"] == rule)
        // The binding's column is 0-based, the table's (the command line's) 1-based.
        .map(|diagnostic| {
            let column = diagnostic["column"].as_u64().unwrap() + 1;
            format!("{}:{column}", diagnostic["line"])
        })
        .collect()
}

fn expected(case: &serde_json::Value, key: &str) -> Vec<String> {
    case[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|at| at.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_binding_reads_the_root_as_the_command_line_does() {
    let table = table();
    let rule = table["rule"].as_str().unwrap();
    let mut differ = 0;
    for case in table["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let module = case["module"].as_str().unwrap();
        let dir = layout(name, case["files"].as_object().unwrap());
        let with_root = reports(
            &dir,
            module,
            rule,
            TransformOptions {
                project_root: Some(dir.to_str().unwrap().to_owned()),
                ..TransformOptions::default()
            },
        );
        assert_eq!(
            with_root,
            expected(case, "withRoot"),
            "{name}: with projectRoot"
        );
        let without_root = reports(&dir, module, rule, TransformOptions::default());
        assert_eq!(
            without_root,
            expected(case, "withoutRoot"),
            "{name}: without projectRoot"
        );
        differ += usize::from(with_root != without_root);
        std::fs::remove_dir_all(dir).unwrap();
    }
    // Without a root nothing is reported: every case the root lets through differs (no
    // stylesheet, a paint-only one, a rule for a class no element carries, one in
    // node_modules, a web app's field, a package naming both runtimes).
    assert_eq!(differ, 6);
}

/// The root's facts are kept until `invalidateProjectFacts`: a stylesheet written after the
/// first read changes nothing until then.
#[test]
fn the_root_is_read_again_after_invalidation() {
    let table = table();
    let rule = table["rule"].as_str().unwrap();
    let case = table["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "draggable, no stylesheet")
        .unwrap();
    let dir = layout("invalidation", case["files"].as_object().unwrap());
    let options = || TransformOptions {
        project_root: Some(dir.to_str().unwrap().to_owned()),
        ..TransformOptions::default()
    };
    assert_eq!(reports(&dir, "src/app.jsx", rule, options()), ["2:46"]);
    std::fs::write(
        dir.join("src/app.css"),
        ".handle { pointer-events: none; }\n",
    )
    .unwrap();
    assert_eq!(reports(&dir, "src/app.jsx", rule, options()), ["2:46"]);
    invalidate_project_facts();
    assert!(reports(&dir, "src/app.jsx", rule, options()).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// `render.spellChecker: false` is the project's own attestation, as `solid-check.json`'s; the
/// root's manifests make it `false` whatever `render` says, never `true`.
#[test]
fn render_spell_checker_and_the_manifests() {
    let table = table();
    let rule = table["rule"].as_str().unwrap();
    let cases = table["cases"].as_array().unwrap();
    let web = cases
        .iter()
        .find(|case| case["name"] == "spellcheck, a web app")
        .unwrap();
    let extension = cases
        .iter()
        .find(|case| case["name"] == "spellcheck, a VS Code extension's webview")
        .unwrap();
    let render = |spell_checker| RenderOption {
        spell_checker: Some(spell_checker),
        ..RenderOption::default()
    };
    let web_dir = layout("spell-web", web["files"].as_object().unwrap());
    let checked = |dir: &Path, root: bool, spell_checker: bool| {
        reports(
            dir,
            "src/app.jsx",
            rule,
            TransformOptions {
                project_root: root.then(|| dir.to_str().unwrap().to_owned()),
                render: Some(render(spell_checker)),
                ..TransformOptions::default()
            },
        )
    };
    assert!(checked(&web_dir, false, false).is_empty());
    assert!(checked(&web_dir, true, false).is_empty());
    assert_eq!(checked(&web_dir, true, true), ["2:35"]);
    let extension_dir = layout("spell-extension", extension["files"].as_object().unwrap());
    assert!(checked(&extension_dir, true, true).is_empty());
    std::fs::remove_dir_all(web_dir).unwrap();
    std::fs::remove_dir_all(extension_dir).unwrap();
}
