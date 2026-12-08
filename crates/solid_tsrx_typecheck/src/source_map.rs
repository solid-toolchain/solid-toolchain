//! Source-map support for the authored-text TSRX projection.
//!
//! Oxc codegen maps generated JavaScript back to the projected TSX. This
//! module records the authored bytes copied into that projection and composes
//! codegen's map through those exact ranges. Generated projection gaps remain
//! explicitly unmapped instead of being attributed to nearby TSRX syntax.

use oxc_sourcemap::{SourceMap, SourceMapBuilder};
use oxc_syntax::identifier::is_identifier_name;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ProjectionSegment {
    projected_start: u32,
    projected_end: u32,
    authored_start: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ExactMapping {
    pub authored_start: u32,
    pub generated_start: u32,
    pub length: u32,
}

/// Generated projected text standing for an authored range: a control-flow component's tag for
/// its `@` keyword, an `each=` attribute for the iterable, a helper import for the helper's
/// first use. Never overlaps a verbatim run (atoms cover only generated text).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ProjectionAtom {
    projected_start: u32,
    projected_end: u32,
    authored_start: u32,
    authored_end: u32,
    head: bool,
    /// The generated text is the authored text and names the same entity ([`SpanKind::Alias`]).
    alias: bool,
}

/// How a [`SpanSegment`] maps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpanKind {
    /// Equal text on both sides, mapped position for position.
    Verbatim,
    /// Generated text standing for the whole authored range; `head` marks a construct's head (a
    /// control-flow component's tag name standing for its `@` keyword), where hover and
    /// go-to-definition may follow the mapping.
    Atom { head: bool },
    /// Generated text equal to the authored range and naming the same entity, where the
    /// authored text means two things: the attribute name `title` of a shorthand attribute
    /// `{title}` (projected `title={title}`, whose value is the verbatim copy). Navigation
    /// (hover, definition, references) may follow it; an edit never does, since no edit of the
    /// name alone is TSRX.
    Alias,
}

/// One entry of a projection's span map, in projected (virtual) order. Offsets are UTF-8 bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpanSegment {
    pub generated_start: u32,
    pub generated_end: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub kind: SpanKind,
}

/// The authored ranges copied into projected TSX (verbatim runs), and the authored constructs
/// the generated text stands for (atoms).
#[derive(Debug)]
pub struct ProjectionMap {
    enabled: bool,
    segments: Vec<ProjectionSegment>,
    atoms: Vec<ProjectionAtom>,
}

impl ProjectionMap {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            segments: Vec::new(),
            atoms: Vec::new(),
        }
    }

    /// Records that the generated `[projected_start, projected_end)` stands for the authored
    /// `[authored_start, authored_end)`. Empty ranges are ignored; an atom adjacent to the
    /// previous one with the same authored range extends it.
    pub fn record_atom(
        &mut self,
        projected_start: u32,
        projected_end: u32,
        (authored_start, authored_end): (u32, u32),
        head: bool,
    ) {
        if !self.enabled || projected_end <= projected_start || authored_end <= authored_start {
            return;
        }
        if let Some(previous) = self.atoms.last_mut()
            && previous.projected_end == projected_start
            && previous.authored_start == authored_start
            && previous.authored_end == authored_end
            && previous.head == head
            && !previous.alias
        {
            previous.projected_end = projected_end;
            return;
        }
        self.atoms.push(ProjectionAtom {
            projected_start,
            projected_end,
            authored_start,
            authored_end,
            head,
            alias: false,
        });
    }

    /// Records that the generated `[projected_start, projected_end)`, equal to the authored
    /// `[authored_start, authored_end)`, names the same entity in another role ([`SpanKind::Alias`]).
    pub fn record_alias(
        &mut self,
        projected_start: u32,
        projected_end: u32,
        (authored_start, authored_end): (u32, u32),
    ) {
        if !self.enabled || projected_end <= projected_start || authored_end <= authored_start {
            return;
        }
        self.atoms.push(ProjectionAtom {
            projected_start,
            projected_end,
            authored_start,
            authored_end,
            head: false,
            alias: true,
        });
    }

    /// Makes room for `length` bytes inserted at projected offset `at` (the helper imports):
    /// everything at or after `at` moves; a verbatim run containing `at` is split around it.
    pub(crate) fn insert(&mut self, at: u32, length: u32) {
        if length == 0 {
            return;
        }
        let mut split = None;
        for segment in &mut self.segments {
            if segment.projected_start >= at {
                segment.projected_start += length;
                segment.projected_end += length;
            } else if segment.projected_end > at {
                let tail = ProjectionSegment {
                    projected_start: at + length,
                    projected_end: segment.projected_end + length,
                    authored_start: segment.authored_start + (at - segment.projected_start),
                };
                segment.projected_end = at;
                split = Some(tail);
            }
        }
        if let Some(tail) = split {
            let index = self
                .segments
                .partition_point(|segment| segment.projected_start < tail.projected_start);
            self.segments.insert(index, tail);
        }
        for atom in &mut self.atoms {
            if atom.projected_start >= at {
                atom.projected_start += length;
                atom.projected_end += length;
            }
        }
    }

    /// The span map: verbatim runs and atoms, ordered and disjoint in projected space.
    pub fn span_segments(&self) -> Vec<SpanSegment> {
        let verbatim = self.segments.iter().map(|segment| SpanSegment {
            generated_start: segment.projected_start,
            generated_end: segment.projected_end,
            source_start: segment.authored_start,
            source_end: segment.authored_start + (segment.projected_end - segment.projected_start),
            kind: SpanKind::Verbatim,
        });
        let atoms = self.atoms.iter().map(|atom| SpanSegment {
            generated_start: atom.projected_start,
            generated_end: atom.projected_end,
            source_start: atom.authored_start,
            source_end: atom.authored_end,
            kind: if atom.alias {
                SpanKind::Alias
            } else {
                SpanKind::Atom { head: atom.head }
            },
        });
        let mut all: Vec<SpanSegment> = verbatim.chain(atoms).collect();
        all.sort_by_key(|segment| segment.generated_start);
        all
    }

    pub fn record_verbatim(
        &mut self,
        projected_start: u32,
        authored_start: u32,
        authored_end: u32,
    ) {
        if !self.enabled || authored_end <= authored_start {
            return;
        }
        let len = authored_end - authored_start;
        let projected_end = projected_start + len;
        if let Some(previous) = self.segments.last_mut()
            && previous.projected_end == projected_start
            && previous.authored_start + (previous.projected_end - previous.projected_start)
                == authored_start
        {
            previous.projected_end = projected_end;
            return;
        }
        self.segments.push(ProjectionSegment {
            projected_start,
            projected_end,
            authored_start,
        });
    }

    pub(super) fn authored_offset(&self, projected_offset: u32) -> Option<u32> {
        let index = self
            .segments
            .partition_point(|segment| segment.projected_start <= projected_offset);
        let segment = self.segments.get(index.checked_sub(1)?)?;
        (projected_offset < segment.projected_end)
            .then(|| segment.authored_start + projected_offset - segment.projected_start)
    }

    fn authored_run(&self, projected_offset: u32) -> Option<(u32, u32)> {
        let index = self
            .segments
            .partition_point(|segment| segment.projected_start <= projected_offset);
        let segment = self.segments.get(index.checked_sub(1)?)?;
        (projected_offset < segment.projected_end).then(|| {
            (
                segment.authored_start + projected_offset - segment.projected_start,
                segment.projected_end - projected_offset,
            )
        })
    }
}

/// Return exact equal-text runs between generated TSX and authored TSRX.
///
/// Source-map points delimit generated token runs, while [`ProjectionMap`]
/// limits each candidate to one affine authored range. Comparing the bytes
/// before publishing a run keeps the editor mapping fail-closed across
/// compiler-created helpers, reordered controls, and normalized trivia.
pub(super) fn exact_mappings(
    intermediate: &SourceMap<'_>,
    projection: &ProjectionMap,
    projected_source: &str,
    authored_source: &str,
    generated_source: &str,
) -> Vec<ExactMapping> {
    #[derive(Clone, Copy)]
    struct Point {
        generated: u32,
        projected: Option<u32>,
    }

    let generated_lines = LineOffsets::new(generated_source);
    let projected_lines = LineOffsets::new(projected_source);
    let mut points = Vec::new();
    for token in intermediate.get_tokens() {
        let Some(generated) =
            generated_lines.byte_offset(token.get_dst_line(), token.get_dst_col())
        else {
            continue;
        };
        let projected = token
            .get_source_id()
            .and_then(|_| projected_lines.byte_offset(token.get_src_line(), token.get_src_col()));
        points.push(Point {
            generated,
            projected,
        });
    }

    let mut mappings: Vec<ExactMapping> = Vec::new();
    for (index, point) in points.iter().enumerate() {
        let Some(projected) = point.projected else {
            continue;
        };
        let Some((authored_start, authored_run)) = projection.authored_run(projected) else {
            continue;
        };
        let generated_end = points
            .get(index + 1)
            .map_or(generated_source.len() as u32, |next| next.generated);
        if generated_end <= point.generated {
            continue;
        }
        let maximum = authored_run
            .min(generated_end - point.generated)
            .min(authored_source.len() as u32 - authored_start)
            .min(generated_source.len() as u32 - point.generated);
        let authored = &authored_source.as_bytes()
            [authored_start as usize..(authored_start + maximum) as usize];
        let generated = &generated_source.as_bytes()
            [point.generated as usize..(point.generated + maximum) as usize];
        let mut length = authored
            .iter()
            .zip(generated)
            .take_while(|(authored, generated)| authored == generated)
            .count() as u32;
        while length > 0
            && (!authored_source.is_char_boundary((authored_start + length) as usize)
                || !generated_source.is_char_boundary((point.generated + length) as usize))
        {
            length -= 1;
        }
        if length == 0 {
            continue;
        }
        if let Some(previous) = mappings.last_mut()
            && previous.authored_start + previous.length == authored_start
            && previous.generated_start + previous.length == point.generated
        {
            previous.length += length;
        } else {
            mappings.push(ExactMapping {
                authored_start,
                generated_start: point.generated,
                length,
            });
        }
    }
    mappings
}

/// Compose an Oxc JavaScript → projected-TSX map into a JavaScript → authored-
/// TSRX map. Tokens landing in generated projection gaps are retained as
/// source-less mappings so a preceding authored mapping cannot bleed across
/// generated code.
pub(super) fn compose(
    intermediate: &SourceMap<'_>,
    projection: &ProjectionMap,
    projected_source: &str,
    authored_source: &str,
    filename: &str,
) -> String {
    let projected_lines = LineOffsets::new(projected_source);
    let authored_lines = LineOffsets::new(authored_source);
    let mut builder = SourceMapBuilder::default();
    let source_id = builder.set_source_and_content(filename, authored_source);
    if let Some(file) = intermediate.get_file() {
        builder.set_file(file);
    }

    for token in intermediate.get_tokens() {
        let mapped = token
            .get_source_id()
            .and_then(|_| projected_lines.byte_offset(token.get_src_line(), token.get_src_col()))
            .and_then(|offset| projection.authored_offset(offset))
            .and_then(|offset| authored_lines.line_column(offset));

        if let Some((line, column)) = mapped {
            let name_id = token
                .get_name_id()
                .and_then(|id| intermediate.get_name(id))
                // Oxc derives names by slicing a node's source span. Projected
                // wrapper and whole-pattern spans can therefore yield strings
                // such as `{ name }`, which are not source-map symbol names.
                .filter(|name| is_identifier_name(name))
                .map(|name| builder.add_name(name));
            builder.add_token(
                token.get_dst_line(),
                token.get_dst_col(),
                line,
                column,
                Some(source_id),
                name_id,
            );
        } else {
            builder.add_token(token.get_dst_line(), token.get_dst_col(), 0, 0, None, None);
        }
    }

    builder.into_sourcemap().to_json_string()
}

/// Converts between UTF-8 byte offsets and source-map line/UTF-16-column
/// coordinates. JavaScript source maps count lines from zero.
struct LineOffsets<'a> {
    source: &'a str,
    starts: Vec<u32>,
    /// Per-line `(relative UTF-8 byte, UTF-16 column)` boundaries, every
    /// character's start and the line's end (its terminator included). Empty
    /// for an ASCII line, where the byte and the column are the same number:
    /// a line with a character has at least two boundaries.
    columns: Vec<Vec<(u32, u32)>>,
}

impl<'a> LineOffsets<'a> {
    fn new(source: &'a str) -> Self {
        let starts = line_starts(source);
        let columns = starts
            .iter()
            .enumerate()
            .map(|(line, start)| {
                let line = &source[*start as usize..line_end(&starts, source, line)];
                if line.is_ascii() {
                    return Vec::new();
                }
                let mut utf16 = 0u32;
                let mut boundaries = Vec::with_capacity(line.chars().count() + 1);
                for (relative, character) in line.char_indices() {
                    boundaries.push((relative as u32, utf16));
                    utf16 += character.len_utf16() as u32;
                }
                boundaries.push((line.len() as u32, utf16));
                boundaries
            })
            .collect();
        Self {
            source,
            starts,
            columns,
        }
    }

    /// The length of an ASCII line, its terminator included.
    fn ascii_length(&self, line: usize) -> u32 {
        (line_end(&self.starts, self.source, line) - self.starts[line] as usize) as u32
    }

    fn byte_offset(&self, line: u32, utf16_column: u32) -> Option<u32> {
        let line = line as usize;
        let start = *self.starts.get(line)?;
        let boundaries = self.columns.get(line)?;
        if boundaries.is_empty() {
            return (utf16_column <= self.ascii_length(line)).then(|| start + utf16_column);
        }
        let index = boundaries
            .binary_search_by_key(&utf16_column, |(_, column)| *column)
            .ok()?;
        Some(start + boundaries[index].0)
    }

    fn line_column(&self, byte_offset: u32) -> Option<(u32, u32)> {
        let byte_offset = byte_offset as usize;
        if byte_offset > self.source.len() {
            return None;
        }
        let line = self
            .starts
            .partition_point(|start| *start as usize <= byte_offset)
            .checked_sub(1)?;
        let start = self.starts[line] as usize;
        let relative = (byte_offset - start) as u32;
        let boundaries = &self.columns[line];
        // An offset on a line lies within it (the last line's end included),
        // and every byte of an ASCII line starts a character.
        if boundaries.is_empty() {
            return Some((line as u32, relative));
        }
        let index = boundaries
            .binary_search_by_key(&relative, |(byte, _)| *byte)
            .ok()?;
        let column = boundaries[index].1;
        Some((line as u32, column))
    }
}

/// Each line's first byte: after `\r\n`, a lone `\r`, `\n`, U+2028 or U+2029.
fn line_starts(source: &str) -> Vec<u32> {
    let mut starts = vec![0];
    let mut chars = source.char_indices().peekable();
    while let Some((offset, ch)) = chars.next() {
        let next = match ch {
            '\r' => {
                if chars.peek().is_some_and(|(_, next)| *next == '\n') {
                    let (next_offset, next) = chars.next().expect("peeked line feed");
                    next_offset + next.len_utf8()
                } else {
                    offset + ch.len_utf8()
                }
            }
            '\n' | '\u{2028}' | '\u{2029}' => offset + ch.len_utf8(),
            _ => continue,
        };
        starts.push(next as u32);
    }
    starts
}

/// The byte after a line's terminator (the source's end for the last line).
fn line_end(starts: &[u32], source: &str, line: usize) -> usize {
    starts
        .get(line + 1)
        .copied()
        .map_or(source.len(), |offset| offset as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_map_resolves_only_exact_verbatim_ranges() {
        let mut map = ProjectionMap::new(true);
        map.record_verbatim(3, 10, 14);
        map.record_verbatim(7, 14, 16);
        map.record_verbatim(12, 30, 32);

        assert_eq!(map.authored_offset(2), None);
        assert_eq!(map.authored_offset(3), Some(10));
        assert_eq!(map.authored_offset(8), Some(15));
        assert_eq!(map.authored_offset(9), None);
        assert_eq!(map.authored_offset(12), Some(30));
        assert_eq!(map.authored_offset(14), None);
    }

    #[test]
    fn atoms_merge_shift_and_interleave_with_verbatim_runs() {
        let mut map = ProjectionMap::new(true);
        map.record_verbatim(0, 0, 10);
        map.record_atom(10, 14, (20, 24), true);
        // Adjacent, same target: extends the previous atom (but not across a `head` change).
        map.record_atom(14, 16, (20, 24), true);
        map.record_atom(16, 18, (20, 24), false);
        map.record_verbatim(18, 24, 30);
        // Empty ranges are ignored.
        map.record_atom(30, 30, (0, 1), false);
        map.record_atom(30, 31, (5, 5), false);
        // A 3-byte header inserted inside the first verbatim run splits it.
        map.insert(4, 3);
        let segment =
            |generated_start, generated_end, source_start, source_end, kind| SpanSegment {
                generated_start,
                generated_end,
                source_start,
                source_end,
                kind,
            };
        assert_eq!(
            map.span_segments(),
            vec![
                segment(0, 4, 0, 4, SpanKind::Verbatim),
                segment(7, 13, 4, 10, SpanKind::Verbatim),
                segment(13, 19, 20, 24, SpanKind::Atom { head: true }),
                segment(19, 21, 20, 24, SpanKind::Atom { head: false }),
                segment(21, 27, 24, 30, SpanKind::Verbatim),
            ]
        );
        assert_eq!(map.authored_offset(8), Some(5));
        assert_eq!(map.authored_offset(5), None);
        assert_eq!(map.authored_offset(14), None, "atoms are not exact");

        let mut disabled = ProjectionMap::new(false);
        disabled.record_atom(0, 4, (0, 4), true);
        assert!(disabled.span_segments().is_empty());
    }

    #[test]
    fn line_offsets_use_utf16_columns_and_javascript_line_breaks() {
        let lines = LineOffsets::new("🚀a\r\n中\u{2028}z");
        assert_eq!(lines.byte_offset(0, 0), Some(0));
        assert_eq!(lines.byte_offset(0, 2), Some(4));
        assert_eq!(lines.byte_offset(0, 1), None);
        assert_eq!(lines.byte_offset(1, 1), Some(10));
        assert_eq!(lines.byte_offset(2, 0), Some(13));
        assert_eq!(lines.line_column(4), Some((0, 2)));
        assert_eq!(lines.line_column(7), Some((1, 0)));
        assert_eq!(lines.line_column(13), Some((2, 0)));
    }

    /// `LineOffsets` as first written: a boundary table for every line.
    struct ReferenceLines<'a> {
        source: &'a str,
        starts: Vec<u32>,
        columns: Vec<Vec<(u32, u32)>>,
    }

    impl<'a> ReferenceLines<'a> {
        fn new(source: &'a str) -> Self {
            let starts = line_starts(source);
            let columns = (0..starts.len())
                .map(|line| {
                    let text = &source[starts[line] as usize..line_end(&starts, source, line)];
                    let mut utf16 = 0u32;
                    let mut boundaries = Vec::new();
                    for (relative, character) in text.char_indices() {
                        boundaries.push((relative as u32, utf16));
                        utf16 += character.len_utf16() as u32;
                    }
                    boundaries.push((text.len() as u32, utf16));
                    boundaries
                })
                .collect();
            Self {
                source,
                starts,
                columns,
            }
        }

        fn byte_offset(&self, line: u32, utf16_column: u32) -> Option<u32> {
            let start = *self.starts.get(line as usize)?;
            let boundaries = self.columns.get(line as usize)?;
            let index = boundaries
                .binary_search_by_key(&utf16_column, |(_, column)| *column)
                .ok()?;
            Some(start + boundaries[index].0)
        }

        fn line_column(&self, byte_offset: u32) -> Option<(u32, u32)> {
            if byte_offset as usize > self.source.len() {
                return None;
            }
            let line = self
                .starts
                .partition_point(|start| *start <= byte_offset)
                .checked_sub(1)?;
            let boundaries = &self.columns[line];
            let index = boundaries
                .binary_search_by_key(&(byte_offset - self.starts[line]), |(byte, _)| *byte)
                .ok()?;
            Some((line as u32, boundaries[index].1))
        }
    }

    /// Every line and column (two past each line's end, two lines past the
    /// last) and every offset (two past the end) converts as the reference does.
    fn same_as_reference(source: &str) {
        let lines = LineOffsets::new(source);
        let reference = ReferenceLines::new(source);
        for line in 0..reference.starts.len() as u32 + 2 {
            let width = reference
                .columns
                .get(line as usize)
                .and_then(|boundaries| boundaries.last())
                .map_or(0, |(_, column)| *column);
            for column in 0..width + 3 {
                assert_eq!(
                    lines.byte_offset(line, column),
                    reference.byte_offset(line, column),
                    "byte_offset({line}, {column}) in {source:?}"
                );
            }
            assert_eq!(lines.byte_offset(line, u32::MAX), None);
        }
        for offset in 0..source.len() as u32 + 3 {
            assert_eq!(
                lines.line_column(offset),
                reference.line_column(offset),
                "line_column({offset}) in {source:?}"
            );
        }
    }

    #[test]
    fn ascii_lines_convert_as_the_boundary_tables_did() {
        for source in [
            "",
            "a",
            "\n",
            "\r",
            "\r\n",
            "\n\n\r\r\n\r",
            "ab\r\ncd\rx\ny",
            "a\r\r\nb",
            "trailing\n",
            "\u{2028}",
            "a\u{2028}b\u{2029}c\n",
            "ascii\nnon-ascii é\nascii again\r\n🚀\r\n\nlast",
            "🚀a\r\n中\u{2028}z",
            "é",
            "x\n\u{1F600}",
            "\u{1F600}\r",
        ] {
            same_as_reference(source);
        }
    }

    /// The repository's tracked `.tsrx` files, as the projections' sources.
    #[test]
    fn tracked_tsrx_files_convert_as_the_boundary_tables_did() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut stack = vec![root.join("crates"), root.join("packages")];
        let mut files = 0;
        while let Some(directory) = stack.pop() {
            for entry in std::fs::read_dir(&directory)
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                let name = entry.file_name();
                if path.is_dir() {
                    if name != "node_modules" && name != "target" && name != ".cache" {
                        stack.push(path);
                    }
                } else if path
                    .extension()
                    .is_some_and(|extension| extension == "tsrx")
                {
                    same_as_reference(&std::fs::read_to_string(&path).expect("UTF-8 .tsrx"));
                    files += 1;
                }
            }
        }
        assert!(files >= 50, "found only {files} .tsrx files");
    }

    #[test]
    fn composition_preserves_generated_gaps_as_unmapped_tokens() {
        let projected = "xxname yy";
        let authored = "before name after";
        let mut projection = ProjectionMap::new(true);
        projection.record_verbatim(2, 7, 11);

        let mut intermediate = SourceMapBuilder::default();
        let projected_id = intermediate.set_source_and_content("input.tsrx", projected);
        let invalid_name = intermediate.add_name("{ name }");
        let valid_name = intermediate.add_name("name");
        intermediate.add_token(0, 0, 0, 0, Some(projected_id), None);
        intermediate.add_token(0, 2, 0, 2, Some(projected_id), Some(invalid_name));
        intermediate.add_token(0, 3, 0, 3, Some(projected_id), Some(valid_name));
        intermediate.add_token(0, 6, 0, 6, Some(projected_id), None);
        let intermediate = intermediate.into_sourcemap();

        let json = compose(
            &intermediate,
            &projection,
            projected,
            authored,
            "input.tsrx",
        );
        let composed = SourceMap::from_json_string(&json).expect("valid composed map");
        let tokens = composed.get_tokens().collect::<Vec<_>>();
        assert_eq!(tokens[0].get_source_id(), None);
        assert_eq!(tokens[1].get_source_id(), Some(0));
        assert_eq!((tokens[1].get_src_line(), tokens[1].get_src_col()), (0, 7));
        assert_eq!(tokens[1].get_name_id(), None);
        assert_eq!(tokens[2].get_source_id(), Some(0));
        assert_eq!(tokens[2].get_name_id(), Some(0));
        assert_eq!(tokens[3].get_source_id(), None);
        assert_eq!(composed.get_names().collect::<Vec<_>>(), vec!["name"]);
        assert_eq!(composed.get_source_content(0), Some(authored));
    }

    #[test]
    fn exact_mappings_publish_only_equal_affine_runs() {
        let projected = "name GENERATED value";
        let authored = "name @{ value";
        let generated = "name;\nhelper();\nvalue";
        let mut projection = ProjectionMap::new(true);
        projection.record_verbatim(0, 0, 5);
        projection.record_verbatim(15, 8, 13);

        let mut intermediate = SourceMapBuilder::default();
        let projected_id = intermediate.set_source_and_content("input.tsrx", projected);
        intermediate.add_token(0, 0, 0, 0, Some(projected_id), None);
        intermediate.add_token(0, 4, 0, 5, None, None);
        intermediate.add_token(2, 0, 0, 15, Some(projected_id), None);
        let intermediate = intermediate.into_sourcemap();

        assert_eq!(
            exact_mappings(&intermediate, &projection, projected, authored, generated),
            vec![
                ExactMapping {
                    authored_start: 0,
                    generated_start: 0,
                    length: 4,
                },
                ExactMapping {
                    authored_start: 8,
                    generated_start: 16,
                    length: 5,
                },
            ]
        );
    }
}
