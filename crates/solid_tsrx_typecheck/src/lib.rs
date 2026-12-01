//! TSRX's typecheck projection: the back end that turns a frontend's projected TSX into the
//! virtual TSX type-checking tools read, with its maps back to the authored TSRX.
//!
//! A frontend projects authored TSRX to TSX text and records, in a [`ProjectionMap`], every
//! authored range it copied (verbatim runs) and the authored construct each piece of generated
//! text stands for (atoms). The projection is already the virtual TSX: the Solid helpers it
//! generates are written under fresh `__tsrx_*` aliases and imported in a header it splices in.
//!
//! - [`project_tsrx_for_mapper`] returns that text and its span map as they are, for a content
//!   mapper (tsrs reads the text; the map reports diagnostics at authored positions).
//! - [`project_tsrx_for_typecheck`] (and [`typecheck_tsx`]) also parse it and print it once,
//!   returning the printed code, a source map composed back to the authored TSRX, the exact
//!   equal-text mappings and the embedded regions, for hosts that want a source map (Volar).
//!
//! It does not run Solid's DOM, SSR or universal transforms. [`utf16::to_utf16`] converts the
//! offsets for a host whose strings are UTF-16.

mod helpers;
mod project;
mod source_map;
pub mod utf16;

use std::path::PathBuf;

use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_span::Span;
use solid_kernel::{Diagnostic, Document};

use solid_tsrx::{FrontendError, semantic::EmbeddedKind};
pub use source_map::{ProjectionMap, SpanKind, SpanSegment};

/// Options for the unstable host-independent typecheck projection.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TsrxTypecheckProjectionOptions {
    pub filename: Option<String>,
}

/// Language of an authored embedded region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TsrxEmbeddedRegionKind {
    Css,
    Script,
}

/// Authored embedded-language region.
///
/// Rust offsets are UTF-8 byte offsets. Host adapters must convert them to
/// their string-coordinate domain (the Node adapter exposes UTF-16 units).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TsrxEmbeddedRegion {
    pub kind: TsrxEmbeddedRegionKind,
    pub start: u32,
    pub end: u32,
    pub content: String,
}

/// Exact equal-text range between authored TSRX and generated virtual TSX.
///
/// Rust offsets and lengths are UTF-8 bytes. Host adapters must convert both
/// coordinate spaces to their native string-offset domain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TsrxTypecheckMapping {
    pub source_start: u32,
    pub generated_start: u32,
    pub length: u32,
}

/// Owned projected virtual TSX and its authored sidecars.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TsrxTypecheckProjection {
    pub code: String,
    pub source_map: String,
    pub mappings: Vec<TsrxTypecheckMapping>,
    pub css: String,
    pub css_hash: Option<String>,
    pub embedded_regions: Vec<TsrxEmbeddedRegion>,
    /// The compile's error when the module is one the compile rejects: the projection is then
    /// that of the engine's editor recovery, served so that an editor keeps the module's types
    /// while it is being edited. `None` for a module the compile accepts.
    pub error: Option<FrontendError>,
}

/// An authored embedded region as the frontend found it: its language and its byte range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EmbeddedSpan {
    pub kind: TsrxEmbeddedRegionKind,
    pub start: u32,
    pub end: u32,
}

/// The virtual TSX of one authored TSRX module as projected, without a reprint: what a content
/// mapper serves.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TsrxMapperProjection {
    /// The virtual TSX (helper imports included).
    pub code: String,
    /// Verbatim runs and atoms, ordered and disjoint in `code`. Offsets are UTF-8 bytes.
    pub segments: Vec<SpanSegment>,
    /// The authored identifiers whose renames `solid-lsp` answers, so a checker must not offer
    /// one there: the bindings a shorthand attribute reads (`solid_frontend::rename`; TypeScript
    /// would rename `{title}` to `{label}`, renaming the attribute too). Sorted; empty without a
    /// shorthand attribute, and for the editor recovery.
    pub renamed_elsewhere: Vec<(u32, u32)>,
    /// The compile's error when the compile rejects the module, whose editor recovery `code`
    /// then is ([`TsrxTypecheckProjection::error`]).
    pub error: Option<FrontendError>,
}

/// What a frontend projected from one authored TSRX module.
pub struct ProjectedTsx<'p> {
    /// The projected TSX.
    pub text: &'p str,
    /// The authored ranges copied into `text`.
    pub map: &'p ProjectionMap,
    /// The scoped stylesheets, joined.
    pub css: String,
    /// The scope hashes, joined with spaces, or `None` without a style.
    pub css_hash: Option<String>,
    /// The embedded CSS and raw-text script bodies, in authored order.
    pub embedded: &'p [EmbeddedSpan],
}

/// Projects authored TSRX into valid TSX for typechecking tools: the compile's frontend up to its
/// verdict (the engine's strict parse, the semantic IR, the style plan and the lowering of
/// `solid_tsrx`), the projection to TSX ([`project`]), then [`typecheck_tsx`].
///
/// A module the compile's frontend rejects is projected from the engine's editor recovery
/// instead, with the compile's error, `(line:column)` included, in
/// [`TsrxTypecheckProjection::error`]; it is rejected with that error when the recovery fails
/// too (or does not project to valid TSX).
pub fn project_tsrx_for_typecheck(
    source: &str,
    options: &TsrxTypecheckProjectionOptions,
) -> Result<TsrxTypecheckProjection, FrontendError> {
    let filename = options.filename.as_deref().unwrap_or("input.tsrx");
    match project_source(source, filename, false) {
        Ok((projection, _)) => print_projection(source, filename, projection),
        Err(error) => project_recovered(source, filename)
            .and_then(|(projection, _)| print_projection(source, filename, projection).ok())
            .map(|projection| TsrxTypecheckProjection {
                error: Some(error.clone()),
                ..projection
            })
            .ok_or(error),
    }
}

/// [`typecheck_tsx`] on a projection.
fn print_projection(
    source: &str,
    filename: &str,
    projection: project::Projection,
) -> Result<TsrxTypecheckProjection, FrontendError> {
    let project::Projection {
        text,
        css,
        css_hash,
        embedded_regions,
        source_map,
    } = projection;
    let embedded = embedded_regions
        .iter()
        .map(|region| EmbeddedSpan {
            kind: match region.kind {
                EmbeddedKind::Css => TsrxEmbeddedRegionKind::Css,
                EmbeddedKind::Script => TsrxEmbeddedRegionKind::Script,
            },
            start: region.span.start,
            end: region.span.end,
        })
        .collect::<Vec<_>>();
    let projected = ProjectedTsx {
        text: &text,
        map: &source_map,
        css,
        css_hash,
        embedded: &embedded,
    };
    typecheck_tsx(source, filename, projected).map_err(|diagnostic| match diagnostic.code {
        "solid/parse" => FrontendError::new(diagnostic.message),
        _ => FrontendError::transform(diagnostic.message),
    })
}

/// Projects authored TSRX to the virtual TSX a content mapper serves, with its span map
/// (verbatim runs and atoms): the same text [`project_tsrx_for_typecheck`] parses and prints,
/// without the parse and the print. A module the compile accepts projects to valid TSX
/// (`solid_tsrx_mapper`'s repository and mutation tests check it), with no error.
///
/// A module the compile's frontend rejects is projected from the engine's editor recovery, with
/// the compile's error in [`TsrxMapperProjection::error`]; it is rejected with that error when
/// the recovery fails. When the engine had to recover from a syntax error, the projection must
/// also parse as TSX (checked here, so on rejected modules only), since its generated code
/// stands around nodes the engine made up. When the engine parsed the module completely (a later
/// stage of the compile rejects it), the projection is served as it is: it can hold an authored
/// TypeScript syntax error the compile's scaffold parse rejects (a type union missing its `|`),
/// which the checker then reports itself, as in a `.tsx` file, next to the compile's error.
/// [`project_tsrx_for_typecheck`] has to print its projection, so it serves the recovery only
/// when it parses, and rejects such a module.
pub fn project_tsrx_for_mapper(
    source: &str,
    options: &TsrxTypecheckProjectionOptions,
) -> Result<TsrxMapperProjection, FrontendError> {
    let filename = options.filename.as_deref().unwrap_or("input.tsrx");
    let (projection, renamed_elsewhere, error) = match project_source(source, filename, true) {
        Ok((projection, renamed_elsewhere)) => (projection, renamed_elsewhere, None),
        Err(error) => match project_recovered(source, filename).filter(|(projection, recovered)| {
            !recovered || {
                let allocator = Allocator::default();
                let document = Document::new(&projection.text, filename);
                solid_syntax::parse_as(&allocator, &document, oxc_span::SourceType::tsx()).is_ok()
            }
        }) {
            Some((projection, _)) => (projection, Vec::new(), Some(error)),
            None => return Err(error),
        },
    };
    Ok(TsrxMapperProjection {
        segments: projection.source_map.span_segments(),
        code: projection.text,
        renamed_elsewhere,
        error,
    })
}

/// The compiler's frontend up to its verdict (`solid_tsrx::lower::check`: the engine, the
/// semantic IR, the style plan and the lowering), then the projection to TSX. A module the
/// compile rejects is rejected here with the compile's error, so the two accept the same
/// modules.
///
/// With `renames`, and when the module has a shorthand attribute, the verdict keeps the tree it
/// lowers (no second lowering) to find the bindings whose renames `solid-lsp` answers
/// ([`TsrxMapperProjection::renamed_elsewhere`]).
fn project_source(
    source: &str,
    filename: &str,
    renames: bool,
) -> Result<(project::Projection, Vec<(u32, u32)>), FrontendError> {
    let tape = solid_tsrx::parse_tape(source, filename)?;
    let semantic = solid_tsrx::lower_semantic(source, &tape)?;
    let shorthand = renames
        && semantic.template_sites.iter().any(|site| {
            matches!(
                site,
                solid_tsrx::semantic::TemplateSite::ShorthandAttribute { .. }
            )
        });
    let (styles, renamed_elsewhere) = if shorthand {
        let allocator = Allocator::default();
        let (styles, lowered, origin) =
            solid_tsrx::check_with_origin(&allocator, source, Some(filename), &semantic)?;
        let front = solid_frontend::FrontEnd {
            language: solid_frontend::Language::Tsrx,
            module: lowered.module,
            origin,
            css: lowered.css,
        };
        let mut spans: Vec<(u32, u32)> = solid_frontend::rename::renamable(&front)
            .iter()
            .flat_map(|binding| binding.occurrences().iter())
            .map(|occurrence| (occurrence.span.start, occurrence.span.end))
            .collect();
        spans.sort_unstable();
        (styles, spans)
    } else {
        (
            solid_tsrx::lower::check(source, Some(filename), &semantic)?,
            Vec::new(),
        )
    };
    let projection =
        project::project_with_styles(source, &semantic, styles, true, false).map_err(|error| {
            let (line, column) = solid_tsrx::line_column(source, error.start);
            FrontendError::new(format!("{} ({line}:{column})", error.message))
        })?;
    Ok((projection, renamed_elsewhere))
}

/// The projection of the engine's editor recovery of a module the compile rejects (a code block
/// without rendered output allowed, a block whose setup statements end without any rendering
/// `null`), and whether the engine had to recover from a syntax error; `None` when the engine,
/// the IR, the style plan or the projection fail even so. Runs only after [`project_source`]
/// failed, so a module the compile accepts never pays for it.
fn project_recovered(source: &str, filename: &str) -> Option<(project::Projection, bool)> {
    let (tape, recovered) = solid_tsrx::parse_recovering_tape(source, filename).ok()?;
    let semantic = solid_tsrx::lower_recovered_semantic(source, &tape).ok()?;
    let styles = solid_tsrx::style_projection::plan(source, filename, &semantic).ok()?;
    let projection = project::project_with_styles(source, &semantic, styles, true, true).ok()?;
    Some((projection, recovered))
}

/// Parses a projection of `source` (named `filename` in the source map) and prints it once.
///
/// Errors carry the code `solid/parse` when the projected TSX or an embedded region is invalid,
/// and `solid/typecheck` when printing produced no source map.
pub fn typecheck_tsx(
    source: &str,
    filename: &str,
    projected: ProjectedTsx<'_>,
) -> Result<TsrxTypecheckProjection, Diagnostic> {
    let allocator = Allocator::default();
    let document = Document::new(projected.text, filename);
    let program =
        solid_syntax::parse_as(&allocator, &document, oxc_span::SourceType::tsx())?.program;
    let build = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path: Some(PathBuf::from(filename)),
            ..CodegenOptions::default()
        })
        .build(&program);
    let intermediate = build.map.as_ref().ok_or_else(|| {
        Diagnostic::error(
            "solid/typecheck",
            Span::default(),
            "TSRX typecheck projection did not produce a source map",
        )
    })?;
    let mappings = source_map::exact_mappings(
        intermediate,
        projected.map,
        projected.text,
        source,
        &build.code,
    )
    .into_iter()
    .map(|mapping| TsrxTypecheckMapping {
        source_start: mapping.authored_start,
        generated_start: mapping.generated_start,
        length: mapping.length,
    })
    .collect();
    let source_map = source_map::compose(
        intermediate,
        projected.map,
        projected.text,
        source,
        filename,
    );

    Ok(TsrxTypecheckProjection {
        code: build.code,
        source_map,
        mappings,
        css: projected.css,
        css_hash: projected.css_hash,
        embedded_regions: collect_embedded_regions(source, projected.embedded)?,
        error: None,
    })
}

fn collect_embedded_regions(
    source: &str,
    regions: &[EmbeddedSpan],
) -> Result<Vec<TsrxEmbeddedRegion>, Diagnostic> {
    regions
        .iter()
        .map(|region| {
            let content = source
                .get(region.start as usize..region.end as usize)
                .ok_or_else(|| {
                    Diagnostic::error(
                        "solid/parse",
                        Span::default(),
                        "TSRX parser returned an invalid embedded region span",
                    )
                })?
                .to_owned();
            Ok(TsrxEmbeddedRegion {
                kind: region.kind,
                start: region.start,
                end: region.end,
                content,
            })
        })
        .collect()
}
