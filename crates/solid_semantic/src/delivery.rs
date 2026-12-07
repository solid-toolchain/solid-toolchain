//! Fact M2, events never delivered ([`Delivery`]): the event handler attributes on native
//! elements whose event the user agent can never deliver, in the shapes the HTML standard (and
//! Solid 2.0.4's runtime) decides, before the render facts confirm what the element is built
//! with (`solid_check`'s `CheckCx::never_delivered`, which reads this walk's [`Candidate`]s).
//!
//! A handler is an attribute of a native element whose name, lowercased, is `on` and an event:
//! Solid's listener (`onClick`, delegated or not) or an inline handler the compiler writes as an
//! attribute (`onclick`). A [`Candidate`] names one basis; it holds only where its premises do.
//!
//! - **Disabled** (`click` only): on a `button`, `input`, `select` or `textarea` with a
//!   `disabled` attribute of its own, or inside a `fieldset` with one, through native element
//!   children written in place, other than through that fieldset's `legend` child (HTML's
//!   "actually disabled": the first legend's descendants stay enabled; any legend child is
//!   taken for the first). HTML: "A form control that is disabled must prevent any click events
//!   that are queued on the user interaction task source from being dispatched on the element";
//!   `click()` returns at once on one, and implicit submission fires no click at a disabled
//!   default button. Not the other mouse and pointer events (Chrome dispatches `mousemove`,
//!   `mouseover` and the pointer events to a disabled control), not `option`, `optgroup` or
//!   `fieldset` itself. The control has no element children (a click on a child may be
//!   dispatched there and bubble), no `id` (a `label for` elsewhere), and no `label` around it
//!   in place (label activation clicks its control). Under Solid's default delegation the
//!   runtime adds its own guard: `eventHandler` skips a node whose `disabled` is true, whatever
//!   dispatched the event.
//! - **Inert**: an element with an `inert` attribute, its own or an ancestor's through native
//!   element children written in place, with no `dialog` or `popover` element on the way (the
//!   top layer is not trusted to keep it): HTML's inert node is absent "for the purposes of
//!   targeting user interaction events", hit-testing as `pointer-events: none`, and it is not
//!   focusable. For [`USER_EVENTS`] only: pointer, mouse, touch, wheel, keyboard and focus
//!   events (not `input`, `change` or `beforeinput`, which autofill may fire, nor drag and
//!   clipboard events). Inertness keeps the user's own targeting away, not the clicks an
//!   activation behaviour fires (verified in Chrome): implicit submission clicks a form's
//!   default button, inert or not (HTML skips only a disabled one), a `label` (around it, or
//!   `for` from anywhere) clicks its control, an access key its element, and an image map's
//!   click lands on an `area` whatever is inert. So the handler's whole subtree must be known
//!   (text and native elements written in place: an expression, a component, a `children`,
//!   `innerHTML` or `outerHTML` attribute, its `prop:` form included, may hold anything), with
//!   no `area`, `dialog` or `popover` element in it for any event (a modal
//!   dialog, opened by a `commandfor` button with no code, or a popover leaves inertness, and
//!   its events bubble to the inert ancestors' handlers), and, for `click`, no labelable element
//!   (`button`, `input`, `meter`, `output`, `progress`, `select`, `textarea`) and no
//!   `accesskey` in it; nothing inside a `map`, nor an `area` itself. A fullscreened
//!   descendant escapes too (`requestFullscreen` is code: [`REACH`], or the premise's), and a
//!   pointer lock targets every mouse event at its element, inert or not (`requestPointerLock`,
//!   verified in Chrome). CSS's `interactivity: auto` does not undo an `inert` (CSS UI 4;
//!   Chrome ships it).
//! - **Never mounted**: a native element at the root of JSX that is discarded (the initializer
//!   of a `const` or `let` binding nothing reads, not exported, or an expression statement), or
//!   one of its element children written in place: nothing inserts it, so no user interaction
//!   reaches it. For [`USER_EVENTS`] only (a detached `img` still loads).
//!
//! **Placed** (every basis): the element's JSX root is left where it is written, so its subtree
//! stays as written. The root is returned (a `return`, an arrow's body, through `?:`, `&&`,
//! `||`, `??`, parentheses and TypeScript wrappers), a JSX child in place (of a fragment or a
//! component, an expression child), an expression statement, or the initializer of a binding,
//! not exported, every read of which is one of those (`{d}`, `return d`). Anywhere else its
//! value is handed to code that may append to it, mount a portal into it (`<Portal mount={d}>`),
//! `insert` or `render` into it, or fullscreen a descendant: an argument, an attribute's value,
//! an alias, a member's object (`d.append(x)`), an array. A root inside another's value goes
//! where both go. A function's caller may still move what it returns (a `Range`'s `insertNode`,
//! `surroundContents` or `extractContents`, whose fragment Solid inserts): those are [`REACH`].
//!
//! **Reached** ([`Delivery::reached`]): every answer is withheld where code of the module may reach
//! an element (dispatch an event at it, `click()` it, clear its attribute, move it): a `ref` on any
//! element, a spread on a native element (it may hold a `ref`), `this` anywhere (a handler's
//! receiver), a `for … in` (an event's keys), a name of [`REACH`] anywhere (a reference, a member,
//! a key, a string: `document`, `target`, `parentNode`, `click`, `dispatchEvent`,
//! `removeAttribute`, `form`, `append`, `insertBefore`, `attachShadow`, `innerHTML`,
//! `requestFullscreen`, `Portal`, `insert`, `render`, ...) or one starting with `$$` (Solid's
//! delegated handler on the node), a member `disabled` or `inert` written (a JSX value is its
//! element: `b.disabled = false`, ``b[`inert`] = false``, `b[k as "disabled"] = false` with `const
//! k = "disabled"`) or one under a computed key that is no string, expression-free template, number
//! or `const` binding of one, and a native element's handler other than a function written in
//! place, or a binding the module declares once and never writes holding one (a function
//! declaration, a `const` function), whose parameters are plain names read only as `p.name` (an
//! event handed to other code, or a bound `[handler, data]`, reaches its target); its target's data
//! (`e.currentTarget.value`, [`TARGET_DATA`]) is no element. A component's handler prop is the
//! component's to call: what it hands it is an element of this module only through code these rules
//! see, or the premise's. `CheckCx::never_delivered` adds F4 (`Intrinsics`): the module reaches no
//! global object nor code from a string, and replaces no listener or DOM built-in (`Object.assign`
//! and the other writers of route 5 included). Code in other modules is the premise's (ruling
//! U-dom: other modules' code does not touch this module's elements): it does not reach the element
//! (a library that resolves `children` to nodes and edits them, a test that dispatches events, a
//! `requestFullscreen` on a descendant). Left to the premise, as F4 leaves it: a property name
//! built at run time from no string the module spells (`e["tar" + "get"]`).
//!
//! **Cost.** One walk of the module, constant work per node, then one pass over the handlers'
//! parameters' references and one over each holding binding's; the candidates sorted once.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

/// The events no user interaction targets at an inert or detached element (the module
/// documentation).
pub const USER_EVENTS: &[&str] = &[
    "auxclick",
    "blur",
    "click",
    "contextmenu",
    "dblclick",
    "focus",
    "focusin",
    "focusout",
    "keydown",
    "keypress",
    "keyup",
    "mousedown",
    "mouseenter",
    "mouseleave",
    "mousemove",
    "mouseout",
    "mouseover",
    "mouseup",
    "pointerdown",
    "pointerenter",
    "pointerleave",
    "pointermove",
    "pointerout",
    "pointerover",
    "pointerup",
    "touchend",
    "touchmove",
    "touchstart",
    "wheel",
];

/// The names through which code reaches an element, dispatches at one or changes what the
/// facts read of one (an attribute, its place): anywhere in the module, they withhold every
/// answer. So does a name starting with `$$` or `_$$` (Solid's delegated handler, a property of
/// the node).
pub const REACH: &[&str] = &[
    "Portal",
    "activeElement",
    "after",
    "anchorNode",
    "append",
    "appendChild",
    "assignedElements",
    "assignedNodes",
    "assignedSlot",
    "attachShadow",
    "attributes",
    "baseNode",
    "before",
    "cells",
    "childNodes",
    "children",
    "click",
    "closest",
    "commandForElement",
    "commonAncestorContainer",
    "contentDocument",
    "control",
    "currentTarget",
    "dispatchEvent",
    "document",
    "elementFromPoint",
    "elements",
    "elementsFromPoint",
    "endContainer",
    "event",
    "explicitOriginalTarget",
    "extractContents",
    "extentNode",
    "fireEvent",
    "firstChild",
    "firstElementChild",
    "focusNode",
    "form",
    "frameElement",
    "fromElement",
    "getAttributeNode",
    "getAttributeNodeNS",
    "getElementById",
    "getElementsByClassName",
    "getElementsByName",
    "getElementsByTagName",
    "getElementsByTagNameNS",
    "getRangeAt",
    "getRootNode",
    "getTargetRanges",
    "host",
    "hydrate",
    "innerHTML",
    "insert",
    "insertAdjacentElement",
    "insertAdjacentHTML",
    "insertBefore",
    "insertNode",
    "labels",
    "lastChild",
    "lastElementChild",
    "list",
    "moveBefore",
    "mozRequestFullScreen",
    "mozRequestPointerLock",
    "nextElementSibling",
    "nextSibling",
    "offsetParent",
    "options",
    "originalTarget",
    "outerHTML",
    "ownerDocument",
    "parentElement",
    "parentNode",
    "popoverTargetElement",
    "prepend",
    "previousElementSibling",
    "previousSibling",
    "querySelector",
    "querySelectorAll",
    "rangeParent",
    "relatedTarget",
    "removeAttribute",
    "removeAttributeNS",
    "removeAttributeNode",
    "render",
    "replaceChild",
    "replaceChildren",
    "replaceWith",
    "requestFullscreen",
    "requestPointerLock",
    "rows",
    "selectedOptions",
    "setAttribute",
    "setAttributeNS",
    "setAttributeNode",
    "setAttributeNodeNS",
    "setHTML",
    "setHTMLUnsafe",
    "setPointerCapture",
    "shadowRoot",
    "showModal",
    "showPopover",
    "srcElement",
    "startContainer",
    "surroundContents",
    "tBodies",
    "target",
    "toElement",
    "toggleAttribute",
    "togglePopover",
    "webkitRequestFullscreen",
    "webkitRequestPointerLock",
];

/// What a handler may read of its event's target (`e.currentTarget.value`): data, no element.
pub const TARGET_DATA: &[&str] = &[
    "checked",
    "dataset",
    "files",
    "id",
    "name",
    "selectedIndex",
    "type",
    "validationMessage",
    "validity",
    "value",
    "valueAsDate",
    "valueAsNumber",
];

/// The elements some activation behaviour clicks with no click on them (`Subtree::activated`):
/// HTML's labelable elements, and `button` and `input` for implicit submission.
const ACTIVATED: &[&str] = &[
    "button", "input", "meter", "output", "progress", "select", "textarea",
];

/// The controls a `disabled` keeps clicks from.
const CONTROLS: &[&str] = &["button", "input", "select", "textarea"];

/// One basis on which the handler at `attribute` is never delivered, for the render facts to
/// confirm: `source`, the static attribute it rests on (`disabled`, `inert`: its element and
/// the attribute's span), `None` for a discarded root; `tree`, whether the handler's element
/// must be in its root's tree as written (an ancestor's attribute, a discarded root).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub attribute: u32,
    pub element: NodeId,
    pub source: Option<(NodeId, Span)>,
    pub tree: bool,
}

/// The module's candidates (the module documentation).
#[derive(Debug, Default)]
pub struct Delivery {
    reached: bool,
    candidates: Vec<Candidate>,
}

impl Delivery {
    /// One walk of `program`.
    pub fn find(program: &Program<'_>, scoping: &Scoping) -> Delivery {
        let mut walk = Walk {
            scoping,
            reached: false,
            candidates: Vec::new(),
            holder: Holder::Placed,
            sites: FxHashMap::default(),
            placed: FxHashSet::default(),
            parent: None,
            subtree: Subtree::default(),
            keys: Vec::new(),
            strings: FxHashMap::default(),
            discarded: FxHashSet::default(),
            exported: FxHashSet::default(),
            members: FxHashSet::default(),
            params: Vec::new(),
            named: FxHashSet::default(),
            functions: FxHashMap::default(),
        };
        walk.visit_program(program);
        // A named handler: a function the module declares once and never writes.
        for symbol in std::mem::take(&mut walk.named) {
            solid_kernel::work::tick();
            let written = scoping.get_resolved_references(symbol).any(|reference| {
                solid_kernel::work::tick();
                reference.is_write()
            });
            match walk.functions.get(&symbol) {
                Some(Some(params))
                    if !written && scoping.symbol_redeclarations(symbol).is_empty() =>
                {
                    walk.params.extend(params.iter().copied());
                }
                _ => walk.reached = true,
            }
        }
        // A key written must resolve to a `const` string other than `disabled` and `inert`.
        if walk
            .keys
            .iter()
            .any(|symbol| walk.strings.get(symbol) != Some(&false))
        {
            walk.reached = true;
        }
        let members = &walk.members;
        if !walk.params.iter().all(|symbol| {
            scoping
                .get_resolved_reference_ids(*symbol)
                .iter()
                .all(|reference| {
                    solid_kernel::work::tick();
                    members.contains(reference)
                })
        }) {
            walk.reached = true;
        }
        // An element is left as written only where its root is placed: a binding holding it is
        // read nowhere else (not exported).
        let mut bindings = FxHashMap::default();
        let mut candidates: Vec<Candidate> = Vec::new();
        for (candidate, holder) in std::mem::take(&mut walk.candidates) {
            let placed = match holder {
                Holder::Placed => true,
                Holder::Loose => false,
                Holder::Binding(symbol) => *bindings.entry(symbol).or_insert_with(|| {
                    !walk.exported.contains(&symbol)
                        && scoping
                            .get_resolved_reference_ids(symbol)
                            .iter()
                            .all(|reference| {
                                solid_kernel::work::tick();
                                walk.placed.contains(reference)
                            })
                }),
            };
            if placed {
                candidates.push(candidate);
            }
        }
        candidates.sort_by_key(|candidate| candidate.attribute);
        Delivery {
            reached: walk.reached,
            candidates,
        }
    }

    /// Nothing proven (a module too deep to walk).
    pub fn unknown() -> Delivery {
        Delivery {
            reached: true,
            candidates: Vec::new(),
        }
    }

    /// Whether code of the module may reach an element (the module documentation): no
    /// candidate holds.
    pub fn reached(&self) -> bool {
        self.reached
    }

    /// The candidates of the handler attribute starting at `attribute`; none where
    /// [`Delivery::reached`].
    pub fn at(&self, attribute: u32) -> &[Candidate] {
        if self.reached {
            return &[];
        }
        let from = self
            .candidates
            .partition_point(|candidate| candidate.attribute < attribute);
        let to = self
            .candidates
            .partition_point(|candidate| candidate.attribute <= attribute);
        &self.candidates[from..to]
    }
}

/// What a native element hands its element children written in place.
#[derive(Clone, Copy)]
struct Context {
    node: NodeId,
    /// The nearest `fieldset` with `disabled`, and its attribute.
    fieldset: Option<(NodeId, Span)>,
    /// The nearest `inert`, with no `dialog` or `popover` element since.
    inert: Option<(NodeId, Span)>,
    label: bool,
    discarded: bool,
    /// Inside a `map`: its areas take clicks on an image, whatever is inert.
    map: bool,
}

/// What an element's subtree may hold, as written (anything not text nor a native element
/// written in place may hold anything).
#[derive(Clone, Copy, Default)]
struct Subtree {
    /// An `area` (an image map's clicks land on it, inert or not), a `dialog` or an element
    /// with `popover` (a modal dialog or a popover leaves the inertness around it, and its
    /// events bubble through the inert ancestors).
    escapes: bool,
    /// An element some activation behaviour clicks without a user's click on it: a labelable
    /// one (a `label` anywhere, `for` or around it), a `button` or `input` (implicit
    /// submission's default button), one with an `accesskey`.
    activated: bool,
}

/// Where a JSX root's value goes: only an element left where it is written keeps its subtree as
/// written (a value handed to other code may get content appended, a portal, a fullscreen
/// descendant).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// Returned (a `return`, an arrow's body), a JSX child in place (of a fragment, a
    /// component, an expression child), an expression statement.
    Placed,
    /// A binding's initializer: placed where every read of the binding is.
    Binding(SymbolId),
    /// Anywhere else: an argument, an attribute's value, a property, an array.
    Loose,
}

impl Holder {
    /// A root inside another's value (in an attribute, a child function) goes where both go.
    fn within(self, outer: Holder) -> Holder {
        match (outer, self) {
            (Holder::Placed, own) | (own, Holder::Placed) => own,
            (Holder::Binding(a), Holder::Binding(b)) if a == b => Holder::Binding(a),
            _ => Holder::Loose,
        }
    }
}

struct Walk<'s> {
    scoping: &'s Scoping,
    reached: bool,
    /// Each candidate with where its root goes.
    candidates: Vec<(Candidate, Holder)>,
    /// Where the JSX root being visited goes.
    holder: Holder,
    /// Where each JSX root (by its start) goes, set where its position is seen.
    sites: FxHashMap<u32, Holder>,
    /// The references placed (returned, a JSX child in place).
    placed: FxHashSet<ReferenceId>,
    /// Set just before a native element's element child is visited.
    parent: Option<Context>,
    /// The bindings written members' computed keys name.
    keys: Vec<SymbolId>,
    /// The `const` bindings a string initializes: whether it is `disabled` or `inert`.
    strings: FxHashMap<SymbolId, bool>,
    /// What the element last visited holds ([`Subtree`]).
    subtree: Subtree,
    /// The JSX roots whose value nothing reads.
    discarded: FxHashSet<NodeId>,
    /// The bindings an `export` declares.
    exported: FxHashSet<SymbolId>,
    /// The references read as a static member's object.
    members: FxHashSet<ReferenceId>,
    /// The handlers' parameters.
    params: Vec<SymbolId>,
    /// The bindings native elements' handlers name (`onClick={handle}`).
    named: FxHashSet<SymbolId>,
    /// Each function declaration's, or `const` initialized with a function's, parameters, when
    /// they are plain names.
    functions: FxHashMap<SymbolId, Option<Vec<SymbolId>>>,
}

fn handler_event(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    (lower.len() > 2 && lower.starts_with("on")).then(|| lower[2..].to_owned())
}

/// A function's parameters when they are all plain names.
fn plain_params(params: &FormalParameters<'_>) -> Option<Vec<SymbolId>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.symbol_id()),
            _ => None,
        })
        .collect()
}

fn discarded_root(expression: &Expression<'_>) -> Option<NodeId> {
    match expression.without_parentheses() {
        Expression::JSXElement(element) => Some(element.node_id.get()),
        _ => None,
    }
}

impl Walk<'_> {
    /// The JSX roots (and, when placed, the references) `expression`'s value may be.
    fn place(&mut self, expression: &Expression<'_>, holder: Holder) {
        match expression.get_inner_expression() {
            Expression::JSXElement(element) => {
                self.sites.insert(element.span.start, holder);
            }
            Expression::JSXFragment(fragment) => {
                self.sites.insert(fragment.span.start, holder);
            }
            Expression::ConditionalExpression(it) => {
                self.place(&it.consequent, holder);
                self.place(&it.alternate, holder);
            }
            Expression::LogicalExpression(it) => {
                self.place(&it.left, holder);
                self.place(&it.right, holder);
            }
            Expression::SequenceExpression(it) => {
                if let Some(last) = it.expressions.last() {
                    self.place(last, holder);
                }
            }
            Expression::Identifier(id) if holder == Holder::Placed => {
                if let Some(reference) = id.reference_id.get() {
                    self.placed.insert(reference);
                }
            }
            _ => {}
        }
    }

    /// A JSX child of a fragment, a component, or an expression child: in place.
    fn place_child(&mut self, child: &JSXChild<'_>) {
        match child {
            JSXChild::Element(element) => {
                self.sites.insert(element.span.start, Holder::Placed);
            }
            JSXChild::Fragment(fragment) => {
                self.sites.insert(fragment.span.start, Holder::Placed);
            }
            JSXChild::ExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression() {
                    self.place(expression, Holder::Placed);
                }
            }
            _ => {}
        }
    }

    /// Entering a JSX root at `start`: where it goes, within where the enclosing root goes.
    fn enter_root(&mut self, start: u32) -> Holder {
        let own = self.sites.remove(&start).unwrap_or(Holder::Loose);
        let outer = self.holder;
        self.holder = own.within(outer);
        outer
    }

    fn reach_name(&mut self, name: &str) {
        if REACH.contains(&name) || name.starts_with("$$") || name.starts_with("_$$") {
            self.reached = true;
        }
    }

    /// A native element's handler: a function written in place, or a binding of one, whose
    /// parameters are plain names (each then read only as a static member's object).
    fn handler_value(&mut self, value: Option<&JSXAttributeValue<'_>>) {
        let Some(value) = value else { return };
        let JSXAttributeValue::ExpressionContainer(container) = value else {
            self.reached = true;
            return;
        };
        let Some(expression) = container.expression.as_expression() else {
            return;
        };
        let params = match expression.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => plain_params(&arrow.params),
            Expression::FunctionExpression(function) => plain_params(&function.params),
            Expression::Identifier(id) => {
                match id
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                {
                    Some(symbol) => {
                        self.named.insert(symbol);
                    }
                    None => self.reached = true,
                }
                return;
            }
            _ => None,
        };
        match params {
            Some(params) => self.params.extend(params),
            None => self.reached = true,
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn visit_export_declaration(&mut self, it: &ExportDeclaration<'a>) {
        if let Declaration::VariableDeclaration(declaration) = &it.declaration {
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                    self.exported.insert(id.symbol_id());
                }
            }
        }
        walk::walk_export_declaration(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if it.is_declaration()
            && let Some(id) = &it.id
        {
            self.functions
                .insert(id.symbol_id(), plain_params(&it.params));
        }
        walk::walk_function(self, it, flags);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if matches!(
            it.kind,
            VariableDeclarationKind::Const | VariableDeclarationKind::Let
        ) {
            for declarator in &it.declarations {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                {
                    self.place(init, Holder::Binding(id.symbol_id()));
                }
                if it.kind == VariableDeclarationKind::Const
                    && let BindingPattern::BindingIdentifier(id) = &declarator.id
                {
                    let params = match declarator
                        .init
                        .as_ref()
                        .map(Expression::without_parentheses)
                    {
                        Some(Expression::ArrowFunctionExpression(arrow)) => {
                            Some(plain_params(&arrow.params))
                        }
                        Some(Expression::FunctionExpression(function)) => {
                            Some(plain_params(&function.params))
                        }
                        _ => None,
                    };
                    if let Some(params) = params {
                        self.functions.insert(id.symbol_id(), params);
                    }
                    if let Some(Key::Text(text)) = declarator.init.as_ref().map(computed_key) {
                        self.strings
                            .insert(id.symbol_id(), matches!(text, "disabled" | "inert"));
                    }
                }
                let unread = matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                    if !self.exported.contains(&id.symbol_id())
                        && self.scoping.get_resolved_reference_ids(id.symbol_id()).is_empty());
                if unread && let Some(root) = declarator.init.as_ref().and_then(discarded_root) {
                    self.discarded.insert(root);
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        if let Some(root) = discarded_root(&it.expression) {
            self.discarded.insert(root);
        }
        self.place(&it.expression, Holder::Placed);
        walk::walk_expression_statement(self, it);
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        if let Some(argument) = &it.argument {
            self.place(argument, Holder::Placed);
        }
        walk::walk_return_statement(self, it);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if let Some(body) = it.get_expression() {
            self.place(body, Holder::Placed);
        }
        walk::walk_arrow_function_expression(self, it);
    }

    fn visit_jsx_fragment(&mut self, it: &JSXFragment<'a>) {
        let outer = self.enter_root(it.span.start);
        for child in &it.children {
            self.place_child(child);
        }
        walk::walk_jsx_fragment(self, it);
        self.holder = outer;
        self.subtree = Subtree {
            escapes: true,
            activated: true,
        };
    }

    fn visit_jsx_element(&mut self, it: &JSXElement<'a>) {
        let parent = self.parent.take();
        let outer = parent.is_none().then(|| self.enter_root(it.span.start));
        let node = it.node_id.get();
        let opening = &it.opening_element;
        let mut native = None;
        if let JSXElementName::Identifier(name) = &opening.name
            && name.name.starts_with(|c: char| c.is_ascii_lowercase())
            && !name.name.contains('-')
        {
            native = Some(name.name.as_str());
        }
        let mut context = None;
        let mut own = Subtree::default();
        let mut inert_handlers = Vec::new();
        if let Some(tag) = native {
            // HTML's parser lowercases tag and attribute names.
            let tag = tag.to_ascii_lowercase();
            let tag = tag.as_str();
            let (mut disabled, mut inert, mut id, mut popover) = (None, None, false, false);
            let mut accesskey = false;
            // Content not written in place (Solid inserts a `children` value, sets markup).
            let mut content = false;
            for item in &opening.attributes {
                match item {
                    JSXAttributeItem::SpreadAttribute(_) => self.reached = true,
                    JSXAttributeItem::Attribute(attribute) => {
                        // `prop:popover`, `prop:innerHTML`, `prop:inert`: as the property.
                        if let JSXAttributeName::NamespacedName(name) = &attribute.name {
                            match name.name.name.to_ascii_lowercase().as_str() {
                                "popover" => popover = true,
                                "disabled" | "inert" => self.reached = true,
                                "children" | "innerhtml" | "outerhtml" => content = true,
                                _ => {}
                            }
                        }
                        if let JSXAttributeName::Identifier(name) = &attribute.name {
                            if handler_event(&name.name).is_some() {
                                self.handler_value(attribute.value.as_ref());
                            }
                            accesskey |= name.name.eq_ignore_ascii_case("accesskey");
                            match name.name.to_ascii_lowercase().as_str() {
                                "disabled" => disabled = Some(attribute.span),
                                "inert" => inert = Some(attribute.span),
                                "id" => id = true,
                                "popover" => popover = true,
                                "children" | "innerhtml" | "outerhtml" => content = true,
                                _ => {}
                            }
                        }
                    }
                }
            }
            let fieldset = if tag == "fieldset"
                && let Some(span) = disabled
            {
                Some((node, span))
            } else {
                parent.and_then(|parent| match parent.fieldset {
                    Some((fieldset, _)) if fieldset == parent.node && tag == "legend" => None,
                    other => other,
                })
            };
            let here = Context {
                node,
                fieldset,
                inert: if tag == "dialog" || popover {
                    None
                } else if let Some(span) = inert {
                    Some((node, span))
                } else {
                    parent.and_then(|parent| parent.inert)
                },
                label: tag == "label" || parent.is_some_and(|parent| parent.label),
                discarded: parent.map_or(self.discarded.contains(&node), |parent| parent.discarded),
                map: tag == "map" || parent.is_some_and(|parent| parent.map),
            };
            let control = CONTROLS.contains(&tag)
                && !id
                && !content
                && !here.label
                && it
                    .children
                    .iter()
                    .all(|child| matches!(child, JSXChild::Text(_)));
            for item in &opening.attributes {
                let JSXAttributeItem::Attribute(attribute) = item else {
                    continue;
                };
                let JSXAttributeName::Identifier(name) = &attribute.name else {
                    continue;
                };
                let Some(event) = handler_event(&name.name) else {
                    continue;
                };
                let holder = self.holder;
                let mut push = |source, tree| {
                    self.candidates.push((
                        Candidate {
                            attribute: attribute.span.start,
                            element: node,
                            source,
                            tree,
                        },
                        holder,
                    ));
                };
                if event == "click" && control {
                    if let Some(span) = disabled {
                        push(Some((node, span)), false);
                    }
                    if let Some(fieldset) = here.fieldset.filter(|(at, _)| *at != node) {
                        push(Some(fieldset), true);
                    }
                }
                if USER_EVENTS.contains(&event.as_str()) {
                    if let Some(inert) = here.inert
                        && !here.map
                        && tag != "area"
                    {
                        inert_handlers.push((attribute.span.start, event == "click", inert));
                    }
                    if here.discarded {
                        push(None, true);
                    }
                }
            }
            own = Subtree {
                escapes: tag == "area" || tag == "dialog" || popover || content,
                activated: ACTIVATED.contains(&tag) || accesskey || content,
            };
            context = Some(here);
        }
        self.visit_jsx_opening_element(opening);
        // What the subtree holds: a component's is anything.
        let mut subtree = if context.is_some() {
            own
        } else {
            Subtree {
                escapes: true,
                activated: true,
            }
        };
        for child in &it.children {
            match (child, context) {
                (JSXChild::Element(element), Some(context)) => {
                    self.parent = Some(context);
                    self.visit_jsx_element(element);
                    subtree.escapes |= self.subtree.escapes;
                    subtree.activated |= self.subtree.activated;
                }
                (JSXChild::Text(_), _) => {}
                (JSXChild::ExpressionContainer(container), _)
                    if matches!(container.expression, JSXExpression::EmptyExpression(_)) => {}
                _ => {
                    self.place_child(child);
                    self.visit_jsx_child(child);
                    subtree = Subtree {
                        escapes: true,
                        activated: true,
                    };
                }
            }
        }
        if let Some(closing) = &it.closing_element {
            self.visit_jsx_closing_element(closing);
        }
        // Inert: no `area`, `dialog` or popover below it (an image map's click lands there, the
        // top layer escapes inertness and bubbles back), and no `click` where an activation
        // behaviour may click an element below it (a label, implicit submission).
        if !subtree.escapes {
            for (attribute, click, (source, span)) in inert_handlers {
                if !(click && subtree.activated) {
                    self.candidates.push((
                        Candidate {
                            attribute,
                            element: node,
                            source: Some((source, span)),
                            tree: source != node,
                        },
                        self.holder,
                    ));
                }
            }
        }
        self.subtree = subtree;
        if let Some(outer) = outer {
            self.holder = outer;
        }
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        if let JSXAttributeName::Identifier(name) = &it.name
            && name.name == "ref"
        {
            self.reached = true;
        }
        walk::walk_jsx_attribute(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        // `e.target.value`, `e.currentTarget.checked`: data of the target, no element.
        if TARGET_DATA.contains(&it.property.name.as_str())
            && let Expression::StaticMemberExpression(inner) = &it.object
            && matches!(inner.property.name.as_str(), "target" | "currentTarget")
            && let Expression::Identifier(event) = &inner.object
        {
            if let Some(reference) = event.reference_id.get() {
                self.members.insert(reference);
            }
            self.visit_identifier_reference(event);
            self.visit_identifier_name(&it.property);
            return;
        }
        if let Expression::Identifier(object) = &it.object
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
        }
        walk::walk_static_member_expression(self, it);
    }

    /// A `disabled` or `inert` written as a property (`b.disabled = false`, `b["inert"]--`): a
    /// JSX value is its element.
    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        let written =
            match it {
                SimpleAssignmentTarget::StaticMemberExpression(member) => {
                    Some(member.property.name.as_str())
                }
                SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                    match computed_key(&member.expression) {
                        Key::Text(text) => Some(text),
                        // A `const` string key (`el[k] = false`): read once every `const` is seen.
                        Key::Binding(key) => {
                            match key.reference_id.get().and_then(|reference| {
                                self.scoping.get_reference(reference).symbol_id()
                            }) {
                                Some(symbol) => self.keys.push(symbol),
                                None => self.reached = true,
                            }
                            None
                        }
                        // A key not resolved: taken for `disabled`.
                        Key::Unknown => Some("disabled"),
                    }
                }
                SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
                | SimpleAssignmentTarget::PrivateFieldExpression(_) => None,
                // A TypeScript wrapper around a member: taken for such a write.
                _ => Some("disabled"),
            };
        if matches!(written, Some("disabled" | "inert")) {
            self.reached = true;
        }
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
        self.reach_name(&it.name);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.reach_name(&it.name);
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        if let Some(value) = it.value.as_str() {
            self.reach_name(value);
        }
    }

    fn visit_template_element(&mut self, it: &TemplateElement<'a>) {
        if let Some(cooked) = it.value.cooked.as_ref().and_then(|cooked| cooked.as_str()) {
            self.reach_name(cooked);
        }
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.reached = true;
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.reached = true;
        walk::walk_for_in_statement(self, it);
    }
}

/// A computed member's key, under parentheses and TypeScript wrappers.
enum Key<'b, 'a> {
    /// A string, an expression-free template, a number (its text never `disabled`).
    Text(&'b str),
    Binding(&'b IdentifierReference<'a>),
    Unknown,
}

fn computed_key<'b, 'a>(expression: &'b Expression<'a>) -> Key<'b, 'a> {
    match expression.get_inner_expression() {
        Expression::StringLiteral(key) => key.value.as_str().map_or(Key::Unknown, Key::Text),
        Expression::TemplateLiteral(key) if key.expressions.is_empty() => key
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .and_then(|cooked| cooked.as_str())
            .map_or(Key::Unknown, Key::Text),
        Expression::NumericLiteral(_) | Expression::BigIntLiteral(_) => Key::Text(""),
        Expression::Identifier(key) => Key::Binding(key),
        _ => Key::Unknown,
    }
}
