//! How a fix writes one of Solid's control-flow components (`<Show>`, `<For>`, `<Switch>`,
//! `<Match>`): under a name that resolves to Solid's export there, with the import that makes it
//! resolve when the file has none ([`CheckCx::built_ins_for_fix`]).
//!
//! The compiler imports an unbound built-in tag itself (`builtIns`), so `<Show>` written where
//! nothing binds `Show` renders Solid's. TypeScript does not know that: the fixed file fails to
//! type-check (`TS2304: Cannot find name 'Show'`). So a fix that writes a built-in the file does
//! not import also imports it, in the same suggestion:
//!
//! - **Bound to Solid's export** at the tag (`import { Show } from "solid-js"`): written as is.
//! - **Imported under another name** (`import { Show as S } from "solid-js"`), that name visible
//!   at the tag and spelled as a component (an uppercase first letter): written under it, `<S>`.
//! - **Bound to anything else** at the tag (a local `Show`, a `Show` from another module): no fix.
//!   Neither is there one when a type of that name sits at the module's top level
//!   (`import type { Show }`, `type Show`): a value import beside it is a redeclaration.
//! - **Unbound** (and one of `builtIns`, as before): written as is, and imported from the module
//!   the file already imports Solid from (`solid-js`, else `@solidjs/web`, which re-exports
//!   these; `solid-js` when it imports neither). The name joins that module's first named import
//!   (`, Show` after its last specifier) when no comment stands inside it; otherwise a new
//!   declaration goes on its own line after the file's last import (only when nothing but
//!   whitespace and comments follow it on its line), or before the first statement when the
//!   file imports nothing (only when every comment before it is plain or about the whole file,
//!   such as `@jsxImportSource`: one like `@ts-expect-error` would apply to the import).
//!   Otherwise no fix. Quotes and the semicolon follow the file's last import.
//!
//! Two fixes adding the same name to one file write the same edit (same span, same text): a host
//! applying several fixes at once writes it once (`solid_lsp`'s "fix all").

use oxc_span::GetSpan;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::{Edit, Span};
use solid_semantic::imports::is_solid_module;
use solid_semantic::shadowing::shadowing_at;
use solid_syntax::comments::{self, Kinds, Meaning};

use crate::CheckCx;

/// The modules a built-in is imported from, the canonical one first. Solid 2.0.4's
/// `@solidjs/web` re-exports `For`, `Show`, `Switch` and `Match` from `solid-js`.
const MODULES: [&str; 2] = ["solid-js", "@solidjs/web"];

/// The names a fix writes Solid's built-ins under, and the import it adds.
#[derive(Debug)]
pub struct BuiltIns {
    /// Per name asked, the tag to write.
    pub tags: Vec<String>,
    /// The edit importing the names the file does not import.
    pub import: Option<Edit>,
}

impl BuiltIns {
    /// The suggestion's edits: `edit`, and the import's.
    pub fn edits(&self, edit: Edit) -> Vec<Edit> {
        let mut edits = vec![edit];
        edits.extend(self.import.clone());
        edits
    }
}

impl CheckCx<'_, '_> {
    /// How a fix writes each of `names` (Solid built-ins `solid-js` exports: `For`, `Show`,
    /// `Switch`, `Match`) at `scope`, or `None` when one cannot be written there (module
    /// documentation).
    pub fn built_ins_for_fix(&self, scope: ScopeId, names: &[&str]) -> Option<BuiltIns> {
        let scoping = &self.facts.scoping;
        let imports = self.imports();
        let mut tags = Vec::with_capacity(names.len());
        let mut missing = Vec::new();
        for &name in names {
            if let Some(symbol) = shadowing_at(scoping, scope, name) {
                if !imports.is_solid(symbol, name) {
                    return None;
                }
                tags.push(name.to_owned());
            } else if let Some(local) = self.aliased(scope, name) {
                tags.push(local);
            } else {
                if !self
                    .options
                    .built_ins
                    .iter()
                    .any(|built_in| built_in == name)
                    || scoping.get_root_binding(Ident::from(name)).is_some()
                {
                    return None;
                }
                tags.push(name.to_owned());
                missing.push(name);
            }
        }
        let import = if missing.is_empty() {
            None
        } else {
            Some(self.import_edit(&missing)?)
        };
        Some(BuiltIns { tags, import })
    }

    /// The local name `name` is imported under from Solid, when it is visible at `scope` and
    /// spelled as a component (the first of them, by binding).
    fn aliased(&self, scope: ScopeId, name: &str) -> Option<String> {
        let scoping = &self.facts.scoping;
        self.imports()
            .iter()
            .filter(|(symbol, import)| {
                import.imported == name
                    && is_solid_module(&import.source)
                    && scoping
                        .symbol_name(*symbol)
                        .starts_with(|c: char| c.is_ascii_uppercase())
                    && shadowing_at(scoping, scope, scoping.symbol_name(*symbol)) == Some(*symbol)
            })
            .map(|(symbol, _)| symbol)
            .min_by_key(|symbol: &SymbolId| symbol.index())
            .map(|symbol| scoping.symbol_name(symbol).to_owned())
    }

    /// Whether every comment starting in `span` is plain or about the whole file (a JSX pragma,
    /// a legal comment, `@ts-check`/`@ts-nocheck`, `@refresh skip`/`reload`): none that could
    /// apply to the statement after it (`@ts-expect-error`, `eslint-disable-next-line`, a JSDoc
    /// type, a coverage hint, ...), which a declaration written before that statement would take.
    fn file_level_comments(&self, span: Span) -> bool {
        let comments = self.comments();
        let range = comments.in_span(span);
        let source = self.source();
        comments.entries()[range.clone()]
            .iter()
            .zip(&comments.kinds()[range])
            .all(|(entry, &kinds)| {
                let text = &source[entry.span.start as usize..entry.span.end as usize];
                let body = comments::body(text, entry.line);
                let mut file = Kinds::JSX_IMPORT_SOURCE | Kinds::JSX_PRAGMA | Kinds::LEGAL;
                if entry.line && comments::ts_check_pragma(body).is_some() {
                    file |= Kinds::TS_DIRECTIVE;
                }
                if comments::refresh_file_mode(body).is_some() {
                    file |= Kinds::REFRESH;
                }
                // `/** @jsxImportSource solid-js */` is a JSDoc comment by its tag.
                if kinds.contains(Kinds::JSX_PRAGMA) {
                    file |= Kinds::JSDOC;
                }
                (file | kinds) == file
            })
    }

    /// The edit importing `names` (module documentation), or `None` where no place is safe.
    fn import_edit(&self, names: &[&str]) -> Option<Edit> {
        let declarations = self.import_declarations();
        let module = MODULES
            .into_iter()
            .find(|module| declarations.imports(module))
            .unwrap_or(MODULES[0]);
        let list = names.join(", ");
        if let Some(into) = declarations.first_named(module)
            && !into.span.is_empty()
            && self.comment_meaning(into.span) == Meaning::None
        {
            let last = declarations.named(into).last()?.span.end;
            return Some(Edit::new(Span::empty(last), format!(", {list}")));
        }
        let source = self.source();
        // A generated declaration (a TSRX lowering's) has an empty span.
        let Some(last) = declarations.iter().rfind(|d| !d.span.is_empty()) else {
            let program = &self.module.program;
            let first = program.body.iter().find(|s| !s.span().is_empty())?;
            let from = program.directives.last().map_or(0, |d| d.span.end);
            if !self.file_level_comments(Span::new(from, first.span().start)) {
                return None;
            }
            let newline = if source.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            return Some(Edit::new(
                Span::empty(first.span().start),
                format!("import {{ {list} }} from \"{module}\";{newline}"),
            ));
        };
        let quote = source
            .get(last.source_span.start as usize..)?
            .chars()
            .next()?;
        let quote = if quote == '\'' { '\'' } else { '"' };
        let semicolon = if source[..last.span.end as usize].ends_with(';') {
            ";"
        } else {
            ""
        };
        // The end of its line, past blanks and the comments on it (`// eslint-disable-line`
        // stays with the line it is about).
        let mut at = last.span.end as usize;
        loop {
            at += source[at..].len() - source[at..].trim_start_matches([' ', '\t']).len();
            match self.comments().starting_at(at as u32) {
                Some(comment)
                    if !source[comment.span.start as usize..comment.span.end as usize]
                        .contains(['\n', '\r', '\u{2028}', '\u{2029}']) =>
                {
                    at = comment.span.end as usize;
                }
                _ => break,
            }
        }
        let after = &source[at..];
        if !(after.is_empty() || after.starts_with(['\n', '\r'])) {
            return None;
        }
        let newline = if after.starts_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        Some(Edit::new(
            Span::empty(at as u32),
            format!("{newline}import {{ {list} }} from {quote}{module}{quote}{semicolon}"),
        ))
    }
}
