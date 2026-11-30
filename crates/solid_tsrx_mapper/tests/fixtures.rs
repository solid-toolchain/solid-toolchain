//! The mapper over every `.tsrx` in the repository (TSRX conformance fixtures, solid-diff
//! probes, examples): the virtual text is exactly `project_tsrx_for_typecheck`'s, the span map
//! passes the tsrs rules, every exact mapping survives as a verbatim segment, and a file that
//! does not project yields a valid mapper diagnostic over the stub module.

use std::path::{Path, PathBuf};

use solid_tsrx_mapper::{STUB_MODULE, code, transform_tsrx};
use solid_tsrx_typecheck::{TsrxTypecheckProjectionOptions, project_tsrx_for_typecheck};
use ts_content_mapper::validate_result;

fn tsrx_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(name.as_ref(), "node_modules" | "target" | ".git" | ".cache") {
                tsrx_files(&path, out);
            }
        } else if name.ends_with(".tsrx") {
            out.push(path);
        }
    }
}

#[test]
fn every_repository_fixture_maps_validly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["conformance", "crates", "packages"] {
        tsrx_files(&root.join(dir), &mut files);
    }
    files.sort();
    assert!(files.len() >= 60, "found only {} .tsrx files", files.len());
    let (mut projected, mut rejected, mut segments) = (0, 0, 0);
    for file in &files {
        let content = std::fs::read_to_string(file).unwrap();
        let name = file.to_string_lossy();
        let (result, dropped) = transform_tsrx(&name, &content);
        validate_result(&result, &content).unwrap_or_else(|error| panic!("{name}: {error}"));
        let expected = project_tsrx_for_typecheck(
            &content,
            &TsrxTypecheckProjectionOptions {
                filename: Some(name.to_string()),
            },
        );
        match expected {
            Ok(expected) => {
                projected += 1;
                assert!(result.diagnostics.is_empty(), "{name}");
                assert_eq!(result.text, expected.code, "{name}");
                assert_eq!(result.extension, ".tsx");
                // Nothing dropped: the exact mappings are equal-text and disjoint already.
                assert_eq!(
                    dropped.overlapping + dropped.not_verbatim,
                    0,
                    "{name}: {dropped:?}"
                );
                let mapped: u32 = result.mappings.iter().map(|s| s.virtual_length).sum();
                let exact: u32 = expected.mappings.iter().map(|m| m.length).sum();
                assert_eq!(mapped, exact, "{name}");
                segments += result.mappings.len();
            }
            Err(error) => {
                rejected += 1;
                assert_eq!(result.text, STUB_MODULE, "{name}");
                assert!(result.mappings.is_empty());
                assert_eq!(result.diagnostics.len(), 1);
                assert!(
                    error
                        .message
                        .starts_with(&result.diagnostics[0].message_text),
                    "{name}: {} vs {}",
                    error.message,
                    result.diagnostics[0].message_text
                );
            }
        }
    }
    eprintln!("{projected} projected ({segments} segments), {rejected} rejected");
    assert!(projected > rejected);
}

#[test]
fn reports_a_parse_error_at_its_position() {
    let content = "export function App() @{\n  <div>{1 +}</div>\n}\n";
    let (result, _) = transform_tsrx("/p/App.tsrx", content);
    assert_eq!(result.text, STUB_MODULE);
    let diagnostic = &result.diagnostics[0];
    assert_eq!(diagnostic.code, code::PARSE, "{diagnostic:?}");
    validate_result(&result, content).unwrap();
    // Somewhere on line 2, not the file start.
    assert!(diagnostic.start > 25, "{diagnostic:?}");
}

#[test]
fn maps_non_ascii_sources_on_code_point_boundaries() {
    let content = "const marker = \"é🚀\";\nexport function Card(props: { rows: string[] }) @{\n  <ul>\n    @for (const row of props.rows) {\n      <li title=\"🚀\">{row}{marker}</li>\n    }\n  </ul>\n}\n";
    let (result, _) = transform_tsrx("/p/Card.tsrx", content);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    validate_result(&result, content).unwrap();
    assert!(!result.mappings.is_empty());
}
