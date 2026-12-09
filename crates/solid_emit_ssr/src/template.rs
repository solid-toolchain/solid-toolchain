//! A template under construction: its string parts, which the root's values join at runtime,
//! and what `validate` and the ASCII conversion read of them.

/// The parts of a template; there is one more part than the root has values.
pub(crate) struct Parts {
    pub(crate) parts: Vec<String>,
    /// Static `innerHTML` markup spliced into a part, as (part, byte range): opaque to
    /// `validate`, as the DOM's property write is.
    opaque: Vec<(usize, std::ops::Range<usize>)>,
    /// The parts after a hole that writes an attribute no parse depends on (not `type`,
    /// `encoding`, `color`, `face` or `size`: `solid_html::validate::decided_attributes`),
    /// ascending: [`Parts::decided_markup`] reads past them.
    harmless: Vec<usize>,
}

impl Parts {
    /// `<tag`.
    pub(crate) fn open(tag: &str) -> Self {
        let mut part = String::with_capacity(tag.len() + 16);
        part.push('<');
        part.push_str(tag);
        Self {
            parts: vec![part],
            opaque: Vec::new(),
            harmless: Vec::new(),
        }
    }

    pub(crate) fn current(&mut self) -> &mut String {
        self.parts.last_mut().expect("a template has a part")
    }

    pub(crate) fn push_str(&mut self, text: &str) {
        self.current().push_str(text);
    }

    /// A value goes here: the markup after it is a new part.
    #[allow(dead_code)]
    pub(crate) fn hole(&mut self) {
        self.parts.push(String::new());
    }

    /// The holes pushed since there were `from` parts write the attribute `name`: harmless to
    /// [`Parts::decided_markup`] unless it is one a parse may depend on.
    pub(crate) fn attribute_holes(&mut self, from: usize, name: &str) {
        if ["type", "encoding", "color", "face", "size"]
            .iter()
            .any(|decides| decides.eq_ignore_ascii_case(name))
        {
            return;
        }
        self.harmless.extend(from..self.parts.len());
    }

    /// Markup `validate` does not read (static `innerHTML`).
    #[allow(dead_code)]
    pub(crate) fn push_opaque(&mut self, text: &str) {
        let part = self.parts.len() - 1;
        let current = self.current();
        let start = current.len();
        current.push_str(text);
        let end = current.len();
        self.opaque.push((part, start..end));
    }

    /// The `validate` input, shaped like the DOM's closed-tags variant: tags keep only their
    /// names (attribute holes drop with the attributes), content holes join as nothing, and
    /// `innerHTML` markup is skipped. The flag says whether a content hole exists.
    pub(crate) fn validation_markup(&self) -> (String, bool) {
        let scan = self.scan(Scan::default());
        (scan.html, scan.content_holes)
    }

    /// [`Parts::validation_markup`] with the attributes that decide how the HTML parser builds
    /// their element (`solid_html::validate::decided_attributes`) in their tags: what the
    /// parser makes of the rendered markup. `None` where a value or a spread is written inside
    /// such a tag (the attributes it renders are not known here).
    pub(crate) fn decided_markup(&self) -> Option<(String, bool)> {
        let scan = self.scan(Scan {
            decide: Some(Decide::default()),
            harmless: self.harmless.clone(),
            ..Scan::default()
        });
        let decide = scan.decide.expect("deciding");
        if decide.unknown {
            return None;
        }
        let mut markup = String::with_capacity(scan.html.len() + 32);
        let mut kept = 0;
        for (at, attributes) in &decide.found {
            markup.push_str(&scan.html[kept..*at]);
            markup.push_str(attributes);
            kept = *at;
        }
        markup.push_str(&scan.html[kept..]);
        Some((markup, scan.content_holes))
    }

    fn scan(&self, mut scan: Scan) -> Scan {
        // `push_opaque` records ranges in part order, and within a part in ascending,
        // disjoint order (a part only grows at its end): one cursor over them suffices, and a
        // part with no range is read in place.
        let mut scratch = String::new();
        let mut next = 0;
        for (index, part) in self.parts.iter().enumerate() {
            let mut text = part.as_str();
            if self
                .opaque
                .get(next)
                .is_some_and(|(owner, _)| *owner == index)
            {
                scratch.clear();
                let mut kept = 0;
                while let Some((owner, range)) = self.opaque.get(next) {
                    if *owner != index {
                        break;
                    }
                    debug_assert!(kept <= range.start, "opaque ranges ascend within a part");
                    scratch.push_str(&part[kept..range.start]);
                    kept = range.end;
                    next += 1;
                }
                scratch.push_str(&part[kept..]);
                text = &scratch;
            }
            scan.part(index, text);
        }
        debug_assert_eq!(next, self.opaque.len(), "every opaque range has its part");
        scan
    }

    /// `validation_markup` as first written: each part cloned, the whole range list filtered
    /// per part, the ranges removed from the last. The reference the tests compare against.
    #[cfg(test)]
    fn validation_markup_reference(&self) -> (String, bool) {
        let mut scan = Scan::default();
        for (index, part) in self.parts.iter().enumerate() {
            let mut text = part.clone();
            let mut ranges: Vec<_> = self
                .opaque
                .iter()
                .filter(|(owner, _)| *owner == index)
                .map(|(_, range)| range.clone())
                .collect();
            ranges.sort_by_key(|range| std::cmp::Reverse(range.start));
            for range in ranges {
                text.replace_range(range, "");
            }
            scan.part(index, &text);
        }
        (scan.html, scan.content_holes)
    }
}

enum State {
    Content,
    Tag(Option<String>),
    Quoted(Option<String>, char),
    Comment,
    Raw(String),
}

/// The `validate` input built part by part (see [`Parts::validation_markup`]).
struct Scan {
    html: String,
    content_holes: bool,
    state: State,
    /// Reading the attributes that decide a parse ([`Parts::decided_markup`]).
    decide: Option<Decide>,
    /// [`Parts::harmless`].
    harmless: Vec<usize>,
}

/// The attributes that decide a parse, as [`Scan`] reads them.
#[derive(Default)]
struct Decide {
    /// The open tag being read, when its attributes may decide its parse: its name and the
    /// attribute text so far.
    tag: Option<(String, String)>,
    /// Each tag's deciding attributes, at the offset in the markup where its name ends.
    found: Vec<(usize, String)>,
    /// A value or a spread is written inside such a tag.
    unknown: bool,
}

impl Default for Scan {
    fn default() -> Self {
        Self {
            html: String::new(),
            content_holes: false,
            state: State::Content,
            decide: None,
            harmless: Vec::new(),
        }
    }
}

impl Scan {
    /// One part, its opaque markup already removed.
    fn part(&mut self, index: usize, text: &str) {
        let Self {
            html,
            content_holes,
            state: scan_state,
            decide,
            harmless,
        } = self;
        let mut state = std::mem::replace(scan_state, State::Content);
        if index > 0 && matches!(state, State::Content) {
            *content_holes = true;
        }
        // A hole inside a tag whose attributes decide its parse: what it renders is not known,
        // unless it writes an attribute no parse depends on (review-a: `<table><input
        // type="text" title={p.title} /></table>` is foster-parented whatever the title).
        if let Some(decide) = decide.as_mut()
            && index > 0
            && decide.tag.is_some()
            && harmless.binary_search(&index).is_err()
        {
            decide.unknown = true;
        }
        let mut cursor = 0;
        while let Some(ch) = text[cursor..].chars().next() {
            let rest = &text[cursor..];
            // A run up to the state's next significant character passes in one step: text
            // and raw text are copied, a tag's name and attributes and a quoted value
            // skipped. A comment goes character by character (its end is read in `html`).
            let run = match &state {
                State::Content | State::Raw(_) => rest.find('<'),
                State::Tag(_) => rest.find(['"', '\'', '>']),
                State::Quoted(_, quote) => rest.find(*quote),
                State::Comment => Some(0),
            }
            .unwrap_or(rest.len());
            if run > 0 {
                if matches!(state, State::Content | State::Raw(_)) {
                    html.push_str(&rest[..run]);
                } else if let Some((_, attributes)) =
                    decide.as_mut().and_then(|decide| decide.tag.as_mut())
                {
                    attributes.push_str(&rest[..run]);
                }
                cursor += run;
                continue;
            }
            cursor += ch.len_utf8();
            // The tag's attribute text, every character up to its `>`.
            if matches!(state, State::Tag(_) | State::Quoted(..))
                && let Some(decide) = decide.as_mut()
            {
                if ch == '>' && matches!(state, State::Tag(_)) {
                    if let Some((tag, attributes)) = decide.tag.take() {
                        let decided = solid_html::validate::decided_attributes(&tag, &attributes);
                        if !decided.is_empty() {
                            decide.found.push((html.len(), decided));
                        }
                    }
                } else if let Some((_, attributes)) = decide.tag.as_mut() {
                    attributes.push(ch);
                }
            }
            state = match state {
                State::Content if rest.starts_with("<!--") => {
                    html.push_str("<!--");
                    cursor += 3;
                    State::Comment
                }
                State::Content
                    if ch == '<' && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) =>
                {
                    let name_end = rest[1..]
                        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
                        .map_or(rest.len(), |end| end + 1);
                    let name = rest[1..name_end].to_ascii_lowercase();
                    cursor += name_end - 1;
                    html.push('<');
                    html.push_str(&name);
                    if let Some(decide) = decide.as_mut()
                        && solid_html::validate::attribute_decided(&name)
                    {
                        decide.tag = Some((name.clone(), String::new()));
                    }
                    // Raw-text and RCDATA contents never parse as markup.
                    let raw = matches!(name.as_str(), "script" | "style" | "textarea" | "title")
                        .then_some(name);
                    State::Tag(raw)
                }
                State::Content => {
                    html.push(ch);
                    State::Content
                }
                State::Tag(raw) if ch == '"' || ch == '\'' => State::Quoted(raw, ch),
                State::Tag(raw) if ch == '>' => {
                    html.push('>');
                    raw.map_or(State::Content, State::Raw)
                }
                State::Tag(raw) => State::Tag(raw),
                State::Quoted(raw, quote) if ch == quote => State::Tag(raw),
                State::Quoted(raw, quote) => State::Quoted(raw, quote),
                State::Comment => {
                    html.push(ch);
                    if html.ends_with("-->") {
                        State::Content
                    } else {
                        State::Comment
                    }
                }
                State::Raw(name)
                    if ch == '<'
                        && rest[1..].starts_with('/')
                        && rest[2..]
                            .get(..name.len())
                            .is_some_and(|tag| tag.eq_ignore_ascii_case(&name)) =>
                {
                    html.push('<');
                    State::Content
                }
                State::Raw(name) => {
                    html.push(ch);
                    State::Raw(name)
                }
            };
        }
        *scan_state = state;
    }
}

/// The template as registered: characters above U+00FF outside tags, comments and raw text
/// become `&#N;`, which keeps the runtime's strings one-byte in V8. The state carries across
/// parts, since a hole can split a tag or a raw-text body.
pub(crate) fn ascii_parts(parts: Vec<String>) -> Vec<String> {
    if parts.iter().all(|part| is_one_byte(part)) {
        return parts;
    }
    convert(&parts, Ascii::Text)
}

/// A spread element's baked attributes (` key="value"`), converted as inside a tag.
pub(crate) fn ascii_attributes(markup: String) -> String {
    if is_one_byte(&markup) {
        return markup;
    }
    let state = Ascii::Tag {
        raw: None,
        value: false,
    };
    convert(std::slice::from_ref(&markup), state)
        .pop()
        .unwrap_or_default()
}

fn convert(parts: &[String], mut state: Ascii) -> Vec<String> {
    parts
        .iter()
        .map(|part| {
            let mut out = String::with_capacity(part.len());
            let mut i = 0;
            while i < part.len() {
                let rest = &part[i..];
                let ch = rest.chars().next().expect("not at the end");
                let mut len = ch.len_utf8();
                match state {
                    Ascii::Text => {
                        let open = [
                            ("<!--", "-->"),
                            ("<![CDATA[", "]]>"),
                            ("<!", ">"),
                            ("<?", ">"),
                        ]
                        .into_iter()
                        .find(|(open, _)| rest.starts_with(open));
                        if let Some((open, end)) = open {
                            state = Ascii::Preserve(end);
                            len = open.len();
                        } else if ch == '<' {
                            let after = &rest[1..];
                            let closing = after.starts_with('/');
                            let name = if closing { &after[1..] } else { after };
                            if name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                                let name = name
                                    .split(|c: char| {
                                        c.is_ascii_whitespace() || c == '/' || c == '>'
                                    })
                                    .next()
                                    .unwrap_or_default()
                                    .to_ascii_lowercase();
                                state = Ascii::Tag {
                                    raw: if closing { None } else { raw_text_close(&name) },
                                    value: false,
                                };
                            } else if closing {
                                state = Ascii::Preserve(">");
                                len = 2;
                            }
                        }
                        if len == ch.len_utf8() {
                            push_ascii(&mut out, ch);
                        } else {
                            out.push_str(&rest[..len]);
                        }
                    }
                    Ascii::Tag { raw, value } => {
                        if value && (ch == '"' || ch == '\'') {
                            state = Ascii::Quoted { quote: ch, raw };
                        } else if ch == '>' {
                            state = raw.map_or(Ascii::Text, |close| Ascii::Raw {
                                close,
                                escaped: false,
                            });
                        } else if ch == '=' || (value && ch.is_ascii_whitespace()) {
                            state = Ascii::Tag { raw, value: true };
                        } else {
                            state = Ascii::Tag { raw, value: false };
                        }
                        out.push(ch);
                    }
                    Ascii::Quoted { quote, raw } => {
                        if ch == quote {
                            state = Ascii::Tag { raw, value: false };
                        }
                        push_ascii(&mut out, ch);
                    }
                    Ascii::Preserve(end) => {
                        if rest.starts_with(end) {
                            state = Ascii::Text;
                            len = end.len();
                        }
                        out.push_str(&rest[..len]);
                    }
                    Ascii::Raw { close, escaped } => {
                        if close == "</script" && rest.starts_with("<!--") {
                            state = Ascii::Raw {
                                close,
                                escaped: true,
                            };
                        } else if !escaped
                            && !close.is_empty()
                            && rest.len() >= close.len()
                            && rest.as_bytes()[..close.len()].eq_ignore_ascii_case(close.as_bytes())
                            && ends_tag_name(rest[close.len()..].chars().next())
                        {
                            state = Ascii::Tag {
                                raw: None,
                                value: false,
                            };
                        }
                        out.push(ch);
                    }
                }
                i += len;
            }
            out
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Ascii {
    Text,
    Tag {
        raw: Option<&'static str>,
        /// Only a quote right after `=` opens a quoted value.
        value: bool,
    },
    Quoted {
        quote: char,
        raw: Option<&'static str>,
    },
    /// Comments, CDATA and bogus comments, kept as written up to the end marker.
    Preserve(&'static str),
    Raw {
        close: &'static str,
        /// `<!--` in a script can start the double-escaped state, where `</script>` does not
        /// close it.
        escaped: bool,
    },
}

/// Browsers do not decode references in raw-text bodies, so those keep their characters.
pub(crate) fn raw_text_close(name: &str) -> Option<&'static str> {
    match name {
        "script" => Some("</script"),
        "style" => Some("</style"),
        "noscript" => Some("</noscript"),
        "iframe" => Some("</iframe"),
        "noembed" => Some("</noembed"),
        "noframes" => Some("</noframes"),
        "xmp" => Some("</xmp"),
        // `<plaintext>` has no end tag.
        "plaintext" => Some(""),
        _ => None,
    }
}

fn ends_tag_name(next: Option<char>) -> bool {
    next.is_none_or(|c| c.is_ascii_whitespace() || c == '/' || c == '>')
}

/// Latin-1 already keeps a V8 string one-byte, and `&#128;`-`&#159;` decode to other
/// characters.
fn is_one_byte(text: &str) -> bool {
    text.chars().all(|ch| (ch as u32) <= 0xff)
}

fn push_ascii(out: &mut String, ch: char) {
    if (ch as u32) <= 0xff {
        out.push(ch);
    } else {
        out.push_str(&format!("&#{};", ch as u32));
    }
}

#[cfg(test)]
mod tests {
    use super::Parts;

    /// A template built by the emitter's own calls: `T` text, `O` opaque markup, `H` a hole.
    enum Step {
        T(&'static str),
        O(&'static str),
        H,
    }
    use Step::{H, O, T};

    fn build(steps: &[Step]) -> Parts {
        let mut parts = Parts::open("div");
        for step in steps {
            match step {
                T(text) => parts.push_str(text),
                O(text) => parts.push_opaque(text),
                H => parts.hole(),
            }
        }
        parts
    }

    fn same(steps: &[Step]) -> (String, bool) {
        let parts = build(steps);
        let markup = parts.validation_markup();
        assert_eq!(markup, parts.validation_markup_reference());
        markup
    }

    #[test]
    fn single_pass_markup_matches_the_reference() {
        let cases: &[&[Step]] = &[
            // No ranges, with and without holes.
            &[T("><p>a</p></div>")],
            &[T(">"), H, T("<b>"), H, T("</b></div>")],
            // Empty ranges, adjacent ranges, a range filling a part.
            &[T("><p>"), O(""), T("</p></div>")],
            &[T("><p>"), O("<i>"), O("</i>"), O(""), T("</p></div>")],
            &[T(">"), H, O("<x-y>"), H, T("</div>")],
            // Ranges at a part's start and end, around holes, in consecutive parts.
            &[
                O("<u>"),
                T(">"),
                H,
                O("<b>"),
                T("x"),
                O("</b>"),
                H,
                O("<i>"),
            ],
            &[
                T("><p>"),
                O("<b>é</b>"),
                H,
                O("ü"),
                H,
                T("</p>"),
                O("<tr>"),
                H,
            ],
            // Parts with no range between parts with ranges; trailing empty parts.
            &[T(">"), O("<a>"), H, T("<p>"), H, O("<td>"), H, H, H],
            // Markup a range hides that would change the scan's state if read.
            &[T("><p title=\""), O("\"><script>"), T("\">x</p></div>")],
            &[T("><!-- "), O("-->"), T(" --></div>")],
        ];
        for steps in cases {
            same(steps);
        }
        assert_eq!(
            same(&[T("><p>"), O("<b>x</b>"), H, O("<i>"), T("y</p></div>")]),
            ("<div><p>y</p></div>".to_owned(), true),
        );
    }

    #[test]
    fn many_holes_and_ranges_match_the_reference() {
        let mut parts = Parts::open("div");
        parts.push_str(">");
        for i in 0..300 {
            match i % 5 {
                0 => parts.push_opaque("<b>x</b>"),
                1 => parts.hole(),
                2 => parts.push_str("<i>t</i>"),
                3 => parts.push_opaque(""),
                _ => {
                    parts.hole();
                    parts.push_opaque("<td>");
                }
            }
        }
        parts.push_str("</div>");
        assert_eq!(
            parts.validation_markup(),
            parts.validation_markup_reference()
        );
    }
}
