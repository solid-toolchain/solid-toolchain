//! Whether bytes are an image a browser decodes to a box with area (review lane-a B3): the
//! `<img>` that loads them has a box a press can reach. Each format is read strictly, and
//! anything else is unknown (`None`): a decoder this module does not hold, a structure it does
//! not settle. Proven in Chrome (the review's probes and lane-a B3's): a PNG whose `IHDR`
//! (nonzero size, correct CRC) is followed by an `IDAT` and an `IEND` has its header's size
//! (a corrupt or short `IDAT` too); a signature alone, no `IDAT`, a wrong CRC: no box. A GIF
//! whose blocks end at its trailer; a truncated one: no box. An SVG that is well-formed XML in
//! the SVG namespace, its `width`/`height` positive lengths or absent (300 × 150, or from a
//! positive `viewBox`); `width='0'`, no namespace, unclosed: no box. A WebP, a JPEG, an AVIF
//! (review 3 F2) whose header gives a nonzero size, each read as [`webp`], [`jpeg`], [`avif`]
//! say (Chrome, the 9-point drag runner: the box is the header's, whatever the payload).
//!
//! The format is the bytes', never the URL's type (the browser sniffs: a PNG served as
//! `image/gif` decodes).

/// The size of the image `bytes` hold, both sides nonzero, `None` where not known.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    png(bytes)
        .or_else(|| gif(bytes))
        .or_else(|| svg(bytes))
        .or_else(|| webp(bytes))
        .or_else(|| jpeg(bytes))
        .or_else(|| avif(bytes))
        .filter(|(width, height)| *width > 0 && *height > 0)
}

/// A WebP (review 3 F2): `RIFF` whose size is the file's, `WEBP`, then whole chunks, the
/// image one of:
/// - `VP8 ` alone: a key frame's tag, the start code, a nonzero size, the first partition
///   within the chunk (Chrome: a 10-byte chunk, no partition, has no box; a garbled one after
///   the frame header has the header's size);
/// - `VP8L` alone: its signature and version 0 (a garbled bit stream still has the header's
///   size);
/// - `VP8X` first, its canvas size, then a `VP8 ` or `VP8L` chunk read as above (no image
///   chunk: no box), no animation.
fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    let riff = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    if riff.checked_add(8)? != bytes.len() {
        return None;
    }
    let mut chunks = Vec::new();
    let mut at = 12;
    while at < bytes.len() {
        let kind = bytes.get(at..at + 4)?;
        let length = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let body = bytes.get(at + 8..(at + 8).checked_add(length)?)?;
        chunks.push((kind, body));
        at += 8 + length + (length & 1);
    }
    if at != bytes.len() {
        return None;
    }
    let vp8 = |body: &[u8]| -> Option<(u32, u32)> {
        let tag =
            u32::from(body[0]) | u32::from(*body.get(1)?) << 8 | u32::from(*body.get(2)?) << 16;
        // A key frame (bit 0 clear), a shown one (bit 4), version 0 to 3.
        if tag & 1 != 0 || (tag >> 1) & 7 > 3 || (tag >> 4) & 1 == 0 {
            return None;
        }
        let partition = (tag >> 5) as usize;
        if body.get(3..6)? != [0x9d, 0x01, 0x2a] || partition == 0 || 10 + partition > body.len() {
            return None;
        }
        let width = u32::from(u16::from_le_bytes(body.get(6..8)?.try_into().ok()?) & 0x3fff);
        let height = u32::from(u16::from_le_bytes(body.get(8..10)?.try_into().ok()?) & 0x3fff);
        Some((width, height))
    };
    let vp8l = |body: &[u8]| -> Option<(u32, u32)> {
        if *body.first()? != 0x2f {
            return None;
        }
        let bits = u32::from_le_bytes(body.get(1..5)?.try_into().ok()?);
        if bits >> 29 != 0 {
            return None;
        }
        Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
    };
    let image = |kind: &[u8], body: &[u8]| match kind {
        b"VP8 " => body.first().and_then(|_| vp8(body)),
        b"VP8L" => vp8l(body),
        _ => None,
    };
    match chunks.as_slice() {
        [(kind, body)] => image(kind, body),
        [(b"VP8X", header), rest @ ..] => {
            // Animation (`ANIM`, `ANMF`, the flag) is not read.
            if header.len() != 10 || header[0] & 0x02 != 0 {
                return None;
            }
            let images: Vec<_> = rest
                .iter()
                .filter(|(kind, _)| matches!(*kind, b"VP8 " | b"VP8L" | b"ANMF" | b"ANIM"))
                .collect();
            let [(kind, body)] = images.as_slice() else {
                return None;
            };
            image(kind, body)?;
            let width = u32::from_le_bytes([header[4], header[5], header[6], 0]) + 1;
            let height = u32::from_le_bytes([header[7], header[8], header[9], 0]) + 1;
            Some((width, height))
        }
        _ => None,
    }
}

/// A JPEG (review 3 F2): `SOI`, then whole marker segments, one frame header (`SOF`: a
/// Huffman or arithmetic frame, nonzero lines and samples per line) before a whole `SOS`,
/// and `EOI` closing the file (Chrome: a file cut after the `SOF` has no box; a garbled scan
/// has the frame's size).
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..2)? != [0xff, 0xd8] || bytes.get(bytes.len().checked_sub(2)?..)? != [0xff, 0xd9]
    {
        return None;
    }
    let mut at = 2;
    let mut frame = None;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        match marker {
            // Fill bytes.
            0xff => {
                at += 1;
                continue;
            }
            0xd8 | 0xd9 | 0x01 | 0xd0..=0xd7 => return None,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes(
            bytes.get(at + 2..at + 4)?.try_into().ok()?,
        ));
        let body = bytes.get(at + 4..(at + 2).checked_add(length)?)?;
        if length < 2 {
            return None;
        }
        match marker {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                if frame.is_some() {
                    return None;
                }
                let height = u32::from(u16::from_be_bytes(body.get(1..3)?.try_into().ok()?));
                let width = u32::from(u16::from_be_bytes(body.get(3..5)?.try_into().ok()?));
                frame = Some((width, height));
            }
            0xda => return frame,
            _ => {}
        }
        at += 2 + length;
    }
}

/// An AVIF still image (review 3 F2): whole top-level boxes, an `ftyp` naming the `avif`
/// brand (major or compatible), a `meta` whose items are one `av01` image (no grid, no tone
/// map, no other item type), with one `ispe` (nonzero size), and an `mdat` (Chrome takes the
/// box from `ispe`: a garbled `mdat` has it, a zero `ispe` has none).
fn avif(bytes: &[u8]) -> Option<(u32, u32)> {
    fn boxes(bytes: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let size = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
            let kind = bytes.get(at + 4..at + 8)?;
            // Size 1: a 64-bit size follows; size 0: the box runs to the end.
            let (header, size) = match size {
                0 => (8, bytes.len() - at),
                1 => (
                    16,
                    usize::try_from(u64::from_be_bytes(
                        bytes.get(at + 8..at + 16)?.try_into().ok()?,
                    ))
                    .ok()?,
                ),
                size => (8, size),
            };
            if size < header {
                return None;
            }
            out.push((kind, bytes.get(at + header..at.checked_add(size)?)?));
            at += size;
        }
        Some(out)
    }
    let top = boxes(bytes)?;
    let (b"ftyp", ftyp) = top.first()? else {
        return None;
    };
    let brands = ftyp.get(..4).into_iter().chain(ftyp.get(8..)?.chunks(4));
    if !brands.into_iter().any(|brand| brand == b"avif") {
        return None;
    }
    if !top.iter().any(|(kind, _)| *kind == b"mdat") {
        return None;
    }
    let metas: Vec<_> = top.iter().filter(|(kind, _)| *kind == b"meta").collect();
    let [(_, meta)] = metas.as_slice() else {
        return None;
    };
    // A full box: version and flags first.
    let inner = boxes(meta.get(4..)?)?;
    let child = |kind: &[u8]| -> Option<&[u8]> {
        let found: Vec<_> = inner.iter().filter(|(k, _)| *k == kind).collect();
        match found.as_slice() {
            [(_, body)] => Some(*body),
            _ => None,
        }
    };
    // Every item an `av01` image.
    let iinf = child(b"iinf")?;
    let version = *iinf.first()?;
    let entries = if version == 0 { 6 } else { 8 };
    let items = boxes(iinf.get(entries..)?)?;
    if items.is_empty() {
        return None;
    }
    for (kind, infe) in &items {
        // `infe` version 2 or 3: item id, protection index, then the item type.
        if *kind != b"infe" || !matches!(infe.first(), Some(2 | 3)) {
            return None;
        }
        let id = if infe[0] == 2 { 2 } else { 4 };
        if infe.get(4 + id + 2..4 + id + 6)? != b"av01" {
            return None;
        }
    }
    let ipco = boxes(child(b"iprp")?).and_then(|iprp| {
        let found: Vec<_> = iprp
            .into_iter()
            .filter(|(kind, _)| *kind == b"ipco")
            .collect();
        match found.as_slice() {
            [(_, body)] => Some(*body),
            _ => None,
        }
    })?;
    let ispes: Vec<_> = boxes(ipco)?
        .into_iter()
        .filter(|(kind, _)| *kind == b"ispe")
        .collect();
    let [(_, ispe)] = ispes.as_slice() else {
        return None;
    };
    let width = u32::from_be_bytes(ispe.get(4..8)?.try_into().ok()?);
    let height = u32::from_be_bytes(ispe.get(8..12)?.try_into().ok()?);
    Some((width, height))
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
        // Review 3 F2 (Chrome, the 9-point drag runner): a WebP, an AVIF and a JPEG as data
        // URLs, the JPEG under `image/png` (the bytes are sniffed, the type is not read).
        for (kind, file) in [
            (
                "image/webp",
                include_bytes!("../tests/images/webp-vp8x-ok.webp").as_slice(),
            ),
            (
                "image/avif",
                include_bytes!("../tests/images/avif-ok.avif").as_slice(),
            ),
            (
                "image/png",
                include_bytes!("../tests/images/jpeg-ok.jpg").as_slice(),
            ),
        ] {
            let url = format!("data:{kind};base64,{}", encode(file));
            assert!(data_url_loads(&url), "{kind}");
        }
    }

    /// Review 3 F2: each file of `tests/images` run in Chrome with the 9-point drag runner
    /// (`<img id="handle" draggable={false} src="/<file>">`, served from the project): the
    /// `-ok`, `-corrupt` (header kept, payload garbled), `-trunc`, `-noeoi`, `-nomdat`,
    /// `vp8l-header`, `riffsize-bad` and `avif-payload` (the `mdat` payload garbled after its header) files have a 100 × 70 box and drag at 9 of 9 points
    /// printed (0 with the keyword); `-header` (WebP VP8, JPEG), `-zero`, `-soi`,
    /// `vp8x-noimage` have none. The reading is stricter than Chrome where it is cheaper to be:
    /// a cut file, a wrong RIFF size, a JPEG with no `EOI`, an AVIF with no `mdat` are not read
    /// (a false negative at worst).
    #[test]
    fn webp_jpeg_avif() {
        macro_rules! image {
            ($name:literal) => {
                (
                    $name,
                    include_bytes!(concat!("../tests/images/", $name)).as_slice(),
                )
            };
        }
        for (name, bytes) in [
            image!("webp-vp8-ok.webp"),
            image!("webp-vp8-corrupt.webp"),
            image!("webp-vp8l-ok.webp"),
            image!("webp-vp8l-corrupt.webp"),
            image!("webp-vp8l-header.webp"),
            image!("webp-vp8x-ok.webp"),
            image!("webp-vp8x-corrupt.webp"),
            image!("jpeg-ok.jpg"),
            image!("jpeg-corrupt.jpg"),
            image!("avif-ok.avif"),
            image!("avif-payload.avif"),
        ] {
            assert_eq!((name, size(bytes)), (name, Some((100, 70))));
        }
        for (name, bytes) in [
            // No box in Chrome.
            image!("webp-vp8-header.webp"),
            image!("webp-vp8-zero.webp"),
            image!("webp-vp8x-noimage.webp"),
            image!("jpeg-header.jpg"),
            image!("jpeg-zero.jpg"),
            image!("jpeg-soi.jpg"),
            image!("avif-zero.avif"),
            // A box in Chrome, not read here.
            image!("webp-vp8-trunc.webp"),
            image!("webp-riffsize-bad.webp"),
            image!("jpeg-noeoi.jpg"),
            image!("avif-nomdat.avif"),
            // The `mdat` garbled from its 64-bit size on.
            image!("avif-corrupt.avif"),
        ] {
            assert_eq!((name, size(bytes)), (name, None));
        }
    }

    fn encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for group in bytes.chunks(3) {
            let n = group
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= group.len() {
                    ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        out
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
