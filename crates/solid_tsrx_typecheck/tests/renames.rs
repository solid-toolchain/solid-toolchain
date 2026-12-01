//! The bindings the content mapper takes the rename from (`renamed_elsewhere`, found on the tree
//! the projection's verdict lowers) are exactly the ones `solid-lsp` answers (found on the tree
//! `solid_frontend::load` lowers): one decision, so for any position one server offers a rename.
//! Over every `.tsrx` input of the repository, and cases with shorthand attributes.

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use solid_frontend::{FrontEnd, Language, rename::renamable};
use solid_tsrx_typecheck::{TsrxTypecheckProjectionOptions, project_tsrx_for_mapper};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "target") {
                walk(&path, out);
            }
        } else if name.ends_with(".tsrx") {
            out.push(path);
        }
    }
}

/// `solid-lsp`'s answer: every occurrence of every renamable binding, sorted, on the tree
/// `solid_frontend::load` lowers a `.tsrx` file to.
fn lsp(source: &str) -> Option<Vec<(u32, u32)>> {
    let allocator = Allocator::default();
    let (lowered, origin) = solid_tsrx::lower_module_with_origin(
        &allocator,
        source,
        Some("v.tsrx"),
        solid_tsrx::DEFAULT_MODULE_NAME,
    )
    .ok()?;
    let front = FrontEnd {
        language: Language::Tsrx,
        module: lowered.module,
        origin,
        css: lowered.css,
    };
    let mut spans: Vec<(u32, u32)> = renamable(&front)
        .iter()
        .flat_map(|binding| binding.occurrences().iter())
        .map(|occurrence| (occurrence.span.start, occurrence.span.end))
        .collect();
    spans.sort_unstable();
    Some(spans)
}

#[test]
fn the_mapper_and_solid_lsp_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    let mut sources: Vec<(String, String)> = files
        .iter()
        .filter_map(|path| {
            Some((
                path.display().to_string(),
                std::fs::read_to_string(path).ok()?,
            ))
        })
        .collect();
    sources.push((
        "case".into(),
        "import { total } from \"./state\";\nexport const heading = \"h\";\nexport function V(props: { as: string }) @{\n  const title = \"x\";\n  const copy = { title };\n  <div>\n    <input {title} />\n    <b {total} />\n    <h1 {heading} />\n    <{title}>t</{title}>\n    @for (const item of [1]) {\n      <i {item}>{item}</i>\n    }\n  </div>\n}\n".into(),
    ));
    let (mut compared, mut with_renames) = (0, 0);
    for (name, source) in &sources {
        let Ok(projection) =
            project_tsrx_for_mapper(source, &TsrxTypecheckProjectionOptions::default())
        else {
            continue;
        };
        if projection.error.is_some() {
            assert!(projection.renamed_elsewhere.is_empty(), "{name}");
            continue;
        }
        let expected = lsp(source).expect("a module the projection accepts loads");
        assert_eq!(projection.renamed_elsewhere, expected, "{name}");
        compared += 1;
        with_renames += usize::from(!expected.is_empty());
    }
    assert!(compared > 70, "{compared}");
    assert!(with_renames >= 3, "{with_renames}");
}
