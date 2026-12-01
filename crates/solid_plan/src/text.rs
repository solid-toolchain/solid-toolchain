//! JSX text and attribute strings as the transform reads them.

use oxc_syntax::xml_entities::XML_ENTITIES;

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

/// A JSX string attribute's value with its character references decoded: the XML named
/// entities and decimal or hexadecimal references, each ended by `;`.
pub fn decode_jsx_attribute_entities(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        match read_reference(rest) {
            Some((character, after)) => {
                decoded.push(character);
                rest = after;
            }
            None => decoded.push('&'),
        }
    }
    decoded.push_str(rest);
    decoded
}

fn read_reference(rest: &str) -> Option<(char, &str)> {
    let Some(number) = rest.strip_prefix('#') else {
        let end = rest.bytes().take(10).position(|byte| byte == b';')?;
        let character = XML_ENTITIES.get(&rest[..end]).copied()?;
        return Some((character, &rest[end + 1..]));
    };
    let (code, after) = read_code_point(number)?;
    if let Some(character) = char::from_u32(code) {
        return Some((character, after));
    }
    // A surrogate pair written as two references.
    let (low, after) = read_code_point(after.strip_prefix("&#")?)?;
    let units = [u16::try_from(code).ok()?, u16::try_from(low).ok()?];
    let character = char::decode_utf16(units).next()?.ok()?;
    Some((character, after))
}

fn read_code_point(number: &str) -> Option<(u32, &str)> {
    let (digits, radix) = match number.strip_prefix('x') {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    let end = digits
        .find(|digit: char| !digit.is_digit(radix))
        .unwrap_or(digits.len());
    let code = u32::from_str_radix(&digits[..end], radix).ok()?;
    Some((code, digits[end..].strip_prefix(';')?))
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

    #[test]
    fn attribute_entities_decode() {
        assert_eq!(decode_jsx_attribute_entities("a&amp;b"), "a&b");
        assert_eq!(
            decode_jsx_attribute_entities("&#x41;&#66;&nope;&"),
            "AB&nope;&"
        );
        assert_eq!(decode_jsx_attribute_entities("&#55357;&#56832;"), "😀");
    }
}
