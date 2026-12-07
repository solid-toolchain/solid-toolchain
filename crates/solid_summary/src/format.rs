//! The summary's serialized form: line-oriented UTF-8 text, one fact per line, canonical (the
//! same summary always encodes to the same bytes, which is what [`Summary::hash`] hashes).
//!
//! ```text
//! solid-summary 1.6
//! server
//! export Button component
//! export LABEL value
//! export MODE value
//! reexport Card ./card default
//! reexport ui ./ui *
//! export useCounter signal-function
//! star ./icons
//! plain Button
//! plain LABEL
//! plain useCounter
//! const LABEL string Save\sall
//! const MODE env
//! inplace Button children
//! inplace Button header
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
//! - `const <name> <kind> [<value>]`: the declared export is a constant
//!   ([`Summary::constant`], [`crate::constants`]; since 1.2): `undefined`, `null`, `true`,
//!   `false`, `env` (a read of the build's environment), `number <text>` (Rust's shortest
//!   round-trip text of the `f64`: `-0`, `NaN`, `inf`, `-inf` included) or `string <text>`.
//! - `inplace <name> <prop>`: the declared export, a component, inserts the prop in place
//!   ([`Summary::in_place`], [`crate::in_place`]; since 1.3), one line per prop.
//!
//! - `esm`, `hidden`, `snapshot-default`: flags, each present when set ([`Summary::esm`],
//!   [`Summary::hidden`], [`Summary::snapshot_default`], [`crate::shape`]; since 1.5).
//! - `hoisted <name>`: the declared export is bound to a function declaration with a body
//!   ([`Summary::hoisted`]; since 1.5).
//! - `hook <name> <context> <exported>*`: ruling UC, the declared export is a context hook
//!   reading the module's context `<context>`, which the module exports under each
//!   `<exported>` name ([`Summary::hooks`], [`solid_semantic::hooks`]; since 1.6), one line per
//!   context.
//! - `provides <specifier> <name>`, `provides-local <name>`: ruling UC, the module renders a
//!   provider tag of the import `<name>` of `<specifier>`, or of its own binding `<name>`
//!   ([`Summary::providers`]; since 1.6).
//!
//! 1.4 changes no line: a type-only re-export (`export type { A } from`, `export { type A }
//! from`) is an `export <name> type` line, no `reexport` (it provides no value).
//!
//! `export` and `reexport` lines come sorted by name, then the `star` lines sorted by
//! specifier, then the `plain` lines sorted by name, then the flags in the order above, then the
//! `hoisted` lines sorted by name, then the `const` lines sorted by name, then
//! the `inplace` lines sorted by name, then prop, then the `hook` lines sorted by name, then
//! context, then the `provides` and `provides-local` lines, sorted. Fields are separated by one space; a field escapes `\` as `\\`, a space as `\s`,
//! a newline as `\n`, a carriage return as `\r` and a tab as `\t`, writes the empty string as
//! `\e`, and a name that is exactly `*` as `\*` (a string export name may be anything). Every
//! line, the last included, ends with `\n`.
//!
//! A reader of major 1 refuses another major, skips lines whose tag it does not know (a newer
//! minor's additions) and reads an unknown kind name as `unknown`.

use std::fmt;

use crate::{
    Binding, Constant, Export, ExportKind, FORMAT_MAJOR, FORMAT_VERSION, Imported, Summary,
};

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
        self.encode_shape(&mut out);
        self.encode_constants(&mut out);
        for (name, keys) in &self.in_place {
            for key in keys {
                out.push_str("inplace ");
                escape(&mut out, name);
                out.push(' ');
                escape(&mut out, key);
                out.push('\n');
            }
        }
        for hook in &self.hooks {
            out.push_str("hook ");
            escape(&mut out, &hook.name);
            out.push(' ');
            escape(&mut out, &hook.context);
            for exported in &hook.exported {
                out.push(' ');
                escape(&mut out, exported);
            }
            out.push('\n');
        }
        for provider in &self.providers {
            match provider {
                crate::Provider::Import { specifier, name } => {
                    out.push_str("provides ");
                    escape(&mut out, specifier);
                    out.push(' ');
                    escape(&mut out, name);
                }
                crate::Provider::Local(name) => {
                    out.push_str("provides-local ");
                    escape(&mut out, name);
                }
            }
            out.push('\n');
        }
        out
    }

    /// The shape's lines ([`Summary::with_shape`]), which only the `const` and `inplace` lines
    /// follow.
    pub(crate) fn encode_shape(&self, out: &mut String) {
        for (flag, set) in [
            ("esm", self.esm),
            ("hidden", self.hidden),
            ("snapshot-default", self.snapshot_default),
        ] {
            if set {
                out.push_str(flag);
                out.push('\n');
            }
        }
        for name in &self.hoisted {
            out.push_str("hoisted ");
            escape(out, name);
            out.push('\n');
        }
    }

    /// The `const` lines, which only the `inplace` lines follow.
    pub(crate) fn encode_constants(&self, out: &mut String) {
        for (name, constant) in &self.constants {
            out.push_str("const ");
            escape(out, name);
            out.push(' ');
            match constant {
                Constant::Undefined => out.push_str("undefined"),
                Constant::Null => out.push_str("null"),
                Constant::Bool(true) => out.push_str("true"),
                Constant::Bool(false) => out.push_str("false"),
                Constant::Environment => out.push_str("env"),
                Constant::Number(bits) => {
                    out.push_str("number ");
                    out.push_str(&f64::from_bits(*bits).to_string());
                }
                Constant::String(text) => {
                    out.push_str("string ");
                    escape(out, text);
                }
            }
            out.push('\n');
        }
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
        let mut constants = Vec::new();
        let mut in_place: Vec<(String, Vec<String>)> = Vec::new();
        let mut shape = crate::shape::Shape::default();
        let mut hooks: Vec<crate::Hook> = Vec::new();
        let mut providers: Vec<crate::Provider> = Vec::new();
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
                "esm" => shape.esm = true,
                "hidden" => shape.hidden = true,
                "snapshot-default" => shape.snapshot_default = true,
                "hoisted" => shape.hoisted.push(field()?),
                "plain" => plain.push(field()?),
                "const" => {
                    let name = field()?;
                    let constant = match field()?.as_str() {
                        "undefined" => Constant::Undefined,
                        "null" => Constant::Null,
                        "true" => Constant::Bool(true),
                        "false" => Constant::Bool(false),
                        "env" => Constant::Environment,
                        "number" => Constant::number(field()?.parse::<f64>().map_err(|_| bad())?),
                        "string" => Constant::String(field()?),
                        // A newer minor's kind: not proven here.
                        _ => continue,
                    };
                    constants.push((name, constant));
                }
                "hook" => {
                    let mut all = line.split(' ').skip(1).map(unescape);
                    let name = all.next().flatten().ok_or_else(bad)?;
                    let context = all.next().flatten().ok_or_else(bad)?;
                    let exported = all
                        .map(|field| field.ok_or_else(bad))
                        .collect::<Result<Vec<_>, _>>()?;
                    hooks.push(crate::Hook {
                        name,
                        context,
                        exported,
                    });
                }
                "provides" => {
                    let specifier = field()?;
                    let name = field()?;
                    providers.push(crate::Provider::Import { specifier, name });
                }
                "provides-local" => providers.push(crate::Provider::Local(field()?)),
                "inplace" => {
                    let name = field()?;
                    let key = field()?;
                    match in_place.last_mut() {
                        Some((last, keys)) if *last == name => keys.push(key),
                        _ => in_place.push((name, vec![key])),
                    }
                }
                _ => {}
            }
        }
        Ok(Summary::new(server, exports, stars)
            .with_plain(plain)
            .with_shape(shape)
            .with_constants(constants)
            .with_in_place(in_place)
            .with_hooks(hooks, providers))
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
