//! Diagnostics as the JavaScript surface reads them: JSON (`index.js` parses it), with byte
//! offsets of the source rendered as UTF-16 offsets and a line and column, once, here at the
//! boundary.

use std::fmt::Write as _;

use solid_compile::location::{Lines, Utf16};
use solid_compile::{Diagnostic, Severity};

/// `diagnostics` as a JSON array of `{ code, severity, message, start, end, line, column,
/// suggestions: [{ message, edits: [{ start, end, replacement }] }] }`; `None` when empty.
pub(crate) fn to_json(source: &str, diagnostics: &[Diagnostic]) -> Option<String> {
    if diagnostics.is_empty() {
        return None;
    }
    let lines = Lines::new(source);
    // One index for every endpoint: a scan from the start for each is quadratic in a file
    // with many diagnostics.
    let units = Utf16::new(source);
    let utf16 = |offset: u32| units.offset(source, offset);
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

#[cfg(test)]
mod tests {
    use oxc_span::Span;
    use solid_compile::Diagnostic;
    use solid_kernel::{Edit, Suggestion};

    #[test]
    fn offsets_are_utf16_and_serializing_many_stays_linear() {
        let source = "é🚀\nab";
        let json = super::to_json(source, &[Diagnostic::error("x", Span::new(7, 9), "m")]).unwrap();
        assert!(
            json.contains("\"start\":4,\"end\":6,\"line\":2,\"column\":0"),
            "{json}"
        );

        // 100k diagnostics, each with an edit, on one non-ASCII line: a scan from the start
        // per endpoint is ~10^11 steps.
        let unit = "<div attr:a=\"é\" />";
        let source = unit.repeat(100_000);
        let diagnostics: Vec<Diagnostic> = (0..100_000u32)
            .map(|index| {
                let start = index * unit.len() as u32;
                let span = Span::new(start, start + 4);
                let mut diagnostic = Diagnostic::error("x", span, "m");
                diagnostic.suggestions.push(Suggestion {
                    message: "s".into(),
                    edits: vec![Edit {
                        span,
                        replacement: "<p".into(),
                    }],
                });
                diagnostic
            })
            .collect();
        let started = std::time::Instant::now();
        let json = super::to_json(&source, &diagnostics).unwrap();
        let last = 99_999 * (unit.encode_utf16().count());
        assert!(json.contains(&format!("\"start\":{last},")));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }
}
