//! F4, built-ins visibly replaced ([`Intrinsics`]): whether a module may replace or observe a
//! built-in it relies on (`setTimeout`, `addEventListener`, `Array.prototype.map`, ...).
//!
//! **The premise** (the owner's ruling): a built-in is intact unless this module visibly writes
//! or shadows it. A replacement in another module, or by a test runner's fake timers, is the
//! unseen caller's premise, like a component's lifetime: it does not count. A replacement the
//! module shows makes every path that relies on that built-in silent.
//!
//! **The answer.** [`Intrinsics::intact`]`(group)` holds only when the module is not
//! [opaque](Intrinsics::opaque) and none of these routes touches the group ([`Builtin`] lists
//! each group's names):
//!
//! 1. **A global written**: an unresolved reference written (`setTimeout = …`, `onclick = …`),
//!    or deleted (`delete setTimeout`, a script's).
//! 2. **A global shadowed**: any binding of the module named like one of the group's globals
//!    (a local, a parameter, a function, a class, an import; not a type alone).
//! 3. **A member written by name, on any receiver**: an assignment (any operator, in a pattern,
//!    a `for … in/of` head, through TypeScript's wrappers), an update or a `delete` whose target
//!    names one of the group's globals or members (`Array.prototype.map = …`,
//!    `e.view.setTimeout = …`, `el.onclick = …`).
//! 4. **A member defined by a subclass**: a class with an `extends` clause that defines one of
//!    those names (`class A extends Array { map() {} }`); a timer's or listener's name as any
//!    object key (`{ setTimeout: … }`, a patch for `Object.assign`).
//! 5. **Every group at once**: a computed member written with a key the module does not spell
//!    (`o[k] = …`; not a number literal), `Object.assign`, `Object.defineProperty(ies)`,
//!    `Object.setPrototypeOf`, `Reflect.set`, `Reflect.defineProperty`,
//!    `Reflect.deleteProperty`, `Reflect.setPrototypeOf`, `__defineGetter__`/`__defineSetter__`,
//!    each on anything but a fresh literal (an object or array literal, or a `const` initialized
//!    with one; an array's then touches [`Builtin::ArrayProto`] alone: its own key may shadow a
//!    method); one of those writers held other than as a direct callee (`const d =
//!    Object.defineProperty`, `Object.assign.call(…)`, `.bind`, an argument,
//!    `x.__defineGetter__` held, a destructuring key `{ __defineGetter__ }`); `Object` or
//!    `Reflect` read other than as `Object.name` (an alias, `const { assign } = Object`, may do
//!    any of those); a built-in prototype held as a value (`Array.prototype`, `x.__proto__`,
//!    `Object.getPrototypeOf(x)` other than read through `.name`), or written through
//!    (`Object.prototype.then = …`); a `__proto__` written.
//! 6. **Timers only**: a canceller named anywhere (`clearTimeout`, as a global, a member, a key
//!    or in a string): its handle is guessable (`for (let i = 0; i < 99; i++) clearTimeout(i)`);
//!    a timer's name in a string; `Promise` written or shadowed, a member of it written
//!    (`Promise.resolve = …`), `Promise` held other than called, constructed or read through
//!    `.name` (`const P = Promise`), or `then`/`catch`/`finally` written (the microtask queue
//!    and the timers interleave).
//! 7. **The DOM only**: an observer named anywhere (`MutationObserver`, any `…Observer`, as a
//!    global, a member or in a string); a custom element (a tag with `-`, an `is` attribute,
//!    `<slot>` or `slot`, `customElements`, `createElement` of a name with `-` or with options,
//!    `component="x-foo"`, `component={"x-foo"}` or a template with no substitution, a class
//!    extending a DOM global).
//!
//! [`Intrinsics::opaque`] (nothing is intact) holds when the module reaches the global object
//! or code built from a string at all:
//!
//! A member's name counts wherever the module reads it: a static or spelled computed member
//! (`x.constructor`, `x["constructor"]`), or a key of a destructuring pattern, a binding's or an
//! assignment's, nested or with a default (`const { constructor: F } = f`,
//! `({ defaultView: { eval: e } } = document)`).
//!
//! - **The global object**: an unresolved `globalThis`, `window`, `self`, `top`, `parent`,
//!   `frames`, `opener`, `open`, `global`, `Function` or `eval`; the global object's own
//!   `addEventListener`, `removeEventListener` or `dispatchEvent` read unqualified (its
//!   listener's `currentTarget`), a global `on…` handler written; a member `defaultView`,
//!   `view` (`UIEvent.view`), `contentWindow`, `opener`, `composedPath`, `constructor` (the
//!   `Function` constructor), `eval`, `Function`, `prepareStackTrace`, `getThis` or
//!   `getFunction` (a V8 call site's receiver); a `with` statement; `this` in a possible classic script (sloppy code's `this`
//!   is the global object: [`crate::script::is_script`]).
//! - **Code from a string**: a member `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `srcdoc`,
//!   `createContextualFragment`, `setHTMLUnsafe`, `parseHTMLUnsafe`, `parseFromString`,
//!   `execCommand`, `write` or `writeln`, or `textContent`, `innerText` or `text` written (a
//!   script element's text); the same names as JSX attributes; `setAttribute`,
//!   `setAttributeNS`, `createAttribute(NS)` of a name the module does not spell, of an `on…`
//!   name (any case) or `srcdoc`; `createElement(NS)` of a tag the module does not spell; one
//!   of those six held other than as a direct callee (`el.setAttribute.call(…)`, an alias, a
//!   destructuring key); a
//!   `<script>` element; a JSX `on…` attribute (any case) given a string, or any `attr:on…`;
//!   `setTimeout`/`setInterval` (a global or a member) read other than as a direct callee (an
//!   alias, `setTimeout.call`, `(0, setTimeout)`, an argument, a destructuring key), or called
//!   with a first argument other than a function, an arrow or a binding the module proves holds
//!   one (a function declaration with a body or a `const` initialized with a function or an
//!   arrow, never written nor redeclared): a whitelist, so a call, a member, a `let`, a
//!   parameter, a global or a spread is taken for a string; an `import()` of a
//!   specifier the module does not spell, or of a `data:`, `blob:` or `javascript:` one; a
//!   navigation to a URL the module does not spell (`location`, `href`, `src`, `action` or
//!   `formAction` assigned anything but a string literal; `location.assign`/`replace` given
//!   anything else, or held other than as a direct callee; the global `location` or `document.location`
//!   held other than as a member's object or a written member; `setAttribute(NS)` of one of
//!   those names, `xlink:href` too, given a value the module does not spell, or
//!   `createAttribute(NS)` of one); a
//!   string holding `script:` (a `javascript:` URL), `<script`, or the tag name `script`
//!   (case, white space and control characters ignored).
//!
//! **Not a replacement**: calling or reading a built-in (`setTimeout(fn)`, `[1, 2].map(f)`,
//! `el.addEventListener("click", f)`, `document.body`); an object's own method of an unrelated
//! name; a computed member read (`w[k]`, or a computed destructuring key `const { [k]: v } = w`:
//! what it yields is as unseen as an import's value);
//! a `Proxy` or an instance's own type (the receiver's question, not the built-in's).
//!
//! **Cost.** One walk of the module, constant work per node, and one pass over its symbols.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::shadowing::shadows;

/// A group of built-ins a consumer relies on ([module documentation](self)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `setTimeout`, `setInterval`, `queueMicrotask`, `requestAnimationFrame`,
    /// `requestIdleCallback`, `setImmediate` and their cancellers; `Promise`'s jobs.
    Timer,
    /// `addEventListener`, `removeEventListener`, `dispatchEvent`, the `on…` properties.
    Listener,
    /// `Array` and `Array.prototype`'s methods.
    ArrayProto,
    /// `Function.prototype.call`, `apply`, `bind`.
    FunctionProto,
    /// `Object`'s and `Reflect`'s static methods.
    ObjectStatics,
    /// The `Node`, `Element`, `CharacterData` and `HTMLElement` prototypes, `document`,
    /// `customElements`, the observers.
    Dom,
}

impl Builtin {
    pub const ALL: [Builtin; 6] = [
        Builtin::Timer,
        Builtin::Listener,
        Builtin::ArrayProto,
        Builtin::FunctionProto,
        Builtin::ObjectStatics,
        Builtin::Dom,
    ];

    const fn bit(self) -> u8 {
        1 << self as u8
    }

    /// The group's globals: written or shadowed, the group is not intact.
    fn global(self, name: &str) -> bool {
        match self {
            Builtin::Timer => listed(TIMERS, name) || name == "Promise",
            Builtin::Listener => {
                listed("addEventListener removeEventListener dispatchEvent", name)
                    || listed("CustomEvent Event EventTarget", name)
            }
            Builtin::ArrayProto => name == "Array",
            Builtin::FunctionProto => name == "Function",
            Builtin::ObjectStatics => name == "Object" || name == "Reflect",
            Builtin::Dom => {
                listed(DOM_GLOBALS, name)
                    || name.ends_with("Observer")
                    || ((name.starts_with("HTML") || name.starts_with("SVG"))
                        && name.ends_with("Element"))
            }
        }
    }

    /// The group's names as members: written on any receiver, or defined by a subclass.
    fn member(self, name: &str) -> bool {
        self.global(name)
            || match self {
                Builtin::Timer => listed("catch finally then postTask", name),
                Builtin::Listener => name == "handleEvent" || handler(name),
                Builtin::ArrayProto => listed(ARRAY_MEMBERS, name),
                Builtin::FunctionProto => listed("apply bind call", name),
                Builtin::ObjectStatics => listed(OBJECT_MEMBERS, name),
                Builtin::Dom => listed(DOM_MEMBERS, name),
            }
    }
}

const ALL: u8 = (1 << Builtin::ALL.len()) - 1;

const CANCELLERS: &str =
    "cancelAnimationFrame cancelIdleCallback clearImmediate clearInterval clearTimeout";
const TIMERS: &str = "cancelAnimationFrame cancelIdleCallback clearImmediate clearInterval \
    clearTimeout queueMicrotask requestAnimationFrame requestIdleCallback scheduler \
    setImmediate setInterval setTimeout";
const LISTENERS: &str = "addEventListener dispatchEvent removeEventListener";
const ARRAY_MEMBERS: &str = "at concat copyWithin entries every fill filter find findIndex \
    findLast findLastIndex flat flatMap forEach from fromAsync includes indexOf isArray join \
    keys lastIndexOf map of pop push reduce reduceRight reverse shift slice some sort splice \
    toReversed toSorted toSpliced unshift values with";
const OBJECT_MEMBERS: &str = "assign create defineProperties defineProperty deleteProperty \
    entries freeze fromEntries getOwnPropertyDescriptor getOwnPropertyDescriptors \
    getOwnPropertyNames getOwnPropertySymbols getPrototypeOf groupBy hasOwn is isExtensible \
    isFrozen isSealed keys ownKeys preventExtensions seal set setPrototypeOf values";
const DOM_GLOBALS: &str = "CharacterData Comment Document DocumentFragment Element Node \
    Range ShadowRoot Text customElements document";
const DOM_MEMBERS: &str = "adoptNode after append appendChild attachShadow before cloneNode \
    createComment createElement createElementNS createTextNode define disconnect importNode \
    insertAdjacentElement insertAdjacentText insertBefore observe prepend remove \
    removeAttribute removeChild replaceChild replaceChildren replaceWith setAttribute \
    setAttributeNS toggleAttribute";
/// Unresolved globals that are, or hand out, the global object or `Function`.
const GLOBAL_ROUTES: &str =
    "Function eval frames global globalThis open opener parent self top window";
/// Members that are, or hand out, a window or `Function`.
const MEMBER_ROUTES: &str = "Function composedPath constructor contentWindow defaultView eval \
    getFunction getThis opener prepareStackTrace view";
/// Members that parse markup or run code from a string, however they are used.
const CODE_MEMBERS: &str = "createContextualFragment execCommand innerHTML insertAdjacentHTML \
    outerHTML parseFromString parseHTMLUnsafe setHTMLUnsafe srcdoc write writeln";
/// Members whose write sets a script element's text.
const CODE_WRITES: &str = "innerText text textContent";
/// Members and globals whose write navigates (a `javascript:` URL runs code).
const NAVIGATES: &str = "action formAction href location src";
/// The key-writing statics of `Object` and `Reflect`: their first argument is written.
const KEY_WRITERS: &str =
    "assign defineProperties defineProperty deleteProperty set setPrototypeOf";
/// The key writers every object inherits: their receiver is written.
const DEFINERS: &str = "__defineGetter__ __defineSetter__";
/// The timers that run a string as code.
const EVALUATORS: &str = "setInterval setTimeout";
/// The calls whose spelled arguments say whether they make code: called only directly.
const SPELLED_CALLS: &str = "createAttribute createAttributeNS createElement createElementNS \
    setAttribute setAttributeNS";

fn listed(table: &str, name: &str) -> bool {
    table.split_ascii_whitespace().any(|word| word == name)
}

/// An `on…` handler property (`onclick`; not a component's `onClick`).
fn handler(name: &str) -> bool {
    name.strip_prefix("on")
        .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_lowercase()))
}

fn starts_on(name: &str) -> bool {
    name.get(..2)
        .is_some_and(|on| on.eq_ignore_ascii_case("on"))
}

/// A string that is or makes code: a `javascript:` (or any `…script:`) URL, markup with a
/// script, or a script's tag name; case, white space and control characters ignored.
fn runs_code(text: &str) -> bool {
    let folded: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .flat_map(char::to_lowercase)
        .collect();
    folded.contains("script:")
        || folded.contains("<script")
        || folded == "script"
        || folded.ends_with(":script")
}

/// What the module may replace or reach ([module documentation](self)), computed once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Intrinsics {
    /// The groups some route touches, by [`Builtin::bit`].
    touched: u8,
    opaque: bool,
}

impl Intrinsics {
    /// One walk of `program` and one pass over its symbols.
    pub fn find(program: &Program<'_>, scoping: &Scoping) -> Intrinsics {
        let mut scan = Scan {
            scoping,
            script: crate::script::is_script(program),
            found: Intrinsics::default(),
            consumed: FxHashSet::default(),
            fresh: FxHashMap::default(),
            receivers: Vec::new(),
            callees: FxHashSet::default(),
            constructed: FxHashSet::default(),
            places: FxHashSet::default(),
            code: Vec::new(),
            functions: FxHashSet::default(),
        };
        for symbol in scoping.symbol_ids() {
            if shadows(scoping, symbol) {
                let name = scoping.symbol_name(symbol);
                for group in Builtin::ALL {
                    if group.global(name) {
                        scan.touch(group);
                    }
                }
            }
        }
        scan.visit_program(program);
        for symbol in std::mem::take(&mut scan.receivers) {
            match scan.fresh.get(&symbol) {
                Some(true) => scan.touch(Builtin::ArrayProto),
                Some(false) => {}
                None => scan.all(),
            }
        }
        let proven = |symbol: &SymbolId| {
            scan.functions.contains(symbol)
                && scoping.symbol_redeclarations(*symbol).is_empty()
                && scoping
                    .get_resolved_references(*symbol)
                    .all(|reference| !reference.is_write())
        };
        if !scan.code.iter().all(proven) {
            scan.found.opaque = true;
        }
        scan.found
    }

    /// Nothing proven: every group not intact and the module opaque (a module too deep to
    /// walk).
    pub fn unknown() -> Intrinsics {
        Intrinsics {
            touched: ALL,
            opaque: true,
        }
    }

    /// Whether the module may replace or observe `group`'s built-ins: `false` when it is
    /// [opaque](Intrinsics::opaque) or a route of the [module documentation](self) touches it.
    pub fn intact(&self, group: Builtin) -> bool {
        !self.opaque && self.touched & group.bit() == 0
    }

    /// The module reaches the global object or code from a string at all: nothing is intact.
    pub fn opaque(&self) -> bool {
        self.opaque
    }
}

struct Scan<'s> {
    scoping: &'s Scoping,
    /// The file may be a classic script, whose `this` may be the global object.
    script: bool,
    found: Intrinsics,
    /// The prototypes, `Object`s and `Reflect`s read through `.name`, by span.
    consumed: FxHashSet<Span>,
    /// The `const`s initialized with an object (`false`) or array (`true`) literal.
    fresh: FxHashMap<SymbolId, bool>,
    /// The bindings written through by a key the module does not spell: each must be fresh.
    receivers: Vec<SymbolId>,
    /// The callees of calls (their inner expression), by span: called directly.
    callees: FxHashSet<Span>,
    /// The callees of `new` (their inner expression), by span.
    constructed: FxHashSet<Span>,
    /// The objects of members (their inner expression) and the members written, by span: a
    /// `location` there is not held as a value.
    places: FxHashSet<Span>,
    /// The bindings a timer is given: each must be one of `functions`, never written.
    code: Vec<SymbolId>,
    /// The function declarations with a body, and the `const`s initialized with a function or
    /// an arrow.
    functions: FxHashSet<SymbolId>,
}

impl Scan<'_> {
    fn touch(&mut self, group: Builtin) {
        self.found.touched |= group.bit();
    }

    fn all(&mut self) {
        self.found.touched = ALL;
    }

    fn opaque(&mut self) {
        self.found.opaque = true;
    }

    /// The binding `identifier` resolves to; `None` for a global.
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// `expression` is the unresolved global `name`.
    fn is_global(&self, expression: &Expression<'_>, name: &str) -> bool {
        matches!(expression.get_inner_expression(), Expression::Identifier(identifier)
            if identifier.name == name && self.symbol(identifier).is_none())
    }

    /// A built-in prototype as a value: `G.prototype` (`G` a global), `x.__proto__`,
    /// `Object.getPrototypeOf(x)`, `Reflect.getPrototypeOf(x)`.
    fn is_prototype(&self, expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::CallExpression(call) => call
                .callee
                .get_inner_expression()
                .as_member_expression()
                .and_then(MemberExpression::static_property_name)
                .is_some_and(|name| name == "getPrototypeOf"),
            expression => expression.as_member_expression().is_some_and(|member| {
                member.static_property_name().is_some_and(|name| {
                    name == "__proto__"
                        || (name == "prototype"
                            && matches!(member.object().get_inner_expression(),
                                    Expression::Identifier(identifier)
                                        if self.symbol(identifier).is_none()))
                })
            }),
        }
    }

    /// Whether writing any key of `target` leaves the built-ins alone: a fresh literal, or a
    /// binding checked once the walk knows the fresh `const`s. An array's own key may shadow
    /// one of `Array.prototype`'s methods (`a[k] = f`, `k` being `"map"`): [`Builtin::ArrayProto`]
    /// is touched.
    fn fresh(&mut self, target: Option<&Expression<'_>>) -> bool {
        match target.map(Expression::get_inner_expression) {
            Some(Expression::ObjectExpression(_)) => true,
            Some(Expression::ArrayExpression(_)) => {
                self.touch(Builtin::ArrayProto);
                true
            }
            Some(Expression::Identifier(identifier)) => match self.symbol(identifier) {
                Some(symbol) => {
                    self.receivers.push(symbol);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// A member written, updated or deleted (routes 3, 5, 6 and code writes).
    fn write(&mut self, member: &MemberExpression<'_>) {
        if let MemberExpression::ComputedMemberExpression(computed) = member
            && matches!(computed.expression, Expression::NumericLiteral(_))
        {
            return;
        }
        if self.is_prototype(member.object()) {
            self.all();
        }
        if self.is_global(member.object(), "Promise") {
            self.touch(Builtin::Timer);
        }
        match member.static_property_name().map(|name| name.as_str()) {
            Some(Some(name)) => {
                for group in Builtin::ALL {
                    if group.member(name) {
                        self.touch(group);
                    }
                }
                if name == "__proto__" {
                    self.all();
                }
                if listed(CODE_WRITES, name) {
                    self.opaque();
                }
            }
            // A name with a lone surrogate names no built-in.
            Some(None) => {}
            None => {
                if !matches!(member, MemberExpression::PrivateFieldExpression(_))
                    && !self.fresh(Some(member.object()))
                {
                    self.all();
                }
            }
        }
    }

    /// A member mentioned, read or written (routes 6, 7 and the opaque members).
    fn mention(&mut self, name: &str) {
        if listed(MEMBER_ROUTES, name) || listed(CODE_MEMBERS, name) {
            self.opaque();
        }
        if listed(CANCELLERS, name) {
            self.touch(Builtin::Timer);
        }
        if name.ends_with("Observer") || name == "customElements" {
            self.touch(Builtin::Dom);
        }
    }

    /// A string anywhere: code, or a timer's, listener's or observer's name.
    fn text(&mut self, text: &str) {
        if runs_code(text) {
            self.opaque();
        }
        if TIMERS
            .split_ascii_whitespace()
            .any(|name| text.contains(name))
        {
            self.touch(Builtin::Timer);
        }
        if LISTENERS
            .split_ascii_whitespace()
            .any(|name| text.contains(name))
        {
            self.touch(Builtin::Listener);
        }
        if text.contains("Observer") {
            self.touch(Builtin::Dom);
        }
    }

    /// The `index`th argument of `call` as a string the module spells.
    fn spelled<'c>(call: &'c CallExpression<'_>, index: usize) -> Option<&'c str> {
        match call
            .arguments
            .get(index)?
            .as_expression()?
            .get_inner_expression()
        {
            Expression::StringLiteral(literal) => literal.value.as_str(),
            Expression::TemplateLiteral(template) => template.single_quasi()?.as_str(),
            _ => None,
        }
    }

    /// A timer's first argument: a function, an arrow, or a binding checked once the walk
    /// knows the module's functions; anything else may be a string, run as code.
    fn callback(&mut self, call: &CallExpression<'_>) {
        let Some(first) = call.arguments.first() else {
            return;
        };
        match first.as_expression().map(Expression::get_inner_expression) {
            Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)) => {}
            Some(Expression::Identifier(identifier)) => match self.symbol(identifier) {
                Some(symbol) => self.code.push(symbol),
                None => self.opaque(),
            },
            _ => self.opaque(),
        }
    }

    /// `location`, or a member named so (`document.location`).
    fn is_location(&self, expression: &Expression<'_>) -> bool {
        let expression = expression.get_inner_expression();
        self.is_global(expression, "location")
            || expression
                .as_member_expression()
                .and_then(MemberExpression::static_property_name)
                .is_some_and(|name| name == "location")
    }

    /// A member read by name (`span` the member's, `object` its receiver): a key writer, an
    /// evaluating timer, a call whose arguments are checked ([`SPELLED_CALLS`]) or a navigation
    /// held as a value instead of called.
    fn named(&mut self, span: Span, object: &Expression<'_>, name: &str) {
        let called = self.callees.contains(&span);
        let statics = self.is_global(object, "Object") || self.is_global(object, "Reflect");
        if !called && ((statics && listed(KEY_WRITERS, name)) || listed(DEFINERS, name)) {
            self.all();
        }
        if !called
            && (listed(EVALUATORS, name)
                || listed(SPELLED_CALLS, name)
                || ((name == "assign" || name == "replace") && self.is_location(object)))
        {
            self.opaque();
        }
        if name == "location" && self.is_global(object, "document") && !self.places.contains(&span)
        {
            self.opaque();
        }
        self.mention(name);
    }

    /// A key of a destructuring pattern: a member read by name, from an unseen value.
    fn pattern(&mut self, name: &str) {
        if listed(DEFINERS, name) {
            self.all();
        }
        if listed(EVALUATORS, name) || listed(SPELLED_CALLS, name) {
            self.opaque();
        }
        self.mention(name);
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let inner = expression.get_inner_expression();
        let held = self.is_prototype(inner)
            || self.is_global(inner, "Object")
            || self.is_global(inner, "Reflect");
        if held && !self.consumed.contains(&inner.span()) {
            self.all();
        }
        let span = inner.span();
        if self.is_global(inner, "Promise")
            && !self.consumed.contains(&span)
            && !self.callees.contains(&span)
            && !self.constructed.contains(&span)
        {
            self.touch(Builtin::Timer);
        }
        if self.is_global(inner, "location") && !self.places.contains(&span) {
            self.opaque();
        }
        walk::walk_expression(self, expression);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        if reference.symbol_id().is_some() || !reference.is_value() {
            return;
        }
        let name = identifier.name.as_str();
        if listed(GLOBAL_ROUTES, name)
            || listed(LISTENERS, name)
            || (listed(EVALUATORS, name) && !self.callees.contains(&identifier.span))
        {
            self.opaque();
        }
        self.mention(name);
        if reference.is_write() {
            if handler(name) {
                self.opaque();
            }
            for group in Builtin::ALL {
                if group.global(name) || (group == Builtin::Listener && handler(name)) {
                    self.touch(group);
                }
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let object = member.object.get_inner_expression();
        if self.is_prototype(object)
            || self.is_global(object, "Object")
            || self.is_global(object, "Reflect")
            || self.is_global(object, "Promise")
        {
            self.consumed.insert(object.span());
        }
        self.places.insert(object.span());
        self.named(member.span, object, member.property.name.as_str());
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let object = member.object.get_inner_expression();
        if self.is_prototype(object) {
            self.consumed.insert(object.span());
        }
        self.places.insert(object.span());
        if let Some(name) = member.static_property_name().and_then(|name| name.as_str()) {
            self.named(member.span, object, name);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = target.as_member_expression() {
            self.places.insert(member.span());
            self.write(member);
        } else if let Some(member) = target
            .get_expression()
            .and_then(|expression| expression.get_inner_expression().as_member_expression())
        {
            self.write(member);
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        let target = match &assignment.left {
            AssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                (self.symbol(identifier).is_none()).then(|| identifier.name.as_str())
            }
            target => target
                .as_member_expression()
                .and_then(MemberExpression::static_property_name)
                .and_then(|name| name.as_str()),
        };
        let spelled = match assignment.right.get_inner_expression() {
            Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.single_quasi().is_some(),
            _ => false,
        };
        if target.is_some_and(|name| listed(NAVIGATES, name)) && !spelled {
            self.opaque();
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete {
            match unary.argument.get_inner_expression() {
                Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                    for group in Builtin::ALL {
                        if group.global(identifier.name.as_str()) {
                            self.touch(group);
                        }
                    }
                }
                argument => {
                    if let Some(member) = argument.as_member_expression() {
                        self.write(member);
                    }
                }
            }
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.get_inner_expression();
        self.callees.insert(callee.span());
        let name = match callee {
            Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                Some(identifier.name.as_str())
            }
            callee => callee
                .as_member_expression()
                .and_then(MemberExpression::static_property_name)
                .and_then(|name| name.as_str()),
        };
        let receiver = callee.as_member_expression().map(MemberExpression::object);
        let statics = receiver.is_some_and(|receiver| {
            self.is_global(receiver, "Object") || self.is_global(receiver, "Reflect")
        });
        match name {
            Some(name) if statics && listed(KEY_WRITERS, name) => {
                if !self.fresh(call.arguments.first().and_then(Argument::as_expression)) {
                    self.all();
                }
            }
            Some("__defineGetter__" | "__defineSetter__") => {
                if !self.fresh(receiver) {
                    self.all();
                }
            }
            Some(
                name
                @ ("setAttribute" | "setAttributeNS" | "createAttribute" | "createAttributeNS"),
            ) => {
                let index = usize::from(name.ends_with("NS"));
                let spelled = Self::spelled(call, index);
                // A navigating attribute (`href`, `xlink:href`) given a value the module does not
                // spell (`createAttribute`'s is set later).
                let navigates = spelled.is_some_and(|attribute| {
                    let local = attribute.rsplit(':').next().unwrap_or(attribute);
                    NAVIGATES
                        .split_ascii_whitespace()
                        .any(|navigates| local.eq_ignore_ascii_case(navigates))
                });
                if spelled.is_none_or(|attribute| {
                    starts_on(attribute) || attribute.eq_ignore_ascii_case("srcdoc")
                }) || (navigates && Self::spelled(call, index + 1).is_none())
                {
                    self.opaque();
                }
            }
            Some(name @ ("createElement" | "createElementNS")) => {
                let index = usize::from(name.ends_with("NS"));
                match Self::spelled(call, index) {
                    None => self.opaque(),
                    Some(tag) if tag.contains('-') || call.arguments.len() > index + 1 => {
                        self.touch(Builtin::Dom);
                    }
                    Some(_) => {}
                }
            }
            Some("setTimeout" | "setInterval") => self.callback(call),
            Some("assign" | "replace")
                if receiver.is_some_and(|receiver| self.is_location(receiver))
                    && Self::spelled(call, 0).is_none() =>
            {
                self.opaque();
            }
            _ => {}
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.constructed
            .insert(new.callee.get_inner_expression().span());
        walk::walk_new_expression(self, new);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.r#type == FunctionType::FunctionDeclaration
            && function.body.is_some()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.functions.insert(symbol);
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some(name) = property.key.static_name()
            && let Some(name) = name.as_str()
        {
            self.pattern(name);
        }
        walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.pattern(property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) {
        if let Some(name) = property.name.static_name()
            && let Some(name) = name.as_str()
        {
            self.pattern(name);
        }
        walk::walk_assignment_target_property_property(self, property);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let constant = declaration.kind == VariableDeclarationKind::Const;
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let Some(symbol) = binding.symbol_id.get() else {
                continue;
            };
            match declarator
                .init
                .as_ref()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::ObjectExpression(_)) if constant => {
                    self.fresh.insert(symbol, false);
                }
                Some(Expression::ArrayExpression(_)) if constant => {
                    self.fresh.insert(symbol, true);
                }
                Some(
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_),
                ) if constant => {
                    self.functions.insert(symbol);
                }
                _ => {}
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        let specifier = match expression.source.get_inner_expression() {
            Expression::StringLiteral(literal) => literal.value.as_str(),
            Expression::TemplateLiteral(template) => {
                template.single_quasi().and_then(|quasi| quasi.as_str())
            }
            _ => None,
        };
        let scheme = |specifier: &str| {
            let specifier = specifier.trim_start().to_ascii_lowercase();
            ["data:", "blob:", "javascript:"]
                .iter()
                .any(|scheme| specifier.starts_with(scheme))
        };
        if specifier.is_none_or(scheme) {
            self.opaque();
        }
        walk::walk_import_expression(self, expression);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.opaque();
        walk::walk_with_statement(self, statement);
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        if self.script {
            self.opaque();
        }
    }

    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        // A string with a lone surrogate is taken for one that names everything.
        match literal.value.as_str() {
            Some(text) => self.text(text),
            None => {
                self.text("setTimeout addEventListener Observer");
                self.opaque();
            }
        }
    }

    fn visit_template_element(&mut self, element: &TemplateElement<'a>) {
        let cooked = element
            .value
            .cooked
            .as_ref()
            .and_then(|cooked| cooked.as_str());
        self.text(cooked.unwrap_or(element.value.raw.as_str()));
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        if let Some(name) = key.static_name()
            && let Some(name) = name.as_str()
        {
            for group in [Builtin::Timer, Builtin::Listener] {
                if group.global(name) {
                    self.touch(group);
                }
            }
        }
        walk::walk_property_key(self, key);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(heritage) = &class.heritage {
            if let Expression::Identifier(identifier) = heritage.expression.get_inner_expression()
                && self.symbol(identifier).is_none()
                && Builtin::Dom.global(identifier.name.as_str())
            {
                self.touch(Builtin::Dom);
            }
            for element in &class.body.body {
                match element.static_name() {
                    Some(name) => {
                        if let Some(name) = name.as_str() {
                            for group in Builtin::ALL {
                                if group.member(name) {
                                    self.touch(group);
                                }
                            }
                        }
                    }
                    None => {
                        if element
                            .property_key()
                            .is_some_and(|key| key.as_expression().is_some())
                        {
                            self.all();
                        }
                    }
                }
            }
        }
        walk::walk_class(self, class);
    }

    fn visit_jsx_opening_element(&mut self, opening: &JSXOpeningElement<'a>) {
        let tag = match &opening.name {
            JSXElementName::Identifier(tag) => Some(tag.name.as_str()),
            JSXElementName::NamespacedName(tag) => Some(tag.name.name.as_str()),
            _ => None,
        };
        if let Some(tag) = tag {
            if tag.eq_ignore_ascii_case("script") {
                self.opaque();
            }
            if tag.contains('-') || tag == "slot" {
                self.touch(Builtin::Dom);
            }
        }
        walk::walk_jsx_opening_element(self, opening);
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let (namespace, name) = match &attribute.name {
            JSXAttributeName::Identifier(name) => (None, name.name.as_str()),
            JSXAttributeName::NamespacedName(name) => {
                (Some(name.namespace.name.as_str()), name.name.name.as_str())
            }
        };
        let string = matches!(attribute.value, Some(JSXAttributeValue::StringLiteral(_)));
        if listed(CODE_MEMBERS, name)
            || listed(CODE_WRITES, name)
            || "innerhtml outerhtml srcdoc"
                .split(' ')
                .any(|code| name.eq_ignore_ascii_case(code))
            || (starts_on(name) && (string || namespace == Some("attr")))
        {
            self.opaque();
        }
        if name == "is" || name == "slot" {
            self.touch(Builtin::Dom);
        }
        // `prop:X={v}` compiles to `el.X = v`: a member write like route 3's (review of F4,
        // round 2).
        if namespace == Some("prop") {
            for group in Builtin::ALL {
                if group.member(name) {
                    self.touch(group);
                }
            }
            if name == "__proto__" {
                self.all();
            }
        }
        // `component="x-foo"`, `component={"x-foo"}` or `` component={`x-foo`} ``.
        let tag = match &attribute.value {
            Some(JSXAttributeValue::StringLiteral(value)) => Some(value.value.as_str()),
            Some(JSXAttributeValue::ExpressionContainer(container)) => match container
                .expression
                .as_expression()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::StringLiteral(value)) => Some(value.value.as_str()),
                Some(Expression::TemplateLiteral(template)) => {
                    template.single_quasi().map(|quasi| quasi.as_str())
                }
                _ => None,
            },
            _ => None,
        };
        if name == "component"
            && let Some(tag) = tag
            && tag.is_none_or(|tag| tag.contains('-'))
        {
            self.touch(Builtin::Dom);
        }
        walk::walk_jsx_attribute(self, attribute);
    }
}
