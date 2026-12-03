//! JSX string attributes' values: what a JSX attribute written as a string passes, its
//! character references decoded as the JSX transform decodes them (the XML named entities and
//! decimal or hexadecimal references, each ended by `;`; Babel's JSX parser). The plans and the
//! constants (`Values::of_attribute`) read the same function.

use oxc_syntax::xml_entities::XML_ENTITIES;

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
