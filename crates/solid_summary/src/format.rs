//! The summary's serialized form: line-oriented UTF-8 text, one fact per line, canonical (the
//! same summary always encodes to the same bytes, which is what [`Summary::hash`] hashes).
//!
//! ```text
//! solid-summary 1.1
//! server
//! export Button component
//! reexport Card ./card default
//! reexport ui ./ui *
//! export useCounter signal-function
//! star ./icons
//! plain Button
//! plain useCounter
//! ```
//!
//! - The first line is `solid-summary <major>.<minor>`.
//! - `server`: present when the module starts with `"use server"`.
//! - `export <name> <kind>`: an export declared in the module, with its kind's name
//!   ([`ExportKind::as_str`]).
//! - `reexport <name> <specifier> <imported>`: an export forwarded from `<specifier>`;
//!   `<imported>` is the name taken there, or a bare `*` for the namespace object.
//! - `star <specifier>`: `export * from "<specifier>"`.
//! - `plain <name>`: the declared export's type is its declaration's own
//!   ([`Summary::plain`]; since 1.1).
//!
//! `export` and `reexport` lines come sorted by name, then the `star` lines sorted by
//! specifier, then the `plain` lines sorted by name. Fields are separated by one space; a field escapes `\` as `\\`, a space as `\s`,
//! a newline as `\n`, a carriage return as `\r` and a tab as `\t`, writes the empty string as
//! `\e`, and a name that is exactly `*` as `\*` (a string export name may be anything). Every
//! line, the last included, ends with `\n`.
//!
//! A reader of major 1 refuses another major, skips lines whose tag it does not know (a newer
//! minor's additions) and reads an unknown kind name as `unknown`.

use std::fmt;

use crate::{Binding, Export, ExportKind, FORMAT_MAJOR, FORMAT_VERSION, Imported, Summary};

const HEADER: &str = "solid-summary";

impl Summary {
    /// The canonical text of the summary (see the [module documentation](self)).
    pub fn encode(&self) -> String {
        let mut out = String::with_capacity(32 + self.exports.len() * 24);
        out.push_str(HEADER);
        out.push(' ');
        out.push_str(FORMAT_VERSION);
        out.push('\n');
        if self.server {
            out.push_str("server\n");
        }
        for export in &self.exports {
            match &export.binding {
                Binding::Local(kind) => {
                    out.push_str("export ");
                    escape(&mut out, &export.name);
                    out.push(' ');
                    out.push_str(kind.as_str());
                }
                Binding::ReExport {
                    specifier,
                    imported,
                } => {
                    out.push_str("reexport ");
                    escape(&mut out, &export.name);
                    out.push(' ');
                    escape(&mut out, specifier);
                    out.push(' ');
                    match imported {
                        Imported::Name(name) => escape(&mut out, name),
                        Imported::Namespace => out.push('*'),
                    }
                }
            }
            out.push('\n');
        }
        for star in &self.stars {
            out.push_str("star ");
            escape(&mut out, star);
            out.push('\n');
        }
        for name in &self.plain {
            out.push_str("plain ");
            escape(&mut out, name);
            out.push('\n');
        }
        out
    }

    /// Reads a summary [`Summary::encode`] wrote, under this crate's major or an older minor of
    /// it; a newer major is refused.
    pub fn decode(text: &str) -> Result<Summary, DecodeError> {
        let mut lines = text.lines();
        let header = lines.next().ok_or(DecodeError::Header)?;
        let version = header
            .strip_prefix(HEADER)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or(DecodeError::Header)?;
        let (major, minor) = version.split_once('.').ok_or(DecodeError::Header)?;
        let major: u32 = major.parse().map_err(|_| DecodeError::Header)?;
        let _minor: u32 = minor.parse().map_err(|_| DecodeError::Header)?;
        if major > FORMAT_MAJOR {
            return Err(DecodeError::NewerMajor(major));
        }
        if major < FORMAT_MAJOR {
            return Err(DecodeError::OlderMajor(major));
        }
        let mut server = false;
        let mut exports = Vec::new();
        let mut stars = Vec::new();
        let mut plain = Vec::new();
        for (index, line) in lines.enumerate() {
            let line_number = index + 2;
            let bad = || DecodeError::Line(line_number);
            let mut fields = line.split(' ');
            let tag = fields.next().unwrap_or_default();
            let mut field = || -> Result<String, DecodeError> {
                unescape(fields.next().ok_or_else(bad)?).ok_or_else(bad)
            };
            match tag {
                "server" => server = true,
                "export" => {
                    let name = field()?;
                    let kind = ExportKind::from_name(&field()?);
                    exports.push(Export {
                        name,
                        binding: Binding::Local(kind),
                    });
                }
                "reexport" => {
                    let name = field()?;
                    let specifier = field()?;
                    let imported = field()?;
                    // A bare `*` unescapes to `*` too: tell it from `\*` by the raw field.
                    let raw_star = line.ends_with(" *");
                    exports.push(Export {
                        name,
                        binding: Binding::ReExport {
                            specifier,
                            imported: if raw_star {
                                Imported::Namespace
                            } else {
                                Imported::Name(imported)
                            },
                        },
                    });
                }
                "star" => stars.push(field()?),
                "plain" => plain.push(field()?),
                _ => {}
            }
        }
        Ok(Summary::new(server, exports, stars).with_plain(plain))
    }
}

/// Why [`Summary::decode`] refused a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// No `solid-summary <major>.<minor>` first line.
    Header,
    /// Written by a newer major of the format: refused.
    NewerMajor(u32),
    /// Written by an older major: refused (re-summarize the module).
    OlderMajor(u32),
    /// A line of a known tag with missing or badly escaped fields (1-based).
    Line(usize),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Header => write!(f, "not a solid summary"),
            DecodeError::NewerMajor(major) => write!(
                f,
                "summary format {major}.x is newer than this reader ({FORMAT_VERSION})"
            ),
            DecodeError::OlderMajor(major) => write!(
                f,
                "summary format {major}.x is older than this reader ({FORMAT_VERSION})"
            ),
            DecodeError::Line(line) => write!(f, "malformed summary line {line}"),
        }
    }
}

impl std::error::Error for DecodeError {}

fn escape(out: &mut String, field: &str) {
    if field.is_empty() {
        out.push_str("\\e");
        return;
    }
    if field == "*" {
        out.push_str("\\*");
        return;
    }
    for char in field.chars() {
        match char {
            '\\' => out.push_str("\\\\"),
            ' ' => out.push_str("\\s"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
}

fn unescape(field: &str) -> Option<String> {
    match field {
        "" => return None,
        "\\e" => return Some(String::new()),
        "\\*" => return Some("*".to_owned()),
        _ => {}
    }
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            out.push(char);
            continue;
        }
        out.push(match chars.next()? {
            '\\' => '\\',
            's' => ' ',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            _ => return None,
        });
    }
    Some(out)
}
