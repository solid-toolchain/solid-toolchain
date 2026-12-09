//! What a project's stylesheets say of the elements a press cannot start a drag from
//! ([`DragStyles`]): the selectors of the rules that declare `pointer-events: none` (a press
//! then lands on what lies under the element, and on its descendants too, since the property
//! is inherited) or `user-drag: none` (`-webkit-user-drag`, Chromium's and WebKit's: the
//! element itself is never dragged).
//!
//! A project host reads every stylesheet of the project (`solid_project`'s
//! `installs::drag_styles`); a rule asks whether one of these selectors may select an element
//! from what the element's JSX proves of its tag, classes, `id`, attributes and parent
//! ([`Compound`]). The answer only ever silences: a selector the reader cannot describe
//! (an interpolation, a pseudo-class that needs a state the JSX does not show) selects
//! nothing, the premise of a host that reads no stylesheet.

/// One compound selector: what an element must be for it to match. A pseudo-class of the
/// user's action (`:hover`, `:active`, `:focus…`), a structural one (`:first-child`, …) or a
/// functional one (`:not()`, `:is()`, `:where()`, `:has()`) may hold of any element and asks
/// nothing here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Compound {
    /// The type selector, lowercase; `None` for `*` or none.
    pub tag: Option<Box<str>>,
    pub classes: Vec<Box<str>>,
    pub ids: Vec<Box<str>>,
    /// The attribute selectors' names, lowercase (`[disabled]`, `[data-x="y"]`): the element
    /// must write that attribute.
    pub attributes: Vec<Box<str>>,
}

impl Compound {
    /// The compound asks for a class, an `id` or an attribute: more than a tag.
    pub fn specific(&self) -> bool {
        !(self.classes.is_empty() && self.ids.is_empty() && self.attributes.is_empty())
    }
}

/// A rule's selector, as far as it reaches the element it styles.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subject {
    /// The compound the rule styles.
    pub compound: Compound,
    /// The compound before a child combinator (`.a > img`): the element's parent.
    pub parent: Option<Compound>,
    /// The compound before a descendant or sibling combinator: some ancestor's or sibling's,
    /// which an element's JSX rarely shows. `None` where the selector starts with the subject
    /// (or its parent).
    pub context: Option<Compound>,
    /// `pointer-events: none`, inherited by the element's descendants; `false` for
    /// `user-drag: none`, which only the element has.
    pub inherited: bool,
}

/// The rules of a project's stylesheets that keep a press from starting a drag on the
/// elements they select ([`Subject`]), sorted and deduplicated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DragStyles {
    pub subjects: Vec<Subject>,
}

/// The declarations [`DragStyles`] reads: `Some(true)` for `pointer-events: none`,
/// `Some(false)` for `user-drag: none` (any vendor prefix).
pub fn drag_declaration(declaration: &str) -> Option<bool> {
    let (property, value) = declaration.split_once(':')?;
    let property = property.trim().to_ascii_lowercase();
    let value = value.trim().trim_end_matches("!important").trim();
    if !value.eq_ignore_ascii_case("none") {
        return None;
    }
    if property == "pointer-events" {
        Some(true)
    } else if matches!(
        property.as_str(),
        "user-drag" | "-webkit-user-drag" | "-khtml-user-drag" | "-moz-user-drag"
    ) {
        Some(false)
    } else {
        None
    }
}

impl DragStyles {
    /// Adds the rules of one stylesheet's text. `line_comments`: SCSS's and Less's `//`
    /// comments. Nested rules (CSS nesting, SCSS, Less) are read with their parents' selectors
    /// (`&` replaced, or a descendant of each); at-rules (`@media`, `@layer`, `@container`,
    /// `@supports`) only wrap the rules they hold, and `@keyframes` frames select nothing.
    pub fn add_stylesheet(&mut self, text: &str, line_comments: bool) {
        let text = strip_comments(text, line_comments);
        let mut headers: Vec<String> = Vec::new();
        let mut buffer = String::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '"' | '\'' => {
                    buffer.push(ch);
                    while let Some(next) = chars.next() {
                        buffer.push(next);
                        if next == '\\' {
                            if let Some(escaped) = chars.next() {
                                buffer.push(escaped);
                            }
                        } else if next == ch {
                            break;
                        }
                    }
                }
                '{' => {
                    headers.push(buffer.trim().to_owned());
                    buffer.clear();
                }
                ';' | '}' => {
                    if let Some(inherited) = drag_declaration(&buffer) {
                        self.add_rule(&headers, inherited);
                    }
                    buffer.clear();
                    if ch == '}' {
                        headers.pop();
                    }
                }
                _ => buffer.push(ch),
            }
        }
    }

    /// Sorts and deduplicates the subjects, once every stylesheet is added.
    pub fn finish(&mut self) {
        self.subjects
            .sort_unstable_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        self.subjects.dedup();
    }

    fn add_rule(&mut self, headers: &[String], inherited: bool) {
        if headers.iter().any(|header| {
            let header = header.to_ascii_lowercase();
            header.starts_with("@keyframes") || header.starts_with("@-webkit-keyframes")
        }) {
            return;
        }
        let selectors: Vec<&str> = headers
            .iter()
            .map(String::as_str)
            .filter(|header| !header.starts_with('@') && !header.is_empty())
            .collect();
        // The rule's full selectors, its parents' substituted in.
        let mut full: Vec<String> = vec![String::new()];
        for selector in selectors {
            let mut next = Vec::new();
            for part in split_top(selector, ',') {
                let part = part.trim();
                for outer in &full {
                    next.push(if outer.is_empty() {
                        part.replace('&', "")
                    } else if part.contains('&') {
                        part.replace('&', outer)
                    } else {
                        format!("{outer} {part}")
                    });
                }
            }
            if next.len() > 256 {
                return;
            }
            full = next;
        }
        for selector in full {
            if let Some(subject) = subject_of(&selector, inherited) {
                self.subjects.push(subject);
            }
        }
    }
}

fn strip_comments(text: &str, line_comments: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut quote: Option<u8> = None;
    while at < bytes.len() {
        let byte = bytes[at];
        if let Some(open) = quote {
            if byte == b'\\' && at + 1 < bytes.len() {
                out.push_str(&text[at..at + 2]);
                at += 2;
                continue;
            }
            if byte == open || byte == b'\n' {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if text[at..].starts_with("/*") {
            at = text[at + 2..]
                .find("*/")
                .map_or(bytes.len(), |end| at + 2 + end + 2);
            out.push(' ');
            continue;
        } else if line_comments
            && text[at..].starts_with("//")
            && (at == 0 || bytes[at - 1].is_ascii_whitespace() || bytes[at - 1] == b';')
        {
            at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
            continue;
        }
        let ch = text[at..].chars().next().unwrap_or(' ');
        out.push(ch);
        at += ch.len_utf8();
    }
    out
}

/// `text` split at `separator` outside parentheses, brackets and strings.
fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (at, ch) in text.char_indices() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if ch == separator && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// A complex selector's compounds, each with the combinator before it (`' '`, `'>'`, `'+'`,
/// `'~'`; `' '` for the first).
fn compounds(selector: &str) -> Vec<(char, &str)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    let mut combinator = ' ';
    let mut escaped = false;
    for (at, ch) in selector.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            continue;
        }
        let boundary = depth == 0 && (ch.is_whitespace() || matches!(ch, '>' | '+' | '~'));
        if boundary {
            if let Some(begun) = start.take() {
                out.push((combinator, &selector[begun..at]));
                combinator = ' ';
            }
            if !ch.is_whitespace() {
                combinator = ch;
            }
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' | '\'' => quote = Some(ch),
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(begun) = start {
        out.push((combinator, &selector[begun..]));
    }
    out
}

/// The pseudo-classes that may hold of any element ([`Compound`]).
const ANY_ELEMENT_PSEUDO: [&str; 19] = [
    "hover",
    "active",
    "focus",
    "focus-within",
    "focus-visible",
    "first-child",
    "last-child",
    "only-child",
    "first-of-type",
    "last-of-type",
    "only-of-type",
    "nth-child",
    "nth-last-child",
    "nth-of-type",
    "nth-last-of-type",
    "not",
    "is",
    "where",
    "has",
];

/// A compound selector, or `None` where it styles no element of its own (a pseudo-element),
/// or asks what the reader does not describe.
fn compound(text: &str) -> Option<Compound> {
    if text.contains("#{") || text.contains('$') || text.contains('@') {
        return None;
    }
    let mut out = Compound::default();
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let read_name = |at: &mut usize| {
        let mut name = String::new();
        while *at < chars.len() {
            let ch = chars[*at];
            if ch == '\\' && *at + 1 < chars.len() {
                name.push(chars[*at + 1]);
                *at += 2;
            } else if ch.is_alphanumeric() || ch == '-' || ch == '_' || !ch.is_ascii() {
                name.push(ch);
                *at += 1;
            } else {
                break;
            }
        }
        name
    };
    // The type selector.
    if chars.first() == Some(&'*') {
        at = 1;
    } else {
        let name = read_name(&mut at);
        if !name.is_empty() {
            out.tag = Some(name.to_ascii_lowercase().into());
        }
    }
    while at < chars.len() {
        match chars[at] {
            '.' => {
                at += 1;
                let name = read_name(&mut at);
                if name.is_empty() {
                    return None;
                }
                out.classes.push(name.into());
            }
            '#' => {
                at += 1;
                let name = read_name(&mut at);
                if name.is_empty() {
                    return None;
                }
                out.ids.push(name.into());
            }
            '[' => {
                at += 1;
                while at < chars.len() && chars[at].is_whitespace() {
                    at += 1;
                }
                let name = read_name(&mut at);
                if name.is_empty() {
                    return None;
                }
                out.attributes.push(name.to_ascii_lowercase().into());
                let mut depth = 1;
                while at < chars.len() && depth > 0 {
                    match chars[at] {
                        '[' => depth += 1,
                        ']' => depth -= 1,
                        _ => {}
                    }
                    at += 1;
                }
            }
            ':' => {
                at += 1;
                if chars.get(at) == Some(&':') {
                    // A pseudo-element: it styles no element of its own.
                    return None;
                }
                let name = read_name(&mut at).to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "before" | "after" | "first-line" | "first-letter"
                ) || !ANY_ELEMENT_PSEUDO.contains(&name.as_str())
                {
                    return None;
                }
                if chars.get(at) == Some(&'(') {
                    let mut depth = 0;
                    while at < chars.len() {
                        match chars[at] {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    at += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        at += 1;
                    }
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

fn subject_of(selector: &str, inherited: bool) -> Option<Subject> {
    let compounds = compounds(selector.trim());
    let (&(combinator, last), before) = compounds.split_last()?;
    let mut subject = Subject {
        compound: compound(last)?,
        parent: None,
        context: None,
        inherited,
    };
    let mut rest = before;
    if combinator == '>' {
        let (&(_, parent), earlier) = rest.split_last()?;
        subject.parent = Some(compound(parent)?);
        rest = earlier;
        if let Some(&(_, context)) = rest.last() {
            subject.context = Some(compound(context).unwrap_or_default());
        }
    } else if let Some(&(_, context)) = rest.last() {
        // A descendant's or a sibling's context: what it asks is kept when described,
        // nothing (any element) otherwise.
        subject.context = Some(compound(context).unwrap_or_default());
    }
    Some(subject)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(text: &str) -> DragStyles {
        let mut styles = DragStyles::default();
        styles.add_stylesheet(text, true);
        styles.finish();
        styles
    }

    #[test]
    fn reads_the_declarations_and_their_selectors() {
        let read = styles(
            "@layer x { .a .b .kart-img { top: 0; pointer-events: none; } }
             .kna > * { pointer-events: none }
             .link { -webkit-user-drag: none }
             .p::before { pointer-events: none }
             .q:disabled { pointer-events: none }
             @keyframes k { from { pointer-events: none } }
             .r { pointer-events: auto }",
        );
        let subjects: Vec<_> = read
            .subjects
            .iter()
            .map(|s| {
                (
                    s.compound.classes.join("."),
                    s.parent.as_ref().map(|p| p.classes.join(".")),
                    s.context.as_ref().map(|c| c.classes.join(".")),
                    s.inherited,
                )
            })
            .collect();
        assert_eq!(
            subjects,
            vec![
                ("kart-img".into(), None, Some("b".into()), true),
                ("link".into(), None, None, false),
                ("".into(), Some("kna".into()), None, true),
            ]
        );
    }

    #[test]
    fn nesting_substitutes_the_parents() {
        let read = styles(".a { &.b { pointer-events: none } .c { user-drag: none } }");
        assert_eq!(read.subjects.len(), 2);
        assert!(
            read.subjects
                .iter()
                .any(|s| s.compound.classes == vec!["a".into(), "b".into()] && s.context.is_none())
        );
        assert!(read.subjects.iter().any(|s| {
            s.compound.classes == vec!["c".into()]
                && s.context
                    .as_ref()
                    .is_some_and(|c| c.classes == vec!["a".into()])
        }));
    }

    #[test]
    fn comments_and_strings_hide_nothing_else() {
        let read = styles(
            "/* .x { pointer-events: none } */ .y { content: \"}\"; pointer-events: none } // .z { pointer-events: none }",
        );
        assert_eq!(read.subjects.len(), 1);
        assert_eq!(read.subjects[0].compound.classes, vec!["y".into()]);
    }
}
