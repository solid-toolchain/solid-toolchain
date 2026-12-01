//! The tools' front ends (ARCHITECTURE.md D11, "one analysis, several front ends"): from a
//! file's path and text to the one thing every layer above reads, an oxc [`Module`] whose spans
//! are in the original file, with its lossless token table (built when asked) and its origin
//! table (which nodes the front end generated). The language is decided here, once per file
//! ([`Language::of`]); nothing above (`Session` facts, `Check` rules, D8 summaries, D5
//! diagnostics and fixes, the D10 store, `solid-check`, `solid-lsp`) knows it.
//!
//! - **TSX/JSX/JS/TS**: parsed by `solid_syntax`; authored throughout ([`Origin::authored`]);
//!   the token table is oxc's ([`solid_syntax::tokens::Tokens::lex`]).
//! - **TSRX** (feature `tsrx`, on by default): lowered by `solid_tsrx` to the same tree the
//!   compile builds, with the origin recorded ([`solid_tsrx::lower_module_with_origin`]) and the
//!   TSRX lexer as the module's ([`solid_tsrx::tokens`]).
//!
//! The two tool-side filters live here too, so a consumer applies them without asking the
//! language: no diagnostic whose primary span is generated ([`FrontEnd::admits`]), and a fix only
//! when its edits cover authored text and the result still reads as the file's language
//! ([`FrontEnd::admits_suggestion`]).
//!
//! **Layer.** Above the syntax and front-end crates (`solid_syntax`, `solid_tsrx`), below the
//! project layer: it depends on no analysis crate and on nothing in the pipeline, so the store
//! (`solid_project`) calls it where it parses today and hands the module to a `Session`.

use oxc_allocator::Allocator;
use oxc_span::{SourceType, Span};
use solid_kernel::{Diagnostic, Severity, Suggestion};
use solid_syntax::{Module, origin::Origin, tokens::Tokens};

/// The language of a file, decided once from its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// TSX/JSX/JS/TS, in the dialect its extension selects.
    Script(SourceType),
    /// TSRX (`.tsrx`).
    Tsrx,
}

impl Language {
    /// The language `path` selects: `.tsrx` is TSRX; any other extension the dialect it names
    /// (TSX without a path), and an unknown one is the compile's `solid/configuration` error.
    pub fn of(path: &str) -> Result<Self, Diagnostic> {
        if path.ends_with(".tsrx") {
            return Ok(Language::Tsrx);
        }
        solid_syntax::source_type(path).map(Language::Script)
    }

    /// Whether a front end generates part of the tree (so the origin table and the filters
    /// apply).
    pub fn generates(self) -> bool {
        matches!(self, Language::Tsrx)
    }
}

/// How to load a file.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct LoadOptions {
    /// Read the file as TSRX whatever its extension (the compile's `syntax: "tsrx"`).
    pub tsrx: bool,
}

impl LoadOptions {
    #[must_use]
    pub fn tsrx(mut self, tsrx: bool) -> Self {
        self.tsrx = tsrx;
        self
    }
}

/// One file through its front end.
pub struct FrontEnd<'a> {
    pub language: Language,
    /// The tree, its spans in the original file; [`Module::tokens`] builds the file's token
    /// table on the first call.
    pub module: Module<'a>,
    /// Which nodes the front end generated ([`Origin::authored`] for a script).
    pub origin: Origin,
    /// TSRX: the scoped stylesheet its `<style>` elements extract (empty without one, and for a
    /// script).
    pub css: String,
}

/// Loads `text`, the file at `path`, into `allocator`: the module, or the error the compile
/// reports for the file (a parse error, an unknown extension, a TSRX module the frontend
/// refuses, or TSRX without the `tsrx` feature).
pub fn load<'a>(
    allocator: &'a Allocator,
    path: &str,
    text: &str,
    options: &LoadOptions,
) -> Result<FrontEnd<'a>, Diagnostic> {
    let language = if options.tsrx {
        Language::Tsrx
    } else {
        Language::of(path)?
    };
    match language {
        Language::Script(source_type) => {
            let source = allocator.alloc_str(text);
            let module = solid_syntax::parse_source(allocator, source, source_type)?;
            Ok(FrontEnd {
                language,
                module,
                origin: Origin::authored(),
                css: String::new(),
            })
        }
        Language::Tsrx => load_tsrx(allocator, path, text),
    }
}

#[cfg(feature = "tsrx")]
fn load_tsrx<'a>(
    allocator: &'a Allocator,
    path: &str,
    text: &str,
) -> Result<FrontEnd<'a>, Diagnostic> {
    let filename = (!path.is_empty()).then_some(path);
    let (lowered, origin) = solid_tsrx::lower_module_with_origin(allocator, text, filename)?;
    Ok(FrontEnd {
        language: Language::Tsrx,
        module: lowered.module,
        origin,
        css: lowered.css,
    })
}

#[cfg(not(feature = "tsrx"))]
fn load_tsrx<'a>(
    _allocator: &'a Allocator,
    _path: &str,
    _text: &str,
) -> Result<FrontEnd<'a>, Diagnostic> {
    Err(Diagnostic::error(
        "solid/configuration",
        Span::default(),
        "TSRX sources require a build with the `tsrx` feature",
    ))
}

impl<'a> FrontEnd<'a> {
    /// The file's text.
    pub fn source(&self) -> &'a str {
        self.module.source()
    }

    /// The file's lossless token table, built on the first call and kept ([`Module::tokens`]).
    pub fn tokens(&self) -> Option<&Tokens> {
        self.module.tokens()
    }

    /// Whether a tool reports `diagnostic` on this file: always for a script; for a front end
    /// that generates code, unless its primary span points at generated code only (empty, or a
    /// span only generated nodes carry: [`Origin::is_generated_span`]). A compile error is
    /// always reported (the file does not compile, wherever the cause sits).
    pub fn admits(&self, diagnostic: &Diagnostic) -> bool {
        !self.language.generates()
            || diagnostic.severity == Severity::Error
            || !self.origin.is_generated_span(diagnostic.span)
    }

    /// Whether a tool offers `suggestion` on this file: always for a script (the rules' own
    /// tests apply and recompile every fix); for a front end that generates code, only when
    /// every edit covers authored text (a replaced span is not generated-only, and each edit
    /// starts and ends between two entries of the file's token table) and the edited file
    /// still loads in its language (for TSRX: scans, parses and lowers again).
    pub fn admits_suggestion(&self, suggestion: &Suggestion) -> bool {
        if !self.language.generates() {
            return true;
        }
        let Some(tokens) = self.tokens() else {
            return false;
        };
        let authored = suggestion.edits.iter().all(|edit| {
            let span = edit.span;
            span.end <= tokens.source_len()
                && (span.is_empty() || !self.origin.is_generated_span(span))
                && on_entry_boundaries(tokens, span)
        });
        authored && self.reloads(&suggestion.apply(self.source()))
    }

    /// `diagnostics` with the filters applied: the ones [`FrontEnd::admits`], each with only the
    /// suggestions [`FrontEnd::admits_suggestion`]. Unchanged for a script.
    pub fn admit(&self, mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
        if !self.language.generates() {
            return diagnostics;
        }
        diagnostics.retain(|diagnostic| self.admits(diagnostic));
        for diagnostic in &mut diagnostics {
            diagnostic
                .suggestions
                .retain(|suggestion| self.admits_suggestion(suggestion));
        }
        diagnostics
    }

    /// Whether `text` loads in this file's language (a TSRX file: scans, parses and lowers).
    fn reloads(&self, text: &str) -> bool {
        let options = LoadOptions::default().tsrx(self.language == Language::Tsrx);
        load(&Allocator::default(), "", text, &options).is_ok()
    }
}

/// Whether `span` starts and ends between two entries of `tokens` (cuts no token or trivia).
pub fn on_entry_boundaries(tokens: &Tokens, span: Span) -> bool {
    let boundary =
        |offset: u32| offset == tokens.source_len() || tokens.entry_starting_at(offset).is_some();
    boundary(span.start) && boundary(span.end)
}
