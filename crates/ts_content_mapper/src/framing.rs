//! LSP base-protocol framing: `Content-Length: <n>\r\n` (other headers allowed and ignored),
//! an empty line, then `n` bytes of UTF-8 JSON.

use std::io::{self, BufRead, Write};

/// Reads one frame body. `Ok(None)` at a clean end of input (no partial header).
///
/// A header block without `Content-Length`, or with one that is not a number, is
/// `InvalidData`: the stream cannot be resynchronized. A body cut short by the end of input is
/// `UnexpectedEof`.
pub fn read_frame(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length: Option<usize> = None;
    let mut saw_header = false;
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return if saw_header {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "end of input inside a frame header",
                ))
            } else {
                Ok(None)
            };
        }
        let text = trim_line_end(&line);
        if text.is_empty() {
            if !saw_header {
                // Stray blank line between frames.
                continue;
            }
            break;
        }
        saw_header = true;
        let text = std::str::from_utf8(text)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame header is not UTF-8"))?;
        if let Some((name, value)) = text.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid Content-Length {:?}", value.trim()),
                )
            })?);
        }
    }
    let length = length.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "frame header without Content-Length",
        )
    })?;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

fn trim_line_end(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && matches!(line[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    &line[..end]
}

/// Writes `body` as one frame and flushes. The caller serializes writers (one whole frame at a
/// time).
pub fn write_frame(output: &mut impl Write, body: &[u8]) -> io::Result<()> {
    write!(output, "Content-Length: {}\r\n\r\n", body.len())?;
    output.write_all(body)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Read};

    /// A reader that hands out at most `step` bytes per `read`, to split frames across reads.
    struct Trickle<'a> {
        data: &'a [u8],
        step: usize,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.step.min(buf.len()).min(self.data.len());
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            Ok(n)
        }
    }

    fn frames(bytes: &[u8], step: usize) -> io::Result<Vec<Vec<u8>>> {
        let mut input = BufReader::with_capacity(step.max(1), Trickle { data: bytes, step });
        let mut out = Vec::new();
        while let Some(frame) = read_frame(&mut input)? {
            out.push(frame);
        }
        Ok(out)
    }

    #[test]
    fn round_trips_frames_split_across_reads() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, br#"{"a":1}"#).unwrap();
        write_frame(&mut bytes, "{\"s\":\"é🚀\"}".as_bytes()).unwrap();
        write_frame(&mut bytes, b"").unwrap();
        for step in [1, 2, 3, 7, 64, 4096] {
            let got = frames(&bytes, step).unwrap();
            assert_eq!(got.len(), 3, "step {step}");
            assert_eq!(got[0], br#"{"a":1}"#);
            assert_eq!(got[1], "{\"s\":\"é🚀\"}".as_bytes());
            assert!(got[2].is_empty());
        }
    }

    #[test]
    fn accepts_other_headers_any_case_and_bare_newlines() {
        let bytes = b"Content-Type: application/json\ncontent-LENGTH:  2 \n\n{}\r\n";
        assert_eq!(frames(bytes, 1).unwrap(), vec![b"{}".to_vec()]);
    }

    #[test]
    fn rejects_a_header_without_length() {
        let error = frames(b"Content-Type: x\r\n\r\n{}", 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let error = frames(b"Content-Length: two\r\n\r\n{}", 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn reports_truncation() {
        let error = frames(b"Content-Length: 10\r\n\r\n{}", 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        let error = frames(b"Content-Length: 10\r\n", 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        assert!(frames(b"", 4).unwrap().is_empty());
    }
}
