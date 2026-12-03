//! JSX text and attribute strings as the transform reads them.

/// Babel's `trimWhitespace`: drop `\r`; in multiline text drop each continuation line's
/// indentation and every all-whitespace line, then join the lines with spaces (the first line
/// keeps its leading and the last its trailing whitespace); finally collapse whitespace runs to
/// one space.
pub fn trim_jsx_text(value: &str) -> String {
    let text = if value.contains('\r') {
        std::borrow::Cow::Owned(value.replace('\r', ""))
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    // Collapsing is a scan with one bit of state, so the kept lines are collapsed as they are
    // joined, with no joined copy.
    let mut collapsed = String::with_capacity(text.len());
    let mut in_whitespace = false;
    let mut collapse = |part: &str| {
        for character in part.chars() {
            if character.is_whitespace() {
                if !in_whitespace {
                    collapsed.push(' ');
                    in_whitespace = true;
                }
            } else {
                collapsed.push(character);
                in_whitespace = false;
            }
        }
    };
    if text.contains('\n') {
        let mut joined = false;
        for (index, line) in text.split('\n').enumerate() {
            let line = if index > 0 {
                line.trim_start_matches(char::is_whitespace)
            } else {
                line
            };
            if line.chars().all(char::is_whitespace) {
                continue;
            }
            if joined {
                collapse(" ");
            }
            collapse(line);
            joined = true;
        }
    } else {
        collapse(&text);
    }
    collapsed
}

/// Full HTML entity decoding (named, numeric and the semicolon-less legacy forms).
pub fn decode_html_entities(value: &str) -> String {
    htmlize::unescape(value).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_trims_like_jsx() {
        assert_eq!(trim_jsx_text("  a  b  "), " a b ");
        assert_eq!(trim_jsx_text("hello\n   world  \n  "), "hello world ");
        assert_eq!(trim_jsx_text("\n   \n"), "");
        assert_eq!(trim_jsx_text("a\r\n  b"), "a b");
    }

    /// Every string of up to six of the characters the trimming treats differently gives what
    /// the split, join and collapse it streams would.
    #[test]
    fn streamed_trim_is_the_joined_trim() {
        fn joined(value: &str) -> String {
            let text = value.replace('\r', "");
            let text = if text.contains('\n') {
                text.split('\n')
                    .enumerate()
                    .map(|(index, line)| {
                        if index > 0 {
                            line.trim_start_matches(char::is_whitespace)
                        } else {
                            line
                        }
                    })
                    .filter(|line| !line.chars().all(char::is_whitespace))
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                text
            };
            let mut collapsed = String::new();
            let mut in_whitespace = false;
            for character in text.chars() {
                if character.is_whitespace() {
                    if !in_whitespace {
                        collapsed.push(' ');
                        in_whitespace = true;
                    }
                } else {
                    collapsed.push(character);
                    in_whitespace = false;
                }
            }
            collapsed
        }
        const CHARS: [char; 7] = ['a', ' ', '\n', '\r', '\t', '\u{a0}', 'é'];
        let mut value = String::new();
        for length in 0..=6u32 {
            for mut index in 0..CHARS.len().pow(length) {
                value.clear();
                for _ in 0..length {
                    value.push(CHARS[index % CHARS.len()]);
                    index /= CHARS.len();
                }
                assert_eq!(trim_jsx_text(&value), joined(&value), "{value:?}");
            }
        }
    }
}
