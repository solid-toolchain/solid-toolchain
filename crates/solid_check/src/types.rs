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
    /// Whether TypeScript accepts the `this` expression at the span: no TS2683 there (`this`
    /// implicitly `any` because its function has no `this` type, under `noImplicitThis`). A
    /// typed receiver, a contextually typed one and a file TypeScript does not check (a
    /// script without `checkJs`) answer yes. Not a gate: unknown keeps the report.
    ThisAccepted,
    /// Whether TypeScript accepts the `arguments` reference at the span: no TS2304 (Cannot find
    /// name) there, as in a checked file where no function binds it. A file TypeScript does not
    /// check answers yes. Not a gate: unknown keeps the report.
    ArgumentsAccepted,
    /// Whether TypeScript reports no diagnostic with this code (TS<code>) at the token: the
    /// general form of [`Ask::ThisAccepted`] and [`Ask::ArgumentsAccepted`] ("does TypeScript
    /// report C here"), answered from the file's semantic diagnostics, asked once per file
    /// whatever the codes. A file TypeScript does not check answers yes. Not a gate: unknown
    /// keeps the report. A rule asks it where reporting would repeat TypeScript's error (D12).
    Unreported(u16),
    /// Whether the type at the token is `any`. Asked at a spread on a native element (`{...rest}`,
    /// the identifier or the member's name): TypeScript checks none of the element's attributes
    /// when a spread is `any`. A **gate** ([`Ask::is_gate`]): `unknown` (no type there) and any
    /// other type report nothing.
    Any,
}

impl Ask {
    /// A stable spelling, for caches and logs.
    pub fn as_str(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            Ask::Accessor => "accessor",
            Ask::ArrayMap => "array-map",
            Ask::AcceptsFunction => "accepts-function",
            Ask::ThisAccepted => "this-accepted",
            Ask::ArgumentsAccepted => "arguments-accepted",
            Ask::Unreported(code) => return std::borrow::Cow::Owned(format!("unreported-{code}")),
            Ask::Any => "any",
        })
    }

    /// The diagnostic code whose absence at the token answers yes: TS2683 for
    /// [`Ask::ThisAccepted`], TS2304 for [`Ask::ArgumentsAccepted`], the code of
    /// [`Ask::Unreported`]; `None` for a question about types.
    pub fn unreported_code(self) -> Option<u16> {
        match self {
            // `'this' implicitly has type 'any' because it does not have a type annotation.`
            Ask::ThisAccepted => Some(2683),
            // `Cannot find name 'arguments'.`
            Ask::ArgumentsAccepted => Some(2304),
            Ask::Unreported(code) => Some(code),
            Ask::Accessor | Ask::ArrayMap | Ask::AcceptsFunction | Ask::Any => None,
        }
    }

    /// Whether the question gates its case ([`Pending`]): unless it answers yes, the case
    /// reports nothing, whatever its other answers.
    pub fn is_gate(self) -> bool {
        matches!(self, Ask::AcceptsFunction | Ask::Any)
    }

    pub fn parse(name: &str) -> Option<Ask> {
        match name {
            "accessor" => Some(Ask::Accessor),
            "array-map" => Some(Ask::ArrayMap),
            "accepts-function" => Some(Ask::AcceptsFunction),
            "this-accepted" => Some(Ask::ThisAccepted),
            "arguments-accepted" => Some(Ask::ArgumentsAccepted),
            "any" => Some(Ask::Any),
            _ => name
                .strip_prefix("unreported-")
                .and_then(|code| code.parse().ok())
                .map(Ask::Unreported),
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

    /// The case under the answers `known` gives where it knows one (the facts', the module
    /// summaries'), before any type layer: [`Settled::Decided`] with what it reports when they
    /// settle it, [`Settled::Open`] with the case holding only the questions left to ask
    /// otherwise. Resolving the open case with any answers to those gives what resolving
    /// `self` with the known answers and the same others gives.
    pub fn settle(&self, mut known: impl FnMut(&Question) -> Option<Answer>) -> Settled {
        let answers: Vec<Option<Answer>> = self.questions.iter().map(&mut known).collect();
        if answers.iter().all(Option::is_some) {
            return Settled::Decided(
                self.resolve(|question| known(question).unwrap_or_default())
                    .cloned(),
            );
        }
        let questions = self.questions.iter().zip(&answers);
        // A gate known to answer anything but yes: nothing, whatever the rest.
        if questions.clone().any(|(question, answer)| {
            question.ask.is_gate() && answer.is_some_and(|a| a != Answer::Yes)
        }) {
            return Settled::Decided(None);
        }
        let disproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::No));
        if disproven {
            if self.no.is_none() {
                return Settled::Decided(None);
            }
            // The outcome is `no`: only the unknown gates are left to decide whether it shows.
            let gates: Vec<Question> = questions
                .filter(|(question, answer)| question.ask.is_gate() && answer.is_none())
                .map(|(question, _)| *question)
                .collect();
            if gates.is_empty() {
                return Settled::Decided(self.no.clone());
            }
            return Settled::Open(Pending {
                questions: gates,
                yes: self.no.clone(),
                no: None,
                unknown: None,
            });
        }
        // Known answers are yes or unknown here; a known unknown keeps the outcome from being
        // yes: what the rest answer yes then reports what unknown does.
        let unproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::Unknown));
        Settled::Open(Pending {
            questions: questions
                .filter(|(_, answer)| answer.is_none())
                .map(|(question, _)| *question)
                .collect(),
            yes: if unproven {
                self.unknown.clone()
            } else {
                self.yes.clone()
            },
            no: self.no.clone(),
            unknown: self.unknown.clone(),
        })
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

/// A question's token that names an import: the callee of `useThing()` imported from
/// `./thing` (`specifier` as written, `imported` the name taken there; a namespace's member by
/// its name). The project host decides an [`Ask::Accessor`] there from the module summaries
/// first (ARCHITECTURE.md D8: a function or value of its own type is no accessor), and asks the
/// type layer only what they cannot settle.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImportedToken {
    pub token: Span,
    pub specifier: String,
    pub imported: String,
}

/// What [`Pending::settle`] leaves of a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// The known answers decide it: what it reports.
    Decided(Option<Diagnostic>),
    /// Still open: the case with only the questions left to ask.
    Open(Pending),
}

/// `pending` resolved with no type layer, merged into `diagnostics` in source order.
pub fn resolve_unknown(diagnostics: &mut Vec<Diagnostic>, pending: &[Pending]) {
    diagnostics.extend(pending.iter().filter_map(|case| case.unknown().cloned()));
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
}

/// Whether TypeScript checks the file (D12: a rule reports only what TypeScript accepts): the
/// shared fact, three-valued ([`solid_semantic::host`]). A rule treats
/// [`TypeScope::Unknown`] as [`TypeScope::Checked`] ([`TypeScope::may_be_checked`]).
pub use solid_semantic::host::TypeScope;

#[cfg(test)]
mod tests {
    use super::Ask;

    /// Every question's spelling reads back as the question (caches store it).
    #[test]
    fn spellings_round_trip() {
        for ask in [
            Ask::Accessor,
            Ask::ArrayMap,
            Ask::AcceptsFunction,
            Ask::ThisAccepted,
            Ask::ArgumentsAccepted,
            Ask::Unreported(2322),
            Ask::Any,
        ] {
            assert_eq!(Ask::parse(&ask.as_str()), Some(ask), "{ask:?}");
        }
        assert_eq!(Ask::Unreported(6133).as_str(), "unreported-6133");
        assert_eq!(Ask::parse("unreported-x"), None);
        assert_eq!(Ask::ThisAccepted.unreported_code(), Some(2683));
        assert_eq!(Ask::Unreported(2554).unreported_code(), Some(2554));
        assert_eq!(Ask::Accessor.unreported_code(), None);
    }
}
