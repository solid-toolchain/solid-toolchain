//! Positions and paths as they appear in generated metadata.

use std::path::{Component, Path, PathBuf};

/// Babel's `loc` for a byte offset: 1-based line, 0-based UTF-16 column. Lines end at `\n`,
/// `\r\n`, `\r`, U+2028 and U+2029, as in JavaScript.
pub fn line_column(source: &str, offset: u32) -> (usize, usize) {
    let offset = (offset as usize).min(source.len());
    let mut line = 1;
    let mut line_start = 0;
    let mut chars = source[..offset].char_indices().peekable();
    while let Some((position, ch)) = chars.next() {
        let next = match ch {
            '\r' => match chars.next_if(|&(_, next)| next == '\n') {
                Some((next_position, _)) => next_position + 1,
                None => position + 1,
            },
            '\n' => position + 1,
            '\u{2028}' | '\u{2029}' => position + ch.len_utf8(),
            _ => continue,
        };
        line += 1;
        line_start = next;
    }
    let column = source[line_start..offset].encode_utf16().count();
    (line, column)
}

/// The line starts of a source, for [`line_column`]'s answers without rescanning the source
/// before each offset.
#[derive(Debug)]
pub struct Lines {
    /// The offset after each line terminator, in order.
    starts: Vec<u32>,
    /// The UTF-16 offsets, built the first time a column spans more than [`SHORT`] bytes: a
    /// long line (minified or generated code) asked for many columns would otherwise be
    /// rescanned from its start for each.
    units: std::sync::OnceLock<Utf16>,
}

/// The longest line prefix [`Lines::line_column`] counts directly.
const SHORT: usize = 256;

impl Lines {
    pub fn new(source: &str) -> Self {
        // The terminators are ASCII but for U+2028 and U+2029 (`E2 80 A8`, `E2 80 A9`), whose
        // bytes no other character in UTF-8 spells: their first bytes are found with SIMD.
        let bytes = source.as_bytes();
        let mut starts = Vec::new();
        // Where the last terminator ended: the `\n` of a `\r\n` is not another line.
        let mut resume = 0;
        for at in memchr::memchr3_iter(b'\n', b'\r', 0xE2, bytes) {
            if at < resume {
                continue;
            }
            let next = match bytes[at] {
                b'\r' if bytes.get(at + 1) == Some(&b'\n') => at + 2,
                b'\r' | b'\n' => at + 1,
                _ if bytes.get(at + 1) == Some(&0x80)
                    && matches!(bytes.get(at + 2), Some(0xA8 | 0xA9)) =>
                {
                    at + 3
                }
                _ => continue,
            };
            starts.push(next as u32);
            resume = next;
        }
        Self {
            starts,
            units: std::sync::OnceLock::new(),
        }
    }

    /// [`line_column`] of `source`, the source these lines were read from.
    pub fn line_column(&self, source: &str, offset: u32) -> (usize, usize) {
        let offset = offset.min(source.len() as u32);
        let mut line = self.starts.partition_point(|&start| start <= offset);
        let mut line_start = match line {
            0 => 0,
            line => self.starts[line - 1],
        };
        // Between the two halves of `\r\n` the `\r` alone ends the line.
        let bytes = source.as_bytes();
        let at = offset as usize;
        if at > 0 && bytes[at - 1] == b'\r' && bytes.get(at) == Some(&b'\n') {
            line += 1;
            line_start = offset;
        }
        let line_start = line_start as usize;
        let column = if at - line_start <= SHORT {
            crate::work::add(at - line_start);
            source[line_start..at].encode_utf16().count()
        } else {
            let units = self.units.get_or_init(|| Utf16::new(source));
            (units.offset(source, at as u32) - units.offset(source, line_start as u32)) as usize
        };
        (line + 1, column)
    }
}

/// UTF-16 offsets of a source's byte offsets, each found by a binary search instead of a
/// scan from the start of the source.
#[derive(Debug, Default)]
pub struct Utf16 {
    /// For each character beyond ASCII, in order: the byte offset after it and how many more
    /// bytes than UTF-16 units the source spends up to there. Empty for an ASCII source.
    wide: Vec<(u32, u32)>,
}

impl Utf16 {
    pub fn new(source: &str) -> Self {
        if source.is_ascii() {
            return Self::default();
        }
        crate::work::add(source.len());
        let mut wide = Vec::new();
        let mut saved = 0;
        for (at, ch) in source.char_indices() {
            if ch.is_ascii() {
                continue;
            }
            saved += (ch.len_utf8() - ch.len_utf16()) as u32;
            wide.push(((at + ch.len_utf8()) as u32, saved));
        }
        Self { wide }
    }

    /// The UTF-16 offset of byte `offset` of `source` (the source this index was built from),
    /// clamped to its end and back to a character boundary.
    pub fn offset(&self, source: &str, offset: u32) -> u32 {
        let mut offset = (offset as usize).min(source.len());
        while !source.is_char_boundary(offset) {
            offset -= 1;
        }
        let offset = offset as u32;
        crate::work::tick();
        let saved = match self.wide.partition_point(|&(end, _)| end <= offset) {
            0 => 0,
            index => self.wide[index - 1].1,
        };
        offset - saved
    }
}

/// A source's line index, shared by everything in a compile session that renders positions
/// (passes, emitters, diagnostics). The first position is read by scanning the source up to it
/// ([`line_column`]); [`Lines`] are built on the second, so a file asked for one position does
/// not pay for a whole-file table.
#[derive(Debug, Default)]
pub struct LineIndex {
    lines: std::cell::OnceCell<Lines>,
    asked: std::cell::Cell<bool>,
}

impl LineIndex {
    /// The lines of `source`, which must be the source every call of this index names.
    pub fn lines(&self, source: &str) -> &Lines {
        self.lines.get_or_init(|| Lines::new(source))
    }

    /// [`line_column`] of `source` (the index's source) at `offset`.
    pub fn line_column(&self, source: &str, offset: u32) -> (usize, usize) {
        if let Some(lines) = self.lines.get() {
            return lines.line_column(source, offset);
        }
        if !self.asked.replace(true) {
            return line_column(source, offset);
        }
        self.lines(source).line_column(source, offset)
    }
}

/// Node's `path.relative(root, file)` with `/` separators; `root` defaults to the working
/// directory.
pub fn relative_path(root: Option<&str>, file: &str) -> String {
    let file = Path::new(file);
    let root = root.map(Path::new);
    // The working directory only resolves a relative path or stands for a missing root. Reading
    // it is a `getcwd`, which costs several system calls on macOS: skip it when both paths are
    // absolute (the Vite plugin's `filename` and `root`).
    let cwd = if file.is_absolute() && root.is_some_and(Path::is_absolute) {
        PathBuf::new()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    };
    let root = normalize(&cwd, root.unwrap_or(&cwd));
    let file = normalize(&cwd, file);
    let mut root_parts = root.iter().peekable();
    let mut file_parts = file.iter().peekable();
    while let (Some(a), Some(b)) = (root_parts.peek(), file_parts.peek()) {
        if a != b {
            break;
        }
        root_parts.next();
        file_parts.next();
    }
    let ups = root_parts.map(|_| "..".into());
    let downs = file_parts.map(|part| part.to_string_lossy());
    ups.chain(downs).collect::<Vec<_>>().join("/")
}

/// Node's `path.resolve`: joined onto `cwd`, with `.` and `..` folded.
fn normalize(cwd: &Path, path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    let mut result = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Lines, Utf16, line_column};

    #[test]
    fn counts_javascript_line_terminators_and_utf16_columns() {
        for terminator in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            let source = format!("é🚀{terminator}a🚀z");
            let next_line = "é🚀".len() + terminator.len();
            for (offset, line, column) in [
                (0, 1, 0),
                (2, 1, 1),
                (6, 1, 3),
                (next_line, 2, 0),
                (next_line + 1, 2, 1),
                (next_line + 5, 2, 3),
                (source.len(), 2, 4),
            ] {
                assert_eq!(line_column(&source, offset as u32), (line, column));
            }
        }
        assert_eq!(line_column("a\r\nb", 2), (2, 0));
        assert_eq!(line_column("", 0), (1, 0));
    }

    #[test]
    fn lines_answer_as_line_column_does() {
        let source = "é🚀\na\r\nb\rc\u{2028}d\u{2029}e🚀\r\n\n\rz";
        let lines = Lines::new(source);
        for (offset, _) in source.char_indices().chain([(source.len(), ' ')]) {
            assert_eq!(
                lines.line_column(source, offset as u32),
                line_column(source, offset as u32),
                "offset {offset}"
            );
        }
        assert_eq!(Lines::new("").line_column("", 0), (1, 0));
    }

    #[test]
    fn utf16_offsets_count_as_encode_utf16_does() {
        let source = "aé🚀\u{2028}b\r\n🚀🚀z";
        let units = Utf16::new(source);
        for offset in 0..=source.len() + 2 {
            let mut boundary = offset.min(source.len());
            while !source.is_char_boundary(boundary) {
                boundary -= 1;
            }
            assert_eq!(
                units.offset(source, offset as u32) as usize,
                source[..boundary].encode_utf16().count(),
                "offset {offset}"
            );
        }
        assert_eq!(Utf16::new("abc").offset("abc", 2), 2);
    }

    /// Long lines (past the direct count) answer as `line_column` does, and asking a column
    /// for each of many endpoints on one long line stays linear overall.
    #[test]
    fn long_lines_answer_as_line_column_does_and_stay_linear() {
        let line = "é<div classList={{a:true}} />🚀".repeat(40);
        let source = format!("x\n{line}\r\n{line}");
        let lines = Lines::new(&source);
        for (offset, _) in source.char_indices().chain([(source.len(), ' ')]) {
            assert_eq!(
                lines.line_column(&source, offset as u32),
                line_column(&source, offset as u32),
                "offset {offset}"
            );
        }
        // n endpoints on one line of n units: a rescan per endpoint is n² bytes. Counted work
        // (`crate::work`: the bytes counted and each lookup), never timed.
        let work = |units: usize| {
            let line = "<div classList={{a:true}} />é".repeat(units);
            let lines = Lines::new(&line);
            crate::work::counted(|| {
                let mut total = 0;
                for (offset, _) in line.match_indices("<div") {
                    total += lines.line_column(&line, offset as u32).1;
                }
                assert!(total > 0);
            })
            .0
        };
        let [small, double, large] = [2_000, 4_000, 8_000].map(work);
        eprintln!(
            "scaling: Lines::line_column, one long line | 2000 | {small} | {double} | {large}"
        );
        assert!(
            double as f64 <= 2.2 * small as f64 && large as f64 <= 2.2 * double as f64,
            "super-linear: {small} / {double} / {large} at n / 2n / 4n"
        );
    }

    /// Every string of up to six of the bytes the scan stops at (and the characters spelled
    /// with them) gives `line_column`'s lines.
    #[test]
    fn lines_agree_on_every_short_mix_of_terminators() {
        const PARTS: [&str; 6] = ["a", "\n", "\r", "\u{2028}", "\u{2029}", "\u{2014}"];
        let mut source = String::new();
        for length in 0..=6u32 {
            for mut index in 0..PARTS.len().pow(length) {
                source.clear();
                for _ in 0..length {
                    source.push_str(PARTS[index % PARTS.len()]);
                    index /= PARTS.len();
                }
                let lines = Lines::new(&source);
                for (offset, _) in source.char_indices().chain([(source.len(), ' ')]) {
                    assert_eq!(
                        lines.line_column(&source, offset as u32),
                        line_column(&source, offset as u32),
                        "{source:?} at {offset}"
                    );
                }
            }
        }
    }
}
