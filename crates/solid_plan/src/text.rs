//! JSX text and attribute strings as the transform reads them.

/// Babel's `trimWhitespace` (`solid_semantic::jsx::trim_jsx_text`, where the facts read it too).
pub use solid_semantic::jsx::trim_jsx_text;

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
