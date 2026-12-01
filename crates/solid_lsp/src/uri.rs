//! `file:` URIs and the store's paths (normalized, `/`-separated, absolute).

use lsp_types::Uri;
use solid_project::normalize_path;

/// The path of a `file:` URI; `None` for another scheme (an untitled buffer, a remote file).
pub fn to_path(uri: &Uri) -> Option<String> {
    let rest = uri.as_str().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(rest)?;
    // `file:///c%3A/x` is `c:/x`.
    let bytes = decoded.as_bytes();
    let path = if bytes.len() >= 3 && bytes[2] == b':' && bytes[1].is_ascii_alphabetic() {
        &decoded[1..]
    } else {
        &decoded
    };
    Some(normalize_path(path))
}

/// The `file:` URI of a path.
pub fn from_path(path: &str) -> Uri {
    let mut uri = String::from("file://");
    if !path.starts_with('/') {
        uri.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.parse().expect("an encoded path is a valid URI")
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for path in ["/a/b c/Ü.tsx", "/x/[id].tsx", "c:/src/a.ts"] {
            let uri = from_path(path);
            assert_eq!(to_path(&uri).as_deref(), Some(path), "{}", uri.as_str());
        }
        let uri: Uri = "file:///C%3A/src/a.ts".parse().unwrap();
        assert_eq!(to_path(&uri).as_deref(), Some("C:/src/a.ts"));
        let uri: Uri = "untitled:Untitled-1".parse().unwrap();
        assert_eq!(to_path(&uri), None);
    }
}
