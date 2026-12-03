//! The TSRX frontend's entry for the pipeline: a TSRX source in, a `solid_syntax::Module` out.
//!
//! The engine validates the module and its tape becomes the semantic IR; the parser's legal-TSX
//! scaffold, parsed once with oxc, becomes the module's tree, with each control-flow construct
//! lowered to the Solid JSX legacy builds (`Show`, `For`, `Switch`/`Match`, `Errored`/`Loading`,
//! code-block IIFEs). Authored nodes keep their authored spans; generated ones get the spans
//! legacy gives them with source maps on, empty ones cleared to `(0, 0)`.
//!
//! The whole lowering, template sites and scoped styles included, is legacy's ([`crate::lower`]).
//! The tree is the same with or without a source map.

use oxc_allocator::Allocator;
use oxc_span::Span;
use solid_kernel::Diagnostic;
use solid_syntax::{Module, origin::Origin};

use crate::{FrontendError, FrontendErrorKind, spans::clear_generated_spans};

/// What the frontend makes of a TSRX module it accepts: the tree, and the stylesheets its
/// `<style>` elements extract (joined), with their scope classes (joined with spaces; `None`
/// without a `<style>`).
pub struct Lowered<'a> {
    pub module: Module<'a>,
    pub css: String,
    pub css_hash: Option<String>,
}

fn error(error: FrontendError) -> Diagnostic {
    let code = match error.kind {
        FrontendErrorKind::Parse => "solid/parse",
        FrontendErrorKind::Transform => "solid/transform",
    };
    Diagnostic::error(code, Span::default(), error.message)
}

/// Lowers a TSRX module to the tree legacy compiles with source maps on (in every mode), and its scoped styles:
/// the engine runs once, the scaffold is parsed once. `module_name` is the module the compile
/// imports Solid's built-ins from (its `moduleName`): a generated built-in the module's own
/// bindings would capture is imported from it under an alias ([`crate::built_ins`]).
pub fn lower_module<'a>(
    allocator: &'a Allocator,
    source: &str,
    filename: Option<&str>,
    module_name: &str,
) -> Result<Lowered<'a>, Diagnostic> {
    let lowered =
        crate::lower::frontend(allocator, source, filename, module_name).map_err(error)?;
    let mut program = lowered.program;
    clear_generated_spans(&mut program);
    Ok(Lowered {
        module: Module::from_tsrx_program(program),
        css: lowered.css,
        css_hash: lowered.css_hash,
    })
}

/// [`lower_module`] for the tools: the same tree, with the origin table telling the nodes the
/// lowering generated ([`solid_syntax::origin`]), and the module's token table built by the
/// TSRX lexer when asked ([`Module::tokens`], [`crate::tokens::lex`]). The compile never calls
/// this: recording costs one walk of the scaffold and one of the tree.
pub fn lower_module_with_origin<'a>(
    allocator: &'a Allocator,
    source: &str,
    filename: Option<&str>,
    module_name: &str,
) -> Result<(Lowered<'a>, Origin), Diagnostic> {
    let lowered = crate::lower::frontend_recording(allocator, source, filename, module_name, true)
        .map_err(error)?;
    Ok(with_origin(lowered))
}

/// The compile's verdict on a module whose tape and IR are built ([`crate::lower::check`]),
/// keeping the tree it lowers: the style plan, and what [`lower_module_with_origin`] returns
/// for the module (the same tree, with `DEFAULT_MODULE_NAME`). For a caller that needs both
/// (the typecheck projection, when the module has a shorthand attribute) without lowering twice.
pub fn check_with_origin<'a, 't>(
    allocator: &'a Allocator,
    source: &str,
    filename: Option<&str>,
    semantic: &crate::semantic::SolidTsrxModule<'t>,
) -> Result<
    (
        crate::style_projection::StyleProjection<'t>,
        Lowered<'a>,
        Origin,
    ),
    FrontendError,
> {
    let (styles, lowered) = crate::lower::check_keeping(allocator, source, filename, semantic)?;
    let (lowered, origin) = with_origin(lowered);
    Ok((styles, lowered, origin))
}

/// A recorded lowering's module (generated spans cleared, the TSRX lexer set) and origin table.
fn with_origin(lowered: crate::lower::DirectLowered<'_>) -> (Lowered<'_>, Origin) {
    let mut program = lowered.program;
    clear_generated_spans(&mut program);
    let origin = lowered
        .authored
        .map_or_else(Origin::default, |authored| authored.origin(&program));
    (
        Lowered {
            module: Module::from_tsrx_program(program).with_lexer(crate::tokens::lex_table),
            css: lowered.css,
            css_hash: lowered.css_hash,
        },
        origin,
    )
}

#[cfg(test)]
mod tests {
    use oxc_ast::ast::{IdentifierReference, JSXElement};
    use oxc_ast_visit::{Visit, walk};

    use super::*;

    fn lowered<'a>(allocator: &'a Allocator, source: &'a str) -> Lowered<'a> {
        lower_module(
            allocator,
            source,
            Some("view.tsrx"),
            crate::DEFAULT_MODULE_NAME,
        )
        .expect("valid TSRX")
    }

    #[test]
    fn generated_nodes_are_unspanned_and_authored_leaves_keep_their_spans() {
        let source = "export const View = ({ ready }) => @if (ready) { <p>yes</p> };";
        let allocator = Allocator::default();
        let Lowered {
            module,
            css,
            css_hash,
        } = lowered(&allocator, source);
        assert_eq!((css.as_str(), css_hash), ("", None));
        assert!(module.is_tsrx());
        assert_eq!(module.program.source_text, source);
        struct Find(Vec<(String, Span)>);
        impl<'a> Visit<'a> for Find {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }

            fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
                let name = element.opening_element.name.to_string();
                self.0.push((name, element.span));
                walk::walk_jsx_element(self, element);
            }
            fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
                self.0.push((identifier.name.to_string(), identifier.span));
            }
        }
        let mut find = Find(Vec::new());
        find.visit_program(&module.program);
        let at = |text: &str, skip: usize| {
            let start = (source.find(text).unwrap() + skip) as u32;
            Span::new(start, start + (text.len() - skip) as u32)
        };
        assert!(find.0.contains(&("Show".into(), Span::default())));
        assert!(find.0.contains(&("ready".into(), at("@if (ready", 5))));
        assert!(find.0.contains(&("p".into(), at("<p>yes</p>", 0))));
    }

    #[test]
    fn scoped_styles_come_with_the_tree() {
        let source = "export function V() @{ <div><p class=\"a\">x</p><style>.a { color: red; }</style></div> }";
        let allocator = Allocator::default();
        let Lowered { css, css_hash, .. } = lowered(&allocator, source);
        let hash = css_hash.expect("a scope class");
        assert!(hash.starts_with("tsrx-"), "{hash}");
        assert!(css.contains(&format!(".a.{hash}")), "{css}");
    }
}
