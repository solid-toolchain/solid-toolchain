//! Printing diagnostics: human lines (`path:line:column  severity  message  rule`) or JSON.
//! Lines are 1-based; columns are 1-based UTF-16 code units (as eslint and editors count).

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};
use solid_kernel::location::Lines;
use solid_kernel::{Diagnostic, Severity};
use solid_project::{FileId, Project};
use solid_resolve::NodeResolver;

use crate::Loaded;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Human,
    Json,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub errors: usize,
    pub warnings: usize,
    pub files: usize,
}

impl Counts {
    pub fn add(&mut self, diagnostics: &[&Diagnostic]) {
        for diagnostic in diagnostics {
            match diagnostic.severity {
                Severity::Error => self.errors += 1,
                Severity::Warning => self.warnings += 1,
            }
        }
        if !diagnostics.is_empty() {
            self.files += 1;
        }
    }
}

pub struct Report {
    root: String,
    pub format: Format,
}

/// A file the static marker left to the rules that read syntax alone (W4): the comment that
/// may be the marker, located as diagnostics are.
struct MarkerNote {
    path: String,
    line: usize,
    column: usize,
    comment: String,
}

/// One file's diagnostics, rendered: what watch mode compares between edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReport {
    pub path: String,
    pub human: Vec<String>,
    pub json: Vec<Value>,
}

impl Report {
    pub fn new(root: &Path, format: Format) -> Report {
        let mut root = root.to_string_lossy().into_owned();
        if !root.ends_with('/') {
            root.push('/');
        }
        Report { root, format }
    }

    /// The path as printed: relative to the root.
    pub fn display<'p>(&self, path: &'p str) -> &'p str {
        path.strip_prefix(self.root.as_str()).unwrap_or(path)
    }

    pub fn file(&self, project: &Project<NodeResolver>, file: FileId) -> FileReport {
        let path = self
            .display(project.graph().path(file).unwrap_or(""))
            .to_owned();
        let diagnostics = project.diagnostics(file);
        // The text (read now if it was loaded unread) only to locate something.
        let text = if diagnostics.is_empty() {
            ""
        } else {
            project.text(file).unwrap_or("")
        };
        let lines = Lines::new(text);
        // The fixes a tool may offer, each checked to load again in the file's language
        // (`Project::fixes`); only the JSON prints them.
        let fixes = if self.format == Format::Json {
            project.fixes_of(file, &diagnostics)
        } else {
            Vec::new()
        };
        let position = |offset: u32| {
            let (line, column) = lines.line_column(text, offset);
            (line, column + 1)
        };
        let mut human = Vec::new();
        let mut entries = Vec::new();
        for (index, diagnostic) in diagnostics.into_iter().enumerate() {
            let (line, column) = position(diagnostic.span.start);
            let (end_line, end_column) = position(diagnostic.span.end);
            let severity = match diagnostic.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            human.push(format!(
                "{path}:{line}:{column}  {severity}  {}  {}",
                diagnostic.message, diagnostic.code
            ));
            if self.format == Format::Json {
                entries.push(json!({
                    "rule": diagnostic.code,
                    "severity": severity,
                    "message": diagnostic.message,
                    "line": line,
                    "column": column,
                    "endLine": end_line,
                    "endColumn": end_column,
                    "start": diagnostic.span.start,
                    "end": diagnostic.span.end,
                    "suggestions": fixes[index].iter().map(|suggestion| json!({
                        "message": suggestion.message,
                        "edits": suggestion.edits.iter().map(|edit| json!({
                            "start": edit.span.start,
                            "end": edit.span.end,
                            "replacement": edit.replacement,
                        })).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                }));
            }
        }
        FileReport {
            path,
            human,
            json: entries,
        }
    }

    /// Where the comment that may be the build's static marker sits in `file` (W4), and its
    /// excerpt; `None` when the span is not a comment of the file's text.
    fn marker_note(
        &self,
        project: &Project<NodeResolver>,
        file: FileId,
        comment: solid_kernel::Span,
    ) -> Option<MarkerNote> {
        let text = project.text(file)?;
        let excerpt = solid_project::marker_excerpt(text, comment)?;
        let (line, column) = Lines::new(text).line_column(text, comment.start);
        Some(MarkerNote {
            path: self
                .display(project.graph().path(file).unwrap_or(""))
                .to_owned(),
            line,
            column: column + 1,
            comment: excerpt,
        })
    }

    /// Every file's diagnostics, sorted by path, then a summary; the counts.
    pub fn print_all(&self, loaded: &Loaded) -> Counts {
        let project = &loaded.project;
        let graph = project.graph();
        let mut files: Vec<(&str, FileId)> = loaded
            .files()
            .map(|file| (graph.path(file).unwrap_or(""), file))
            .collect();
        let checked = files.len();
        files.sort_unstable();
        let mut counts = Counts::default();
        let mut out = Vec::new();
        // The files the rules left unchecked for a `staticMarker` or `builtIns` the project does
        // not attest (W4): said, so a quiet run is not read as a clean one.
        let mut unchecked = 0usize;
        // The files the marker left to the rules that read syntax alone, each with the comment
        // that may be the marker: named, so the reader sees what to attest.
        let mut marked: Vec<MarkerNote> = Vec::new();
        for (_, file) in files {
            match project.unattested(file) {
                solid_project::Unattested::No => {}
                solid_project::Unattested::BuiltIns => unchecked += 1,
                solid_project::Unattested::Marker(comment) => {
                    unchecked += 1;
                    marked.extend(self.marker_note(project, file, comment));
                }
            }
            let diagnostics = project.diagnostics(file);
            counts.add(&diagnostics);
            // Rendering locates positions, which indexes the file's lines: only for a file
            // with something to print.
            if !diagnostics.is_empty() {
                out.push(self.file(project, file));
            }
        }
        let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
        match self.format {
            Format::Human => {
                for report in &out {
                    for line in &report.human {
                        let _ = writeln!(stdout, "{line}");
                    }
                }
                for note in &marked {
                    let _ = writeln!(
                        stdout,
                        "{}:{}:{}  not checked  {}",
                        note.path,
                        note.line,
                        note.column,
                        solid_project::marker_reason(&note.comment)
                    );
                }
                let _ = writeln!(
                    stdout,
                    "{} error{}, {} warning{} in {} of {} files",
                    counts.errors,
                    plural(counts.errors),
                    counts.warnings,
                    plural(counts.warnings),
                    counts.files,
                    checked
                );
                if unchecked > 0 {
                    let _ = writeln!(
                        stdout,
                        "{unchecked} file{} not checked: a comment where Solid reads a static marker, or an unbound component tag, means what the build's `staticMarker` or `builtIns` says, which nothing attests (state them in solid-check.json: see the README, \"Attest your build\")",
                        plural(unchecked)
                    );
                }
            }
            Format::Json => {
                let files: Vec<Value> = out
                    .iter()
                    .map(|report| json!({ "path": report.path, "diagnostics": report.json }))
                    .collect();
                let _ = writeln!(
                    stdout,
                    "{}",
                    json!({
                        "files": files,
                        "errors": counts.errors,
                        "warnings": counts.warnings,
                        "checked": checked,
                        "unchecked": unchecked,
                        "markerComments": marked.iter().map(|note| json!({
                            "path": note.path,
                            "line": note.line,
                            "column": note.column,
                            "comment": note.comment,
                        })).collect::<Vec<_>>(),
                    })
                );
            }
        }
        counts
    }

    /// Watch mode: the files whose results changed since the last print (`removed`: deleted
    /// files, now without results).
    pub fn print_changed(&self, changed: &[FileReport], removed: &[String]) {
        match self.format {
            Format::Human => {
                for report in changed {
                    if report.human.is_empty() {
                        println!("{}: no problems", report.path);
                    }
                    for line in &report.human {
                        println!("{line}");
                    }
                }
                for path in removed {
                    println!("{path}: removed");
                }
            }
            Format::Json => {
                // One line per batch (newline-delimited JSON).
                let files: Vec<Value> = changed
                    .iter()
                    .map(|report| json!({ "path": report.path, "diagnostics": report.json }))
                    .collect();
                println!("{}", json!({ "changed": files, "removed": removed }));
            }
        }
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}
