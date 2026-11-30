//! Diagnostics as the JavaScript surface reads them: JSON (`index.js` parses it), with byte
//! offsets of the source rendered as UTF-16 offsets and a line and column, once, here at the
//! boundary.

use std::fmt::Write as _;

use solid_compile::location::Lines;
use solid_compile::{Diagnostic, Severity};

/// `diagnostics` as a JSON array of `{ code, severity, message, start, end, line, column,
/// suggestions: [{ message, edits: [{ start, end, replacement }] }] }`; `None` when empty.
pub(crate) fn to_json(source: &str, diagnostics: &[Diagnostic]) -> Option<String> {
    if diagnostics.is_empty() {
        return None;
    }
    let lines = Lines::new(source);
    let utf16 = |offset: u32| utf16_offset(source, offset);
    let mut json = String::from("[");
    for (index, diagnostic) in diagnostics.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        let (line, column) = lines.line_column(source, diagnostic.span.start);
        json.push_str("{\"code\":");
        string(&mut json, diagnostic.code);
        json.push_str(",\"severity\":");
        string(
            &mut json,
            match diagnostic.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            },
        );
        json.push_str(",\"message\":");
        string(&mut json, &diagnostic.message);
        let _ = write!(
            json,
            ",\"start\":{},\"end\":{},\"line\":{line},\"column\":{column},\"suggestions\":[",
            utf16(diagnostic.span.start),
            utf16(diagnostic.span.end),
        );
        for (index, suggestion) in diagnostic.suggestions.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            json.push_str("{\"message\":");
            string(&mut json, &suggestion.message);
            json.push_str(",\"edits\":[");
            for (index, edit) in suggestion.edits.iter().enumerate() {
                if index > 0 {
                    json.push(',');
                }
                let _ = write!(
                    json,
                    "{{\"start\":{},\"end\":{},\"replacement\":",
                    utf16(edit.span.start),
                    utf16(edit.span.end),
                );
                string(&mut json, &edit.replacement);
                json.push('}');
            }
            json.push_str("]}");
        }
        json.push_str("]}");
    }
    json.push(']');
    Some(json)
}

/// The UTF-16 offset of a byte offset of `source` (clamped to its end and to a character
/// boundary below it).
fn utf16_offset(source: &str, offset: u32) -> u32 {
    let mut offset = (offset as usize).min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    source[..offset].encode_utf16().count() as u32
}

/// `value` as a JSON string.
pub(crate) fn string(json: &mut String, value: &str) {
    json.push('"');
    for ch in value.chars() {
        match ch {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{2028}' || ch == '\u{2029}' => {
                let _ = write!(json, "\\u{:04x}", ch as u32);
            }
            ch => json.push(ch),
        }
    }
    json.push('"');
}
