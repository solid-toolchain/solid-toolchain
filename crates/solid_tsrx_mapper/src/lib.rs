//! A content mapper for `.tsrx` (`docs/typecheck-design.md` §2): tsrs (or TypeScript 7.1) hands
//! it a `.tsrx` file's text, it answers with the virtual TSX of [`project_tsrx_for_typecheck`]
//! and a span map, and the checker reports its diagnostics at the authored `.tsrx` positions.
//!
//! - Positions are UTF-8 bytes, the crate's native unit: no conversion on either side.
//! - The virtual TSX is [`project_tsrx_for_mapper`]'s: the projection as written, not parsed
//!   and reprinted (design §3.3).
//! - The span map (design §2.2 step 2): authored text copied into the virtual TSX is verbatim;
//!   generated text (a `<__tsrx_For0>` tag, its `each=`, a helper import, an IIFE around a
//!   code block) is an atom for the authored construct it stands for (`@for`, the iterable, the
//!   helper's first use, `@{`), so a type error there is reported on authored syntax. Atoms
//!   carry no language-service features except a construct's head (hover, go to definition).
//! - A file the compile's frontend rejects gets the compile's error as one mapper diagnostic,
//!   over the projection of the parser's editor recovery (the file keeps its types) or over a
//!   stub module when the recovery fails; never an RPC error (each of those counts toward tsrs's
//!   budget of 5 before the mapper is disabled).
//! - Results are cached per project by (file name, content hash).

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rustc_hash::{FxHashMap, FxHasher};
use solid_tsrx_typecheck::{
    SpanKind, SpanSegment, TsrxTypecheckProjectionOptions, project_tsrx_for_mapper,
};
use ts_content_mapper::segments::{Dropped, Kind, Segment, feature};
use ts_content_mapper::{
    CloseProjectParams, InitializeParams, InitializeResult, Mapper, MapperDiagnostic,
    OpenProjectParams, OpenProjectResult, PositionEncoding, RpcError, TransformParams,
    TransformResult, verbatim_segments,
};

/// The prefix tsrs prints before our codes: `error solid-tsrx1: …`.
pub const DIAGNOSTIC_SOURCE: &str = "solid-tsrx";

/// The module tsrs reads for a file that does not project: no exports, so importers see
/// "no exported member" rather than a cascade inside the file.
pub const STUB_MODULE: &str = "export {};\n";

/// Mapper diagnostic codes, one per frontend error kind.
pub mod code {
    /// The engine, the IR or the scaffold parse rejects the module.
    pub const PARSE: i32 = 1;
    /// The lowering cannot build the tree.
    pub const TRANSFORM: i32 = 2;
    /// The projection panicked (a compiler bug; reported, never fatal).
    pub const INTERNAL: i32 = 3;
}

/// Cached results per project before the oldest is evicted.
const CACHE_CAPACITY: usize = 8192;

#[derive(Default)]
struct ProjectCache {
    entries: FxHashMap<CacheKey, Arc<TransformResult>>,
    order: VecDeque<CacheKey>,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct CacheKey {
    file_name: String,
    length: usize,
    hash: u64,
}

impl ProjectCache {
    fn insert(&mut self, key: CacheKey, result: Arc<TransformResult>) {
        if self.entries.insert(key.clone(), result).is_none() {
            self.order.push_back(key);
            while self.order.len() > CACHE_CAPACITY {
                if let Some(oldest) = self.order.pop_front() {
                    self.entries.remove(&oldest);
                }
            }
        }
    }
}

/// Counters for `--stats` / `SOLID_TSRX_MAPPER_STATS`.
#[derive(Debug, Default)]
pub struct Stats {
    pub transforms: AtomicU64,
    pub cache_hits: AtomicU64,
    pub failures: AtomicU64,
    pub projection_nanos: AtomicU64,
    pub bytes_in: AtomicU64,
    pub bytes_out: AtomicU64,
    pub segments: AtomicU64,
    pub dropped_overlapping: AtomicU64,
    pub dropped_not_verbatim: AtomicU64,
}

impl Stats {
    pub fn summary(&self) -> String {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        format!(
            "solid-tsrx-mapper: {} transforms ({} cached, {} with diagnostics), projection {:.1} ms, {} B in, {} B out, {} segments ({} overlapping and {} not-verbatim runs dropped)",
            load(&self.transforms),
            load(&self.cache_hits),
            load(&self.failures),
            load(&self.projection_nanos) as f64 / 1e6,
            load(&self.bytes_in),
            load(&self.bytes_out),
            load(&self.segments),
            load(&self.dropped_overlapping),
            load(&self.dropped_not_verbatim),
        )
    }
}

/// The `.tsrx` mapper.
#[derive(Default)]
pub struct TsrxMapper {
    projects: Mutex<FxHashMap<String, Arc<Mutex<ProjectCache>>>>,
    pub stats: Stats,
}

impl TsrxMapper {
    pub fn new() -> Self {
        Self::default()
    }

    fn cache(&self, project_handle: &str) -> Option<Arc<Mutex<ProjectCache>>> {
        self.projects
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(project_handle)
            .cloned()
    }
}

impl Mapper for TsrxMapper {
    fn initialize(&self, _params: InitializeParams) -> Result<InitializeResult, RpcError> {
        // tsrs always offers utf-8; a host that does not would reject us at once, which is the
        // right outcome (we never convert).
        Ok(InitializeResult {
            position_encoding: PositionEncoding::Utf8,
            diagnostic_source: DIAGNOSTIC_SOURCE.into(),
        })
    }

    fn open_project(&self, params: OpenProjectParams) -> Result<OpenProjectResult, RpcError> {
        self.projects
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(params.project_handle, Arc::default());
        Ok(OpenProjectResult::default())
    }

    fn transform(&self, params: TransformParams) -> Result<Arc<TransformResult>, RpcError> {
        self.stats.transforms.fetch_add(1, Ordering::Relaxed);
        self.stats
            .bytes_in
            .fetch_add(params.content.len() as u64, Ordering::Relaxed);
        let cache = self.cache(&params.project_handle);
        let key = cache.as_ref().map(|_| {
            let mut hasher = FxHasher::default();
            params.content.hash(&mut hasher);
            CacheKey {
                file_name: params.file_name.clone(),
                length: params.content.len(),
                hash: hasher.finish(),
            }
        });
        if let (Some(cache), Some(key)) = (&cache, &key)
            && let Some(hit) = cache
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .entries
                .get(key)
                .cloned()
        {
            self.stats.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(hit);
        }
        let started = Instant::now();
        let (result, dropped) = transform_tsrx(&params.file_name, &params.content);
        self.stats
            .projection_nanos
            .fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.stats
            .bytes_out
            .fetch_add(result.text.len() as u64, Ordering::Relaxed);
        self.stats
            .segments
            .fetch_add(result.mappings.len() as u64, Ordering::Relaxed);
        self.stats
            .dropped_overlapping
            .fetch_add(dropped.overlapping as u64, Ordering::Relaxed);
        self.stats
            .dropped_not_verbatim
            .fetch_add(dropped.not_verbatim as u64, Ordering::Relaxed);
        if !result.diagnostics.is_empty() {
            self.stats.failures.fetch_add(1, Ordering::Relaxed);
        }
        let result = Arc::new(result);
        if let (Some(cache), Some(key)) = (cache, key) {
            cache
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .insert(key, result.clone());
        }
        Ok(result)
    }

    fn close_project(&self, params: CloseProjectParams) {
        self.projects
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&params.project_handle);
    }
}

/// What an atom opts into: a construct head (the generated tag standing for `@for`, `@if`, …)
/// hovers and goes to definition through it; any other atom maps diagnostics only. Renames and
/// edits never go through an atom (tsrs requires verbatim geometry for those anyway).
const HEAD_FEATURES: u32 = feature::HOVER | feature::DEFINITION;

/// Turns the projection's span map into protocol segments: verbatim runs re-checked as
/// equal text (and merged where adjacent on both sides), atoms with their features.
pub fn segments(
    spans: &[SpanSegment],
    virtual_text: &str,
    original: &str,
) -> (Vec<Segment>, Dropped) {
    let (verbatim, mut dropped) = verbatim_segments(
        spans
            .iter()
            .filter(|span| span.kind == SpanKind::Verbatim)
            .map(|span| {
                (
                    span.generated_start,
                    span.source_start,
                    span.generated_end - span.generated_start,
                )
            }),
        virtual_text,
        original,
    );
    let mut all = verbatim;
    for span in spans {
        let SpanKind::Atom { head } = span.kind else {
            continue;
        };
        let on_boundaries = virtual_text.is_char_boundary(span.generated_start as usize)
            && virtual_text.is_char_boundary(span.generated_end as usize)
            && original.is_char_boundary(span.source_start as usize)
            && original.is_char_boundary(span.source_end as usize)
            && span.generated_end as usize <= virtual_text.len()
            && span.source_end as usize <= original.len();
        if !on_boundaries {
            dropped.not_verbatim += 1;
            continue;
        }
        all.push(Segment {
            virtual_start: span.generated_start,
            virtual_length: span.generated_end - span.generated_start,
            original_start: span.source_start,
            original_length: span.source_end - span.source_start,
            kind: Kind::Atom,
            features: Some(if head { HEAD_FEATURES } else { feature::NONE }),
        });
    }
    all.sort_by_key(|segment| segment.virtual_start);
    // Atoms cover only generated text, so they never overlap a verbatim run; keep the check.
    let mut end = 0;
    all.retain(|segment| {
        let keep = segment.virtual_start >= end;
        if keep {
            end = segment.virtual_end();
        } else {
            dropped.overlapping += 1;
        }
        keep
    });
    (all, dropped)
}

/// One file's transform result: the projection and its span map (with the compile's error as a
/// mapper diagnostic when the projection is the editor recovery of a module the compile
/// rejects), or a stub module and the error. Never fails; a panic in the projection is reported
/// as [`code::INTERNAL`].
pub fn transform_tsrx(file_name: &str, content: &str) -> (TransformResult, Dropped) {
    let options = TsrxTypecheckProjectionOptions {
        filename: Some(file_name.to_string()),
    };
    let projected = catch_unwind(AssertUnwindSafe(|| {
        project_tsrx_for_mapper(content, &options)
    }));
    match projected {
        Ok(Ok(projection)) => {
            let (mappings, dropped) = segments(&projection.segments, &projection.code, content);
            (
                TransformResult {
                    text: projection.code,
                    extension: ".tsx".into(),
                    mappings,
                    diagnostics: projection
                        .error
                        .iter()
                        .map(|error| diagnostic(content, error))
                        .collect(),
                },
                dropped,
            )
        }
        Ok(Err(error)) => (stub_with(diagnostic(content, &error)), Dropped::default()),
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|message| (*message).to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".into());
            (
                stub(
                    content,
                    &format!("internal error in the TSRX typecheck projection: {message}"),
                    code::INTERNAL,
                ),
                Dropped::default(),
            )
        }
    }
}

/// Where authored spans of a `.tsrx` file are in the virtual TSX a type checker reads for it
/// (the text of [`transform_tsrx`], this mapper's own answer for `content`): that text and, per
/// span (UTF-8 byte offsets), the virtual start of the first verbatim run that copies the whole
/// span. `None`: the span is generated, or no run copies it whole (an atom's text stands for
/// it), so nothing can be asked there.
pub fn virtual_starts(
    file_name: &str,
    content: &str,
    spans: &[(u32, u32)],
) -> (String, Vec<Option<u32>>) {
    let (result, _) = transform_tsrx(file_name, content);
    let verbatim: Vec<&Segment> = result
        .mappings
        .iter()
        .filter(|segment| segment.kind == Kind::Verbatim)
        .collect();
    let starts = spans
        .iter()
        .map(|&(start, end)| {
            verbatim
                .iter()
                .find(|segment| {
                    segment.original_start <= start
                        && end <= segment.original_start + segment.original_length
                })
                .map(|segment| segment.virtual_start + (start - segment.original_start))
        })
        .collect();
    (result.text, starts)
}

/// The mapper diagnostic for the compile's error.
fn diagnostic(content: &str, error: &solid_tsrx::FrontendError) -> MapperDiagnostic {
    let code = match error.kind {
        solid_tsrx::FrontendErrorKind::Parse => code::PARSE,
        solid_tsrx::FrontendErrorKind::Transform => code::TRANSFORM,
    };
    let (message_text, start, length) = locate(content, &error.message);
    MapperDiagnostic {
        message_text,
        start,
        length,
        code,
    }
}

fn stub(content: &str, message: &str, code: i32) -> TransformResult {
    let (message_text, start, length) = locate(content, message);
    stub_with(MapperDiagnostic {
        message_text,
        start,
        length,
        code,
    })
}

fn stub_with(diagnostic: MapperDiagnostic) -> TransformResult {
    TransformResult {
        text: STUB_MODULE.into(),
        extension: ".tsx".into(),
        mappings: vec![],
        diagnostics: vec![diagnostic],
    }
}

/// Splits a frontend message's trailing ` (line:column)` (1-based line, 0-based UTF-16 column,
/// `solid_tsrx::line_column`) off and turns it into a UTF-8 offset in `content`, spanning the
/// character there (empty at a line end or the end of the file). Without a position: offset 0,
/// empty.
fn locate(content: &str, message: &str) -> (String, u32, u32) {
    let parsed = message
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .and_then(|(text, position)| {
            let (line, column) = position.split_once(':')?;
            Some((text, line.parse::<u32>().ok()?, column.parse::<u32>().ok()?))
        });
    let Some((text, line, column)) = parsed else {
        return (message.to_string(), 0, 0);
    };
    let start = offset_of(content, line, column);
    let length = content[start..]
        .chars()
        .next()
        .filter(|ch| !matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        .map_or(0, char::len_utf8);
    (text.to_string(), start as u32, length as u32)
}

/// The UTF-8 offset of a 1-based line and 0-based UTF-16 column, with `solid_tsrx`'s line
/// terminators (`\n`, `\r\n`, `\r`, U+2028, U+2029); clamped to the line's end.
pub fn offset_of(content: &str, line: u32, column: u32) -> usize {
    let mut current = 1;
    let mut line_start = 0;
    let mut chars = content.char_indices().peekable();
    while current < line {
        let Some((position, ch)) = chars.next() else {
            return content.len();
        };
        let next = match ch {
            '\r' => match chars.peek() {
                Some((_, '\n')) => {
                    chars.next();
                    position + 2
                }
                _ => position + 1,
            },
            '\n' | '\u{2028}' | '\u{2029}' => position + ch.len_utf8(),
            _ => continue,
        };
        current += 1;
        line_start = next;
    }
    let mut units = 0;
    for (position, ch) in content[line_start..].char_indices() {
        if units >= column || matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return line_start + position;
        }
        units += ch.len_utf16() as u32;
    }
    content.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_frontend_positions() {
        let content = "é🚀\r\nab🚀c\u{2028}x";
        assert_eq!(offset_of(content, 1, 0), 0);
        assert_eq!(offset_of(content, 1, 1), 2);
        assert_eq!(offset_of(content, 1, 3), 6);
        assert_eq!(offset_of(content, 2, 0), 8);
        assert_eq!(offset_of(content, 2, 4), 14);
        assert_eq!(offset_of(content, 2, 99), 15);
        assert_eq!(offset_of(content, 3, 0), 18);
        assert_eq!(offset_of(content, 9, 0), content.len());
        assert_eq!(
            locate(content, "Unexpected token (2:2)"),
            ("Unexpected token".into(), 10, 4)
        );
        assert_eq!(locate(content, "no position"), ("no position".into(), 0, 0));
        assert_eq!(locate(content, "end (1:3)"), ("end".into(), 6, 0));
    }

    #[test]
    fn maps_authored_tokens_into_the_virtual_text() {
        let content = "export function Rows(props: { rows: string[] }) @{\n  <ul>\n    @for (const row of props.rows) {\n      <li>{row.length}</li>\n    }\n  </ul>\n}\n";
        let span = |needle: &str| {
            let start = content.find(needle).unwrap() as u32;
            (start, start + needle.len() as u32)
        };
        let (rows, length, for_keyword) = (span("props.rows"), span("length"), span("@for"));
        let (text, starts) = virtual_starts("Rows.tsrx", content, &[rows, length, for_keyword]);
        assert_eq!(text, transform_tsrx("Rows.tsrx", content).0.text);
        for ((start, end), found) in [rows, length].into_iter().zip(&starts) {
            let at = found.expect("an authored token is copied verbatim") as usize;
            assert_eq!(
                &text[at..at + (end - start) as usize],
                &content[start as usize..end as usize]
            );
        }
        // `@for` is generated text standing for the construct (an atom): nothing to ask.
        assert_eq!(starts[2], None);
    }
}
