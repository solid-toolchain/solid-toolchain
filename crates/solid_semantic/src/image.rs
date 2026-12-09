//! Whether bytes are an image a browser decodes to a box with area (review lane-a B3): the
//! `<img>` that loads them has a box a press can reach. Each format is read strictly, and
//! anything else is unknown (`None`): a decoder this module does not hold, a structure it does
//! not settle. Proven in Chrome (the review's probes and lane-a B3's): a PNG whose `IHDR`
//! (nonzero size, correct CRC) is followed by an `IDAT` and an `IEND` has its header's size
//! (a corrupt or short `IDAT` too); a signature alone, no `IDAT`, a wrong CRC: no box. A GIF
//! whose blocks end at its trailer; a truncated one: no box. An SVG that is well-formed XML in
//! the SVG namespace, its `width`/`height` positive lengths or absent (300 × 150, or from a
//! positive `viewBox`); `width='0'`, no namespace, unclosed: no box.
//!
//! The format is the bytes', never the URL's type (the browser sniffs: a PNG served as
//! `image/gif` decodes).

/// The size of the image `bytes` hold, both sides nonzero, `None` where not known.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    png(bytes)
        .or_else(|| gif(bytes))
        .or_else(|| svg(bytes))
        .filter(|(width, height)| *width > 0 && *height > 0)
}

/// Whether a `data:` URL holds an image with area ([`size`]): `data:image/…[;base64],…`,
/// its payload percent-decoded, then base64-decoded where it says so.
pub fn data_url_loads(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("data:") else {
        return false;
    };
    let Some((header, payload)) = rest.split_once(',') else {
        return false;
    };
    let header = header.to_ascii_lowercase();
    if !header.starts_with("image/") {
        return false;
    }
    let Some(decoded) = percent_decode(payload) else {
        return false;
    };
    let bytes = if header
        .split(';')
        .skip(1)
        .any(|part| part.trim() == "base64")
    {
        match base64(&decoded) {
            Some(bytes) => bytes,
            None => return false,
        }
    } else {
        decoded
    };
    size(&bytes).is_some()
}

fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    Some(out)
}

/// Strict base64 (whitespace skipped, padding only at the end).
fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let body = digits
        .strip_suffix(b"==")
        .or_else(|| digits.strip_suffix(b"="))
        .unwrap_or(&digits);
    let value = |byte: u8| -> Option<u32> {
        Some(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for group in body.chunks(4) {
        let mut word = 0u32;
        for (index, byte) in group.iter().enumerate() {
            word |= value(*byte)? << (18 - 6 * index);
        }
        let take = group.len() - 1;
        out.extend_from_slice(&word.to_be_bytes()[1..1 + take]);
    }
    Some(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG: its signature, then chunks each with a correct CRC: `IHDR` first (nonzero size, a
/// bit depth its colour type allows), at least one `IDAT`, `IEND` last.
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut rest = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let mut size = None;
    let mut data = false;
    let mut first = true;
    loop {
        let length = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let kind = rest.get(4..8)?;
        let body = rest.get(8..8 + length)?;
        let crc = u32::from_be_bytes(rest.get(8 + length..12 + length)?.try_into().ok()?);
        if crc32(&rest[4..8 + length]) != crc {
            return None;
        }
        match kind {
            b"IHDR" if first && length == 13 => {
                let width = u32::from_be_bytes(body[..4].try_into().ok()?);
                let height = u32::from_be_bytes(body[4..8].try_into().ok()?);
                let (depth, colour) = (body[8], body[9]);
                let allowed: &[u8] = match colour {
                    0 => &[1, 2, 4, 8, 16],
                    3 => &[1, 2, 4, 8],
                    2 | 4 | 6 => &[8, 16],
                    _ => return None,
                };
                if !allowed.contains(&depth) || body[10] != 0 || body[11] != 0 || body[12] > 1 {
                    return None;
                }
                size = Some((width, height));
            }
            _ if first => return None,
            b"IHDR" => return None,
            b"IDAT" => data = true,
            b"IEND" => return (data && length == 0).then_some(size).flatten(),
            _ => {}
        }
        first = false;
        rest = &rest[12 + length..];
    }
}

/// A GIF: its header and logical screen (nonzero size), its global colour table, then blocks
/// (extensions, images with their data sub-blocks) up to the trailer, one image at least.
fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let width = u32::from(u16::from_le_bytes(bytes.get(6..8)?.try_into().ok()?));
    let height = u32::from(u16::from_le_bytes(bytes.get(8..10)?.try_into().ok()?));
    let packed = *bytes.get(10)?;
    let mut at = 13;
    if packed & 0x80 != 0 {
        at += 3 << ((packed & 7) + 1);
    }
    let sub_blocks = |mut at: usize| -> Option<usize> {
        loop {
            let length = *bytes.get(at)? as usize;
            at += 1;
            if length == 0 {
                return Some(at);
            }
            at += length;
        }
    };
    let mut images = 0;
    loop {
        match *bytes.get(at)? {
            0x3b => return (images > 0).then_some((width, height)),
            0x21 => {
                bytes.get(at + 1)?;
                at = sub_blocks(at + 2)?;
            }
            0x2c => {
                let descriptor = bytes.get(at + 1..at + 10)?;
                let local = descriptor[8];
                let image_width = u16::from_le_bytes(descriptor[4..6].try_into().ok()?);
                let image_height = u16::from_le_bytes(descriptor[6..8].try_into().ok()?);
                if image_width == 0 || image_height == 0 {
                    return None;
                }
                at += 10;
                if local & 0x80 != 0 {
                    at += 3 << ((local & 7) + 1);
                }
                let minimum = *bytes.get(at)?;
                if !(2..=8).contains(&minimum) {
                    return None;
                }
                at = sub_blocks(at + 1)?;
                images += 1;
            }
            _ => return None,
        }
    }
}

/// An SVG: optional whitespace and an XML declaration, then one `svg` element in the SVG
/// namespace, well-formed (elements and whitespace only: no text, comment, entity or CDATA,
/// each read as unknown), and its size: `width`/`height` as positive numbers (`px` allowed)
/// or absent (a percentage is read as absent, as Chrome does), the missing side from a
/// positive `viewBox`'s ratio or 300 × 150.
fn svg(bytes: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let text = match text.strip_prefix("<?xml") {
        Some(rest) => rest.split_once("?>")?.1.trim_start(),
        None => text,
    };
    let mut parser = Xml { text, at: 0 };
    let (name, attributes) = parser.element()?;
    if name != "svg" || !parser.text[parser.at..].trim().is_empty() {
        return None;
    }
    let attribute = |wanted: &str| {
        attributes
            .iter()
            .find(|(name, _)| *name == wanted)
            .map(|(_, value)| *value)
    };
    if attribute("xmlns") != Some("http://www.w3.org/2000/svg") {
        return None;
    }
    // `Some(None)`: written as a percentage (auto); `None` absent; a length otherwise.
    let length = |value: Option<&str>| -> Option<Option<Option<f64>>> {
        let Some(value) = value else {
            return Some(None);
        };
        let value = value.trim();
        if value.ends_with('%') {
            return Some(None);
        }
        let number: f64 = value
            .strip_suffix("px")
            .unwrap_or(value)
            .trim()
            .parse()
            .ok()?;
        (number.is_finite() && number > 0.0).then_some(Some(Some(number)))
    };
    let width = length(attribute("width"))?.flatten();
    let height = length(attribute("height"))?.flatten();
    let ratio = match attribute("viewBox") {
        Some(view_box) => {
            let parts: Vec<f64> = view_box
                .split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|part| !part.is_empty())
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            let [_, _, w, h] = parts[..] else {
                return None;
            };
            if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
                return None;
            }
            Some(w / h)
        }
        None => None,
    };
    let (width, height) = match (width, height, ratio) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(ratio)) => (w, w / ratio),
        (None, Some(h), Some(ratio)) => (h * ratio, h),
        (Some(w), None, None) => (w, 150.0),
        (None, Some(h), None) => (300.0, h),
        (None, None, Some(ratio)) => (300.0, 300.0 / ratio),
        (None, None, None) => (300.0, 150.0),
    };
    // Below one pixel either way: not claimed.
    (width >= 1.0 && height >= 1.0).then_some((width as u32, height as u32))
}

/// A strict reader of the XML subset [`svg`] accepts.
struct Xml<'t> {
    text: &'t str,
    at: usize,
}

impl<'t> Xml<'t> {
    fn skip_space(&mut self) {
        while self.text[self.at..].starts_with(|c: char| c.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn name(&mut self) -> Option<&'t str> {
        let rest = &self.text[self.at..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-' | '.')))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')
        {
            return None;
        }
        self.at += end;
        Some(name)
    }

    /// One element and its descendants: its name and attributes.
    fn element(&mut self) -> Option<(&'t str, Vec<(&'t str, &'t str)>)> {
        self.text[self.at..].starts_with('<').then_some(())?;
        self.at += 1;
        let name = self.name()?;
        let mut attributes: Vec<(&str, &str)> = Vec::new();
        loop {
            let before = self.at;
            self.skip_space();
            let rest = &self.text[self.at..];
            if let Some(after) = rest.strip_prefix("/>") {
                self.at = self.text.len() - after.len();
                return Some((name, attributes));
            }
            if rest.starts_with('>') {
                self.at += 1;
                break;
            }
            if self.at == before {
                return None;
            }
            let attribute = self.name()?;
            self.skip_space();
            self.text[self.at..].starts_with('=').then_some(())?;
            self.at += 1;
            self.skip_space();
            let quote = self.text[self.at..]
                .chars()
                .next()
                .filter(|c| *c == '"' || *c == '\'')?;
            let end = self.text[self.at + 1..].find(quote)? + self.at + 1;
            let value = &self.text[self.at + 1..end];
            if value.contains(['<', '&']) || attributes.iter().any(|(seen, _)| *seen == attribute) {
                return None;
            }
            attributes.push((attribute, value));
            self.at = end + 1;
        }
        loop {
            self.skip_space();
            let rest = &self.text[self.at..];
            if let Some(after) = rest.strip_prefix("</") {
                self.at = self.text.len() - after.len();
                let closing = self.name()?;
                self.skip_space();
                (closing == name && self.text[self.at..].starts_with('>')).then_some(())?;
                self.at += 1;
                return Some((name, attributes));
            }
            if rest.starts_with("<!") || rest.starts_with("<?") || !rest.starts_with('<') {
                return None;
            }
            self.element()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Chrome probes of review lane-a B3 (`naturalWidth`, a box, a drag in the printed
    /// state).
    #[test]
    fn what_chrome_decodes() {
        for url in [
            "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/%3E",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'/%3E",
            "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>",
            "data:image/svg+xml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHdpZHRoPScxMCcgaGVpZ2h0PScxMCcvPg==",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='100' height='70'%3E%3Crect width='100' height='70' fill='red'/%3E%3C/svg%3E",
        ] {
            assert!(data_url_loads(url), "{url}");
        }
        for url in [
            "data:image/png;base64,iVBORw0KGgo=",
            "data:image/gif;base64,R0lGODlhAQABAAAAACw=",
            "data:image/png,broken",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='0' height='0'/%3E",
            "data:image/svg+xml,%3Csvg width='10' height='10'/%3E",
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'%3E",
            "data:text/plain,x",
            "data:image/jpeg;base64,/9j/",
        ] {
            assert!(!data_url_loads(url), "{url}");
        }
    }

    fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let mut crc_input = kind.to_vec();
        crc_input.extend_from_slice(body);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
        out
    }

    #[test]
    fn pngs() {
        let ihdr = chunk(b"IHDR", &[0, 0, 0, 4, 0, 0, 0, 4, 8, 2, 0, 0, 0]);
        let png = |parts: &[&[u8]]| {
            let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
            for part in parts {
                out.extend_from_slice(part);
            }
            out
        };
        let idat = chunk(b"IDAT", &[0x78, 0x9c, 0xff, 0xff]);
        let iend = chunk(b"IEND", &[]);
        // A corrupt `IDAT` still has the header's size (Chrome: `naturalWidth` 4, dragged).
        assert_eq!(size(&png(&[&ihdr, &idat, &iend])), Some((4, 4)));
        assert_eq!(size(&png(&[&ihdr, &iend])), None);
        let mut bad = ihdr.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert_eq!(size(&png(&[&bad, &idat, &iend])), None);
        assert_eq!(size(&png(&[&ihdr, &idat])), None);
        let zero = chunk(b"IHDR", &[0, 0, 0, 0, 0, 0, 0, 4, 8, 2, 0, 0, 0]);
        assert_eq!(size(&png(&[&zero, &idat, &iend])), None);
    }
}
