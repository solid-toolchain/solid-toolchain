//! Positions: LSP's (line, UTF-16 column) against the store's UTF-8 byte offsets, and the
//! incremental text sync's edits.
//!
//! Lines end at `\n`, `\r\n` and `\r`, as the protocol counts them (not at U+2028/U+2029, which
//! JavaScript counts and `solid_kernel::location` follows for Babel's `loc`).

use lsp_types::{Position, Range, TextDocumentContentChangeEvent};

/// The byte offset of each line's start.
#[derive(Clone, Debug)]
pub struct LineIndex {
    starts: Vec<u32>,
    /// UTF-16 offsets: a column is a difference of two, not a rescan of its line.
    units: std::sync::Arc<solid_kernel::location::Utf16>,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'\n' => starts.push(index as u32 + 1),
                b'\r' => {
                    if bytes.get(index + 1) == Some(&b'\n') {
                        index += 1;
                    }
                    starts.push(index as u32 + 1);
                }
                _ => {}
            }
            index += 1;
        }
        Self {
            starts,
            units: std::sync::Arc::new(solid_kernel::location::Utf16::new(text)),
        }
    }

    /// The position of a byte offset (clamped to the text, and back to a character boundary).
    pub fn position(&self, text: &str, offset: u32) -> Position {
        let mut offset = (offset as usize).min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self
            .starts
            .partition_point(|&start| start as usize <= offset)
            - 1;
        let start = self.starts[line] as usize;
        let character =
            self.units.offset(text, offset as u32) - self.units.offset(text, start as u32);
        Position::new(line as u32, character)
    }

    pub fn range(&self, text: &str, start: u32, end: u32) -> Range {
        Range::new(self.position(text, start), self.position(text, end))
    }

    /// The byte offset of a position: a column past the line's end is the line's end (before
    /// its line break), a line past the last is the text's end, as the protocol asks.
    pub fn offset(&self, text: &str, position: Position) -> u32 {
        let Some(&start) = self.starts.get(position.line as usize) else {
            return text.len() as u32;
        };
        let start = start as usize;
        let mut end = self
            .starts
            .get(position.line as usize + 1)
            .map_or(text.len(), |&next| next as usize);
        let line = &text[start..end];
        if line.ends_with("\r\n") {
            end -= 2;
        } else if line.ends_with('\n') || line.ends_with('\r') {
            end -= 1;
        }
        let mut units = 0;
        for (index, character) in text[start..end].char_indices() {
            if units >= position.character as usize {
                return (start + index) as u32;
            }
            units += character.len_utf16();
        }
        end as u32
    }
}

/// Applies one change of `textDocument/didChange` (a range edit, or the whole text).
pub fn apply_change(text: &mut String, change: TextDocumentContentChangeEvent) {
    match change.range {
        Some(range) => {
            let index = LineIndex::new(text);
            let start = index.offset(text, range.start) as usize;
            let end = (index.offset(text, range.end) as usize).max(start);
            text.replace_range(start..end, &change.text);
        }
        None => *text = change.text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_and_every_line_break() {
        let text = "a\r\nb😀c\rd\ne";
        let index = LineIndex::new(text);
        assert_eq!(index.position(text, 0), Position::new(0, 0));
        assert_eq!(index.position(text, 3), Position::new(1, 0));
        // `c` after a surrogate pair: column 3.
        let c = text.find('c').unwrap() as u32;
        assert_eq!(index.position(text, c), Position::new(1, 3));
        assert_eq!(index.offset(text, Position::new(1, 3)), c);
        assert_eq!(
            index.offset(text, Position::new(2, 0)),
            text.find('d').unwrap() as u32
        );
        assert_eq!(
            index.offset(text, Position::new(3, 0)),
            text.find('e').unwrap() as u32
        );
        // Past the line's end: before its break; past the last line: the end.
        assert_eq!(index.offset(text, Position::new(0, 9)), 1);
        assert_eq!(index.offset(text, Position::new(9, 0)), text.len() as u32);
        // Inside a character: back to its start.
        assert_eq!(index.position(text, c - 1), Position::new(1, 1));
    }

    #[test]
    fn applies_range_and_full_changes() {
        let mut text = "const a = 1;\nconst b = 2;\n".to_owned();
        apply_change(
            &mut text,
            TextDocumentContentChangeEvent {
                range: Some(Range::new(Position::new(1, 6), Position::new(1, 7))),
                range_length: None,
                text: "bee".to_owned(),
            },
        );
        assert_eq!(text, "const a = 1;\nconst bee = 2;\n");
        apply_change(
            &mut text,
            TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: "x".to_owned(),
            },
        );
        assert_eq!(text, "x");
    }
}
