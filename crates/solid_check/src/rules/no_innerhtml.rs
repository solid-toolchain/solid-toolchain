//! `solid/no-innerhtml`: `innerHTML` on a native element (eslint-plugin-solid's rule of the same
//! name, with its default `allowStatic: true`; the option itself is not read), decided from
//! facts. Five reports:
//!
//! - **Dangerous**: `innerHTML` (or `prop:innerHTML`, the same property) whose value may come
//!   from elsewhere than the program's own text.
//! - **Children conflict**: `innerHTML` the server drops for the element's children while the
//!   browser writes it, where the two are proven to leave different content.
//! - **Children overwritten**: in a client-only build, `innerHTML` written over static JSX
//!   children, which never show.
//! - **Not HTML**: a constant that holds no markup, which `textContent` writes the same.
//! - **`dangerouslySetInnerHTML`**, React's form, which Solid writes as an attribute.
//!
//! # The premise of "dangerous" (security parity)
//!
//! The plugin reports every `innerHTML` whose value is not a constant: markup that may come from
//! outside the program is the sink, and the rule cannot tell a safe dynamic value (a sanitizer's
//! result, a prop the app always fills itself) from an unsafe one. A value is **static**, and not
//! reported, only when every value it can give is a literal this module writes, through
//! bindings nothing outside the module can reach ([`CheckCx::written`] is `Constant`,
//! `solid_semantic::written`: every result leaf of `&&`, `||`, `??`, `?:` is known to the
//! constants, or is the result only as no string but `""` (`c() && "<b/>"`), or reads closed
//! data no code writes (`ICONS.home`, `Calls::data`) or an array of literals written in place,
//! or is a text too long for the constants to hold, or is a module-closed literal, ruling P: a
//! read of a signal, a store or a local function that only ever holds or returns the module's
//! literals, `solid_semantic::module_closed`, or a prop of a component every site of this
//! module gives such a value). Reported is what comes from elsewhere ([`Written::Dynamic`]: a
//! prop, a call, an import, a `let`, a member of an object some code of the module writes with
//! a value from anywhere; a signal whose setter escapes or is given anything but a literal, a
//! store whose setter is bound or raw object shared, a component exported or used as a value).
//! P changes only this classification: the conflict and "not HTML" keep the constants' values.
//! What the facts do not answer is not reported ([`Written::Unknown`], #73 and #65: an opaque
//! module, a leaf the constants do not fold, the module's own data literal exported or passed
//! on with no write seen): the value may well be the program's own text, and a report there
//! would claim an input the facts do not show. Exception (#316): a global read
//! (`location.hash`, `window.name`, or such a read in a `+` or template) can report in
//! an exported function when literal evals are the module's sole source of opacity
//! ([`CheckCx::read_from_global`]). The eval sources must parse as scripts and contain
//! no `var`, function or class declarations, including in nested blocks. `let` and
//! `const` stay scoped to the eval even in sloppy bundles. Unknown arguments, further
//! evaluation and other opaque uses withhold the report. The existing reachability
//! checks apply to the function's own code and the module body. Eval can still assign
//! to an exported function declaration, including `export default function C`; the
//! check treats the written function body as it does on main.
//!
//! **A type proves nothing here.** TypeScript's type of the value says what the program claims
//! of it, not where it comes from: `html as "<i>x</i>"`, `const t: "<i>x</i>" = input` (an
//! `any`), an `as const` on a non-literal, a `declare`d or `.d.ts`-declared function typed to
//! return a literal while its implementation returns anything, a generic, an overload, a JSDoc
//! `@type`, a module augmentation all give a literal type to outside text (sol-pr20-r2 1,
//! `solid_equiv/tests/no_innerhtml.rs`). The constants read through every such wrapper to the
//! value itself, so the rule asks no type of the value: an imported `const`, a literal-typed
//! prop or a call typed to return a literal is reported, as the plugin reports it (an imported
//! constant is the module summaries' to prove, `values::Outside`: #73; a project host's
//! summaries prove an exported `const` folded to a string, which is then static).
//!
//! # TypeScript (D12)
//!
//! Solid's JSX types declare `innerHTML?: string` and no `prop:innerHTML` nor
//! `dangerouslySetInnerHTML`: TypeScript reports TS2322 on the attribute for a value it
//! does not accept (at the name, or at the value for some types: `() => string`), and the rule
//! reports nothing TypeScript reports **on the attribute**. Every report (the conflict too) goes
//! through the same gate: where TypeScript may check the file, only where it is known to
//! report no TS2322 starting in the attribute (`CheckCx::report_where_accepted`; one inside the
//! value, JSX of its own, silences the report too: a miss, never a duplicate), so with no type
//! layer nothing is reported there; a file it does not check ([`TypeScope::Unchecked`]:
//! `// @ts-nocheck`, JavaScript without `checkJs`) is reported at once. A string written in
//! place (a string attribute, a string or plain template in braces) is a value TypeScript
//! accepts for `innerHTML` by construction: its reports (not HTML, a conflict) are made unless
//! TypeScript is known to reject the attribute (`CheckCx::report_unless_rejected`). What
//! TypeScript says of the element itself is another finding at another place (TS2339 at the
//! tag of an element `JSX.IntrinsicElements` does not declare, whose attributes it then does
//! not check): the rule's report on the attribute stands beside it, and is true of what Solid
//! renders.
//!
//! [`TypeScope::Unchecked`]: crate::types::TypeScope::Unchecked
//!
//! # A quoted value's text (#361)
//!
//! What a quoted `innerHTML="…"` holds is the compiler's reading of its text. This compiler and
//! the official `@solidjs/compiler` decode its character references and keep its backslashes
//! (`\x3c` stays four characters). `@solidjs/babel-plugin` 2.0.3 agrees in SSR, but in DOM mode
//! prints the attribute's source text as the JavaScript string it assigns (`_el$.innerHTML =
//! "\x3cb\x3ex"`): its escapes are decoded (`<b>x`, markup) and its references are not
//! (`&#72;ello`, which `innerHTML` reads as `Hello` and `textContent` writes as written). Babel
//! also collapses a folded `textarea`'s default value (`trimWhitespace`: a run of JavaScript
//! `\s` holding a line break or a tab becomes one space), where the native compiler keeps it
//! raw. `@solidjs/vite-plugin` 3.0.1 compiles with the native `@solidjs/compiler` 2.0.3 unless
//! its `compiler` option asks for Babel, and the project's compile reading refuses that option
//! (review 4 of lane B, R4-B1/F1: `RenderConfig::native_compiler`, twins
//! `solid_equiv::no_innerhtml::compiler_dependent_texts_review4`). So the reports that read the
//! value ("not HTML", the conflict, a textarea's overwritten default) read such a text only where
//! this compiler or the attested native one builds the module ([`CheckCx::compiled_as_ours`],
//! [`content_value`]); elsewhere the compiler is unknown and they stay silent. A string in braces
//! is JavaScript's under every compiler.
//!
//! # Children conflict
//!
//! From the render facts' writers of the content sink (`Writers::of(Sink::Content)`, their
//! `kept` list: what each mode keeps and drops), Solid 2.0.4 as this compiler plans it: the
//! browser writes every child property in order and the JSX children around them, the server
//! writes only the last child property and none beside JSX children or a later `children`
//! attribute (it writes those, unescaped). Reported on the `innerHTML` that is the last child
//! property the DOM keeps (a property write, not a bare attribute, not a value that folds to
//! `false`, which writes nothing) and that the server plans and drops, with none of the
//! writers' reasons that the plan does not decide the content (a spread, a refused form, a
//! custom element, a universal renderer, an unplanned element, the platform's own content, an
//! alias). The two modes then leave what two different writers print: `null` and `""` clear the
//! children in the browser while the server keeps them (`<div innerHTML=""><b>kid</b></div>`),
//! `undefined` prints `undefined` there, any other value its text. Reported only where the two
//! are proven to differ (#73): what the server's children print is known
//! (`Writers::children_markup`: text, bare plain phrasing elements, expressions the compiler
//! folds into the markup, and `null` or a boolean, which render nothing and which the
//! browser's `insert` leaves alone), and every value the attribute can hold (a constant, or
//! each of a choice of constants) leaves other content (`print::content_differs`: a string,
//! `null` or `undefined`, never a number, whose text JavaScript computes; both in the
//! children's grammar, in an element of a short list of ordinary ones, and not the same
//! text), where the element is built as an HTML element where it is written (not inside a
//! `<select>`, nor an `<option>` a `select` may be open around) and no client `ref` or
//! directive on it may write the content
//! itself. Anything else is silent, the contents may agree: a value from elsewhere, an
//! expression child or a component (the browser inserts it beside `innerHTML`), nested or
//! attributed markup, another spelling of the same markup, `<table>`, `<pre>` (whose leading
//! newline the parser drops), `<option>`, and (#236) a value that is one bare formatting
//! element holding exactly the children's text in an element that is not phrasing
//! (`<div innerHTML="<b>x</b>">x</div>`): raw markup earlier in the document, from any module,
//! can leave a formatting element the parser rebuilds around the server's children
//! ([`rebuilt_wrapper_may_agree`]). A comment or white space across lines are no JSX
//! children to the server (it writes `innerHTML` there), so neither is reported, and nothing
//! is to fix. One question per element, whatever the number of attributes.
//!
//! # Children overwritten
//!
//! Where no server renders and no client hydrates (the host's render configuration:
//! `generate: "dom"`, `hydratable: false`, no server render; a compile of the module's own
//! output in a client-only build, as `solid-check.json` states it), the fresh client is the
//! only build, and the conflict above has no server side. There the compiler writes the
//! element's static JSX children into its template, clones it, and then writes the
//! `innerHTML` property (`_el$.innerHTML = "…"`), which replaces them: the render facts say so
//! (a compiler fact, `solid_plan::effective`'s content writer over static children, which
//! `solid_compile/tests/inner_html_over_children.rs` pins to the output), and the children
//! never show. Reported, asked where the conflict did not report, on the `innerHTML` that is
//! the DOM's content writer and final ([`Fate::Final`](solid_plan::effective::Fate): a value
//! known at compile time, no `ref`, directive, spread or custom element anywhere in the
//! module), never in the markup, on an element of ordinary content (or a `<textarea>` holding
//! only text, compared as RCDATA text: [`rcdata_differs`]) built as an HTML element,
//! whose JSX children are all static (`Writers::static_children`: text, strings the compiler
//! folds, and attribute-free elements of a phrasing tag, or a `div` or `p` where no `p` is open,
//! the parser keeping each where written), where every value the attribute can hold builds
//! another tree than the children (`solid_html::content::same_tree` in the element: the same
//! markup is no loss). Silent: a hydratable or unknown build, an expression child (`{null}`
//! too: the compiler still inserts it, after the write), a component, an attribute on a child,
//! a tag the parser may move out (`<p>` in a `<p>`, `<li>`, `<a>`...), a dynamic value, a
//! `ref` or spread, `textContent` (the compiler drops it beside children), `prop:innerHTML`.
//! No fix: which content is meant is the author's.
//!
//! # Not HTML
//!
//! A constant string or number written as `innerHTML` that the parser reads as text
//! (`print::markup_text`: no `<` or `&`, no carriage return or NUL, truthy, in an element whose
//! content is ordinary content). Fixed to `textContent` only where that provably writes the
//! same in every mode ([`sole_final_content`]): in the DOM the write is final (the render
//! facts' `Fate::Final`: a value known at compile time, written when the element is built, in a
//! module with no `ref`, directive, spread or custom element anywhere, any of which may run
//! code with the element (its own, an ancestor's or a sibling's reaching it) before the write
//! and see which property is set: sol-pr20-r2 4), and the attribute is the content sink's only
//! writer in the DOM and on the server (no JSX children, no other child property or
//! `children`, no reason at all).
//!
//! # `dangerouslySetInnerHTML`
//!
//! Solid writes it as the attribute `dangerouslysetinnerhtml="[object Object]"`. Reported where
//! TypeScript accepts it (above). No fix: `innerHTML={value}` turns an inert attribute into
//! parsed content, which the element's context decides (in a `<table>` the server's markup
//! puts it before the table, a void element's is dropped: sol-pr20-r2 2); the migration is
//! the author's.
//!
//! # Code that never runs (ruling M, #263)
//!
//! Reported unless the facts prove the element is never built ([`CheckCx::dead`]: a path the
//! build folds away, Solid's control flow with a literal condition, code after a certain
//! throw, a function never called, a slot a local component never reads, an empty array's
//! callback, a native element's `children` attribute it does not render, #355, a component's
//! `ref` no build applies). Not "proven to run": an `innerHTML` in a component that may be rendered is the
//! sink. The conflict and `prop:innerHTML` (a client property) are what the browser writes, so
//! they are silent where the client build never builds the element; `innerHTML`'s dangerous
//! value, text written as HTML and React's form reach the server's markup too, so they are
//! silent only where neither build builds it.
//!
//! Only native elements a web renderer lays out: not a component's prop, not where the host or
//! the analysis says a universal renderer does (`RenderConfig::dom_tag`, `universal_tag`; an
//! unknown output mode is the compiler's default, the DOM's and the server's).
//!
//! # Cost
//!
//! One pass over the element's attributes; for an element that writes one of the three, the
//! dead-code fact (computed once per module on the first ask, then binary searches). Each
//! `innerHTML` value's text fact (the constants' leaves, kept by node; a member chain walked
//! once). The render facts are asked only for a "not HTML" fix candidate (O(1) per attribute)
//! and, once per element, a children conflict candidate (JSX children or a `children`
//! attribute beside `innerHTML`): a hash lookup per mode for the content sink, one pass over
//! its writers. Linear in the element.

use oxc_ast::ast::{
    Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement,
    JSXElementName, JSXExpression,
};
use oxc_span::GetSpan;
use solid_html::namespace::Namespace;
use solid_kernel::{Diagnostic, Edit, Suggestion};
use solid_plan::effective::print::{
    ChildrenMarkup, MarkupText, content_differs, markup_text, ordinary_content,
};
use solid_plan::effective::{ContentKey, ContentWriter, Mode, Reasons, Sink, WritePath};
use solid_semantic::Needs;
use solid_semantic::host::{Build, Known, OutputMode};
use solid_semantic::values::{Const, Value};
use solid_semantic::written::{Unwritten, Written};

use crate::{Check, CheckCx, Visits};

pub struct NoInnerhtml;

const DANGEROUS: &str = "The innerHTML attribute is dangerous; passing unsanitized input can lead to security vulnerabilities.";
const NOT_HTML: &str = "The string passed to innerHTML does not appear to be valid HTML: it holds no markup. For text content, `textContent` is clearer and safer.";
const DANGEROUSLY_SET: &str = "The dangerouslySetInnerHTML prop is not supported; use innerHTML instead. Solid writes it as an HTML attribute (`[object Object]`).";

/// What TypeScript reports for a JSX attribute value it does not accept, or a name the element
/// does not declare.
const REJECTED: [u32; 1] = [2322];

/// The writers' reasons the plan does not decide an element's content: a spread, a refused
/// form, a custom element, a universal renderer, an unplanned element, the platform's own
/// content, another spelling. Not a `ref` (`conflict` rules it out itself, on the client), not
/// `MARKUP` (an `innerHTML` makes the server's markup raw), not `REPEATED` (the conflict is two
/// writers).
fn undecided() -> Reasons {
    Reasons::SPREAD_BEFORE
        | Reasons::SPREAD_AFTER
        | Reasons::REFUSED
        | Reasons::CUSTOM_ELEMENT
        | Reasons::UNIVERSAL
        | Reasons::UNPLANNED
        | Reasons::PLATFORM
        | Reasons::ALIAS
}

/// The attributes the rule reads, from one pass.
#[derive(Default)]
struct Found<'e, 'a> {
    inner_html: Vec<&'e JSXAttribute<'a>>,
    prop_inner_html: Vec<&'e JSXAttribute<'a>>,
    react: Vec<&'e JSXAttribute<'a>>,
    children_attribute: bool,
}

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta = crate::RuleMeta::new(&NoInnerhtml, crate::Presets::all(2));

impl Check for NoInnerhtml {
    fn rule(&self) -> &'static str {
        "solid/no-innerhtml"
    }

    fn description(&self) -> &'static str {
        "`innerHTML` whose value may be markup the program does not write, `innerHTML` the server drops for children, text written as HTML, and React's `dangerouslySetInnerHTML`"
    }

    fn needs(&self) -> Needs {
        // `CheckCx::render` plans the module on first use, for a candidate only.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        let JSXElementName::Identifier(tag) = &opening.name else {
            return;
        };
        let tag = tag.name.as_str();
        let mut found = Found::default();
        for item in &opening.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            match &attribute.name {
                JSXAttributeName::Identifier(name) => match name.name.as_str() {
                    "innerHTML" => found.inner_html.push(attribute),
                    "dangerouslySetInnerHTML" => found.react.push(attribute),
                    "children" => found.children_attribute = true,
                    _ => {}
                },
                JSXAttributeName::NamespacedName(name) => {
                    if name.namespace.name == "prop" && name.name.name == "innerHTML" {
                        found.prop_inner_html.push(attribute);
                    }
                }
            }
        }
        if found.inner_html.is_empty() && found.prop_inner_html.is_empty() && found.react.is_empty()
        {
            return;
        }
        if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
            return;
        }
        // Ruling M (the module documentation, "Code that never runs"): the conflict and
        // `prop:innerHTML` are the browser's writes, silent where the client build never builds
        // the element; the others are printed by the server too, silent only where neither
        // build builds it.
        let client_dead = cx.dead(element.span, Build::Client);
        if client_dead && cx.dead(element.span, Build::Server) {
            return;
        }
        for attribute in &found.inner_html {
            dangerous(cx, attribute);
        }
        // `prop:innerHTML` is the client's alone: the server never writes it.
        if !client_dead {
            for attribute in &found.prop_inner_html {
                dangerous(cx, attribute);
            }
        }
        for attribute in &found.inner_html {
            not_html(cx, element, tag, attribute);
        }
        // Once per element: at most one `innerHTML` is the conflicting writer. A `<textarea>`'s
        // promoted default value is content as its children are (review 3 of lane B, F1).
        let textarea = tag.eq_ignore_ascii_case("textarea");
        if !client_dead
            && !found.inner_html.is_empty()
            && (!element.children.is_empty() || found.children_attribute || textarea)
            && !conflict(cx, element, tag, &found)
            && (!element.children.is_empty() || textarea)
        {
            overwritten(cx, element, tag, &found);
        }
        for attribute in &found.react {
            let diagnostic = cx.diagnostic(attribute.span, DANGEROUSLY_SET, Vec::new());
            cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
        }
    }
}

/// The expression an attribute's value holds (`None` for a bare one, a string, JSX or `{}`).
fn expression<'e, 'a>(attribute: &'e JSXAttribute<'a>) -> Option<&'e Expression<'a>> {
    match attribute.value.as_ref()? {
        JSXAttributeValue::ExpressionContainer(container) => container.expression.as_expression(),
        _ => None,
    }
}

/// Reports `diagnostic` on `attribute` where TypeScript does not report it (the module
/// documentation, "TypeScript"): a string written in place (a string attribute, a string or
/// plain template in braces) is a value TypeScript accepts for `innerHTML` by construction,
/// reported unless it is known to reject the attribute; any other value only where it is known
/// to accept it, or does not check the file.
fn report_accepted(cx: &mut CheckCx<'_, '_>, attribute: &JSXAttribute<'_>, diagnostic: Diagnostic) {
    let in_place = match attribute.value.as_ref() {
        Some(JSXAttributeValue::StringLiteral(_)) => true,
        Some(JSXAttributeValue::ExpressionContainer(container)) => {
            matches!(&container.expression, JSXExpression::StringLiteral(_))
                || matches!(&container.expression, JSXExpression::TemplateLiteral(template) if template.expressions.is_empty())
        }
        _ => false,
    };
    if in_place {
        cx.report_unless_rejected(&REJECTED, attribute.span, diagnostic);
    } else {
        cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
    }
}

/// `innerHTML` or `prop:innerHTML` whose value may be a string the program does not write: a
/// leaf whose value comes from elsewhere ([`Written::Dynamic`]), or, in a module opaque only
/// through inert literal evals ([`CheckCx::evals_inert`]), a value
/// read from a global in a function the module exports
/// ([`CheckCx::read_from_global`], #316). Not where the facts say nothing of where it comes
/// from ([`Written::Unknown`]: an opaque module, a leaf the constants do not fold, the
/// module's own data literal whose closure is not decided).
fn dangerous(cx: &mut CheckCx<'_, '_>, attribute: &JSXAttribute<'_>) {
    let Some(value) = expression(attribute) else {
        return;
    };
    let dangerous = match cx.written(value) {
        Written::Dynamic { .. } => true,
        Written::Unknown(Unwritten::Opaque) => cx.read_from_global(value),
        Written::Constant | Written::Unknown(Unwritten::Unfolded { .. }) => false,
    };
    if !dangerous {
        return;
    }
    let diagnostic = cx.diagnostic(attribute.span, DANGEROUS, Vec::new());
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// The value `innerHTML` holds ([`CheckCx::attribute_value`]), unknown for a quoted text the
/// compilers read apart (the module documentation, "A quoted value's text"): one holding a
/// backslash, which Babel's DOM output decodes as a JavaScript escape, or a character reference,
/// which it leaves for `innerHTML` to read; known where this compiler or the native one builds
/// the module ([`CheckCx::compiled_as_ours`]).
fn content_value(cx: &CheckCx<'_, '_>, value: &JSXAttributeValue<'_>) -> Value {
    if let JSXAttributeValue::StringLiteral(literal) = value
        && !cx.compiled_as_ours()
        && literal
            .value
            .as_str()
            .is_none_or(solid_semantic::entities::babel_property_differs)
    {
        return Value::Unknown;
    }
    cx.attribute_value(value)
}

/// A constant that holds no markup, which `textContent` writes the same.
fn not_html(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    attribute: &JSXAttribute<'_>,
) {
    let Some(value) = attribute.value.as_ref() else {
        return;
    };
    let Value::Known(constant) = content_value(cx, value) else {
        return;
    };
    if markup_text(tag, &constant) != MarkupText::Text {
        return;
    }
    let fix = (sole_final_content(cx, element, attribute) == Some(true)).then(|| {
        Suggestion::new(
            "Use `textContent`",
            vec![Edit::new(attribute.name.span(), "textContent")],
        )
    });
    let diagnostic = cx.diagnostic(attribute.span, NOT_HTML, fix.into_iter().collect());
    report_accepted(cx, attribute, diagnostic);
}

/// Whether `attribute` is the element's content in every mode, whatever the module does before
/// it is written: in the DOM its write is final ([`Fate::Final`](solid_plan::effective::Fate),
/// the render facts' confident core: a value known at compile time, written when the element
/// is built, and no code of the module that may run with the element before or after, no
/// `ref`, directive, spread or custom element anywhere in it) and the content's last writer;
/// in the DOM and on the server it is the content sink's only planned writer, kept, with no
/// JSX children and no reason that something else on the element may write it. `None` when the
/// render facts answer nothing.
fn sole_final_content(
    cx: &CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    attribute: &JSXAttribute<'_>,
) -> Option<bool> {
    let render = cx.render()?;
    let node = element.node_id();
    let dom = render.effective(node, Mode::Dom)?;
    let ContentWriter::Attribute {
        index,
        key: ContentKey::InnerHtml,
    } = dom.content.writer
    else {
        return Some(false);
    };
    if dom.attributes[index].span != attribute.span || !dom.attributes[index].is_final() {
        return Some(false);
    }
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = render.effective(node, mode)?;
        let content = render.writers(node, mode)?.of(&Sink::Content);
        let sole = matches!(content.planned, [index] if effective.attributes[*index].span == attribute.span)
            && content.kept == content.planned
            && !content.children
            && content.reasons.without(Reasons::MARKUP).is_empty();
        if !sole {
            return Some(false);
        }
    }
    Some(true)
}

/// `innerHTML` the server drops for the element's other content while the browser writes it
/// (the module documentation, "Children conflict"). Asked once per element: one pass over the
/// content writers of each mode. Whether it reported.
fn conflict(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    found: &Found<'_, '_>,
) -> bool {
    // Review 10 of lane B, B9: `main`'s conflict is kept in every build (a client-only one
    // included, where [`overwritten`] may only add a report); only the `<textarea>` reading
    // added in lane B (review 3, F1) stays out of a build with no server render.
    let client_only = cx.render_config().server_render == Known::Known(false);
    let Some(render) = cx.render() else {
        return false;
    };
    let node = element.node_id();
    let (Some(dom), Some(server)) = (
        render.effective(node, Mode::Dom),
        render.effective(node, Mode::Ssr),
    ) else {
        return false;
    };
    let (Some(dom_writers), Some(server_writers)) = (
        render.writers(node, Mode::Dom),
        render.writers(node, Mode::Ssr),
    ) else {
        return false;
    };
    let dom_content = dom_writers.of(&Sink::Content);
    let server_content = server_writers.of(&Sink::Content);
    if (dom_content.reasons | server_content.reasons).intersects(undecided()) {
        return false;
    }
    // A client's `ref` (or a directive) runs with the element once its attributes are written
    // and may write the content itself (`el.innerHTML = "<b>kid</b>"`): the contents may agree.
    if dom_content
        .reasons
        .intersects(Reasons::REF_MAY_WRITE | Reasons::DIRECTIVE)
    {
        return false;
    }
    // The parser makes an HTML element of the tag where the template writes it: not inside a
    // `<select>`, nor an `<option>` a `select` may be open around, which drop the tags of what
    // they hold, nor in foreign content.
    if render.namespace(node, Mode::Dom) != Some(Namespace::Html) {
        return false;
    }
    // The last child property the browser keeps: what it leaves as the content (a `children`
    // attribute after it is inserted beside it).
    let child_property = |index: usize| {
        let name = dom.attributes[index].name.as_str();
        matches!(
            name.strip_prefix("prop:").unwrap_or(name),
            "innerHTML" | "textContent" | "innerText"
        )
    };
    let Some(&index) = dom_content
        .kept
        .iter()
        .rev()
        .find(|&&index| child_property(index))
    else {
        return false;
    };
    let written = &dom.attributes[index];
    // The browser writes it, as the `innerHTML` property (not a bare attribute, not a value
    // that folds to `false`, which writes nothing).
    if written.name != "innerHTML"
        || written.writes.is_empty()
        || written
            .writes
            .iter()
            .any(|write| matches!(write.path, WritePath::Template))
    {
        return false;
    }
    // The server plans it and drops it.
    let dropped = server
        .attributes
        .get(index)
        .is_some_and(|planned| planned.span == written.span)
        && server_content.planned.contains(&index)
        && !server_content.kept.contains(&index);
    if !dropped {
        return false;
    }
    let Some(attribute) = found
        .inner_html
        .iter()
        .find(|attribute| attribute.span == written.span)
    else {
        return false;
    };
    let Some(value) = attribute.value.as_ref() else {
        return false;
    };
    // Only where both modes are proven to leave different content: the server's children
    // print a known markup (`children_markup`: text, bare plain elements, and expressions that
    // render nothing, which the browser's `insert` leaves alone), and every value the
    // browser's `innerHTML` can hold leaves other content (`content_differs`). Anything the
    // facts do not prove (an expression child, a component, a dynamic value, nested or
    // attributed markup, an element whose parsing is not ordinary) is silent: the contents may
    // agree.
    // A `<textarea>` (review 3 of lane B, F1): the server's markup is its RCDATA, which the
    // document's parser reads after the start tag (dropping one leading newline), and the
    // browser's `innerHTML` parses its value as the element's RCDATA: the texts decide.
    let textarea = tag.eq_ignore_ascii_case("textarea") && !client_only;
    let server_text = if textarea {
        let compiled_as_ours = cx.compiled_as_ours();
        let Some(text) = server_writers
            .textarea_text()
            .filter(|text| compiled_as_ours || !text.compiler_dependent)
            .and_then(|text| text.server.as_deref())
            .and_then(solid_html::content::rcdata_text)
        else {
            return false;
        };
        // No text, nothing the write overwrites: the element is as empty as a childless one.
        let text = text.strip_prefix('\n').map_or(text.clone(), str::to_owned);
        if text.is_empty() {
            return false;
        }
        Some(text)
    } else {
        None
    };
    let markup = match server_writers.children_markup() {
        ChildrenMarkup::Markup(markup) => markup,
        _ if textarea => Box::default(),
        _ => return false,
    };
    let differs = |constant: &Const| match &server_text {
        Some(server) => rcdata_value(constant).is_some_and(|value| value != *server),
        None => {
            content_differs(tag, constant, &markup) == Some(true)
                && !rebuilt_wrapper_may_agree(tag, constant, &markup)
        }
    };
    let proven = match content_value(cx, value) {
        Value::Known(constant) => differs(&constant),
        Value::OneOf(constants) => constants.iter().all(differs),
        Value::Dynamic(_) | Value::Unknown => false,
    };
    if !proven {
        return false;
    }
    let message = if server_content.children {
        format!(
            "The innerHTML attribute should not be used on an element with child elements; they will be overwritten. On <{tag}> the browser writes innerHTML over the children, while server rendering drops innerHTML and writes the children, unescaped."
        )
    } else {
        format!(
            "The innerHTML attribute should not be used on an element with a `children` attribute after it. On <{tag}> the browser writes innerHTML, while server rendering drops innerHTML and writes only the `children`, unescaped."
        )
    };
    let diagnostic = cx.diagnostic(attribute.span, message, Vec::new());
    report_accepted(cx, attribute, diagnostic);
    true
}

/// `innerHTML` that replaces the element's static JSX children in a client-only build (the
/// module documentation, "Children overwritten"): the children never show. Asked once per
/// element where [`conflict`] did not report.
fn overwritten(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    found: &Found<'_, '_>,
) {
    // A client-only build: the DOM's output, which never hydrates and has no server render
    // (whose markup a hydrating client adopts instead of its template).
    // Review 10 of lane B, B8: the compiler attested (this one, or the native `@solidjs/compiler`
    // at the release read: no Babel configuration, `RenderConfig::native_compiler`); a Babel
    // plugin may write the element otherwise.
    let config = cx.render_config();
    if config.generate != Known::Known(OutputMode::Dom)
        || config.hydratable != Known::Known(false)
        || config.server_render != Known::Known(false)
        || !cx.compiled_as_ours()
    {
        return;
    }
    // A `<textarea>` is raw text (RCDATA) to both parsers: their decoded texts decide (review 3 of lane B, F1).
    let textarea = tag.eq_ignore_ascii_case("textarea");
    if !ordinary_content(tag) && !textarea {
        return;
    }
    let Some(render) = cx.render() else {
        return;
    };
    let node = element.node_id();
    let (Some(dom), Some(writers)) = (
        render.effective(node, Mode::Dom),
        render.writers(node, Mode::Dom),
    ) else {
        return;
    };
    let content = writers.of(&Sink::Content);
    if content
        .reasons
        .intersects(undecided() | Reasons::REF_MAY_WRITE | Reasons::DIRECTIVE)
    {
        return;
    }
    if render.namespace(node, Mode::Dom) != Some(Namespace::Html) {
        return;
    }
    // The `innerHTML` property is the content's last writer, final (a value known at compile
    // time, written when the element is built, nothing of the module's that may run with the
    // element before or after it), written by the element's code once its template is cloned:
    // the render facts know that writer beside the JSX children only where the fresh client's
    // template holds them all, static (the compiler's output: they are cloned, then
    // `_el$.innerHTML = …` replaces them).
    let ContentWriter::Attribute {
        index,
        key: ContentKey::InnerHtml,
    } = dom.content.writer
    else {
        return;
    };
    let written = &dom.attributes[index];
    if written.name != "innerHTML"
        || !written.is_final()
        || written.writes.is_empty()
        || written
            .writes
            .iter()
            .any(|write| matches!(write.path, WritePath::Template))
    {
        return;
    }
    // The children are all static: the template holds them, and the write replaces them. A
    // `<textarea>`'s are its RCDATA text as the compiler writes it, or its promoted default
    // value (review 3 of lane B, F1), compared below as the parser decodes it.
    let rcdata = if textarea {
        let compiled_as_ours = cx.compiled_as_ours();
        let Some(text) = writers
            .textarea_text()
            .filter(|text| compiled_as_ours || !text.compiler_dependent)
            .and_then(|text| solid_html::content::rcdata_text(&text.template))
        else {
            return;
        };
        // No text, nothing the write overwrites: the element is as empty as a childless one.
        let text = text.strip_prefix('\n').map_or(text.clone(), str::to_owned);
        if text.is_empty() {
            return;
        }
        Some(text)
    } else {
        None
    };
    let children = match (&rcdata, writers.static_children()) {
        (Some(_), _) => "",
        (None, Some(children)) => children,
        (None, None) => return,
    };
    let Some(attribute) = found
        .inner_html
        .iter()
        .find(|attribute| attribute.span == written.span)
    else {
        return;
    };
    let Some(value) = attribute.value.as_ref() else {
        return;
    };
    // The template's parser reads the children after the element's start tag, where a `<pre>`,
    // a `<listing>` or a `<textarea>` drops one leading newline (HTML's "in body" start tags);
    // `innerHTML`'s fragment parse in the element has no start tag and keeps it (review B4:
    // `<pre innerHTML="<b>x</b>">{"\n"}<b>x</b></pre>` leaves one tree; `innerHTML={"\n<b>x</b>"}`
    // another). `static_children` holds no `\r` and no reference: only a raw `\n` is a newline.
    let children = if ["pre", "listing", "textarea"]
        .iter()
        .any(|name| tag.eq_ignore_ascii_case(name))
    {
        children.strip_prefix('\n').unwrap_or(children)
    } else {
        children
    };
    // Every value leaves another tree than the children (`same_tree`, the fragment parser in
    // the element): what was there is gone, not rewritten the same.
    let differs = |constant: &Const| {
        if let Some(template) = &rcdata {
            return rcdata_value(constant).is_some_and(|value| value != *template);
        }
        let text = match constant {
            Const::Null => "",
            Const::Undefined => "undefined",
            Const::String(text) => &**text,
            Const::Number(_) | Const::Bool(_) | Const::Array(_) => return false,
        };
        matches!(
            solid_html::content::same_tree(solid_html::content::Context::html(tag), text, children),
            solid_html::content::Tree::Differs
        )
    };
    let proven = match content_value(cx, value) {
        Value::Known(constant) => differs(&constant),
        Value::OneOf(constants) => constants.iter().all(differs),
        Value::Dynamic(_) | Value::Unknown => false,
    };
    if !proven {
        return;
    }
    let message = format!(
        "The innerHTML attribute should not be used on an element with child elements; they will be overwritten. On <{tag}> the browser's innerHTML replaces the children, which never show."
    );
    let diagnostic = cx.diagnostic(attribute.span, message, Vec::new());
    report_accepted(cx, attribute, diagnostic);
}

/// The text `constant`, written as a `<textarea>`'s `innerHTML`, leaves: its RCDATA decoded
/// (`solid_html::content::rcdata_text`; the fragment parse has no start tag, so a leading
/// newline stays). `None` for a value whose text JavaScript computes or the parser may read
/// otherwise.
fn rcdata_value(constant: &Const) -> Option<String> {
    let text = match constant {
        Const::Null => "",
        Const::Undefined => "undefined",
        Const::String(text) => &**text,
        Const::Number(_) | Const::Bool(_) | Const::Array(_) => return None,
    };
    solid_html::content::rcdata_text(text)
}

/// The formatting elements the tree builder keeps in its list of active formatting elements,
/// and rebuilds ("reconstruct the active formatting elements") where one was closed by another
/// element's end tag without its own (HTML's "in body" insertion mode).
const FORMATTING: [&str; 14] = [
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];

/// #236: whether the server's children, parsed in the document where the element is, may build
/// what `value` builds after all. Raw markup written earlier in the document (an `innerHTML` the
/// server writes, in this module or in any other one rendered before it) can leave a formatting
/// element closed by another's end tag but still in the list of active formatting elements; the
/// parser rebuilds a copy of it (with its attributes) before the first text or phrasing start tag
/// it inserts. The start tag of an element of `DIFFERS_IN` that is not phrasing (`div`, `p`,
/// `section`, a heading...) rebuilds nothing, so the copy wraps the element's children: the
/// server's markup `x` builds `<b>x</b>`. A phrasing element's own start tag rebuilds the copy
/// around the element, whose children it then leaves alone (every entry is open again). In
/// [`content_differs`]' grammar (one level of bare plain phrasing elements) the value can only
/// build that wrapped tree as one bare formatting element holding exactly the children's text,
/// so that shape, and only it, is not proven to differ. Linear in the texts.
fn rebuilt_wrapper_may_agree(tag: &str, value: &Const, markup: &str) -> bool {
    if solid_plan::effective::print::PLAIN_PHRASING.contains(&tag) {
        return false;
    }
    let Const::String(value) = value else {
        return false;
    };
    if markup.contains('<') {
        return false;
    }
    FORMATTING.iter().any(|name| {
        value
            .strip_prefix('<')
            .and_then(|rest| rest.strip_prefix(name))
            .and_then(|rest| rest.strip_prefix('>'))
            .and_then(|rest| rest.strip_suffix('>'))
            .and_then(|rest| rest.strip_suffix(name))
            .and_then(|rest| rest.strip_suffix("</"))
            .is_some_and(|inner| inner == markup)
    })
}
