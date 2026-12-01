//! Type questions (ARCHITECTURE.md D12): what a check asks the type layer where the compiler's
//! facts and the module summaries cannot decide, and the diagnostics that hang on the answer.
//!
//! A check that declares [`crate::Needs::TYPES`] reports such a case with [`CheckCx::ask`]
//! instead of [`CheckCx::report`]: one [`Pending`] holding the [`Question`]s (each at an
//! identifier's span, where the type layer types the token) and the diagnostic to report for
//! each outcome. The host answers the questions when it has a type oracle (the tsrs sidecar,
//! `solid_tsrs`), batched per file, and resolves each pending case with [`Pending::resolve`];
//! without one every answer is [`Answer::Unknown`], which gives the fast-facts result: what
//! the rule reported before it asked anything. So a run with no type layer reports exactly
//! what the rules reported without one, and answers only refine it (a fix added, a case
//! dropped as proven wrong, a case reported as proven right).
//!
//! [`CheckCx::ask`]: crate::CheckCx::ask
//! [`CheckCx::report`]: crate::CheckCx::report

use solid_kernel::{Diagnostic, Span};

/// What a check wants to know about the token at a span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Ask {
    /// Whether the identifier's type is one of Solid's accessor types: the alias `Accessor`
    /// or `SourceAccessor` (or `Resource`, `InitializedResource`) declared in `solid-js` or
    /// `@solidjs/signals`, checked by the alias declaration's module, not by name alone. A
    /// custom primitive or a library that returns `Accessor<T>` answers yes; `() => T` written
    /// out, or an alias of one's own, answers no.
    Accessor,
    /// Whether the member name at the span (`map` in `items.map(...)`) is the `map` method of
    /// the standard library's `Array` or `ReadonlyArray`: the receiver is an array.
    ArrayMap,
    /// Whether TypeScript accepts a function as the value of the JSX attribute whose name is
    /// at the span (an identifier name, not a namespaced one): the attribute's contextual
    /// type is absent (a hyphenated name the element's attributes do not declare, or no JSX
    /// types), `any` or `unknown`, or it (or a member of its union) has a call signature. A
    /// type that rejects a function answers no, and so does a hyphenated name typed only by
    /// an index signature (TypeScript does not check those in JSX: a miss, never a false
    /// report). It is a **gate** ([`Ask::is_gate`]): a case holding one is reported only when
    /// it answers yes, so a run without a type layer reports nothing there. This keeps a rule
    /// out of what TypeScript's own check reports (D12), asked only where the attribute's
    /// name cannot tell.
    AcceptsFunction,
}

impl Ask {
    /// A stable spelling, for caches and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Ask::Accessor => "accessor",
            Ask::ArrayMap => "array-map",
            Ask::AcceptsFunction => "accepts-function",
        }
    }

    /// Whether the question gates its case ([`Pending`]): unless it answers yes, the case
    /// reports nothing, whatever its other answers.
    pub fn is_gate(self) -> bool {
        matches!(self, Ask::AcceptsFunction)
    }

    pub fn parse(name: &str) -> Option<Ask> {
        match name {
            "accessor" => Some(Ask::Accessor),
            "array-map" => Some(Ask::ArrayMap),
            "accepts-function" => Some(Ask::AcceptsFunction),
            _ => None,
        }
    }
}

/// One question: what to ask about the token at `span` (byte offsets of the checked source).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Question {
    pub ask: Ask,
    pub span: Span,
}

impl Question {
    pub fn new(ask: Ask, span: Span) -> Self {
        Self { ask, span }
    }
}

/// The type layer's answer to a [`Question`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Answer {
    /// Proven.
    Yes,
    /// Typed, and not what was asked (including `any` or an unresolved type: not proven).
    No,
    /// Not typed: no type layer, it failed, or the file is in no program it could build.
    #[default]
    Unknown,
}

impl Answer {
    pub fn as_char(self) -> char {
        match self {
            Answer::Yes => 'y',
            Answer::No => 'n',
            Answer::Unknown => '?',
        }
    }

    pub fn from_char(c: char) -> Option<Answer> {
        match c {
            'y' => Some(Answer::Yes),
            'n' => Some(Answer::No),
            '?' => Some(Answer::Unknown),
            _ => None,
        }
    }
}

/// A case a check reported pending type answers: the diagnostic for each outcome of its
/// questions taken together. `yes` when every answer is [`Answer::Yes`], `no` when any is
/// [`Answer::No`], `unknown` otherwise (some unknown, none no). `unknown` is the rule's
/// fast-facts result, what it reports with no type layer. A gate question ([`Ask::is_gate`])
/// stands apart: unless every gate answers yes the case reports nothing (so its fast-facts
/// result is nothing), and the outcome is that of the other questions (`yes` when there are
/// none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub questions: Vec<Question>,
    pub yes: Option<Diagnostic>,
    pub no: Option<Diagnostic>,
    pub unknown: Option<Diagnostic>,
}

impl Pending {
    /// The outcome of the questions under `answer`.
    pub fn outcome(&self, mut answer: impl FnMut(&Question) -> Answer) -> Answer {
        let mut all_yes = true;
        for question in self
            .questions
            .iter()
            .filter(|question| !question.ask.is_gate())
        {
            match answer(question) {
                Answer::No => return Answer::No,
                Answer::Unknown => all_yes = false,
                Answer::Yes => {}
            }
        }
        if all_yes && !self.questions.is_empty() {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// The diagnostic to report under `answer` (see [`Pending`]).
    pub fn resolve(&self, mut answer: impl FnMut(&Question) -> Answer) -> Option<&Diagnostic> {
        let gated = self
            .questions
            .iter()
            .filter(|question| question.ask.is_gate())
            .any(|question| answer(question) != Answer::Yes);
        if gated {
            return None;
        }
        match self.outcome(answer) {
            Answer::Yes => self.yes.as_ref(),
            Answer::No => self.no.as_ref(),
            Answer::Unknown => self.unknown.as_ref(),
        }
    }

    /// The fast-facts result: every answer unknown.
    pub fn unknown(&self) -> Option<&Diagnostic> {
        self.resolve(|_| Answer::Unknown)
    }

    /// Where the case is reported, for ordering: the first diagnostic it can report.
    pub fn span(&self) -> Span {
        self.yes
            .iter()
            .chain(&self.unknown)
            .chain(&self.no)
            .next()
            .map_or_else(|| self.questions[0].span, |diagnostic| diagnostic.span)
    }
}

/// `pending` resolved with no type layer, merged into `diagnostics` in source order.
pub fn resolve_unknown(diagnostics: &mut Vec<Diagnostic>, pending: &[Pending]) {
    diagnostics.extend(pending.iter().filter_map(|case| case.unknown().cloned()));
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
}
