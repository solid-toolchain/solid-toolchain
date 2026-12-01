//! The mapper over every `.tsrx` in the repository (the TSRX conformance fixtures, solid-diff
//! probes, the package's e2e projects) and over deterministic mutations of each (CRLF line
//! endings, a byte-order mark, truncations, deleted bytes): the span map passes the tsrs rules,
//! the virtual text parses as TSX, it is the text `project_tsrx_for_typecheck` parses and prints,
//! both reject exactly the inputs the compiler's frontend (`solid_tsrx::lower_module`) rejects,
//! with its message, and a file that does not project yields a valid mapper diagnostic over the
//! stub module, never a panic.

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_tsrx_mapper::{STUB_MODULE, code, transform_tsrx};
use solid_tsrx_typecheck::{TsrxTypecheckProjectionOptions, project_tsrx_for_typecheck};
use ts_content_mapper::segments::{Kind, Segment};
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

fn repository_files() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["conformance", "crates", "packages"] {
        tsrx_files(&root.join(dir), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .map(|file| {
            let name = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned();
            (name, std::fs::read_to_string(&file).unwrap())
        })
        .collect()
}

/// Whether `text` parses as TSX (the parse `project_tsrx_for_typecheck` runs on the same text).
fn parses(text: &str) -> Result<(), String> {
    let allocator = Allocator::default();
    let document = Document::new(text, "virtual.tsx");
    solid_syntax::parse_as(&allocator, &document, oxc_span::SourceType::tsx())
        .map(|_| ())
        .map_err(|diagnostic| diagnostic.message)
}

/// What one input yields: `Some(segments)` when it projects.
fn check(name: &str, content: &str) -> Option<Vec<Segment>> {
    let (result, dropped) = transform_tsrx(name, content);
    validate_result(&result, content).unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(
        dropped.overlapping + dropped.not_verbatim,
        0,
        "{name}: {dropped:?}"
    );
    assert_eq!(result.extension, ".tsx");
    if let Some(diagnostic) = result.diagnostics.first() {
        assert_ne!(diagnostic.code, code::INTERNAL, "{name}: {diagnostic:?}");
        assert_eq!(result.text, STUB_MODULE, "{name}");
        assert!(result.mappings.is_empty(), "{name}");
        assert_eq!(result.diagnostics.len(), 1, "{name}");
        return None;
    }
    Some(result.mappings)
}

/// [`check`], plus: the mapper projects exactly the inputs `project_tsrx_for_typecheck` accepts
/// (that path parses the same text; the mapper does not), both reject exactly the inputs the
/// compile's frontend rejects, with the compile's message, and every text the mapper serves
/// parses. Returns whether it projected.
fn check_parses(name: &str, content: &str) -> bool {
    let mapped = check(name, content).is_some();
    let accepted = project_tsrx_for_typecheck(
        content,
        &TsrxTypecheckProjectionOptions {
            filename: Some(name.to_string()),
        },
    );
    assert_eq!(
        mapped,
        accepted.is_ok(),
        "{name}: project_tsrx_for_typecheck {:?}",
        accepted.err().map(|error| error.message)
    );
    let allocator = Allocator::default();
    let compiled = solid_tsrx::lower_module(
        &allocator,
        content,
        Some(name),
        solid_tsrx::DEFAULT_MODULE_NAME,
    );
    assert_eq!(
        accepted.as_ref().err().map(|error| error.message.as_str()),
        compiled
            .as_ref()
            .err()
            .map(|diagnostic| diagnostic.message.as_str()),
        "{name}: the projection and the compile's frontend disagree\n{content}"
    );
    if mapped {
        let text = transform_tsrx(name, content).0.text;
        parses(&text).unwrap_or_else(|error| {
            panic!("{name}: the virtual text does not parse: {error}\n{text}")
        });
    }
    mapped
}

#[test]
fn every_repository_file_maps_validly() {
    let files = repository_files();
    assert!(files.len() >= 60, "found only {} .tsrx files", files.len());
    let (mut projected, mut rejected, mut verbatim, mut atoms) = (0, 0, 0, 0);
    for (name, content) in &files {
        if check_parses(name, content) {
            projected += 1;
            let segments = check(name, content).unwrap();
            verbatim += segments.iter().filter(|s| s.kind == Kind::Verbatim).count();
            atoms += segments.iter().filter(|s| s.kind == Kind::Atom).count();
        } else {
            rejected += 1;
            let error = project_tsrx_for_typecheck(
                content,
                &TsrxTypecheckProjectionOptions {
                    filename: Some(name.clone()),
                },
            )
            .unwrap_err();
            let (result, _) = transform_tsrx(name, content);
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
    eprintln!(
        "{projected} projected ({verbatim} verbatim segments, {atoms} atoms), {rejected} rejected"
    );
    assert!(projected > rejected);
    assert!(atoms > projected, "control flow should produce atoms");
}

/// A deterministic xorshift, so a failure reproduces.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Every file with CRLF line endings, with a byte-order mark, truncated at 16 points and with
/// 16 single deletions: the mapper never panics, every result validates, it projects exactly
/// what `project_tsrx_for_typecheck` and the compile accept and what it serves parses, and the CRLF and BOM
/// variants project like the file.
#[test]
fn mutations_map_validly_or_report() {
    let mut rng = Rng(0x5eed_7a11_c0de_f00d);
    let (mut inputs, mut projected) = (0, 0);
    for (name, content) in repository_files() {
        let accepted = check(&name, &content).is_some();
        for variant in [
            content.replace("\r\n", "\n").replace('\n', "\r\n"),
            format!("\u{feff}{content}"),
        ] {
            inputs += 1;
            assert_eq!(check_parses(&name, &variant), accepted, "{name}");
            projected += usize::from(accepted);
        }
        let mut variants = Vec::new();
        for _ in 0..16 {
            let at = floor_boundary(&content, rng.below(content.len()));
            variants.push(content[..at].to_string());
            let start = floor_boundary(&content, rng.below(content.len()));
            let end = floor_boundary(&content, (start + 1 + rng.below(8)).min(content.len()));
            variants.push(format!("{}{}", &content[..start], &content[end..]));
        }
        for variant in variants {
            inputs += 1;
            projected += usize::from(check_parses(&name, &variant));
        }
    }
    eprintln!("{inputs} mutated inputs, {projected} projected");
}

/// CRLF and a BOM map exactly like the plain text: the same segments, shifted in the original
/// by the BOM or by one byte per line break before them.
#[test]
fn crlf_and_bom_shift_segments_exactly() {
    let plain = "export function List(props: { rows: string[] }) @{\n  <ul>\n    @for (const row of props.rows) {\n      <li>{row}</li>\n    }\n  </ul>\n}\n";
    let crlf = plain.replace('\n', "\r\n");
    let bom = format!("\u{feff}{plain}");
    let (plain_result, _) = transform_tsrx("/p/List.tsrx", plain);
    let (crlf_result, _) = transform_tsrx("/p/List.tsrx", &crlf);
    let (bom_result, _) = transform_tsrx("/p/List.tsrx", &bom);
    validate_result(&crlf_result, &crlf).unwrap();
    validate_result(&bom_result, &bom).unwrap();
    assert_eq!(crlf_result.mappings.len(), plain_result.mappings.len());
    // The BOM stays first (the helper import goes after it): one more verbatim run, its own.
    assert_eq!(bom_result.mappings[0], Segment::verbatim(0, 0, 3));
    assert_eq!(bom_result.mappings.len(), plain_result.mappings.len() + 1);
    for (plain_segment, crlf_segment) in plain_result.mappings.iter().zip(&crlf_result.mappings) {
        assert_eq!(plain_segment.kind, crlf_segment.kind);
        let breaks_before = plain[..plain_segment.original_start as usize]
            .matches('\n')
            .count();
        assert_eq!(
            crlf_segment.original_start,
            plain_segment.original_start + breaks_before as u32,
            "{:?} vs {:?}",
            plain_result.mappings,
            crlf_result.mappings
        );
    }
    for (plain_segment, bom_segment) in plain_result.mappings.iter().zip(&bom_result.mappings[1..])
    {
        assert_eq!(bom_segment.original_start, plain_segment.original_start + 3);
        assert_eq!(bom_segment.original_length, plain_segment.original_length);
        assert_eq!(bom_segment.kind, plain_segment.kind);
    }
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
