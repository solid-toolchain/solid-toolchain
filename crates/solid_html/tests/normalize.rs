//! `normalize_attribute_value`'s fast path (a value already normal is copied as is) answers what
//! the full loop does: every string of up to 5 characters over an alphabet of the characters
//! the loop treats apart, for `class`, `style` and another name.

/// The loop alone, as it was before the fast path.
fn reference(name: &str, value: &str) -> String {
    if name != "style" && name != "class" {
        return value.to_owned();
    }
    let mut normalized = String::new();
    let mut previous_was_whitespace = false;
    for character in value.chars().filter(|c| *c != '\r') {
        if character.is_whitespace() {
            if !previous_was_whitespace {
                normalized.push(' ');
                previous_was_whitespace = true;
            }
        } else {
            normalized.push(character);
            previous_was_whitespace = false;
        }
    }
    if name == "style" {
        normalized.replace("; ", ";").replace(": ", ":")
    } else {
        normalized
    }
}

#[test]
fn fast_path_matches_the_loop() {
    const ALPHABET: [char; 10] = [
        'a', ' ', ';', ':', '\t', '\n', '\r', '\u{b}', '\u{a0}', '\u{3000}',
    ];
    let mut values = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..5 {
        layer = layer
            .iter()
            .flat_map(|prefix| ALPHABET.iter().map(move |c| format!("{prefix}{c}")))
            .collect();
        values.extend(layer.iter().cloned());
    }
    for name in ["class", "style", "id"] {
        for value in &values {
            assert_eq!(
                solid_html::normalize_attribute_value(name, value),
                reference(name, value),
                "{name}={value:?}"
            );
        }
    }
}
