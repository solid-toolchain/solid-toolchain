//! The mapper over every `.tsrx` in the repository (the TSRX conformance fixtures, solid-diff
//! probes, the package's e2e projects) and over deterministic mutations of each (CRLF line
//! endings, a byte-order mark, truncations, deleted bytes): the span map passes the tsrs rules,
//! a module the compiler's frontend (`solid_tsrx::lower_module`) accepts projects to TSX that
//! parses, with no diagnostic, and is the text `project_tsrx_for_typecheck` parses and prints; a
//! module it rejects reports exactly its error, once, over the editor recovery's projection or
//! over the stub module, and `project_tsrx_for_typecheck` serves the same recovery with the same
//! error or rejects it with that error; never a panic.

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

/// What one input yields.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    /// The compile accepts it: projected, no diagnostic.
    Accepted,
    /// The compile rejects it: the editor recovery's projection, with the compile's error.
    Recovered,
    /// The compile rejects it and the recovery does not project: the stub, with the error.
    Stub,
}

/// The mapper's result for one input: valid, and its outcome with its segments.
fn check(name: &str, content: &str) -> (Outcome, Vec<Segment>) {
    let (result, dropped) = transform_tsrx(name, content);
    validate_result(&result, content).unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(
        dropped.overlapping + dropped.not_verbatim,
        0,
        "{name}: {dropped:?}"
    );
    assert_eq!(result.extension, ".tsx");
    let Some(diagnostic) = result.diagnostics.first() else {
        return (Outcome::Accepted, result.mappings);
    };
    assert_ne!(diagnostic.code, code::INTERNAL, "{name}: {diagnostic:?}");
    assert_eq!(result.diagnostics.len(), 1, "{name}");
    if result.text == STUB_MODULE {
        assert!(result.mappings.is_empty(), "{name}");
        return (Outcome::Stub, result.mappings);
    }
    (Outcome::Recovered, result.mappings)
}

/// [`check`], plus, against the compile's frontend and `project_tsrx_for_typecheck`:
/// - an accepted module is one the compile accepts; its text parses, and the typecheck
///   projection accepts it with no error;
/// - a rejected one (recovered or stub) is one the compile rejects, and its one diagnostic is
///   the compile's message (its `(line:column)` turned into the position);
/// - a recovered text parses unless the engine parsed the module completely (a later stage
///   rejects it: the text then holds the authored syntax error the scaffold parse rejects); the
///   typecheck projection serves the recovery with the compile's error exactly when the text
///   parses, and rejects the module with that error otherwise.
///
/// Returns the outcome.
fn check_parses(name: &str, content: &str) -> Outcome {
    let (outcome, _) = check(name, content);
    let typecheck = project_tsrx_for_typecheck(
        content,
        &TsrxTypecheckProjectionOptions {
            filename: Some(name.to_string()),
        },
    );
    let allocator = Allocator::default();
    let compiled = solid_tsrx::lower_module(
        &allocator,
        content,
        Some(name),
        solid_tsrx::DEFAULT_MODULE_NAME,
    );
    let (result, _) = transform_tsrx(name, content);
    let Err(compile_error) = compiled else {
        assert_eq!(
            outcome,
            Outcome::Accepted,
            "{name}: the compile accepts it\n{content}"
        );
        let projection = typecheck
            .unwrap_or_else(|error| panic!("{name}: project_tsrx_for_typecheck {}", error.message));
        assert_eq!(projection.error, None, "{name}");
        parses(&result.text).unwrap_or_else(|error| {
            panic!(
                "{name}: the virtual text does not parse: {error}\n{}",
                result.text
            )
        });
        return outcome;
    };
    assert_ne!(
        outcome,
        Outcome::Accepted,
        "{name}: the compile rejects it\n{content}"
    );
    let message = &result.diagnostics[0].message_text;
    assert!(
        compile_error.message == *message
            || compile_error
                .message
                .strip_prefix(message.as_str())
                .is_some_and(|rest| rest.starts_with(" (") && rest.ends_with(')')),
        "{name}: {message:?} is not the compile's {:?}\n{content}",
        compile_error.message
    );
    let typecheck_error = match &typecheck {
        Ok(projection) => projection.error.as_ref().map(|error| &error.message),
        Err(error) => Some(&error.message),
    };
    assert_eq!(
        typecheck_error,
        Some(&compile_error.message),
        "{name}: the typecheck projection's error\n{content}"
    );
    match outcome {
        Outcome::Stub => assert!(
            typecheck.is_err(),
            "{name}: the typecheck projection serves"
        ),
        Outcome::Recovered => {
            let parsed = parses(&result.text);
            assert_eq!(
                typecheck.is_ok(),
                parsed.is_ok(),
                "{name}: the typecheck projection serves exactly the recoveries that parse"
            );
            if let Err(error) = parsed {
                let (_, engine_recovered) =
                    solid_tsrx::parse_recovering_tape(content, name).unwrap();
                assert!(
                    !engine_recovered,
                    "{name}: an engine recovery projected to text that does not parse: {error}\n{}",
                    result.text
                );
            }
        }
        Outcome::Accepted => unreachable!(),
    }
    outcome
}

#[test]
fn every_repository_file_maps_validly() {
    let files = repository_files();
    assert!(files.len() >= 60, "found only {} .tsrx files", files.len());
    let (mut projected, mut recovered, mut rejected, mut verbatim, mut atoms) = (0, 0, 0, 0, 0);
    for (name, content) in &files {
        match check_parses(name, content) {
            Outcome::Accepted => {
                projected += 1;
                let (_, segments) = check(name, content);
                verbatim += segments.iter().filter(|s| s.kind == Kind::Verbatim).count();
                atoms += segments.iter().filter(|s| s.kind == Kind::Atom).count();
            }
            Outcome::Recovered => recovered += 1,
            Outcome::Stub => rejected += 1,
        }
    }
    eprintln!(
        "{projected} projected ({verbatim} verbatim segments, {atoms} atoms), {recovered} recovered, {rejected} stubs"
    );
    assert!(projected > recovered + rejected);
    assert!(recovered > 0, "the error probes recover");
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
/// 16 single deletions: the mapper never panics, every result validates and is what
/// [`check_parses`] requires against the compile and `project_tsrx_for_typecheck`, and the CRLF
/// and BOM variants have the file's outcome.
#[test]
fn mutations_map_validly_or_report() {
    let mut rng = Rng(0x5eed_7a11_c0de_f00d);
    let (mut inputs, mut projected, mut recovered) = (0, 0, 0);
    let mut count = |outcome| {
        inputs += 1;
        projected += usize::from(outcome == Outcome::Accepted);
        recovered += usize::from(outcome == Outcome::Recovered);
    };
    for (name, content) in repository_files() {
        let (outcome, _) = check(&name, &content);
        for variant in [
            content.replace("\r\n", "\n").replace('\n', "\r\n"),
            format!("\u{feff}{content}"),
        ] {
            let variant_outcome = check_parses(&name, &variant);
            assert_eq!(variant_outcome, outcome, "{name}");
            count(variant_outcome);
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
            count(check_parses(&name, &variant));
        }
    }
    eprintln!("{inputs} mutated inputs, {projected} projected, {recovered} recovered");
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
    // The engine's editor recovery does not recover from an incomplete expression either.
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
