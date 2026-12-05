//! Per-prop constancy (facts-gaps F12, L7): for a component this module alone renders, whether
//! a prop holds the same value at every render site, so that nothing a component reads from its
//! props object at that key can ever change.
//!
//! Question: may `props.key` of the component `id` read a different value later than when it
//! was first read? Answer: [`Constancy::Constant`] (never, at any site), or
//! [`Constancy::Unknown`] with the reason ([`Unproven`]): the props premise ("a component's
//! props may change") stays.
//!
//! # The confident core
//!
//! `Constant` needs **every render site visible** and **every value proven constant**; one site
//! not seen, or one value not proven, is `Unknown`.
//!
//! - **Every render site is one this module shows**, of one of four kinds; every site of the
//!   function must be seen, and each sees the props object it passes:
//!   - **a tag naming its binding** ([`Calls::rendered`] is [`Rendered::Written`]: every
//!     [`Calls::sites`] entry a [`Role::Render`] tag or a direct call below), each tag found
//!     by this fact's walk matched to a site by its name's span, the counts agreeing;
//!   - **a direct call of its binding** (`Card({ title: "static" })`, audit 3 FP-3: a
//!     [`SiteKind::Call`] site): the call's first argument an object literal of data
//!     properties at static keys (no getter, setter, method, spread, computed key or
//!     `__proto__`), each value constant (the caller's `constant`). The literal is the
//!     parameter, a fresh object nothing else holds, so each key holds that constant (absent:
//!     `undefined`). Any other call (a value not proven constant, another argument, `?.()`,
//!     `.call`, `new`, through an alias) is a site not matched: `Unknown`;
//!   - **a row callback of its binding** (`ROWS.map(Row)`, FP-3), a function of one parameter
//!     (its third argument would be the array, whose other rows it could write): one argument, the callee
//!     `.map` of a `const` whose initializer is an array literal of primitive literals and of
//!     object literals of constants as above (holes allowed, no spread), every use of that
//!     array such a call for this one function. Each row is then one of those literals, which
//!     nothing else can reach or write. The realm's `Array.prototype.map` is assumed intact,
//!     as [`Calls`] assumes the realm's built-ins. The same rows given to Solid's `<For>`
//!     (proven, [`Calls::component`]): `<For each={ROWS}>{Row}</For>`, `each` the `const`'s
//!     identifier, the binding the one child the transform keeps, no spread (#161);
//!   - **a member tag** (`<icons.Close size={16} />`, FP-4): the function is a function literal
//!     at a static key of a `const` object literal, [`Calls::function_use`] proves it rendered
//!     only (every use of the object followed, so nothing replaces `o.k`, never called, never
//!     escaping: a closing tag or a `<Dynamic>`/`createComponent` use does), and every use of
//!     the object is one of the member tags the walk saw or a read that passes nothing on.
//!
//!   Every use of the function's binding must be one of these (or a closing tag's name,
//!   `typeof`): the call graph keeps a function's first escape only ([`Escape::Other`] for a
//!   closing tag, [`Escape::Passed`] for a row callback), so the walk checks each use. An
//!   exported, stored, aliased, otherwise passed, `<Dynamic>`- or `createComponent`-rendered
//!   function stays `Unknown`: its render sites in other modules, or the props another caller
//!   builds, are not seen (a later, cross-module fact).
//! - **No tag can supply an unknown key**: a spread attribute (`{...rest}`) makes every prop of
//!   the component unknown ([`Unproven::Spread`]), except a spread of an object literal whose
//!   every property is a plain data property at a static key other than `__proto__` (no getter,
//!   no method, no computed key, no spread inside): each of its keys counts as an attribute;
//!   and (audit 3 FP-4) a spread of a `const` whose initializer is such a literal with every
//!   value constant, every use of that `const` a spread at this component's tags (no other
//!   reference: nothing else reads, writes or hands it on, so no other component's code can
//!   write it either): each of its keys counts as an attribute holding that constant. A `ref`
//!   key never counts.
//!   A namespaced attribute (`on:click`, `prop:x`, `attr:x`) makes every prop unknown too
//!   ([`Unproven::Namespaced`]): its key is the compiler's choice.
//! - **At every tag, the prop's value never changes for that instance**: the compiler passes it
//!   as a plain data property (`{ key: value }`, never `get key() { … }`), or its value is
//!   constant; or the key is **absent at every tag** (absent is the constant `undefined`).
//!   - **Plain** is the compiler's own decision ([`JsxFacts`], the classification the render
//!     plan reads for a component's prop: `Dynamic::is_dynamic(true, _)`): an expression with
//!     no call, member access, `in` test, tagged template or JSX outside a nested function (an
//!     identifier such as a keyed `<For>` item, a `<Show keyed>` parameter or a forwarded
//!     `ctx={ctx}`; an object or array literal of such; a function) is written `key: value`,
//!     evaluated once when the tag runs, in every mode (DOM, SSR, universal, dynamic,
//!     hydratable, dev). The props object then holds that value for the component's life,
//!     however the binding it was read from changes later. The static marker
//!     (`/*@static*/`) is not honored here: whether a build reads it is an option
//!     (`staticMarker`) the check may not share, so a marked dynamic expression stays a getter.
//!   - **Constant**: a string attribute, an attribute without a value (`true`), or an
//!     expression whose value the evaluation fact proves never changes
//!     ([`Reruns::never_changes`](crate::evaluation::Reruns::never_changes): a literal, a
//!     binding the constants fold, a module or imported constant, closed data no code writes,
//!     a `const` holding one of several values chosen when it was initialized: the caller's
//!     `constant`), passed as a getter or not (a getter evaluates it again, to the same value).
//!
//!   A `ref` attribute never counts (the compiler passes a function that assigns), nor does an
//!   element or a fragment given as a value (a getter: each read builds new nodes).
//! - **`children`** is a prop too: an element's children count when every child is JSX text
//!   (the compiler passes the string), or when the one child is an expression container whose
//!   expression the compiler passes plain (`children: value`, as for an attribute). Any other
//!   children do not: an element child, or several children (a getter of an array built at
//!   each read). A `children` attribute is an attribute like any other.
//! - **A spread of an object literal** whose every property is a plain data property at a
//!   static key: its properties count as attributes. When the compiler passes the whole literal
//!   plain (no call, member access, … in it: `Dynamic::is_dynamic(false, false)`, the render
//!   plan's test for a spread), the props object reads its properties from that one object,
//!   so each one counts; otherwise the literal is behind a function evaluated at each read
//!   (`mergeProps(() => ({ … }))`), and only a constant value counts.
//!
//! Neither "plain" nor "constant" says anything of the members of the value: a plain object
//! passed down keeps its identity while its fields change (a store row, a context object). The
//! readers ask only whether `props.key` itself reads the same value (`crate::snapshots`: a
//! member of a prop's value is never a source).
//!
//! A key passed at some tags and absent at others is constant when every value passed is: each
//! render of the component reads one fixed value at the key (the props object's keys are fixed
//! per tag). Constant means the value a read returns is the same at every read of one render,
//! not that every render gets the same value: `<Label text="a" />` and `<Label text="b" />`
//! render two components, each of which never sees a change.
//!
//! `merge(defaults, props)` and `omit(props, …)` are the reader's: a merged key is constant when
//! both the default and every site's value are (`crate::snapshots::Captures::props_constant`).
//!
//! # Cost
//!
//! Built once per module, on first use, by a consumer about to report on the props premise (a
//! rule never asks before its own cheaper checks passed). When no function qualifies, nothing is
//! walked. Otherwise one walk of the module (its calls looked up by their callee's binding, a
//! hash lookup; the declarators of `const` objects holding a member-tag function), and a
//! second one only when a tag spreads a `const` or a row callback maps one, which reads only
//! those declarators. Each binding's uses are scanned once (the spread or mapped `const`s, the
//! member tags' objects, each qualifying function's binding), each spread `const`'s keys added
//! once per component. Then attributes of the qualifying components' tags only:
//! one map entry per (component, key) (keys inline up to 24 bytes). Whether a value is plain is
//! a lookup in the JSX facts (computed once per module, by node), asked before the evaluation
//! fact. Answers are hash lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use rustc_hash::{FxHashMap, FxHashSet};

use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;

use crate::calls::{Calls, Escape, FnId, Role, SiteKind, UseKind};
use crate::jsx::JsxFacts;

/// Whether a prop never changes (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constancy {
    /// The same value at every read, at every render site.
    Constant,
    /// Not proven, and why.
    Unknown(Unproven),
}

impl Constancy {
    pub fn is_constant(self) -> bool {
        self == Constancy::Constant
    }
}

/// Why a prop is not proven constant ([`Constancy::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// Some render site is not seen: the function is exported, passed on, stored, called,
    /// rendered through an alias, `<Dynamic>` or `createComponent`, unused, or the module is
    /// opaque.
    Sites,
    /// A tag spreads an object whose keys are not proven.
    Spread(Span),
    /// A tag has a namespaced attribute.
    Namespaced(Span),
    /// A tag passes a value at the key as a getter, and the value is not proven constant: the
    /// first one found.
    Changing(Span),
}

/// One component's render sites, as the walk found them.
#[derive(Debug, Default)]
struct Component {
    /// The render sites the call graph lists (tags naming its binding, direct calls); for a
    /// function run by member tags (`<o.k />`), the tags the walk matched, once accounted for.
    sites: u32,
    /// The binding its tags and calls name.
    symbol: Option<SymbolId>,
    /// Its closing tags' names, by start (the call graph counts each as a use that escapes).
    closing: FxHashSet<u32>,
    /// The tags and direct calls the walk matched to them.
    seen: u32,
    /// The direct calls matched (`Row({ … })`), by node: each a use of the binding.
    calls: FxHashSet<NodeId>,
    /// The row calls matched (`ROWS.map(Row)`), by node: each a use of the binding.
    rows: FxHashSet<NodeId>,
    /// The `<For>` children matched (`<For each={ROWS}>{Row}</For>`), by the start of the
    /// binding's identifier there: each a use of the binding.
    for_rows: FxHashSet<u32>,
    /// The first spread or namespaced attribute: every key unknown.
    unknown: Option<Unproven>,
    /// Each key passed at some tag: `None` while every value is constant, else the first value
    /// that is not.
    keys: FxHashMap<CompactStr, Option<Span>>,
    /// The keys some tag passes a value not proven the same at every read
    /// ([`PropConstancy::stable`]).
    unstable: FxHashSet<CompactStr>,
    /// The tags (named or member) added: each a summary.
    tags: u32,
    /// Each key path a tag passes inside object literals ([`Summary::literals`]): how many tags
    /// pass one there, whether every one of them is an object literal there, and whether every
    /// one of them is stable (the same value, the same object, at every read).
    literals: FxHashMap<Vec<CompactStr>, LiteralPath>,
}

/// What the tags pass at a key path inside object literals ([`Component::literals`]).
#[derive(Clone, Copy, Debug)]
struct LiteralPath {
    tags: u32,
    object: bool,
    stable: bool,
}

impl Component {
    /// Adds one tag's attributes.
    fn add(&mut self, summary: Summary) {
        if self.unknown.is_none() {
            self.unknown = summary.unknown;
        }
        for (key, changing) in summary.found {
            solid_kernel::work::tick();
            let slot = self.keys.entry(key).or_insert(None);
            if slot.is_none() {
                *slot = changing;
            }
        }
        self.unstable.extend(summary.unstable);
        for (path, found) in summary.literals {
            solid_kernel::work::tick();
            let slot = self.literals.entry(path).or_insert(LiteralPath {
                tags: 0,
                object: true,
                stable: true,
            });
            slot.tags += 1;
            slot.object &= found.object;
            slot.stable &= found.stable;
        }
    }
}

/// What one tag passes: each key with the first value that is not proven fixed, the first
/// attribute that hides every key, and the spreads of a binding left to check.
#[derive(Debug, Default)]
struct Summary {
    found: Vec<(CompactStr, Option<Span>)>,
    unknown: Option<Unproven>,
    /// `{...name}`: the binding, its identifier's start, the spread.
    spreads: Vec<(SymbolId, u32, Span)>,
    /// The keys whose value is not proven the same at every read ([`Component::unstable`]).
    unstable: Vec<CompactStr>,
    /// The key paths an attribute's object literal shows, each once ([`literal_paths`]): an
    /// attribute `inbox={{ value: v }}` gives `inbox` (an object) and `inbox.value`.
    literals: Vec<(Vec<CompactStr>, LiteralPath)>,
}

impl Summary {
    /// Each key path once, from a key passed once: a key passed twice at a tag (an attribute
    /// written again, or given by a spread too), any key a spread of a binding may give, and a
    /// path a literal shows twice (`{ value: a, value: b }`) are no literal path there.
    fn unique_literals(&mut self) {
        if self.literals.is_empty() {
            return;
        }
        if !self.spreads.is_empty() {
            self.literals.clear();
            return;
        }
        let mut keys: FxHashMap<&str, u32> = FxHashMap::default();
        for (key, _) in &self.found {
            solid_kernel::work::tick();
            *keys.entry(key.as_str()).or_default() += 1;
        }
        let mut paths: FxHashMap<Vec<CompactStr>, Option<LiteralPath>> = FxHashMap::default();
        for (path, found) in self.literals.drain(..) {
            solid_kernel::work::tick();
            let once = path
                .first()
                .is_some_and(|key| keys.get(key.as_str()) == Some(&1));
            paths
                .entry(path)
                .and_modify(|slot| *slot = None)
                .or_insert(once.then_some(found));
        }
        self.literals = paths
            .into_iter()
            .filter_map(|(path, found)| Some((path, found?)))
            .collect();
    }
}

/// Per-prop constancy of the module's components (see the module documentation).
#[derive(Debug, Default)]
pub struct PropConstancy {
    components: FxHashMap<FnId, Component>,
}

impl PropConstancy {
    /// The components' props, over the call graph and one walk of `program`; `jsx` is the
    /// module's JSX facts (whether the compiler passes a value plain), `constant` the evaluation
    /// fact's [`Reruns::never_changes`](crate::evaluation::Reruns::never_changes) for an
    /// attribute's expression.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        jsx: &JsxFacts,
        constant: &dyn Fn(&Expression<'_>) -> bool,
    ) -> Self {
        Self::find_reading(program, scoping, calls, jsx, constant, &|_| false)
    }

    /// [`PropConstancy::find`], with `reads`: whether an attribute's expression is a read that
    /// returns the same value, the same object, at every read until a reactive write (a signal's
    /// accessor called bare, `count()`: `Origins::value_signal`), for [`PropConstancy::stable`].
    pub fn find_reading(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        jsx: &JsxFacts,
        constant: &dyn Fn(&Expression<'_>) -> bool,
        reads: &dyn Fn(&Expression<'_>) -> bool,
    ) -> Self {
        let mut components: FxHashMap<FnId, Component> = FxHashMap::default();
        // The tags' name spans, by start: each one a render site of a qualifying component.
        let mut tags: FxHashMap<u32, FnId> = FxHashMap::default();
        // The qualifying functions run by member tags only (`<o.k />`).
        let mut members: FxHashSet<FnId> = FxHashSet::default();
        if calls.opaque() {
            return Self { components };
        }
        for id in calls.ids() {
            solid_kernel::work::tick();
            match Self::run_by(calls, id) {
                None => continue,
                Some(RunBy::Own) => {
                    let sites = calls.sites(id);
                    tags.extend(
                        sites
                            .iter()
                            .filter(|site| site.kind == SiteKind::Callback(Role::Render))
                            .map(|site| (site.span.start, id)),
                    );
                    components.insert(
                        id,
                        Component {
                            sites: sites.len() as u32,
                            ..Component::default()
                        },
                    );
                }
                Some(RunBy::Members) => {
                    members.insert(id);
                    components.insert(id, Component::default());
                }
            }
        }
        if components.is_empty() {
            return Self { components };
        }
        let mut walk = Tags {
            scoping,
            calls,
            jsx,
            constant,
            reads,
            tags: &tags,
            members: &members,
            components: &mut components,
            held: FxHashMap::default(),
            member_tags: Vec::new(),
            spreads: Vec::new(),
            rows: Vec::new(),
            parameters: FxHashSet::default(),
        };
        walk.visit_program(program);
        let Tags {
            held,
            member_tags,
            spreads,
            rows,
            parameters,
            ..
        } = walk;

        // The literals spread at a tag or mapped to rows: checked in a second walk, only of
        // the declarators of the bindings asked about (none in most modules).
        let mut literals = Literals {
            scoping,
            constant,
            wanted: spreads
                .iter()
                .map(|(_, symbol, ..)| *symbol)
                .chain(
                    member_tags
                        .iter()
                        .flat_map(|tag| tag.summary.spreads.iter().map(|(symbol, ..)| *symbol)),
                )
                .chain(rows.iter().map(|row| row.array))
                .collect(),
            found: FxHashMap::default(),
        };
        if !literals.wanted.is_empty() {
            literals.visit_program(program);
        }
        let literals = literals.found;
        // Each binding spread or mapped, with the uses the walk matched (by the start of its
        // identifier) and the one function they all go to: any other use, or uses for two
        // functions, and the literal is not followed.
        let mut owners: FxHashMap<SymbolId, (Option<FnId>, FxHashSet<u32>)> = FxHashMap::default();
        let mut own = |symbol: SymbolId, id: FnId, at: u32| {
            let entry = owners
                .entry(symbol)
                .or_insert((Some(id), FxHashSet::default()));
            if entry.0 != Some(id) {
                entry.0 = None;
            }
            entry.1.insert(at);
        };
        for &(id, symbol, at, _) in &spreads {
            own(symbol, id, at);
        }
        for row in &rows {
            own(row.array, row.function, row.at);
        }
        // Member tags, matched to the functions their objects hold.
        let mut resolved: Vec<(FnId, Summary)> = Vec::new();
        // Each object's member tags, by the start of its identifier.
        let mut objects: FxHashMap<SymbolId, FxHashSet<u32>> = FxHashMap::default();
        for tag in member_tags {
            solid_kernel::work::tick();
            objects.entry(tag.object).or_default().insert(tag.at);
            if let Some(&id) = held.get(&(tag.object, tag.key)) {
                for &(symbol, at, _) in &tag.summary.spreads {
                    own(symbol, id, at);
                }
                resolved.push((id, tag.summary));
            }
        }
        // Whether a binding is followed: its one function, when every use of it is a matched
        // one. Each binding's uses scanned once.
        let mut followed: FxHashMap<SymbolId, Option<FnId>> = FxHashMap::default();
        for (&symbol, (owner, at)) in &owners {
            let all = calls.uses(symbol).iter().all(|(used, found)| {
                solid_kernel::work::tick();
                *used == symbol && at.contains(&found.span.start)
            });
            followed.insert(symbol, owner.filter(|_| all));
        }
        let followed = |symbol: SymbolId, id: FnId| followed.get(&symbol) == Some(&Some(id));
        // A spread of a binding: its literal's keys when followed (once per component and
        // binding: they are the same at every tag), else every key unknown.
        let mut spread_once: FxHashSet<(FnId, SymbolId)> = FxHashSet::default();
        let mut spread = |id: FnId, symbol: SymbolId, span: Span, component: &mut Component| {
            solid_kernel::work::tick();
            match literals.get(&symbol) {
                Some(Literal::Object(keys)) if followed(symbol, id) => {
                    if spread_once.insert((id, symbol)) {
                        // Read from an object the module holds, which a call may write in
                        // between: never stable.
                        component.add(Summary {
                            found: keys.clone(),
                            unstable: keys.iter().map(|(key, _)| key.clone()).collect(),
                            ..Summary::default()
                        });
                    }
                }
                _ => {
                    component.unknown.get_or_insert(Unproven::Spread(span));
                }
            }
        };
        for (id, summary) in resolved {
            let Some(component) = components.get_mut(&id) else {
                continue;
            };
            component.seen += 1;
            component.tags += 1;
            for &(symbol, _, span) in &summary.spreads {
                spread(id, symbol, span, component);
            }
            component.add(summary);
        }
        for &(id, symbol, _, span) in &spreads {
            if let Some(component) = components.get_mut(&id) {
                spread(id, symbol, span, component);
            }
        }
        // A row callback over an array that is not followed, or one whose function takes more
        // than the row (`(item, index, array)`: the array is its own to write): a site not seen.
        for row in &rows {
            solid_kernel::work::tick();
            if let Some(component) = components.get_mut(&row.function)
                && !(matches!(literals.get(&row.array), Some(Literal::Rows))
                    && followed(row.array, row.function)
                    && !parameters.contains(&row.function))
            {
                component.seen = u32::MAX;
            }
        }
        // Whether every use of an object holding functions run by member tags is one of its
        // member tags, or a read that passes nothing on (`Calls::function_use` followed every
        // one, so no other code replaces `o.k`): then those tags are each function's every
        // render site. Each object's uses scanned once.
        let mut holders: FxHashMap<FnId, SymbolId> = FxHashMap::default();
        let mut accounted_objects: FxHashMap<SymbolId, bool> = FxHashMap::default();
        for (&(object, _), &id) in &held {
            solid_kernel::work::tick();
            holders.insert(id, object);
            accounted_objects.entry(object).or_insert_with(|| {
                let tags = objects.get(&object);
                calls.uses(object).iter().all(|(used, found)| {
                    solid_kernel::work::tick();
                    *used == object
                        && match found.kind {
                            UseKind::Member { write: false } | UseKind::Typeof => true,
                            UseKind::MemberEscape => {
                                tags.is_some_and(|tags| tags.contains(&found.span.start))
                            }
                            _ => false,
                        }
                })
            });
        }

        for (&id, component) in components.iter_mut() {
            solid_kernel::work::tick();
            if members.contains(&id) {
                let accounted = holders
                    .get(&id)
                    .is_some_and(|object| accounted_objects[object]);
                if accounted && component.seen > 0 {
                    component.sites = component.seen;
                } else {
                    component.seen = u32::MAX;
                }
                continue;
            }
            if component.seen != component.sites {
                continue;
            }
            // Something runs it, and every use of its binding is one of its matched tags, their
            // closing tags, its matched direct calls or row calls (the call graph records a
            // closing tag's name as a use that escapes, `Escape::Other`, and an argument as
            // `Escape::Passed`, keeping the first escape only).
            let runs =
                component.seen > 0 || !component.rows.is_empty() || !component.for_rows.is_empty();
            let accounted = runs
                && component.symbol.is_some_and(|symbol| {
                    calls.uses(symbol).iter().all(|(used, found)| {
                        solid_kernel::work::tick();
                        *used == symbol
                            && match found.kind {
                                UseKind::Tag { component: true } => {
                                    tags.get(&found.span.start) == Some(&id)
                                }
                                UseKind::Other => {
                                    component.closing.contains(&found.span.start)
                                        || component.for_rows.contains(&found.span.start)
                                }
                                UseKind::Call { call } => component.calls.contains(&call),
                                UseKind::Argument { call, index: 0 } => {
                                    component.rows.contains(&call)
                                }
                                UseKind::Typeof => true,
                                _ => false,
                            }
                    })
                });
            if !accounted {
                component.seen = u32::MAX;
            }
        }
        Self { components }
    }

    /// Whether every render site of `id` may be one this fact sees, from the call graph alone
    /// (see the module documentation): its own binding's tags, direct calls and row callbacks
    /// (every site a tag or a direct call, escaping nowhere but maybe through a closing tag,
    /// [`Escape::Other`], or an argument, [`Escape::Passed`], which [`PropConstancy::find`]
    /// then checks use by use); or the member tags of an object `Calls::function_use` followed
    /// ([`FunctionUse::rendered`](crate::calls::FunctionUse), never called, not escaping).
    /// Linear in its sites.
    pub fn qualifies(calls: &Calls, id: FnId) -> bool {
        Self::run_by(calls, id).is_some()
    }

    fn run_by(calls: &Calls, id: FnId) -> Option<RunBy> {
        if calls.opaque() {
            return None;
        }
        let info = calls.get(id);
        let sites = calls.sites(id);
        if !sites.iter().all(|site| {
            solid_kernel::work::tick();
            matches!(site.kind, SiteKind::Callback(Role::Render) | SiteKind::Call)
        }) {
            return None;
        }
        match info.escape {
            None if !sites.is_empty() => return Some(RunBy::Own),
            // A closing tag's name, or a `<For>` child (`<For each={ROWS}>{Row}</For>`, no
            // site): the walk accounts for every use of the binding, and something must run
            // it (a matched tag, call or row).
            Some(Escape::Other | Escape::Passed) => return Some(RunBy::Own),
            _ => {}
        }
        let used = info
            .node
            .map(|node| calls.function_use(node))
            .unwrap_or_default();
        (sites.is_empty() && used.rendered && !used.called && !used.escapes)
            .then_some(RunBy::Members)
    }

    /// Whether the prop `key` of the component `id` never changes.
    pub fn prop(&self, id: FnId, key: &str) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component.keys.get(key) {
            Some(Some(span)) => Constancy::Unknown(Unproven::Changing(*span)),
            // Constant wherever passed, absent elsewhere.
            Some(None) | None => Constancy::Constant,
        }
    }

    /// Whether `props.key` of the component `id` reads the same value, the same object, at
    /// every read until a reactive write, at every render site: every site is matched and
    /// every key at it known (no spread of unknown keys, no namespaced attribute), and every tag
    /// passes at the key nothing, a string, a value the compiler passes plain (evaluated once
    /// when the tag runs), a constant that builds no object ([`builds_object`]: not a literal,
    /// a call, `new`, a function or JSX) or a bare read of a signal holding a value
    /// ([`PropConstancy::find_reading`]); a direct call or a row passes a constant. Never
    /// `ref`, JSX, a child that is not text or plain, a key a spread of a binding gives, nor a
    /// getter computing anew: a new object, a new node, a getter with effects, plain data a call
    /// of the component's may change.
    pub fn stable(&self, id: FnId, key: &str) -> bool {
        self.seen(id).is_some_and(|component| {
            component.unknown.is_none()
                && !component.unstable.contains(key)
                && ((component.rows.is_empty() && component.for_rows.is_empty())
                    || self.prop(id, key).is_constant())
        })
    }

    /// Whether every render site of the component `id` is a tag, and every tag passes at
    /// `path`'s first key an object literal of data properties ([`literal_paths`]), each key
    /// of `path` but the last naming such a literal again, and the last one a stable value:
    /// `props.inbox.value` (`["inbox", "value"]`) reads at every tag what the tag wrote
    /// there (`inbox={{ value: v }}`, `v` evaluated once or constant), through objects that no
    /// code but the component's own holds, and that hold no getter, method or prototype of
    /// their own. `false` for a path of fewer than two keys, a component with a spread or a
    /// namespaced attribute at a tag, or rendered by a direct call or a row callback.
    pub fn literal(&self, id: FnId, path: &[&str]) -> bool {
        let Some(component) = self.seen(id) else {
            return false;
        };
        if path.len() < 2
            || component.unknown.is_some()
            || component.tags == 0
            || component.tags != component.seen
            || !component.rows.is_empty()
            || !component.for_rows.is_empty()
        {
            return false;
        }
        let mut prefix: Vec<CompactStr> = Vec::with_capacity(path.len());
        for (index, key) in path.iter().enumerate() {
            solid_kernel::work::tick();
            prefix.push((*key).into());
            let Some(found) = component.literals.get(&prefix) else {
                return false;
            };
            let last = index + 1 == path.len();
            if found.tags != component.tags || (!last && !found.object) || (last && !found.stable) {
                return false;
            }
        }
        true
    }

    /// Whether every prop of the component `id` never changes (a rest pattern's object holds
    /// them all), and its keys are fixed at every tag (no spread).
    pub fn every(&self, id: FnId) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component
            .keys
            .values()
            .flatten()
            .min_by_key(|span| span.start)
        {
            Some(span) => Constancy::Unknown(Unproven::Changing(*span)),
            None => Constancy::Constant,
        }
    }

    /// The component's sites, when every render site was matched to one.
    fn seen(&self, id: FnId) -> Option<&Component> {
        self.components
            .get(&id)
            .filter(|component| component.seen == component.sites)
    }
}

/// How a qualifying function is run ([`PropConstancy::qualifies`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunBy {
    /// Through its own binding: tags, direct calls, row callbacks.
    Own,
    /// By member tags of the objects holding it.
    Members,
}

/// A member tag `<o.k … />`, matched to its function once the walk has seen `o`'s literal.
struct MemberTag {
    object: SymbolId,
    key: CompactStr,
    /// The start of `o`'s identifier.
    at: u32,
    summary: Summary,
}

/// A row callback `ROWS.map(Row)` of a qualifying function.
struct Row {
    function: FnId,
    array: SymbolId,
    /// The start of the array's identifier.
    at: u32,
}

/// What a `const` asked about holds ([`Literals`]).
#[derive(Debug)]
enum Literal {
    /// An object literal of data properties at static keys, each value constant: its keys.
    Object(Vec<(CompactStr, Option<Span>)>),
    /// An array literal whose every element is a constant primitive or such an object literal.
    Rows,
}

/// The walk over the qualifying components' tags, direct calls and row callbacks.
struct Tags<'w> {
    scoping: &'w Scoping,
    calls: &'w Calls,
    jsx: &'w JsxFacts,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    reads: &'w dyn Fn(&Expression<'_>) -> bool,
    tags: &'w FxHashMap<u32, FnId>,
    members: &'w FxHashSet<FnId>,
    components: &'w mut FxHashMap<FnId, Component>,
    /// The functions run by member tags, by the `const` object holding them and the key.
    held: FxHashMap<(SymbolId, CompactStr), FnId>,
    member_tags: Vec<MemberTag>,
    /// `{...name}` at a tag of a component run through its binding: the component, the
    /// binding, its identifier's start, the spread.
    spreads: Vec<(FnId, SymbolId, u32, Span)>,
    rows: Vec<Row>,
    /// The qualifying functions with more than one parameter (or a rest): a row callback's
    /// third argument is the array itself, whose other rows it could write.
    parameters: FxHashSet<FnId>,
}

impl Tags<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    /// The qualifying component a tag renders, when its name is one of the sites.
    fn component(&self, element: &JSXOpeningElement<'_>) -> Option<FnId> {
        let JSXElementName::IdentifierReference(name) = &element.name else {
            return None;
        };
        self.tags.get(&name.span.start).copied()
    }

    /// The qualifying function a binding holds, run through that binding.
    fn bound(&self, identifier: &IdentifierReference<'_>) -> Option<(FnId, SymbolId)> {
        let symbol = self.symbol(identifier)?;
        let id = self.calls.bound(symbol)?;
        (self.components.contains_key(&id) && !self.members.contains(&id)).then_some((id, symbol))
    }

    /// What a tag's attributes and children pass.
    fn summary(&self, element: &JSXElement<'_>) -> Summary {
        let constant = self.constant;
        let mut summary = Summary::default();
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        summary
                            .unknown
                            .get_or_insert(Unproven::Namespaced(attribute.span));
                        continue;
                    };
                    let key = name.name.as_str();
                    // Whether the value is constant, and whether it is the same at every read.
                    let (fixed, stable) = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => (true, true),
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            match container.expression.as_expression() {
                                Some(expression) => {
                                    let plain = self.plain(expression, true);
                                    literal_paths(
                                        key,
                                        expression,
                                        plain,
                                        constant,
                                        &mut summary.literals,
                                    );
                                    self.value(expression, plain)
                                }
                                None => (false, false),
                            }
                        }
                        Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => {
                            (false, false)
                        }
                    };
                    if key == "ref" || !stable {
                        summary.unstable.push(key.into());
                    }
                    let fixed = key != "ref" && fixed;
                    summary
                        .found
                        .push((key.into(), (!fixed).then_some(attribute.span)));
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    // `{...name}`: a `const` object literal, checked once the walk is done.
                    if let Expression::Identifier(identifier) = unwrapped(&spread.argument)
                        && let Some(symbol) = self.symbol(identifier)
                        && self.scoping.symbol_flags(symbol).is_const_variable()
                    {
                        summary
                            .spreads
                            .push((symbol, identifier.span.start, spread.span));
                    } else if !self.literal_spread(&spread.argument, &mut summary) {
                        summary.unknown.get_or_insert(Unproven::Spread(spread.span));
                    }
                }
            }
        }
        if !element.children.is_empty() {
            let (text, stable) = match element.children.as_slice() {
                // One expression the compiler passes as it is: `children: value`.
                [JSXChild::ExpressionContainer(container)] => {
                    match container.expression.as_expression() {
                        Some(expression) => {
                            let plain = self.plain(expression, true);
                            (plain, plain || (self.reads)(expression))
                        }
                        None => (false, false),
                    }
                }
                children => {
                    let text = children.iter().all(|child| {
                        solid_kernel::work::tick();
                        matches!(child, JSXChild::Text(_))
                    });
                    (text, text)
                }
            };
            if !stable {
                summary.unstable.push("children".into());
            }
            let span = element
                .children
                .first()
                .map(GetSpan::span)
                .unwrap_or(element.span);
            summary
                .found
                .push(("children".into(), (!text).then_some(span)));
        }
        summary.unique_literals();
        summary
    }

    fn element(&mut self, id: FnId, element: &JSXElement<'_>) {
        let mut summary = self.summary(element);
        let symbol = match &element.opening_element.name {
            JSXElementName::IdentifierReference(name) => self.symbol(name),
            _ => None,
        };
        let closing = match element
            .closing_element
            .as_ref()
            .map(|closing| &closing.name)
        {
            Some(JSXElementName::IdentifierReference(name)) => Some(name.span.start),
            _ => None,
        };
        self.spreads.extend(
            summary
                .spreads
                .drain(..)
                .map(|(symbol, at, span)| (id, symbol, at, span)),
        );
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.seen += 1;
        component.tags += 1;
        component.see(symbol);
        component.closing.extend(closing);
        component.add(summary);
    }

    /// `<o.k … />` with `o` an identifier: kept until the walk has seen what `o` holds.
    fn member_tag(&mut self, element: &JSXElement<'_>) {
        if self.members.is_empty() {
            return;
        }
        let JSXElementName::MemberExpression(member) = &element.opening_element.name else {
            return;
        };
        let JSXMemberExpressionObject::IdentifierReference(object) = &member.object else {
            return;
        };
        let Some(symbol) = self.symbol(object) else {
            return;
        };
        let summary = self.summary(element);
        self.member_tags.push(MemberTag {
            object: symbol,
            key: member.property.name.as_str().into(),
            at: object.span.start,
            summary,
        });
    }

    /// A direct call `Row(argument)` of a qualifying function's binding: a site whose
    /// argument is an object literal of constants ([`data_literal`]); any other call is a site
    /// left unmatched.
    fn call(&mut self, call: &CallExpression<'_>) {
        let Expression::Identifier(callee) = unwrapped(&call.callee) else {
            return;
        };
        if call.optional {
            return;
        }
        let Some((id, symbol)) = self.bound(callee) else {
            return;
        };
        let constant = self.constant;
        let fixed = match call.arguments.first().and_then(Argument::as_expression) {
            Some(Expression::ObjectExpression(object)) => data_literal(object, constant)
                .is_some_and(|keys| keys.iter().all(|(_, changing)| changing.is_none())),
            _ => false,
        };
        if !fixed {
            return;
        }
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.seen += 1;
        component.see(Some(symbol));
        component.calls.insert(call.node_id());
    }

    /// `ROWS.map(Row)`, with `ROWS` an identifier and `Row` a qualifying function's binding:
    /// a row callback over `ROWS`, checked once the walk is done.
    fn row(&mut self, call: &CallExpression<'_>) {
        let Expression::StaticMemberExpression(member) = unwrapped(&call.callee) else {
            return;
        };
        if call.optional || member.optional || member.property.name != "map" {
            return;
        }
        let Expression::Identifier(array) = unwrapped(&member.object) else {
            return;
        };
        let [argument] = call.arguments.as_slice() else {
            return;
        };
        let Some(Expression::Identifier(callback)) = argument.as_expression().map(unwrapped) else {
            return;
        };
        let Some((id, symbol)) = self.bound(callback) else {
            return;
        };
        let Some(array_symbol) = self
            .symbol(array)
            .filter(|&symbol| self.scoping.symbol_flags(symbol).is_const_variable())
        else {
            return;
        };
        self.rows.push(Row {
            function: id,
            array: array_symbol,
            at: array.span.start,
        });
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.see(Some(symbol));
        component.rows.insert(call.node_id());
    }

    /// `<For each={ROWS}>{Row}</For>` (Solid's `For`, proven), with `ROWS` a `const`'s
    /// identifier, `Row` a qualifying function's binding and the one child the transform keeps,
    /// no spread: rows over `ROWS`, as `ROWS.map(Row)`, checked once the walk is done.
    fn for_row(&mut self, element: &JSXElement<'_>) {
        if self.calls.component(element.node_id()) != Some(crate::calls::SolidComponent::For) {
            return;
        }
        let mut each = None;
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                        if name.name == "each") =>
                {
                    each = match &attribute.value {
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            container.expression.as_expression().map(unwrapped)
                        }
                        _ => None,
                    };
                }
                JSXAttributeItem::Attribute(_) => {}
                JSXAttributeItem::SpreadAttribute(_) => return,
            }
        }
        let Some(Expression::Identifier(array)) = each else {
            return;
        };
        let mut kept = element.children.iter().filter(|child| {
            solid_kernel::work::tick();
            crate::jsx::component_child_kept(child)
        });
        let (Some(JSXChild::ExpressionContainer(child)), None) = (kept.next(), kept.next()) else {
            return;
        };
        let Some(Expression::Identifier(callback)) =
            child.expression.as_expression().map(unwrapped)
        else {
            return;
        };
        let Some((id, symbol)) = self.bound(callback) else {
            return;
        };
        let Some(array_symbol) = self
            .symbol(array)
            .filter(|&symbol| self.scoping.symbol_flags(symbol).is_const_variable())
        else {
            return;
        };
        self.rows.push(Row {
            function: id,
            array: array_symbol,
            at: array.span.start,
        });
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.see(Some(symbol));
        component.for_rows.insert(callback.span.start);
    }

    /// Records a qualifying function that takes more than one parameter.
    fn parameters(&mut self, node: NodeId, parameters: &FormalParameters<'_>) {
        if (parameters.items.len() > 1 || parameters.rest.is_some())
            && let Some(id) = self.calls.function(node)
            && self.components.contains_key(&id)
        {
            self.parameters.insert(id);
        }
    }

    /// Whether the compiler passes `expression` as it is, evaluated once when the tag runs: a
    /// plain data property for an attribute or the one child (`tags`, the render plan's
    /// `isDynamic(value, { checkMember: true, checkTags: true })`), a source object of its own
    /// for a spread (not `tags`). Never through the static marker (see the module
    /// documentation). An expression the JSX facts do not answer is not plain.
    fn plain(&self, expression: &Expression<'_>, tags: bool) -> bool {
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| !dynamic.is_dynamic(tags, false))
    }

    /// Whether `expression`, passed plain or not (`plain`), is constant, and whether it is the
    /// same value, the same object, at every read ([`PropConstancy::stable`]): plain, a
    /// constant that builds no object, or a bare read of a signal holding a value (`reads`).
    fn value(&self, expression: &Expression<'_>, plain: bool) -> (bool, bool) {
        if plain {
            return (true, true);
        }
        let fixed = (self.constant)(expression);
        let stable = (fixed && !builds_object(expression)) || (self.reads)(expression);
        (fixed, stable)
    }

    /// A spread of an object literal of plain data properties at static keys: each its own
    /// attribute. `false` for anything else.
    fn literal_spread(&self, argument: &Expression<'_>, summary: &mut Summary) -> bool {
        let Expression::ObjectExpression(object) = argument.without_parentheses() else {
            return false;
        };
        // The literal passed as it is, one source object: every value read from it is the one
        // evaluated when the tag ran.
        let plain = self.plain(argument, false);
        let start = summary.found.len();
        let unstable = summary.unstable.len();
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                summary.found.truncate(start);
                summary.unstable.truncate(unstable);
                return false;
            };
            // A data property at a static key (a getter or a method is another kind).
            let Some(key) = static_key(&property.key) else {
                summary.found.truncate(start);
                summary.unstable.truncate(unstable);
                return false;
            };
            let (fixed, stable) = self.value(&property.value, plain);
            if key == "ref" || !stable {
                summary.unstable.push(key.into());
            }
            let fixed = key != "ref" && fixed;
            summary
                .found
                .push((key.into(), (!fixed).then_some(property.span)));
        }
        // Behind a getter, the compiler passes the literal as a function source (`merge(() =>
        // ({ … }))`), evaluated again at the read of any key: one value computed anew there
        // runs at every read of the others too.
        if !plain && summary.unstable.len() > unstable {
            let keys: Vec<CompactStr> = summary.found[start..]
                .iter()
                .map(|(key, _)| key.clone())
                .collect();
            summary.unstable.extend(keys);
        }
        true
    }
}

impl Component {
    /// One more site naming `symbol`: all must name the same binding.
    fn see(&mut self, symbol: Option<SymbolId>) {
        if self.symbol.is_none() {
            self.symbol = symbol;
        } else if symbol != self.symbol {
            self.seen = u32::MAX;
        }
    }
}

/// A property key written statically (an identifier, or a string), other than `__proto__`.
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
        _ => None,
    }
    .filter(|key| *key != "__proto__")
}

/// How many keys deep [`literal_paths`] follows nested literals.
const LITERAL_DEPTH: usize = 8;

/// Whether an object literal holds only data properties at static keys (no getter, setter,
/// method, spread, computed key or `__proto__`): what it holds at a key is that property's
/// value, which no code of its own computes, and nothing names the literal itself.
fn data_object(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| {
        solid_kernel::work::tick();
        matches!(property, ObjectPropertyKind::ObjectProperty(property)
            if static_key(&property.key).is_some())
    })
}

/// The key paths an attribute's value (`expression`, at `key`) shows through object literals of
/// data properties ([`data_object`]), into `out`: `key` itself when its value is one, then each
/// of its properties, through nested literals (up to [`LITERAL_DEPTH`] keys; a worklist). A
/// path is an object when its value is such a literal, and stable when it reads the same value,
/// the same object, at every read of the prop: always when the compiler passes the attribute
/// plain (evaluated once, when the tag runs); behind a getter (the literal built again at each
/// read) when the value is constant and builds no object ([`builds_object`]). An object built
/// behind a getter is new at each read, which nothing else holds: what matters is what it
/// holds.
fn literal_paths(
    key: &str,
    expression: &Expression<'_>,
    plain: bool,
    constant: &dyn Fn(&Expression<'_>) -> bool,
    out: &mut Vec<(Vec<CompactStr>, LiteralPath)>,
) {
    let Expression::ObjectExpression(object) = unwrapped(expression) else {
        return;
    };
    if !data_object(object) {
        return;
    }
    let root = vec![CompactStr::from(key)];
    out.push((
        root.clone(),
        LiteralPath {
            tags: 1,
            object: true,
            stable: plain,
        },
    ));
    let mut stack = vec![(root, &**object)];
    while let Some((path, object)) = stack.pop() {
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                continue;
            };
            let Some(name) = static_key(&property.key) else {
                continue;
            };
            let mut child = path.clone();
            child.push(name.into());
            let value = &property.value;
            match unwrapped(value) {
                Expression::ObjectExpression(inner)
                    if child.len() < LITERAL_DEPTH && data_object(inner) =>
                {
                    out.push((
                        child.clone(),
                        LiteralPath {
                            tags: 1,
                            object: true,
                            stable: plain,
                        },
                    ));
                    stack.push((child, &**inner));
                }
                _ => out.push((
                    child,
                    LiteralPath {
                        tags: 1,
                        object: false,
                        stable: plain || (constant(value) && !builds_object(value)),
                    },
                )),
            }
        }
    }
}

/// Whether evaluating `expression` may build a new object (a literal, a function, a call's
/// result, `new`, a regular expression, JSX): a constant such value is equal at each
/// evaluation, never the same object. A worklist over the operands that may be the value.
fn builds_object(expression: &Expression<'_>) -> bool {
    let mut stack = vec![expression];
    while let Some(expression) = stack.pop() {
        solid_kernel::work::tick();
        match unwrapped(expression) {
            Expression::ConditionalExpression(conditional) => {
                stack.push(&conditional.consequent);
                stack.push(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                stack.push(&logical.left);
                stack.push(&logical.right);
            }
            Expression::SequenceExpression(sequence) => {
                stack.extend(sequence.expressions.last());
            }
            Expression::AssignmentExpression(assignment) => stack.push(&assignment.right),
            Expression::Identifier(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::PrivateInExpression(_)
            | Expression::ThisExpression(_)
            | Expression::Super(_) => {}
            _ => return true,
        }
    }
    false
}

/// The keys of an object literal of data properties at static keys (no getter, setter,
/// method, spread, computed key or `__proto__`), each with its span when its value is not
/// constant (or the key is `ref`, which the compiler treats as a function to call); `None`
/// for any other literal.
fn data_literal(
    object: &ObjectExpression<'_>,
    constant: &dyn Fn(&Expression<'_>) -> bool,
) -> Option<Vec<(CompactStr, Option<Span>)>> {
    let mut keys = Vec::with_capacity(object.properties.len());
    for property in &object.properties {
        solid_kernel::work::tick();
        // Getters, setters and methods are another variant in oxc
        // (`ObjectPropertyKind::MethodProperty`), so an `ObjectProperty` is always a data
        // property: no test of its kind is needed, and none could be made. The evaluation
        // fact answers `Settled::Invariant` for any function value, so a getter taken for a
        // data property would read as a constant: `getters_and_methods_are_another_variant`
        // (tests/prop_constancy.rs) pins the parser's split. `literal_spread` and the
        // member-holder walk rely on it too.
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let key = static_key(&property.key)?;
        let fixed = key != "ref" && constant(&property.value);
        keys.push((key.into(), (!fixed).then_some(property.span)));
    }
    Some(keys)
}

/// Whether an array literal's every element is a primitive literal or an object literal of
/// constants ([`data_literal`]): a row read from it never changes while no code writes it.
fn row_literal(array: &ArrayExpression<'_>, constant: &dyn Fn(&Expression<'_>) -> bool) -> bool {
    array.elements.iter().all(|element| {
        solid_kernel::work::tick();
        match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            element => match element.as_expression().map(unwrapped) {
                Some(Expression::ObjectExpression(object)) => data_literal(object, constant)
                    .is_some_and(|keys| keys.iter().all(|(_, changing)| changing.is_none())),
                Some(
                    expression @ (Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::BigIntLiteral(_)),
                ) => constant(expression),
                _ => false,
            },
        }
    })
}

/// The second walk: what each `const` asked about holds ([`Literal`]).
struct Literals<'w> {
    scoping: &'w Scoping,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    wanted: FxHashSet<SymbolId>,
    found: FxHashMap<SymbolId, Literal>,
}

impl<'a> Visit<'a> for Literals<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && self.wanted.contains(&symbol)
            && self.scoping.symbol_flags(symbol).is_const_variable()
            && let Some(init) = &declarator.init
        {
            let literal = match unwrapped(init) {
                Expression::ObjectExpression(object) => {
                    data_literal(object, self.constant).map(Literal::Object)
                }
                Expression::ArrayExpression(array) => {
                    row_literal(array, self.constant).then_some(Literal::Rows)
                }
                _ => None,
            };
            if let Some(literal) = literal {
                self.found.insert(symbol, literal);
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

impl<'a> Visit<'a> for Tags<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let Some(id) = self.component(&element.opening_element) {
            self.element(id, element);
        } else {
            self.member_tag(element);
            self.for_row(element);
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.call(call);
        self.row(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.parameters(function.node_id(), &function.params);
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.parameters(arrow.node_id(), &arrow.params);
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        // `const o = { k: <function>, … }` holding a function run by member tags.
        if !self.members.is_empty()
            && let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && self.scoping.symbol_flags(symbol).is_const_variable()
            && let Some(Expression::ObjectExpression(object)) =
                declarator.init.as_ref().map(unwrapped)
        {
            for property in &object.properties {
                solid_kernel::work::tick();
                if let ObjectPropertyKind::ObjectProperty(property) = property
                    && let Some(key) = static_key(&property.key)
                    && let node = match unwrapped(&property.value) {
                        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
                        Expression::FunctionExpression(function) => Some(function.node_id()),
                        _ => None,
                    }
                    && let Some(function) = node.and_then(|node| self.calls.function(node))
                    && self.members.contains(&function)
                {
                    self.held.insert((symbol, key.into()), function);
                }
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

/// How each binding of the module is used where a props object could be handed on
/// (opus-pr151 B1): the bindings with a reference anywhere but a read of one of its members, an
/// object pattern's initializer or a JSX spread's argument ([`HandedOn::escapes`]), and the
/// bindings a `const`/`let` declarator's initializer hands one on to, as the whole initializer
/// (an alias, `const p = props`) or as an argument of the call that is the whole initializer
/// (`const m = merge(d, props)`) ([`HandedOn::into`]).
///
/// A props object used only these ways is never written through code the component does not
/// show: a member read reads (never a method's receiver: `props.f()` hands `this` on), an object
/// pattern reads, a JSX spread is read by `mergeProps` (but a spread at a component tag that
/// passes no attribute and no child the transform keeps: the component may get the object
/// itself, `createComponent(D, props)`, or `merge`'s one truthy source, `mergeProps(props,
/// none)`; an escape), and a binding it flows into is the
/// asker's to check (Solid's `merge`/`omit` results and aliases are props objects of their own;
/// any other binding is a hand-off). Any other use (an argument, `Object.assign(props, …)`,
/// `[props]`, `q = props`, `p={props}`, a returned or stored value, a member as an assignment,
/// update, `delete` or destructuring target, a method's receiver) is an escape.
///
/// One walk of the module, built on first use by a reader about to drop a report; a hash-set
/// insertion per escaping reference, nothing per other node.
#[derive(Debug, Default)]
pub struct HandedOn {
    escapes: rustc_hash::FxHashSet<SymbolId>,
    into: FxHashMap<SymbolId, Vec<SymbolId>>,
}

impl HandedOn {
    pub fn find(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut walk = Handing {
            scoping,
            found: HandedOn::default(),
            target: 0,
        };
        walk.visit_program(program);
        walk.found
    }

    /// Whether some reference to `symbol` may hand it on (see the type's documentation).
    pub fn escapes(&self, symbol: SymbolId) -> bool {
        self.escapes.contains(&symbol)
    }

    /// The bindings a declarator's initializer hands `symbol` on to.
    pub fn into(&self, symbol: SymbolId) -> &[SymbolId] {
        self.into.get(&symbol).map_or(&[], Vec::as_slice)
    }
}

/// The walk of [`HandedOn::find`].
struct Handing<'s> {
    scoping: &'s Scoping,
    found: HandedOn,
    /// Inside an assignment, update or `delete` target: a member's object there is written.
    target: u32,
}

/// `expression` through parentheses and TypeScript's wrappers.
fn unwrapped<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

impl Handing<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    fn escape(&mut self, identifier: &IdentifierReference<'_>) {
        if let Some(symbol) = self.symbol(identifier) {
            self.found.escapes.insert(symbol);
        }
    }

    /// A member's object: read, unless the member is written (an escape then).
    fn object(&mut self, object: &Expression<'_>) -> bool {
        match object {
            Expression::Identifier(identifier) => {
                if self.target > 0 {
                    self.escape(identifier);
                }
                true
            }
            _ => false,
        }
    }

    /// A callee whose member hands its object on as `this` (`props.f()`, `(props.f)()`,
    /// `props.f?.()`, ``props.f`…` ``).
    fn receiver(&mut self, callee: &Expression<'_>) {
        let object = match unwrapped(callee) {
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            Expression::PrivateFieldExpression(member) => &member.object,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => &member.object,
                ChainElement::ComputedMemberExpression(member) => &member.object,
                ChainElement::PrivateFieldExpression(member) => &member.object,
                _ => return,
            },
            _ => return,
        };
        if let Expression::Identifier(identifier) = unwrapped(object) {
            self.escape(identifier);
        }
    }

    /// A call, its arguments' identifiers handed on to `into` when it is a declarator's whole
    /// initializer.
    fn call<'a>(&mut self, call: &CallExpression<'a>, into: Option<SymbolId>) {
        solid_kernel::work::tick();
        self.receiver(&call.callee);
        self.visit_expression(&call.callee);
        for argument in &call.arguments {
            solid_kernel::work::tick();
            match (into, argument.as_expression().map(unwrapped)) {
                (Some(into), Some(Expression::Identifier(identifier))) => {
                    if let Some(symbol) = self.symbol(identifier) {
                        self.found.into.entry(symbol).or_default().push(into);
                    }
                }
                _ => self.visit_argument(argument),
            }
        }
    }
}

impl<'a> Visit<'a> for Handing<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        solid_kernel::work::tick();
        self.escape(identifier);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
        // The key is read whatever the member is.
        let target = std::mem::take(&mut self.target);
        self.visit_expression(&member.expression);
        self.target = target;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.call(call, None);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.receiver(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_simple_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let delete = unary.operator == UnaryOperator::Delete;
        self.target += u32::from(delete);
        walk::walk_unary_expression(self, unary);
        self.target -= u32::from(delete);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // A component tag's props argument is the transform's: its spreads and one object
        // literal of its attributes and kept children, as they are when there is one source,
        // through `mergeProps` otherwise (`solid_emit_dom`'s and `solid_emit_ssr`'s
        // `build_component`). Solid 2.0.4's `merge` returns its one truthy source as it is
        // ("a single non-function source is returned as is"), and a spread may be `undefined`
        // at run time. So unless the tag also passes that object literal, a source that is
        // always an object (an attribute other than `ref`, whose target the transform may
        // drop; a child the transform keeps, `crate::jsx::component_child_kept`), any spread of
        // a binding may be the component's props object itself, which it may write: an escape.
        // A tag with that literal gets a `merge` view, which ignores writes.
        let opening = &element.opening_element;
        if crate::jsx::is_component_tag(&opening.name)
            && !opening.attributes.iter().any(|attribute| {
                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                    if !attribute.is_identifier("ref"))
            })
            && !element
                .children
                .iter()
                .any(crate::jsx::component_child_kept)
        {
            for attribute in &opening.attributes {
                solid_kernel::work::tick();
                if let JSXAttributeItem::SpreadAttribute(spread) = attribute
                    && let Expression::Identifier(identifier) = unwrapped(&spread.argument)
                {
                    self.escape(identifier);
                }
            }
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        // `mergeProps` reads the spread object's keys and values.
        if !matches!(unwrapped(&spread.argument), Expression::Identifier(_)) {
            walk::walk_jsx_spread_attribute(self, spread);
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let Some(init) = &declarator.init else {
            return walk::walk_variable_declarator(self, declarator);
        };
        match (&declarator.id, unwrapped(init)) {
            // An object pattern reads the keys it names (a rest copies the rest).
            (BindingPattern::ObjectPattern(pattern), Expression::Identifier(_)) => {
                self.visit_object_pattern(pattern);
            }
            (BindingPattern::BindingIdentifier(id), init) => {
                let into = id.symbol_id.get();
                match (into, init) {
                    (Some(into), Expression::Identifier(identifier)) => {
                        if let Some(symbol) = self.symbol(identifier) {
                            self.found.into.entry(symbol).or_default().push(into);
                        }
                    }
                    (into, Expression::CallExpression(call)) => self.call(call, into),
                    _ => walk::walk_variable_declarator(self, declarator),
                }
            }
            _ => walk::walk_variable_declarator(self, declarator),
        }
    }
}
