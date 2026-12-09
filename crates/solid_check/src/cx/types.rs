//! Whether TypeScript checks the module (D12, the coverage fact): [`CheckCx::type_scope`] and
//! [`CheckCx::file_type_scope`].

use std::cell::OnceCell;

use solid_kernel::{Diagnostic, Span};

use crate::types::{Question, TypeScope};
use oxc_ast::ast::Program;

use crate::{CheckCx, Shared, types};

#[derive(Default)]
pub(crate) struct Cells {
    type_scope: OnceCell<types::TypeScope>,
    file_scope: OnceCell<Option<types::TypeScope>>,
}

impl CheckCx<'_, '_> {
    /// Whether TypeScript checks the module (D12: [`types::TypeScope`], from its leading
    /// `// @ts-check`/`// @ts-nocheck`, its dialect, then the host's knowledge of the programs
    /// that hold it). Computed once per run.
    pub fn type_scope(&self) -> types::TypeScope {
        debug_assert!(
            self.coverage,
            "{} reads the coverage without Needs::COVERAGE",
            self.rule
        );
        self.shared.type_scope(&self.module.program, self.options)
    }

    /// What the module alone decides of [`CheckCx::type_scope`] (its pragma, its dialect:
    /// [`types::TypeScope::of_file`]): `None` for JavaScript with no pragma, whose host answer a
    /// rule asks only when it needs it (it may cost a search of the workspace's configs).
    /// Computed once per run.
    pub fn file_type_scope(&self) -> Option<types::TypeScope> {
        self.shared.file_type_scope(&self.module.program)
    }
}

impl Shared {
    /// [`CheckCx::type_scope`] of `program` (the module these facts are of), computed on first
    /// use.
    pub(crate) fn type_scope(
        &self,
        program: &Program<'_>,
        options: &solid_semantic::AnalysisOptions<'_>,
    ) -> types::TypeScope {
        *self.types.type_scope.get_or_init(|| {
            self.file_type_scope(program)
                .unwrap_or_else(|| options.host.programs())
        })
    }

    /// What `program` (the module these facts are of) alone decides of its coverage
    /// ([`types::TypeScope::of_file`]), computed on first use: the slot
    /// [`CheckCx::file_type_scope`] reads.
    pub fn file_type_scope(&self, program: &Program<'_>) -> Option<types::TypeScope> {
        *self
            .types
            .file_scope
            .get_or_init(|| types::TypeScope::of_file(program))
    }
}

/// The coverage questions, as a rule asks them (ARCHITECTURE.md D12, facts T steps 2 and 3).
/// The answers are the type layer's, computed at most once per file per run and kept in the file's one answer
/// slot (the host's), which every rule's case reads; a rule never derives them again.
impl CheckCx<'_, '_> {
    /// The question that decides an unknown [`crate::CheckCx::type_scope`] from the TypeScript
    /// programs themselves ([`types::Ask::Checked`]): `Some` when the file and the host's coverage
    /// leave it [`TypeScope::Unknown`] and the rule declared [`crate::Needs::TYPES`]; `None`
    /// when they decide it (read `type_scope`) or the rule cannot ask. Asking it costs the
    /// host's search of the workspace's configs: ask only for a finding.
    pub fn checked_question(&self) -> Option<Question> {
        (self.types && self.type_scope() == TypeScope::Unknown).then(Question::checked)
    }

    /// Reports `diagnostic` only where TypeScript does not check the file (D12: a rule reports
    /// what TypeScript would not): at once when `type_scope` is [`TypeScope::Unchecked`],
    /// never when it is checked, and when it is unknown only if the type layer answers
    /// [`types::Ask::Checked`] no (nothing without a type layer, or for a rule that does not declare
    /// [`crate::Needs::TYPES`]). Nothing in server-only code.
    pub fn report_unless_checked(&mut self, diagnostic: Diagnostic) {
        match self.type_scope() {
            TypeScope::Unchecked => self.push_reported(diagnostic),
            TypeScope::Checked => {}
            TypeScope::Unknown => {
                if let Some(question) = self.checked_question() {
                    self.ask(vec![question], None, Some(diagnostic), None);
                }
            }
        }
    }

    /// The **non-gate** form of [`types::Ask::Rejected`]: reports `diagnostic` unless TypeScript is
    /// known to report one of `codes` starting in `span`. With no type layer or an unknown
    /// answer it is reported (the rule's fast-facts result). For a value form the rule has
    /// proven TypeScript accepts (FACTS2 T2's short list: boolean literals, `!` over numeric
    /// or boolean literals, `&&`/`||` over boolean literals, `as const`), where the question
    /// only guards against what the rule could not see. For a rule declaring
    /// [`crate::Needs::TYPES`]; `codes` must make a [`types::Codes`] set (else reported as is).
    /// Nothing in server-only code.
    pub fn report_unless_rejected(&mut self, codes: &[u32], span: Span, diagnostic: Diagnostic) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        self.report_unless_rejected_anywhere(codes, span, diagnostic);
    }

    /// [`crate::CheckCx::report_unless_rejected`], in server-only code too
    /// (`no-invalid-server-capture`).
    pub(crate) fn report_unless_rejected_anywhere(
        &mut self,
        codes: &[u32],
        span: Span,
        diagnostic: Diagnostic,
    ) {
        match Question::rejected(codes, span) {
            Some(question) if self.types => self.ask_in_server_code(
                vec![question],
                None,
                Some(diagnostic.clone()),
                Some(diagnostic),
            ),
            _ => self.push(crate::Case::Reported(diagnostic)),
        }
    }

    /// The **gate** form of [`types::Ask::Rejected`]: reports `diagnostic` only where TypeScript is
    /// known not to report one of `codes` starting in `span`. In a file TypeScript does not
    /// check ([`TypeScope::Unchecked`]) at once, unasked; elsewhere only when the type layer
    /// answers no, so with no type layer, or an unknown answer, nothing (never a report where
    /// `tsc` may report the same span). For a value form the rule has not proven accepted.
    /// Nothing for a rule that does not declare [`crate::Needs::TYPES`], or when `codes`
    /// makes no [`types::Codes`] set. Nothing in server-only code.
    pub fn report_where_accepted(&mut self, codes: &[u32], span: Span, diagnostic: Diagnostic) {
        if self.type_scope() == TypeScope::Unchecked {
            self.push_reported(diagnostic);
            return;
        }
        if let Some(question) = Question::rejected(codes, span)
            && self.types
        {
            self.ask(vec![question], None, Some(diagnostic), None);
        }
    }

    /// The **gate** form of [`types::Ask::Reported`] (research T2): reports `diagnostic` only
    /// where TypeScript is known to report nothing starting in `span`, whatever the code, so a
    /// rule never repeats a TypeScript error without keeping its own list of codes. In a file
    /// TypeScript does not check ([`TypeScope::Unchecked`]) at once, unasked; elsewhere only
    /// when the type layer answers no, so with no type layer, or an unknown answer, nothing.
    /// Silence tier: an unrelated error in the span hides a true report (the spans are tokens or
    /// single attributes). For a rule declaring [`crate::Needs::TYPES`] (nothing otherwise) and
    /// [`crate::Needs::COVERAGE`]. Nothing in server-only code.
    pub fn report_where_unreported(&mut self, span: Span, diagnostic: Diagnostic) {
        if self.type_scope() == TypeScope::Unchecked {
            self.push_reported(diagnostic);
            return;
        }
        if self.types {
            self.ask(
                vec![Question::new(types::Ask::Reported, span)],
                None,
                Some(diagnostic),
                None,
            );
        }
    }

    /// [`CheckCx::report_where_accepted`] for a diagnostic whose node runs when the node at
    /// `at` does ([`CheckCx::report_ran_at`]): the executes filter asks there.
    pub(crate) fn report_where_accepted_at(
        &mut self,
        codes: &[u32],
        span: Span,
        at: Span,
        diagnostic: Diagnostic,
    ) {
        if self.server_code().holds(diagnostic.span) {
            return;
        }
        if self.type_scope() == TypeScope::Unchecked {
            self.push(crate::Case::ReportedAt(diagnostic, at));
            return;
        }
        if let Some(question) = Question::rejected(codes, span)
            && self.types
        {
            self.push(crate::Case::Asked {
                questions: vec![question],
                at: Some(at),
                yes: Vec::new(),
                no: vec![diagnostic],
                unknown: Vec::new(),
            });
        }
    }

    // no-browser-globals-in-server-function: begin
    /// [`CheckCx::report_where_accepted`], in server-only code too: for what is wrong with the
    /// server code itself (`no-browser-globals-in-server-function`).
    pub(crate) fn report_where_accepted_anywhere(
        &mut self,
        codes: &[u32],
        span: Span,
        diagnostic: Diagnostic,
    ) {
        if self.type_scope() == TypeScope::Unchecked {
            self.push(crate::Case::Reported(diagnostic));
            return;
        }
        if let Some(question) = Question::rejected(codes, span)
            && self.types
        {
            self.ask_in_server_code(vec![question], None, Some(diagnostic), None);
        }
    }
    // no-browser-globals-in-server-function: end

    /// Adds `diagnostic` as reported, unless it lies in server-only code.
    fn push_reported(&mut self, diagnostic: Diagnostic) {
        if !self.server_code().holds(diagnostic.span) {
            self.push(crate::Case::Reported(diagnostic));
        }
    }
}
