//! Research PoC, off by default (`docs/research/fine-grained-incremental.md`): the slice rules'
//! diagnostics of open documents from a fine-grained incremental document
//! ([`solid_fine::Doc`]) instead of the project's per-file run.
//!
//! `SOLID_LSP_FINE=serve`: published from the incremental document (the project's own results
//! for those rules are dropped). `SOLID_LSP_FINE=check`: both computed, any difference logged on
//! stderr, the project's published (the live equivalence gate). Unset: nothing here runs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use solid_kernel::Diagnostic;
use solid_project::Checks;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Serve,
    Check,
}

pub struct Fine {
    pub mode: Mode,
    checks: Rc<Checks>,
    docs: RefCell<HashMap<String, solid_fine::Doc>>,
    /// Documents checked, and those whose results differed (`check`).
    pub compared: std::cell::Cell<u64>,
    pub differed: std::cell::Cell<u64>,
}

impl Fine {
    /// From `SOLID_LSP_FINE`; `None` (the default path) when unset or unknown.
    pub fn from_env(checks: Option<&Checks>) -> Option<Fine> {
        let mode = match std::env::var("SOLID_LSP_FINE").ok()?.as_str() {
            "serve" | "1" => Mode::Serve,
            "check" => Mode::Check,
            _ => return None,
        };
        Some(Fine {
            mode,
            checks: Rc::new(solid_fine::slice_of(checks?)),
            docs: RefCell::default(),
            compared: Default::default(),
            differed: Default::default(),
        })
    }

    /// The configuration changed: the documents start over under the new checks.
    pub fn reconfigure(&mut self, checks: &Checks) {
        self.checks = Rc::new(solid_fine::slice_of(checks));
        self.docs.borrow_mut().clear();
    }

    pub fn close(&self, path: &str) {
        self.docs.borrow_mut().remove(path);
    }

    /// Whether `path` is one this handles (`.tsrx` lowers first: not in the PoC).
    pub fn handles(path: &str) -> bool {
        [".tsx", ".jsx", ".ts", ".js"]
            .iter()
            .any(|ext| path.ends_with(ext))
    }

    /// The slice rules' diagnostics of the open document at `path` with `text` (the project's
    /// text for it), brought up to date incrementally.
    pub fn diagnostics(&self, path: &str, text: &str) -> Vec<Diagnostic> {
        let mut docs = self.docs.borrow_mut();
        let doc = docs.entry(path.to_owned()).or_insert_with(|| {
            solid_fine::Doc::new(path, text.to_owned(), self.checks.clone(), true)
        });
        if doc.text().as_str() != text {
            doc.set_text(text.to_owned());
        }
        let out = doc.diagnostics();
        // Slots of anchors the text no longer has, now and then.
        doc.sweep();
        out
    }

    /// Splits the project's diagnostics of an open document: the slice rules' (replaced, or
    /// compared) and the rest. Returns what to publish.
    pub fn merge<'d>(
        &self,
        path: &str,
        text: &str,
        project: Vec<&'d Diagnostic>,
    ) -> Vec<Merged<'d>> {
        // A parse error is the project's to report (its own code, kept in `rest`).
        let fine: Vec<Diagnostic> = self
            .diagnostics(path, text)
            .into_iter()
            .filter(|d| solid_fine::in_slice(d.code))
            .collect();
        match self.mode {
            Mode::Check => {
                self.compared.set(self.compared.get() + 1);
                let theirs: Vec<Diagnostic> = project
                    .iter()
                    .filter(|d| solid_fine::in_slice(d.code))
                    .map(|d| (*d).clone())
                    .collect();
                if theirs != fine {
                    self.differed.set(self.differed.get() + 1);
                    let mut report = format!(
                        "solid-lsp fine: {path}: incremental {} diagnostics, per-file {} (differ)\n",
                        fine.len(),
                        theirs.len()
                    );
                    for d in theirs.iter().filter(|d| !fine.contains(d)) {
                        report += &format!(
                            "  per-file only    {} {:?} {:?} {}\n",
                            d.code, d.severity, d.span, d.message
                        );
                    }
                    for d in fine.iter().filter(|d| !theirs.contains(d)) {
                        report += &format!(
                            "  incremental only {} {:?} {:?} {}\n",
                            d.code, d.severity, d.span, d.message
                        );
                    }
                    eprint!("{report}");
                    // `SOLID_LSP_FINE_LOG`: the differences appended to a file too.
                    if let Some(log) = std::env::var_os("SOLID_LSP_FINE_LOG") {
                        use std::io::Write as _;
                        if let Ok(mut file) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(log)
                        {
                            let _ = file.write_all(report.as_bytes());
                        }
                    }
                }
                // Published as the default path publishes it.
                project.into_iter().map(Merged::Project).collect()
            }
            Mode::Serve => {
                let mut out: Vec<Merged<'d>> = project
                    .into_iter()
                    .filter(|d| !solid_fine::in_slice(d.code))
                    .map(Merged::Project)
                    .collect();
                out.extend(fine.into_iter().map(Merged::Fine));
                out
            }
        }
    }

    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({
            "mode": format!("{:?}", self.mode),
            "documents": self.docs.borrow().len(),
            "compared": self.compared.get(),
            "differed": self.differed.get(),
        })
    }
}

/// A diagnostic to publish: the project's, or the incremental document's.
pub enum Merged<'d> {
    Project(&'d Diagnostic),
    Fine(Diagnostic),
}

impl Merged<'_> {
    pub fn get(&self) -> &Diagnostic {
        match self {
            Merged::Project(diagnostic) => diagnostic,
            Merged::Fine(diagnostic) => diagnostic,
        }
    }
}
