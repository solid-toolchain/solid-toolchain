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
//! ([`FrontEnd::admits_suggestion`]), after [`FrontEnd::admit`] wrote it in the file's own
//! spelling where the mapping is exact (a TSRX shorthand attribute, a dynamic tag). The last
//! part, loading the edited file again, is the only costly one (a lowering per group of fixes
//! that keep clear of one another: [`suggestions_load`]), so a host that shows fixes only on
//! request can defer it: [`FrontEnd::admit_unverified`] applies the rest, and
//! [`suggestion_loads`] (one fix) or [`suggestions_load`] (several) answers it later from the
//! text alone.
//!
//! **Layer.** Above the syntax and front-end crates (`solid_syntax`, `solid_tsrx`), below the
//! project layer: it depends on no analysis crate and on nothing in the pipeline, so the store
//! (`solid_project`) calls it where it parses today and hands the module to a `Session`.

#[cfg(feature = "rename")]
pub mod rename;

use oxc_allocator::Allocator;
use oxc_span::{SourceType, Span};
use solid_kernel::{Diagnostic, Edit, Severity, Suggestion};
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

/// What this build's front ends are, as a persistent cache keys a file's results by it: the
/// languages [`load`] reads and, with TSRX, the engine revision it lowers with
/// ([`solid_tsrx::ENGINE_REV`]). A build without the `tsrx` feature refuses `.tsrx` files, so
/// its entries for them differ from a TSRX build's.
pub fn identity() -> String {
    #[cfg(feature = "tsrx")]
    return format!("script; tsrx {}", solid_tsrx::ENGINE_REV);
    #[cfg(not(feature = "tsrx"))]
    return "script".to_owned();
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
    let (lowered, origin) = solid_tsrx::lower_module_with_origin(
        allocator,
        text,
        filename,
        solid_tsrx::DEFAULT_MODULE_NAME,
    )?;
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
        diagnostic.severity == Severity::Error || self.admits_span(diagnostic.span)
    }

    /// Whether a tool points at `span` in this file: always for a script; for a front end that
    /// generates code, unless the span is generated only ([`Origin::is_generated_span`]). What
    /// [`FrontEnd::admits`] asks of a diagnostic that is not a compile error, for a span that
    /// is not a diagnostic yet (a cross-module rule's use).
    pub fn admits_span(&self, span: Span) -> bool {
        !self.language.generates() || !self.origin.is_generated_span(span)
    }

    /// Whether a tool offers `suggestion` on this file: always for a script (the rules' own
    /// tests apply and recompile every fix); for a front end that generates code, only when
    /// its edits are disjoint and each covers authored text (a replaced span is not
    /// generated-only, and each edit starts and ends between two entries of the file's token
    /// table) and the edited file
    /// still loads in its language (for TSRX: scans, parses and lowers again).
    pub fn admits_suggestion(&self, suggestion: &Suggestion) -> bool {
        self.admits_suggestion_edits(suggestion)
            && suggestion_loads(self.language, self.source(), suggestion)
    }

    /// [`FrontEnd::admits_suggestion`] but for the reload: whether `suggestion`'s edits are
    /// disjoint and each covers authored text on token boundaries. Cheap (no load); what is
    /// left is [`suggestion_loads`] on the same text.
    pub fn admits_suggestion_edits(&self, suggestion: &Suggestion) -> bool {
        if !self.language.generates() {
            return true;
        }
        let Some(tokens) = self.tokens() else {
            return false;
        };
        disjoint(suggestion)
            && suggestion.edits.iter().all(|edit| {
                let span = edit.span;
                span.end <= tokens.source_len()
                    && (span.is_empty() || !self.origin.is_generated_span(span))
                    && on_entry_boundaries(tokens, span)
            })
    }

    /// `diagnostics` with the filters applied: the ones [`FrontEnd::admits`], each with only the
    /// suggestions [`FrontEnd::admits_suggestion`], and a diagnostic repeated with the same rule,
    /// span and message kept once (a front end that copies an authored node, as TSRX copies a
    /// `@switch` discriminant into each case's `===`, makes a rule see it once per copy), as is
    /// an edit a suggestion repeats (the same replacement of the same span, once per copy).
    /// Each suggestion is written in the file's own spelling first where the rules' TSX
    /// spelling has an exact one (a TSRX shorthand attribute, a dynamic tag's closing tag:
    /// [`solid_tsrx::spelling`]). Unchanged for a script.
    pub fn admit(&self, diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
        let mut diagnostics = self.admit_unverified(diagnostics);
        // Checked together ([`suggestions_load`]): a load per group of fixes, not per fix.
        let mut seen = std::collections::HashSet::new();
        let distinct: Vec<&Suggestion> = diagnostics
            .iter()
            .flat_map(|d| &d.suggestions)
            .filter(|suggestion| seen.insert(&suggestion.edits))
            .collect();
        let loads: std::collections::HashMap<Vec<Edit>, bool> = distinct
            .iter()
            .map(|suggestion| suggestion.edits.clone())
            .zip(suggestions_load(self.language, self.source(), &distinct))
            .collect();
        for diagnostic in &mut diagnostics {
            diagnostic
                .suggestions
                .retain(|suggestion| loads.get(&suggestion.edits).copied().unwrap_or(false));
        }
        diagnostics
    }

    /// [`FrontEnd::admit`] without its one costly check: each suggestion kept is in the file's
    /// spelling and [`FrontEnd::admits_suggestion_edits`], but whether the edited file loads
    /// is left to the caller ([`suggestions_load`], a load per group of fixes), which must ask it before
    /// it offers the fix. A host that shows fixes only on request (a language server's code
    /// action) asks it then, for the fixes it shows. Unchanged for a script.
    pub fn admit_unverified(&self, mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
        if !self.language.generates() {
            return diagnostics;
        }
        let mut seen = std::collections::HashSet::new();
        diagnostics.retain(|diagnostic| {
            self.admits(diagnostic)
                && seen.insert((
                    diagnostic.code,
                    diagnostic.span.start,
                    diagnostic.span.end,
                    diagnostic.message.clone(),
                ))
        });
        // TSRX's own spelling of a fix the rules wrote as TSX (a shorthand attribute, a dynamic
        // tag's closing tag), found once per file and only when a fix is offered.
        let mut spelling = None;
        for diagnostic in &mut diagnostics {
            for suggestion in &mut diagnostic.suggestions {
                // The same edit made once per copy of an authored node is one edit.
                suggestion.edits.dedup();
                self.respell(&mut spelling, suggestion);
            }
            diagnostic
                .suggestions
                .retain(|suggestion| self.admits_suggestion_edits(suggestion));
        }
        diagnostics
    }

    /// `suggestion`'s edits in the file's own spelling where the rules' TSX spelling has an
    /// exact one ([`solid_tsrx::spelling`]): for TSRX, a shorthand attribute's value replaced
    /// becomes `name={...}`, and an edit of a dynamic tag's expression is made in its closing tag
    /// too. `spelling` holds the file's constructs, found on the first call.
    #[cfg(feature = "tsrx")]
    fn respell(
        &self,
        spelling: &mut Option<solid_tsrx::spelling::Spelling>,
        suggestion: &mut Suggestion,
    ) {
        if self.language != Language::Tsrx {
            return;
        }
        let Some(tokens) = self.tokens() else {
            return;
        };
        let spelling = spelling.get_or_insert_with(|| {
            solid_tsrx::spelling::Spelling::of(&self.module.program, self.source(), tokens)
        });
        if let Some(edits) = spelling.respell(&suggestion.edits) {
            suggestion.edits = edits;
        }
    }

    #[cfg(not(feature = "tsrx"))]
    fn respell(&self, _: &mut Option<()>, _: &mut Suggestion) {}
}

/// Whether `source`, a file in `language`, still loads in it with `suggestion` applied (a TSRX
/// file: scans, parses and lowers again): the costly part of [`FrontEnd::admits_suggestion`],
/// a function of the text and the fix alone, so a host can ask it when it shows the fix and
/// keep the answer for the text. Always for a script (the rules' own tests apply and recompile
/// every fix); never for edits that overlap or leave the text.
pub fn suggestion_loads(language: Language, source: &str, suggestion: &Suggestion) -> bool {
    if !language.generates() {
        return true;
    }
    // Edits a lowered tree's copies make can overlap (two edits of one authored text): such a
    // fix has no single reading, and `Suggestion::apply` needs them disjoint and in order.
    applicable(source, suggestion) && loads_with(language, source, suggestion)
}

/// [`suggestion_loads`] of each of `suggestions` (in order), with a load per group of fixes
/// instead of a load per fix: the fixes whose edits keep clear of one another are applied
/// together, and a group whose edited text loads admits each of its fixes; a group that does
/// not is halved until each fix that fails is found alone (so a fix is rejected only when it
/// fails alone, as [`suggestion_loads`] rejects it). N fixes that load cost a load per
/// group (one, when no two touch), not N; k that do not, about k·log N more.
///
/// A fix is a local edit that loads on its own: a group loading is taken to mean each of its
/// fixes does (fixes that each break the file and only repair each other, an opening and a
/// closing tag deleted by two fixes, would be admitted together; no rule offers such a pair).
pub fn suggestions_load(
    language: Language,
    source: &str,
    suggestions: &[&Suggestion],
) -> Vec<bool> {
    if !language.generates() {
        return vec![true; suggestions.len()];
    }
    let mut verdicts = vec![false; suggestions.len()];
    // The fixes that can be applied at all, by where their edits start.
    let mut candidates: Vec<(usize, u32, u32)> = suggestions
        .iter()
        .enumerate()
        .filter(|(_, suggestion)| applicable(source, suggestion))
        .map(
            |(index, suggestion)| match (suggestion.edits.first(), suggestion.edits.last()) {
                (Some(first), Some(last)) => (index, first.span.start, last.span.end),
                _ => (index, 0, 0),
            },
        )
        .collect();
    candidates.sort_by_key(|&(index, start, end)| (start, end, index));
    // Interval partitioning: each fix joins the group whose last fix ends first, when that one
    // ends strictly before this one starts (two insertions at one offset have no order); a fix
    // without edits stays alone.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut ends: std::collections::BinaryHeap<std::cmp::Reverse<(u32, usize)>> =
        std::collections::BinaryHeap::new();
    for (index, start, end) in candidates {
        if suggestions[index].edits.is_empty() {
            groups.push(vec![index]);
            continue;
        }
        match ends.peek() {
            Some(&std::cmp::Reverse((last_end, group))) if last_end < start => {
                ends.pop();
                groups[group].push(index);
                ends.push(std::cmp::Reverse((end, group)));
            }
            _ => {
                ends.push(std::cmp::Reverse((end, groups.len())));
                groups.push(vec![index]);
            }
        }
    }
    for group in groups {
        settle(language, source, suggestions, &group, &mut verdicts);
    }
    verdicts
}

/// The verdicts of `group` (fixes in source order whose edits keep clear of one another): all
/// admitted when the text with every one applied loads, else each half settled on its own.
fn settle(
    language: Language,
    source: &str,
    suggestions: &[&Suggestion],
    group: &[usize],
    verdicts: &mut [bool],
) {
    let together = Suggestion {
        message: String::new(),
        edits: group
            .iter()
            .flat_map(|&index| suggestions[index].edits.iter().cloned())
            .collect(),
        verify: false,
    };
    if loads_with(language, source, &together) {
        for &index in group {
            verdicts[index] = true;
        }
    } else if group.len() > 1 {
        let (left, right) = group.split_at(group.len() / 2);
        settle(language, source, suggestions, left, verdicts);
        settle(language, source, suggestions, right, verdicts);
    }
}

/// Whether `suggestion` can be applied to `source`: its edits disjoint, in order, inside the
/// text and on character boundaries.
fn applicable(source: &str, suggestion: &Suggestion) -> bool {
    disjoint(suggestion)
        && suggestion.edits.iter().all(|edit| {
            edit.span.end as usize <= source.len()
                && source.is_char_boundary(edit.span.start as usize)
                && source.is_char_boundary(edit.span.end as usize)
        })
}

/// Whether `source` with `suggestion` (applicable) applied loads in `language`.
fn loads_with(language: Language, source: &str, suggestion: &Suggestion) -> bool {
    let options = LoadOptions::default().tsrx(language == Language::Tsrx);
    load(
        &Allocator::default(),
        "",
        &suggestion.apply(source),
        &options,
    )
    .is_ok()
}

/// Whether `suggestion`'s edits are in source order and do not overlap.
fn disjoint(suggestion: &Suggestion) -> bool {
    suggestion
        .edits
        .windows(2)
        .all(|pair| pair[0].span.end <= pair[1].span.start)
}

/// Whether `span` starts and ends between two entries of `tokens` (cuts no token or trivia).
pub fn on_entry_boundaries(tokens: &Tokens, span: Span) -> bool {
    let boundary =
        |offset: u32| offset == tokens.source_len() || tokens.entry_starting_at(offset).is_some();
    boundary(span.start) && boundary(span.end)
}
