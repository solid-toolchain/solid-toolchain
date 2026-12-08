//! The string value that the compiler emits for a quoted JSX attribute. The planner, constants
//! and built-in integrity facts share this decoder.

use oxc_syntax::xml_entities::XML_ENTITIES;

/// Decodes a quoted JSX attribute's contents as the native compiler does. Character references
/// are decoded once. Backslashes are ordinary JSX characters and survive JS code generation.
/// JavaScript escapes in expression containers (such as `value={"\x3c"}`) are handled by the
/// JavaScript parser before this decoder would be needed.
pub fn decode_jsx_attribute_entities(value: &str) -> String {
    let mut decoded = String::new();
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

#[cfg(test)]
mod tests {
    use super::*;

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
