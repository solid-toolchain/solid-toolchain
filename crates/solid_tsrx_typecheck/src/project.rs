//! TSRX → Solid JSX desugaring, as authored-text projection.
//!
//! Mirrors `@solidjs/babel-plugin`'s `src/tsrx/desugar.ts` (the frozen
//! contract) construct-for-construct, but in the text domain: typed nodes from
//! [`solid_tsrx::semantic`] identify Solid semantics and each construct extent is
//! replaced with the desugared Solid-JSX source form. Authored bytes outside
//! constructs are copied verbatim. The projected text reparses with the
//! crate's own oxc and produces the same AST the Babel frontend hands its
//! pipeline — generated parentheses are trivia (`preserve_parens: false`)
//! and generated JSX carries no stray whitespace children.
//!
//! Emission is strictly append-only (no detached buffers), so anchor offsets
//! are final as they are recorded. Where output order differs from authored
//! order (a `@switch` `@default` case becomes the leading `fallback`
//! attribute), blocks are validated in the Babel frontend's order first and
//! re-analyzed cheaply during emission.

use crate::ProjectionMap;
use crate::helpers::{Helper, Helpers};
use solid_tsrx::style_projection::{
    RefSetup, StyleAction, StyleProjection, class_attribute, decode_json_string, is_callback_ref,
    is_class_attribute, is_direct_ref_target, push_class_map, push_js_string,
};
use solid_tsrx::{
    semantic::{
        self, CodeBlock, ControlFlow, ForLoop, IfChain, RenderShape as Shape,
        Switch as SemanticSwitch, SwitchArm, TemplateSite, Try as SemanticTry,
    },
    tape::Node,
};

/// Result of projecting one TSRX module to plain TSX.
pub struct Projection {
    pub text: String,
    /// Concatenated extracted stylesheets in owner-visitor order.
    pub css: String,
    /// Space-separated scope hashes, or `None` when no styles were present.
    pub css_hash: Option<String>,
    /// Parser-authored embedded CSS and raw-text script bodies.
    pub(crate) embedded_regions: Vec<semantic::EmbeddedRegion>,
    /// The authored ranges copied into `text` and the atoms of the generated text.
    pub(crate) source_map: ProjectionMap,
}

pub use solid_tsrx::style_projection::ProjectError;

type Result<T> = std::result::Result<T, ProjectError>;

/// Where a node sits, which decides its rendered form.
#[derive(Clone, Copy, PartialEq)]
enum Position {
    /// The `@{}` body of a function: statements plus `return render;`.
    FunctionBody,
    /// Expression slot (arrow body, attribute container, argument, …).
    Expression,
    /// JSX child slot: non-JSX results need `{…}` wrapping.
    JsxChild,
}

const FUNCTION_TYPES: [&str; 3] = [
    "FunctionDeclaration",
    "FunctionExpression",
    "ArrowFunctionExpression",
];

fn is_function(ty: &str) -> bool {
    FUNCTION_TYPES.contains(&ty)
}

pub fn project_with_styles(
    source: &str,
    semantic: &semantic::SolidTsrxModule<'_>,
    styles: StyleProjection<'_>,
    source_maps: bool,
    recover: bool,
) -> Result<Projection> {
    let root = semantic.root;
    let css = styles.css.clone();
    let css_hash = styles.css_hash.clone();
    let embedded_regions = semantic.embedded_regions.clone();
    let mut renderer = Renderer {
        source,
        out: String::with_capacity(source.len() + source.len() / 4 + 128),
        semantic,
        styles,
        source_map: ProjectionMap::new(source_maps),
        helpers: Helpers::new(source),
        recover,
    };

    renderer.emit_verbatim_with_specials(root, 0, source.len() as u32, Position::Expression)?;
    let at = crate::helpers::import_offset(source, root);
    renderer
        .helpers
        .insert_imports(&mut renderer.out, &mut renderer.source_map, at);

    Ok(Projection {
        text: renderer.out,
        css,
        css_hash,
        embedded_regions,
        source_map: renderer.source_map,
    })
}

// ---------------------------------------------------------------------------
// Special-node collection (for verbatim regions)
// ---------------------------------------------------------------------------

struct Special<'t> {
    node: Node<'t>,
    /// Replacement span in authored bytes.
    span: (u32, u32),
    position: Position,
}

fn has_synthetic_closing_element(node: Node<'_>) -> bool {
    node.node_field("closingElement")
        .and_then(Node::span)
        .is_some_and(|(start, end)| start == end)
}

fn is_synthetic_undefined(node: Node<'_>) -> bool {
    node.ty() == "Identifier"
        && node.str_field("name") == Some("undefined")
        && node.span().is_some_and(|(start, end)| start == end)
}

/// Find the outermost nodes within `node`'s subtree that need re-rendering,
/// in document order. Does not descend into found specials: their renderers
/// re-collect within themselves. `position` classifies `node` itself when it
/// is special.
fn collect_specials<'t>(
    node: Node<'t>,
    position: Position,
    styles: &StyleProjection<'t>,
    semantic: &semantic::SolidTsrxModule<'t>,
    out: &mut Vec<Special<'t>>,
) {
    let ty = node.ty();
    let start = node.span().map_or(u32::MAX, |span| span.0);

    let special_span = if let Some(control) = semantic.control_for(node) {
        let extent = control.origin().extent;
        Some((extent.start, extent.end))
    } else if semantic.template_site_for(node).is_some()
        || (ty == "JSXElement"
            && (styles.element_hashes.contains_key(&start)
                || styles.owner_setups.contains_key(&start)
                || has_synthetic_closing_element(node)))
        || (ty == "JSXFragment" && styles.owner_setups.contains_key(&start))
        || is_synthetic_undefined(node)
    {
        node.span()
    } else {
        None
    };

    if let Some(span) = special_span {
        out.push(Special {
            node,
            span,
            position,
        });
        return;
    }

    collect_children(node, styles, semantic, out);
}

fn collect_children<'t>(
    node: Node<'t>,
    styles: &StyleProjection<'t>,
    semantic: &semantic::SolidTsrxModule<'t>,
    out: &mut Vec<Special<'t>>,
) {
    let ty = node.ty();
    for (key, value) in node.fields() {
        if matches!(key, "type" | "start" | "end" | "metadata" | "loc" | "range") {
            continue;
        }
        let child_position = match (ty, key) {
            (parent, "body") if is_function(parent) => Position::FunctionBody,
            ("JSXElement" | "JSXFragment", "children") => Position::JsxChild,
            _ => Position::Expression,
        };
        match value.kind() {
            tsrx_tape_schema::ValueKind::Object => {
                if let Some(child) = Node::from_value(node.tape(), value) {
                    collect_specials(child, child_position, styles, semantic, out);
                }
            }
            tsrx_tape_schema::ValueKind::List => {
                if let Some(list) = value.as_list() {
                    let mut next = node.tape().list_first_value(list);
                    while let Some(entry) = next.filter(|entry| !entry.is_none()) {
                        if let Some(item) = node.tape().list_value(entry)
                            && let Some(child) = Node::from_value(node.tape(), item)
                        {
                            collect_specials(child, child_position, styles, semantic, out);
                        }
                        next = node.tape().list_value_next(entry);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

struct Renderer<'s, 'm, 't> {
    source: &'s str,
    out: String,
    semantic: &'m semantic::SolidTsrxModule<'t>,
    styles: StyleProjection<'t>,
    source_map: ProjectionMap,
    helpers: Helpers,
    /// Projecting the editor recovery of a module the compile rejects: a block whose setup
    /// statements end without rendered output (or a `@for`/`@try`/`@catch` body without any)
    /// renders `null` instead of failing.
    recover: bool,
}

/// An authored byte range `[start, end)`.
type Target = (u32, u32);

impl<'s, 'm, 't> Renderer<'s, 'm, 't> {
    /// Generated text standing for the authored `target`.
    fn push_atom(&mut self, text: &str, target: Target) {
        let start = self.out.len() as u32;
        self.out.push_str(text);
        self.source_map
            .record_atom(start, self.out.len() as u32, target, false);
    }

    /// Records everything written since `start` as an atom for `target`.
    fn atom_since(&mut self, start: usize, target: Target) {
        self.source_map
            .record_atom(start as u32, self.out.len() as u32, target, false);
    }

    /// `prefix` and the helper's alias (`<__tsrx_For0`): a construct head standing for the
    /// authored keyword. The alias alone is the head atom (hover, definition): an editor maps a
    /// position inside the keyword to the atom's virtual start, which must be the identifier,
    /// not the `<`. The prefix is a plain atom for the same keyword.
    fn push_head(&mut self, prefix: &str, helper: Helper, keyword: Target) {
        self.push_atom(prefix, keyword);
        let start = self.out.len() as u32;
        self.out.push_str(self.helpers.use_(helper, keyword));
        self.source_map
            .record_atom(start, self.out.len() as u32, keyword, true);
    }

    /// A closing tag (`</__tsrx_For0>`) standing for `target`.
    fn push_closing(&mut self, helper: Helper, target: Target) {
        let start = self.out.len();
        self.out.push_str("</");
        self.out.push_str(self.helpers.use_(helper, target));
        self.out.push('>');
        self.atom_since(start, target);
    }

    /// The `@keyword` starting at `start` (`@for`, `@if`, `@switch`, `@case`, `@try`, …).
    fn keyword_at(&self, start: u32) -> Target {
        let bytes = self.source.as_bytes();
        let mut end = start as usize;
        if bytes.get(end) == Some(&b'@') {
            end += 1;
        }
        while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
            end += 1;
        }
        (
            start,
            (end as u32).max(start + 1).min(self.source.len() as u32),
        )
    }

    /// The last `@keyword` between `low` and `high` (`@else`, `@else if`, `@empty`,
    /// `@pending`), or `fallback`.
    fn keyword_between(&self, low: u32, high: u32, fallback: Target) -> Target {
        let Some(text) = self.source.get(low as usize..high as usize) else {
            return fallback;
        };
        let Some(at) = text.rfind('@') else {
            return fallback;
        };
        let (start, end) = self.keyword_at(low + at as u32);
        let rest = &self.source[end as usize..high as usize];
        let trimmed = rest.trim_start();
        if trimmed.starts_with("if")
            && !trimmed[2..]
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$')
        {
            return (start, end + (rest.len() - trimmed.len()) as u32 + 2);
        }
        (start, end)
    }

    /// The opening `{` of a block spanning `span`, or the whole span.
    fn open_brace(&self, (start, end): Target) -> Target {
        if self.source.as_bytes().get(start as usize) == Some(&b'{') {
            (start, start + 1)
        } else {
            (start, end)
        }
    }

    /// The closing `}` of a block spanning `span`, or the whole span.
    fn close_brace(&self, (start, end): Target) -> Target {
        if end > start && self.source.as_bytes().get(end as usize - 1) == Some(&b'}') {
            (end - 1, end)
        } else {
            (start, end)
        }
    }

    fn push_verbatim(&mut self, start: u32, end: u32) {
        if end <= start {
            return;
        }
        self.source_map
            .record_verbatim(self.out.len() as u32, start, end);
        self.out
            .push_str(&self.source[start as usize..end as usize]);
    }

    fn push(&mut self, text: &str) {
        self.out.push_str(text);
    }

    /// Emit `[start, end)` of authored source, re-rendering the specials
    /// found within `scope`'s subtree.
    fn emit_verbatim_with_specials(
        &mut self,
        scope: Node<'_>,
        start: u32,
        end: u32,
        position: Position,
    ) -> Result<()> {
        let mut specials = Vec::new();
        collect_specials(scope, position, &self.styles, self.semantic, &mut specials);
        self.emit_region(start, end, &mut specials)
    }

    /// Emit an authored region, splicing in the specials whose replacement
    /// span lies within `[start, end)`.
    fn emit_region(&mut self, start: u32, end: u32, specials: &mut Vec<Special<'_>>) -> Result<()> {
        // Tape field order is not source order (e.g. `children` can precede
        // `openingElement`): splice in document order.
        specials.sort_by_key(|special| special.span.0);
        let mut cursor = start;
        for special in specials.iter() {
            let (s_start, s_end) = special.span;
            if s_start < cursor || s_end > end {
                continue;
            }
            self.push_verbatim(cursor, s_start);
            self.render_special(special.node, special.position)?;
            cursor = s_end;
        }
        self.push_verbatim(cursor, end);
        Ok(())
    }

    /// Emit one authored node in the given position: dispatches specials
    /// directly, copies everything else verbatim with nested specials.
    fn emit_node(&mut self, node: Node<'_>, position: Position) -> Result<()> {
        let ty = node.ty();
        let start = node.span().map_or(u32::MAX, |span| span.0);
        if self.semantic.control_for(node).is_some()
            || self.semantic.template_site_for(node).is_some()
            || (ty == "JSXElement"
                && (self.styles.element_hashes.contains_key(&start)
                    || self.styles.owner_setups.contains_key(&start)
                    || has_synthetic_closing_element(node)))
            || (ty == "JSXFragment" && self.styles.owner_setups.contains_key(&start))
            || is_synthetic_undefined(node)
        {
            return self.render_special(node, position);
        }
        let (start, end) = span_of(node)?;
        let mut specials = Vec::new();
        collect_children(node, &self.styles, self.semantic, &mut specials);
        self.emit_region(start, end, &mut specials)
    }

    fn render_special(&mut self, node: Node<'_>, position: Position) -> Result<()> {
        if let Some(control) = self.semantic.control_for(node) {
            return match control {
                ControlFlow::CodeBlock(code) => self.render_code_block(code, position),
                ControlFlow::If(chain) => self.render_if(chain),
                ControlFlow::For(loop_) => self.render_for(loop_),
                ControlFlow::Switch(switch) => self.render_switch(switch),
                ControlFlow::Try(try_) => self.render_try(try_, position),
            };
        }
        if let Some(site) = self.semantic.template_site_for(node) {
            return match site {
                TemplateSite::StyleElement { .. } => self.render_style(node),
                TemplateSite::ShorthandAttribute { name, .. } => {
                    self.render_shorthand_attr(node, name)
                }
                TemplateSite::RawTextScript(_) => self.render_raw_text_script(node, position),
                TemplateSite::DynamicElement { .. } => self.render_scoped_element(node, position),
            };
        }
        match node.ty() {
            "JSXFragment" => self.render_scoped_fragment(node, position),
            "JSXElement" => self.render_scoped_element(node, position),
            "Identifier" if is_synthetic_undefined(node) => {
                self.push("undefined");
                Ok(())
            }
            other => Err(ProjectError::new(
                format!("Unsupported TSRX construct `{other}`"),
                node,
            )),
        }
    }

    // -- @{} statement containers ---------------------------------------------

    fn render_code_block(&mut self, code: &CodeBlock<'t>, position: Position) -> Result<()> {
        let node = code.origin.tape;
        let render = code.render;
        let setup = &code.setup;
        let style_setups = self
            .styles
            .owner_setups
            .get(&span_of(node)?.0)
            .cloned()
            .unwrap_or_default();
        // `@{` and the closing `}`; `return` stands for what it returns.
        let opener = (code.origin.span.start, code.origin.span.start + 2);
        let closer = self.close_brace((code.origin.extent.start, code.origin.extent.end));
        let returned = match render {
            Some(render) => span_of(render)?,
            None => opener,
        };

        match position {
            Position::FunctionBody => {
                self.push_atom("{\n", opener);
                self.emit_statements(setup)?;
                for setup in &style_setups {
                    self.emit_ref_setup(setup)?;
                }
                self.push_atom("return ", returned);
                if let Some(render) = render {
                    self.render_entry_expression(render)?;
                } else {
                    self.push_atom("null", opener);
                }
                self.push_atom(";\n}", closer);
            }
            Position::Expression | Position::JsxChild => {
                let wrap = position == Position::JsxChild
                    && (if setup.is_empty() && style_setups.is_empty() {
                        render.is_none_or(|render| {
                            semantic::predict_entry_shape(render) == Shape::Expr
                        })
                    } else {
                        true
                    });
                if wrap {
                    self.push_atom("{", opener);
                }
                if setup.is_empty() && style_setups.is_empty() {
                    if let Some(render) = render {
                        self.render_entry_expression(render)?;
                    } else {
                        self.push_atom("null", opener);
                    }
                } else {
                    self.push_atom("(() => {\n", opener);
                    self.emit_statements(setup)?;
                    for setup in &style_setups {
                        self.emit_ref_setup(setup)?;
                    }
                    self.push_atom("return ", returned);
                    if let Some(render) = render {
                        self.render_entry_expression(render)?;
                    } else {
                        self.push_atom("null", opener);
                    }
                    self.push_atom(";\n})()", closer);
                }
                if wrap {
                    self.push_atom("}", closer);
                }
            }
        }
        Ok(())
    }

    // -- @if — Show / Switch+Match ---------------------------------------------

    fn render_if(&mut self, chain: &IfChain<'t>) -> Result<()> {
        let has_fallback = chain
            .fallback
            .as_ref()
            .is_some_and(|fallback| !fallback.is_empty());
        let keyword = self.keyword_at(chain.origin.span.start);
        let closer = self.close_brace((chain.origin.extent.start, chain.origin.extent.end));
        let else_keyword = match (&chain.fallback, chain.branches.last()) {
            (Some(fallback), Some(last)) => self.keyword_between(
                span_of(last.body.node)?.1,
                span_of(fallback.node)?.0,
                keyword,
            ),
            _ => keyword,
        };

        if let [branch] = chain.branches.as_slice() {
            let test = span_of(branch.test)?;
            self.push_head("<", Helper::Show, keyword);
            self.push_atom(" when={", test);
            self.emit_node(branch.test, Position::Expression)?;
            self.push_atom("}", test);
            if has_fallback {
                self.push_atom(" fallback={", else_keyword);
                self.emit_template_block_expression(chain.fallback.as_ref().unwrap(), "@else")?;
                self.push_atom("}", else_keyword);
            }
            return self.emit_construct_children(&branch.body, "@if", Helper::Show, closer);
        }

        self.push_head("<", Helper::Switch, keyword);
        if has_fallback {
            self.push_atom(" fallback={", else_keyword);
            self.emit_template_block_expression(chain.fallback.as_ref().unwrap(), "@else")?;
            self.push_atom("}", else_keyword);
        }
        self.push_atom(">", keyword);
        let mut previous_end = chain.origin.span.start;
        for (index, branch) in chain.branches.iter().enumerate() {
            let test = span_of(branch.test)?;
            let branch_keyword = if index == 0 {
                keyword
            } else {
                self.keyword_between(previous_end, test.0, keyword)
            };
            let body = span_of(branch.body.node)?;
            previous_end = body.1;
            self.push_head("<", Helper::Match, branch_keyword);
            self.push_atom(" when={", test);
            self.emit_node(branch.test, Position::Expression)?;
            self.push_atom("}", test);
            let body_close = self.close_brace(body);
            self.emit_construct_children(&branch.body, "@if", Helper::Match, body_close)?;
        }
        self.push_closing(Helper::Switch, closer);
        Ok(())
    }

    /// Emit a construct's block as its JSX children (or self-close when the
    /// block renders nothing), then the closing tag, which stands for `closer`.
    fn emit_construct_children(
        &mut self,
        block: &semantic::TemplateBlock<'_>,
        construct: &str,
        helper: Helper,
        closer: Target,
    ) -> Result<()> {
        let body = span_of(block.node)?;
        let (open, close) = (self.open_brace(body), self.close_brace(body));
        if block.is_empty() {
            self.push_atom("/>", closer);
            return Ok(());
        }
        self.push_atom(">", open);
        if block.shape == Shape::Jsx {
            self.emit_template_block_expression(block, construct)?;
        } else {
            self.push_atom("{", open);
            self.emit_template_block_expression(block, construct)?;
            self.push_atom("}", close);
        }
        self.push_closing(helper, closer);
        Ok(())
    }

    // -- @for — For --------------------------------------------------------------

    fn render_for(&mut self, loop_: &ForLoop<'t>) -> Result<()> {
        let node = loop_.origin.tape;
        let pattern = loop_.pattern;
        let each = loop_.iterable;
        let index = loop_.index;
        let key = loop_.key;
        let mode = loop_.callback_mode;
        let body = &loop_.body;
        if body.renders.is_empty() && !self.recover {
            return Err(ProjectError::new(
                "A TSRX @for body must end with rendered output",
                node,
            ));
        }
        let keyword = self.keyword_at(loop_.origin.span.start);
        let closer = self.close_brace((loop_.origin.extent.start, loop_.origin.extent.end));
        let iterable = span_of(each)?;
        let body_span = span_of(body.node)?;
        let (body_open, body_close) = (self.open_brace(body_span), self.close_brace(body_span));

        self.push_head("<", Helper::For, keyword);
        self.push_atom(" each={", iterable);
        self.emit_node(each, Position::Expression)?;
        self.push_atom("}", iterable);
        if let Some(key) = key {
            let key_span = span_of(key)?;
            self.push_atom(" keyed={(", key_span);
            self.emit_node(pattern, Position::Expression)?;
            self.push_atom(") => (", key_span);
            self.emit_node(key, Position::Expression)?;
            self.push_atom(")}", key_span);
        } else if mode.emits_non_keyed_intent() {
            let clause = match index {
                Some(index) => span_of(index)?,
                None => keyword,
            };
            self.push_atom(" keyed={false}", clause);
        }
        if let Some(empty) = &loop_.empty
            && !empty.is_empty()
        {
            let empty_keyword = self.keyword_between(body_span.1, span_of(empty.node)?.0, keyword);
            self.push_atom(" fallback={", empty_keyword);
            self.emit_template_block_expression(empty, "@empty")?;
            self.push_atom("}", empty_keyword);
        }
        self.push_atom(">{", body_open);

        // The callback bindings pass through as authored (#3474): where `For`
        // hands the callback an accessor (the item in every non-default mode,
        // the index under a custom key), the author reads it as one — `item()`,
        // `i()` — exactly as in JSX. A destructured accessor was rejected at
        // semantic lowering.
        self.push_atom("(", span_of(pattern)?);
        self.emit_node(pattern, Position::Expression)?;
        if let Some(index) = index {
            self.push_atom(", ", span_of(index)?);
            self.emit_node(index, Position::Expression)?;
        }
        if body.renders.is_empty() {
            // Only when recovering.
            self.push_atom(") => {\n", body_open);
            self.emit_statements(&body.setup)?;
            self.push("return null;\n");
            self.push_atom("}", body_close);
        } else if body.setup.is_empty() {
            self.push_atom(") => (", body_open);
            self.emit_renders_expression(&body.renders)?;
            self.push_atom(")", body_close);
        } else {
            self.push_atom(") => {\n", body_open);
            self.emit_statements(&body.setup)?;
            self.push_atom("return ", span_of(body.renders[0])?);
            self.emit_renders_expression(&body.renders)?;
            self.push_atom(";\n}", body_close);
        }
        self.push_atom("}", body_close);
        self.push_closing(Helper::For, closer);
        Ok(())
    }

    // -- @switch — Switch / Match --------------------------------------------------

    fn render_switch(&mut self, switch: &SemanticSwitch<'t>) -> Result<()> {
        // Validate every case in authored order first (the @default case is
        // emitted out of order, as the leading `fallback` attribute).
        for arm in &switch.arms {
            let block = arm.block();
            if !block.setup.is_empty() && block.renders.is_empty() && !self.recover {
                return Err(ProjectError::new(
                    "A TSRX @case block with setup statements must end with rendered output",
                    arm.origin().tape,
                ));
            }
        }

        let keyword = self.keyword_at(switch.origin.span.start);
        let closer = self.close_brace((switch.origin.extent.start, switch.origin.extent.end));
        let default_arm = switch.default_arm();
        let has_fallback = default_arm.is_some_and(|arm| !arm.block().is_empty());

        self.push_head("<", Helper::Switch, keyword);
        if has_fallback {
            let arm = default_arm.unwrap();
            let default_keyword = self.keyword_at(arm.origin().span.start);
            self.push_atom(" fallback={", default_keyword);
            self.emit_template_block_expression(arm.block(), "@default")?;
            self.push_atom("}", default_keyword);
        }
        self.push_atom(">", keyword);
        for arm in &switch.arms {
            let SwitchArm::Case {
                origin,
                test,
                block,
            } = arm
            else {
                continue;
            };
            // `@case <test>:` stands for the generated comparison; the case's last `}` (or the
            // whole case) for its closing tag.
            let case_keyword = self.keyword_at(origin.span.start);
            let mut head_end = span_of(*test)?.1;
            if self.source.as_bytes().get(head_end as usize) == Some(&b':') {
                head_end += 1;
            }
            let head = (origin.span.start, head_end);
            let case_close = self.close_brace((origin.extent.start, origin.extent.end));
            self.push_head("<", Helper::Match, case_keyword);
            self.push_atom(" when={(", head);
            self.emit_node(switch.discriminant, Position::Expression)?;
            self.push_atom(") === (", head);
            self.emit_node(*test, Position::Expression)?;
            self.push_atom(")}", head);

            if block.is_empty() {
                self.push_atom("/>", case_close);
                continue;
            }
            self.push_atom(">", head);
            let shape = if block.setup.is_empty() {
                match block.renders.as_slice() {
                    [only] => semantic::predict_entry_shape(*only),
                    _ => Shape::Jsx,
                }
            } else {
                Shape::Expr
            };
            if shape == Shape::Jsx {
                self.emit_template_block_expression(block, "@case")?;
            } else {
                self.push_atom("{", head);
                self.emit_template_block_expression(block, "@case")?;
                self.push_atom("}", case_close);
            }
            self.push_closing(Helper::Match, case_close);
        }
        self.push_closing(Helper::Switch, closer);
        Ok(())
    }

    // -- @try / @pending / @catch — Errored / Loading -------------------------------

    fn render_try(&mut self, try_: &SemanticTry<'t>, position: Position) -> Result<()> {
        let node = try_.origin.tape;
        let block = &try_.body;
        if block.renders.is_empty() && !self.recover {
            // Setup-only blocks get blockToExpression's message; fully empty
            // ones get the @try-specific message, matching the Babel frontend.
            return Err(if block.setup.is_empty() {
                ProjectError::new("A TSRX @try block must end with rendered output", node)
            } else {
                ProjectError::new(
                    "A TSRX @try block with setup statements must end with rendered output",
                    block.node,
                )
            });
        }
        let pending = try_.pending.as_ref();
        let handler = try_.catch.as_ref();
        // A bare `@catch` binds the compile's generated name (`solid_tsrx::lower`), which no
        // authored name collides with.
        let mut error_name = String::new();
        let mut reset_name: Option<String> = None;
        if let Some(handler) = handler {
            error_name = match handler.binding {
                Some(name) => name.to_string(),
                None => solid_tsrx::unused_name(self.source, "_e"),
            };
            if let Some(reset) = handler.reset.and_then(ident_name) {
                reset_name = Some(reset.to_string());
            }
            if handler.body.renders.is_empty() && !self.recover {
                return Err(if handler.body.setup.is_empty() {
                    ProjectError::new(
                        "A TSRX @catch block must end with rendered output",
                        handler.origin.tape,
                    )
                } else {
                    ProjectError::new(
                        "A TSRX @catch block with setup statements must end with rendered output",
                        handler.body.node,
                    )
                });
            }
        }

        let inner_shape = if pending.is_some() {
            Shape::Jsx
        } else {
            block.shape
        };
        let result_shape = if handler.is_some() {
            Shape::Jsx
        } else {
            inner_shape
        };
        let keyword = self.keyword_at(try_.origin.span.start);
        let closer = self.close_brace((try_.origin.extent.start, try_.origin.extent.end));
        let body = span_of(block.node)?;
        let (body_open, body_close) = (self.open_brace(body), self.close_brace(body));

        let wrap = position == Position::JsxChild && result_shape != Shape::Jsx;
        if wrap {
            self.push_atom("{", keyword);
        }

        if let Some(handler) = handler {
            let catch_keyword = self.keyword_at(handler.origin.span.start);
            let handler_body = span_of(handler.body.node)?;
            self.push_head("<", Helper::Errored, keyword);
            self.push_atom(" fallback={(", catch_keyword);
            // `Errored` passes an `ErrorAccessor`; the binding passes through
            // as authored and the author reads it as `err()` (#3474).
            match self.catch_binding_span(handler.origin.span.start, handler_body.0, &error_name) {
                Some((start, end)) => self.push_verbatim(start, end),
                None => self.push_atom(&error_name, catch_keyword),
            }
            if let Some(reset) = handler.reset.filter(|_| reset_name.is_some()) {
                self.push_atom(", ", span_of(reset)?);
                self.emit_node(reset, Position::Expression)?;
            }
            self.push_atom(") => (", self.open_brace(handler_body));
            self.emit_template_block_expression(&handler.body, "@catch")?;
            self.push_atom(")}>", self.close_brace(handler_body));
        }

        if let Some(pending) = pending {
            let pending_span = span_of(pending.node)?;
            let pending_keyword = self.keyword_between(body.1, pending_span.0, keyword);
            self.push_head("<", Helper::Loading, pending_keyword);
            if !pending.is_empty() {
                self.push_atom(" fallback={", pending_keyword);
                self.emit_template_block_expression(pending, "@pending")?;
                self.push_atom("}", pending_keyword);
            }
            self.push_atom(">", body_open);
            let content_shape = block.shape;
            if content_shape == Shape::Jsx {
                self.emit_template_block_expression(block, "@try")?;
            } else {
                self.push_atom("{", body_open);
                self.emit_template_block_expression(block, "@try")?;
                self.push_atom("}", body_close);
            }
            let pending_close = self.close_brace(pending_span);
            self.push_closing(Helper::Loading, pending_close);
        } else if handler.is_some() {
            let content_shape = block.shape;
            if content_shape == Shape::Jsx {
                self.emit_template_block_expression(block, "@try")?;
            } else {
                self.push_atom("{", body_open);
                self.emit_template_block_expression(block, "@try")?;
                self.push_atom("}", body_close);
            }
        } else {
            self.emit_template_block_expression(block, "@try")?;
        }

        if handler.is_some() {
            self.push_closing(Helper::Errored, closer);
        }
        if wrap {
            self.push_atom("}", closer);
        }
        Ok(())
    }

    /// The authored `@catch (name` binding between `low` and `high`, when it is exactly `name`.
    fn catch_binding_span(&self, low: u32, high: u32, name: &str) -> Option<Target> {
        let text = self.source.get(low as usize..high as usize)?;
        let open = text.find('(')?;
        let after = &text[open + 1..];
        let start = open + 1 + (after.len() - after.trim_start().len());
        text[start..].starts_with(name).then(|| {
            let start = low + start as u32;
            (start, start + name.len() as u32)
        })
    }

    // -- Dynamic tags and shorthand props -----------------------------------------

    fn render_style(&mut self, node: Node<'_>) -> Result<()> {
        let span = span_of(node)?;
        let start = span.0;
        match self.styles.actions.get(&start).cloned() {
            Some(StyleAction::Remove) => Ok(()),
            Some(StyleAction::ClassMap(entries)) => {
                let out = self.out.len();
                push_class_map(&mut self.out, &entries);
                self.atom_since(out, span);
                Ok(())
            }
            Some(StyleAction::EmptyElement) => {
                let opening = node.node_field("openingElement").ok_or_else(|| {
                    ProjectError::new("A TSRX <style> element is malformed", node)
                })?;
                let (opening_start, opening_end) = span_of(opening)?;
                if opening.bool_field("selfClosing") {
                    self.emit_verbatim_with_specials(
                        opening,
                        opening_start,
                        opening_end,
                        Position::Expression,
                    )
                } else {
                    self.emit_verbatim_with_specials(
                        opening,
                        opening_start,
                        opening_end.saturating_sub(1),
                        Position::Expression,
                    )?;
                    self.push_atom(" />", (opening_end.saturating_sub(1), opening_end));
                    Ok(())
                }
            }
            None => Err(ProjectError::new(
                "internal TSRX frontend error: unprocessed style element",
                node,
            )),
        }
    }

    fn render_scoped_fragment(&mut self, node: Node<'_>, position: Position) -> Result<()> {
        let start = span_of(node)?.0;
        let setups = self
            .styles
            .owner_setups
            .get(&start)
            .cloned()
            .unwrap_or_default();
        let (start, end) = span_of(node)?;
        self.begin_style_setup(&setups, position, (start, end))?;
        let mut specials = Vec::new();
        collect_children(node, &self.styles, self.semantic, &mut specials);
        self.emit_region(start, end, &mut specials)?;
        self.end_style_setup(&setups, position, (start, end));
        Ok(())
    }

    fn render_scoped_element(&mut self, node: Node<'_>, position: Position) -> Result<()> {
        let start = span_of(node)?.0;
        let setups = self
            .styles
            .owner_setups
            .get(&start)
            .cloned()
            .unwrap_or_default();
        let hashes = self
            .styles
            .element_hashes
            .get(&start)
            .map(|hashes| hashes.join(" "))
            .unwrap_or_default();
        let span = span_of(node)?;
        self.begin_style_setup(&setups, position, span)?;
        if self.semantic.is_dynamic_element(node) {
            self.render_dynamic_element(node, &hashes)?;
        } else {
            self.render_native_scoped_element(node, &hashes)?;
        }
        self.end_style_setup(&setups, position, span);
        Ok(())
    }

    fn render_raw_text_script(&mut self, node: Node<'_>, position: Position) -> Result<()> {
        let start = span_of(node)?.0;
        let setups = self
            .styles
            .owner_setups
            .get(&start)
            .cloned()
            .unwrap_or_default();
        let hashes = self
            .styles
            .element_hashes
            .get(&start)
            .map(|hashes| hashes.join(" "))
            .unwrap_or_default();
        let payload = self
            .semantic
            .raw_text_script_for(node)
            .map(|script| script.payload)
            .ok_or_else(|| ProjectError::new("A TSRX raw-text script is malformed", node))?;
        let source = self.source;
        let content = source
            .get(payload.start as usize..payload.end as usize)
            .ok_or_else(|| ProjectError::new("A TSRX raw-text script span is invalid", node))?;
        let span = span_of(node)?;
        self.begin_style_setup(&setups, position, span)?;
        self.emit_native_opening(node, &hashes)?;
        let out = self.out.len();
        self.push("{");
        push_js_string(&mut self.out, content);
        self.push("}");
        self.atom_since(out, (payload.start, payload.end));
        self.push_verbatim(payload.end, span.1);
        self.end_style_setup(&setups, position, span);
        Ok(())
    }

    /// The scoped-class setup wrapper around an element owning refs; it stands for the element.
    fn begin_style_setup(
        &mut self,
        setups: &[RefSetup<'t>],
        position: Position,
        owner: Target,
    ) -> Result<()> {
        if setups.is_empty() {
            return Ok(());
        }
        if position == Position::JsxChild {
            self.push_atom("{", owner);
        }
        self.push_atom("(() => {\n", owner);
        for setup in setups {
            self.emit_ref_setup(setup)?;
        }
        self.push_atom("return ", owner);
        Ok(())
    }

    fn end_style_setup(&mut self, setups: &[RefSetup<'t>], position: Position, owner: Target) {
        if setups.is_empty() {
            return;
        }
        self.push_atom(";\n})()", owner);
        if position == Position::JsxChild {
            self.push_atom("}", owner);
        }
    }

    /// A ref's scoped-class setup; the generated code stands for the authored ref target.
    fn emit_ref_setup(&mut self, setup: &RefSetup<'t>) -> Result<()> {
        let target = span_of(setup.target)?;
        if is_direct_ref_target(setup.target) {
            self.emit_node(setup.target, Position::Expression)?;
            let out = self.out.len();
            self.push(" = ");
            push_class_map(&mut self.out, &setup.class_map);
            self.push(";\n");
            self.atom_since(out, target);
            return Ok(());
        }
        if is_callback_ref(setup.target) {
            self.push_atom("(", target);
            self.emit_node(setup.target, Position::Expression)?;
            let out = self.out.len();
            self.push(")(");
            push_class_map(&mut self.out, &setup.class_map);
            self.push(");\n");
            self.atom_since(out, target);
            return Ok(());
        }
        let temp = setup.temp_name.as_deref().ok_or_else(|| {
            ProjectError::new(
                "internal TSRX frontend error: dynamic style ref has no temporary",
                setup.target,
            )
        })?;
        let out = self.out.len();
        self.push("let ");
        self.push(temp);
        self.push(" = ");
        self.atom_since(out, target);
        self.emit_node(setup.target, Position::Expression)?;
        let out = self.out.len();
        self.push(";\nif (typeof ");
        self.push(temp);
        self.push(" === \"function\") {\n");
        self.push(temp);
        self.push("(");
        push_class_map(&mut self.out, &setup.class_map);
        self.push(");\n} else if (");
        self.push(temp);
        self.push(" && typeof ");
        self.push(temp);
        self.push(" === \"object\") {\nif (\"current\" in ");
        self.push(temp);
        self.push(") ");
        self.push(temp);
        self.push(".current = ");
        push_class_map(&mut self.out, &setup.class_map);
        self.push(";\nelse if (\"value\" in ");
        self.push(temp);
        self.push(") ");
        self.push(temp);
        self.push(".value = ");
        push_class_map(&mut self.out, &setup.class_map);
        self.push(";\n}\n");
        self.atom_since(out, target);
        Ok(())
    }

    fn render_native_scoped_element(&mut self, node: Node<'_>, hash: &str) -> Result<()> {
        let opening_end = self.emit_native_opening(node, hash)?;
        let (_, node_end) = span_of(node)?;
        let closing = node.node_field("closingElement");
        let synthetic_closing = closing
            .and_then(Node::span)
            .is_some_and(|(start, end)| start == end);
        let children_end = closing.and_then(Node::span).map_or(node_end, |span| span.0);
        let mut children = Vec::new();
        for child in node.list_field("children").flatten() {
            collect_specials(
                child,
                Position::JsxChild,
                &self.styles,
                self.semantic,
                &mut children,
            );
        }
        self.emit_region(opening_end, children_end, &mut children)?;
        if synthetic_closing {
            let opening = node.node_field("openingElement").ok_or_else(|| {
                ProjectError::new("Recovered JSX element is missing its opening tag", node)
            })?;
            let name = opening.node_field("name").ok_or_else(|| {
                ProjectError::new("Recovered JSX opening tag is missing its name", opening)
            })?;
            let (name_start, name_end) = span_of(name)?;
            let out = self.out.len();
            self.push("</");
            self.push(&self.source[name_start as usize..name_end as usize]);
            self.push(">");
            self.atom_since(out, (name_start, name_end));
        } else if let Some(closing) = closing {
            let (_, closing_end) = span_of(closing)?;
            self.push_verbatim(children_end, closing_end);
        }
        Ok(())
    }

    fn emit_native_opening(&mut self, node: Node<'_>, hash: &str) -> Result<u32> {
        let opening = node
            .node_field("openingElement")
            .ok_or_else(|| ProjectError::new("JSX element is missing its opening tag", node))?;
        let (opening_start, opening_end) = span_of(opening)?;
        let mut specials = Vec::new();
        collect_children(opening, &self.styles, self.semantic, &mut specials);

        if hash.is_empty() {
            self.emit_region(opening_start, opening_end, &mut specials)?;
        } else if let Some(attribute) = class_attribute(opening) {
            if let Some(value) = attribute.node_field("value") {
                let (value_start, value_end) = span_of(value)?;
                self.emit_region(opening_start, value_start, &mut specials)?;
                self.emit_scoped_attribute_value(value, hash)?;
                self.emit_region(value_end, opening_end, &mut specials)?;
            } else {
                let attribute_span = span_of(attribute)?;
                self.emit_region(opening_start, attribute_span.1, &mut specials)?;
                let out = self.out.len();
                self.push("=");
                push_js_string(&mut self.out, hash);
                self.atom_since(out, attribute_span);
                self.emit_region(attribute_span.1, opening_end, &mut specials)?;
            }
        } else {
            let source = &self.source[opening_start as usize..opening_end as usize];
            let suffix = if source.ends_with("/>") { 2 } else { 1 };
            let insertion = opening_end.saturating_sub(suffix);
            let name = match opening.node_field("name") {
                Some(name) => span_of(name)?,
                None => (opening_start, opening_end),
            };
            self.emit_region(opening_start, insertion, &mut specials)?;
            let out = self.out.len();
            self.push(" class=");
            push_js_string(&mut self.out, hash);
            self.atom_since(out, name);
            self.emit_region(insertion, opening_end, &mut specials)?;
        }

        Ok(opening_end)
    }

    fn emit_scoped_attribute_value(&mut self, value: Node<'_>, hash: &str) -> Result<()> {
        let span = span_of(value)?;
        if value.ty() == "Literal"
            && let Some(current) = value.str_field("value").and_then(decode_json_string)
        {
            let out = self.out.len();
            push_js_string(&mut self.out, &format!("{current} {hash}"));
            self.atom_since(out, span);
            return Ok(());
        }
        let expression = if value.ty() == "JSXExpressionContainer" {
            value.node_field("expression").ok_or_else(|| {
                ProjectError::new("A JSX class expression is missing its value", value)
            })?
        } else {
            value
        };
        self.push_atom("{`${", span);
        self.emit_node(expression, Position::Expression)?;
        let out = self.out.len();
        self.push("} ");
        self.push(hash);
        self.push("`}");
        self.atom_since(out, span);
        Ok(())
    }

    fn render_dynamic_element(&mut self, node: Node<'_>, hash: &str) -> Result<()> {
        let opening = node
            .node_field("openingElement")
            .ok_or_else(|| ProjectError::new("Dynamic tag is missing its opening element", node))?;
        let name = opening.node_field("name");
        let component = name
            .and_then(|name| name.node_field("expression"))
            .ok_or_else(|| {
                ProjectError::new("Dynamic tag is missing its component expression", node)
            })?;
        // The tag stands for the authored `<{expression}` name, `component=` for the expression.
        let tag = match name {
            Some(name) => span_of(name)?,
            None => span_of(opening)?,
        };
        let component_span = span_of(component)?;

        self.push_head("<", Helper::Dynamic, tag);
        self.push_atom(" component={", component_span);
        self.emit_node(component, Position::Expression)?;
        self.push_atom("}", component_span);
        // The closing tag `</{expression}>` spells the expression again: a second copy, so a
        // checker sees (renames, finds, hovers) the closing tag's identifiers too. Its prop
        // takes anything (`DYNAMIC_DECLARATION`).
        let closing = node.node_field("closingElement");
        if let Some(expression) = closing
            .and_then(|closing| closing.node_field("name"))
            .and_then(|name| name.node_field("expression"))
            && let Some(span @ (start, end)) = expression.span()
            && end > start
        {
            self.push_atom(" __tsrx_closing={", span);
            self.emit_node(expression, Position::Expression)?;
            self.push_atom("}", span);
        }
        let mut found_class = false;
        for attribute in opening.list_field("attributes").flatten() {
            self.push(" ");
            if !hash.is_empty() && is_class_attribute(attribute) {
                found_class = true;
                let attribute_span = span_of(attribute)?;
                let name = attribute
                    .node_field("name")
                    .and_then(|name| name.str_field("name"))
                    .unwrap_or("class");
                self.push_atom(name, attribute_span);
                if let Some(value) = attribute.node_field("value") {
                    self.push_atom("=", attribute_span);
                    self.emit_scoped_attribute_value(value, hash)?;
                } else {
                    let out = self.out.len();
                    self.push("=");
                    push_js_string(&mut self.out, hash);
                    self.atom_since(out, attribute_span);
                }
            } else {
                self.emit_node(attribute, Position::Expression)?;
            }
        }
        if !hash.is_empty() && !found_class {
            let out = self.out.len();
            self.push(" class=");
            push_js_string(&mut self.out, hash);
            self.atom_since(out, tag);
        }

        let has_children = node.list_field("children").next().is_some();
        if !has_children {
            self.push_atom("/>", tag);
            return Ok(());
        }
        self.push_atom(">", tag);
        let (_, opening_end) = span_of(opening)?;
        let children_end = match closing {
            Some(closing) => span_of(closing)?.0,
            None => span_of(node)?.1,
        };
        // Children are authored content: emit the region verbatim with nested
        // specials (preserves JSXText exactly, like the Babel frontend).
        let mut specials = Vec::new();
        for child in node.list_field("children").flatten() {
            collect_specials(
                child,
                Position::JsxChild,
                &self.styles,
                self.semantic,
                &mut specials,
            );
        }
        self.emit_region(opening_end, children_end, &mut specials)?;
        let closing_target = match closing.and_then(Node::span) {
            Some((start, end)) if end > start => (start, end),
            _ => tag,
        };
        self.push_closing(Helper::Dynamic, closing_target);
        Ok(())
    }

    /// `{name}` becomes `name={name}`: the name and `{name}` are authored text, the `=` stands
    /// for the whole shorthand.
    fn render_shorthand_attr(&mut self, node: Node<'_>, name: &str) -> Result<()> {
        let (start, end) = span_of(node)?;
        let authored = &self.source[start as usize..end as usize];
        let inner = authored
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .filter(|inner| *inner == name);
        if inner.is_some() {
            // The name is an alias of the authored identifier, the value its verbatim copy: an
            // edit (a rename) goes through the value only, so a rename of the attribute (a
            // prop) cannot rewrite the binding the value reads.
            let at = self.out.len() as u32;
            self.out.push_str(name);
            self.source_map
                .record_alias(at, self.out.len() as u32, (start + 1, end - 1));
            self.push_atom("=", (start, end));
            self.push_verbatim(start, end);
        } else {
            let out = self.out.len();
            self.push(name);
            self.push("={");
            self.push(name);
            self.push("}");
            self.atom_since(out, (start, end));
        }
        Ok(())
    }

    // -- Template block helpers -----------------------------------------------------

    /// Lower a whole template block to one expression (Babel
    /// `blockToExpression`). Callers must not invoke this for empty blocks.
    fn emit_template_block_expression(
        &mut self,
        block: &semantic::TemplateBlock<'_>,
        construct: &str,
    ) -> Result<()> {
        if block.renders.is_empty() && self.recover {
            if block.setup.is_empty() {
                self.push("null");
                return Ok(());
            }
        } else if !block.setup.is_empty() && block.renders.is_empty() {
            return Err(ProjectError::new(
                format!(
                    "A TSRX {construct} block with setup statements must end with rendered output"
                ),
                block.node,
            ));
        }
        self.emit_parts_expression(&block.setup, &block.renders)
    }

    fn emit_parts_expression(&mut self, setup: &[Node<'_>], renders: &[Node<'_>]) -> Result<()> {
        if setup.is_empty() {
            return self.emit_renders_expression(renders);
        }
        // The IIFE stands for the block's statements, `return` for what it returns.
        let first = span_of(setup[0])?;
        let last = span_of(setup[setup.len() - 1])?;
        let statements = (first.0, last.1);
        self.push_atom("(() => {\n", statements);
        self.emit_statements(setup)?;
        if let Some(render) = renders.first() {
            self.push_atom("return ", span_of(*render)?);
        } else {
            // Only when recovering (a setup-only block is the compile's error otherwise).
            self.push("return null");
        }
        self.emit_renders_expression(renders)?;
        self.push_atom(";\n})()", statements);
        Ok(())
    }

    /// Combine render nodes into one expression (fragment for siblings).
    fn emit_renders_expression(&mut self, renders: &[Node<'_>]) -> Result<()> {
        match renders {
            [] => Ok(()),
            [only] => self.render_entry_expression(*only),
            many => {
                // The fragment stands for the rendered siblings.
                let all = (span_of(many[0])?.0, span_of(many[many.len() - 1])?.1);
                self.push_atom("<>", all);
                for render in many {
                    self.emit_node(*render, Position::JsxChild)?;
                }
                self.push_atom("</>", all);
                Ok(())
            }
        }
    }

    /// One render entry as an expression: JSXText becomes a string literal,
    /// everything else renders in expression position.
    fn render_entry_expression(&mut self, node: Node<'_>) -> Result<()> {
        if node.ty() == "JSXText" {
            // The tape scalar is already JSON-escaped: requote it as a JS
            // string literal (matches Babel's JSON.stringify raw).
            let value = node.str_field("value").unwrap_or("");
            let out = self.out.len();
            self.push("\"");
            self.push(value);
            self.push("\"");
            if let Some(span) = node.span() {
                self.atom_since(out, span);
            }
            return Ok(());
        }
        self.emit_node(node, Position::Expression)
    }

    fn emit_statements(&mut self, statements: &[Node<'_>]) -> Result<()> {
        for statement in statements {
            let before = self.out.len();
            self.emit_node(*statement, Position::Expression)?;
            let trimmed = self.out[before..].trim_end();
            if !trimmed.ends_with(';') && !trimmed.ends_with('}') {
                self.push(";");
            }
            self.push("\n");
        }
        Ok(())
    }
}

fn span_of(node: Node<'_>) -> Result<(u32, u32)> {
    node.span().ok_or_else(|| {
        ProjectError::new(
            format!("TSRX node `{}` is missing its span", node.ty()),
            node,
        )
    })
}

fn ident_name<'t>(node: Node<'t>) -> Option<&'t str> {
    if matches!(node.ty(), "Identifier" | "JSXIdentifier") {
        node.str_field("name")
    } else {
        None
    }
}
