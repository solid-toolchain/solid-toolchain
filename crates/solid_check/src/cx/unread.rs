//! The props a local component never reads (research D3): [`CheckCx::prop_unread`], read by
//! [`CheckCx::dead`].
//!
//! Question: does the component a binding always holds never read the prop `key` of the props
//! object a render site builds for it? Answer: `true` only when the component's code names
//! every key it may read, and `key` is not among them:
//!
//! - the binding always holds one function ([`solid_semantic::Calls::bound`], in a module that
//!   is not opaque), not a class;
//! - its first parameter is the props object, and is one of:
//!   - absent (no parameter, no rest): nothing is read;
//!   - an object pattern with no rest element, no default for the whole, each key static: the
//!     keys it lists (a nested pattern or a default reads its key all the same);
//!   - a plain identifier ([`Tracked::Props`]: never written) whose every use is a member read
//!     ([`UseKind::Member`] not written, or [`UseKind::MemberEscape`]) written `props.key` or
//!     `props?.key` (an ASCII name right after it): C1's member-reads-only test
//!     (`cx/forwarded.rs`). A method called on it (`props.init()` runs with the props object as
//!     `this`), an alias, an argument (`merge(props)`, `omit(props, …)`, `splitProps`), a
//!     spread, a rest, a computed key, `in` or any other use names no key: nothing is answered;
//! - a `function` whose code never reads its `arguments` (`arguments[0]` is the props object).
//!
//! A read anywhere in the component counts, whether or not it runs (inside an effect, a
//! callback, `children(() => props.children)`).
//!
//! **Why each site is its own.** Solid's transform builds a new props object at each render
//! site and hands it to `createComponent(Comp, props)`, which only calls `Comp(props)` (Solid
//! 2.0.4, both builds, development too: its record keeps `props` for the development tools,
//! which this module does not run), as does solid-refresh's proxy in a development build. No
//! other code holds that object, so a key the component never reads is never read there,
//! whether the component also escapes, is exported or is rendered elsewhere (each of those has
//! a props object of its own). Who reads a getter decides only whether it runs: the transform
//! puts a dynamic value behind one, and passes any other value as it is, evaluated where the
//! element is built (`Modes::find_dead` applies D1's own condition). Across an edit, hot
//! reload may run the component's new code with a props object the old site built, which can
//! read a getter the old code never read: that is another source than the one analysed, and
//! the next analysis reads the new code.
//!
//! # Cost
//!
//! Nothing until asked (at a local component's element, by the walk of `CheckCx::dead`). On
//! the first ask, one walk of the module recording each function's first parameter; then, once
//! per component, a pass over its parameter's uses; a query is a hash lookup.

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::{ArrowFunctionExpression, BindingPattern, FormalParameters, Function};
use oxc_ast_visit::{Visit, walk};
use oxc_str::CompactStr;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{Calls, FnId, FunctionKind, Tracked, UseKind};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    /// Each function's first parameter, found once.
    params: OnceCell<FxHashMap<FnId, Params>>,
    /// The keys each component may read (`None`: not known), each found once.
    keys: RefCell<FxHashMap<FnId, Option<FxHashSet<CompactStr>>>>,
}

/// A function's first parameter, as the props object.
struct Params {
    /// The function's own scope (where its `arguments` is read).
    scope: ScopeId,
    /// An arrow: it has no `arguments` of its own.
    arrow: bool,
    first: First,
}

enum First {
    /// No parameter.
    None,
    /// A plain identifier.
    Identifier(SymbolId),
    /// An object pattern with static keys and no rest: the keys it reads.
    Keys(FxHashSet<CompactStr>),
    /// Anything else (a rest, a default, an array pattern, a computed key).
    Unknown,
}

impl CheckCx<'_, '_> {
    /// Whether the component the binding `symbol` always holds never reads the prop `key` of
    /// its props object (see the module documentation): `false` where that is not proven.
    pub(crate) fn prop_unread(&self, symbol: SymbolId, key: &str) -> bool {
        let calls = self.calls();
        if calls.opaque() {
            return false;
        }
        let Some(id) = calls
            .bound(symbol)
            .filter(|&id| calls.get(id).kind == FunctionKind::Function)
        else {
            return false;
        };
        if let Some(keys) = self.shared.unread.keys.borrow().get(&id) {
            return keys.as_ref().is_some_and(|keys| !keys.contains(key));
        }
        let keys = self.read_keys(id);
        let unread = keys.as_ref().is_some_and(|keys| !keys.contains(key));
        self.shared.unread.keys.borrow_mut().insert(id, keys);
        unread
    }

    /// The keys the component `id` may read of its props object; `None` when it is not known.
    fn read_keys(&self, id: FnId) -> Option<FxHashSet<CompactStr>> {
        let calls = self.calls();
        let params = self
            .shared
            .unread
            .params
            .get_or_init(|| Walk::find(&self.module.program, calls));
        let params = params.get(&id)?;
        if !params.arrow && self.reads_arguments().contains(&params.scope) {
            return None;
        }
        let symbol = match &params.first {
            First::None => return Some(FxHashSet::default()),
            First::Keys(keys) => return Some(keys.clone()),
            First::Unknown => return None,
            First::Identifier(symbol) => *symbol,
        };
        if calls.tracked(symbol) != Some(Tracked::Props) {
            return None;
        }
        let source = self.source().as_bytes();
        let name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
        let mut keys = FxHashSet::default();
        for (_, used) in calls.uses(symbol) {
            solid_kernel::work::tick();
            if !matches!(
                used.kind,
                UseKind::Member { write: false } | UseKind::MemberEscape
            ) {
                return None;
            }
            let rest = source.get(used.span.end as usize..)?;
            let rest = rest
                .strip_prefix(b"?.")
                .or_else(|| rest.strip_prefix(b"."))?;
            let length = rest.iter().take_while(|byte| name(byte)).count();
            // A name that goes on past ASCII is not read here.
            if length == 0 || rest.get(length).is_some_and(|&byte| byte >= 0x80) {
                return None;
            }
            keys.insert(CompactStr::from(std::str::from_utf8(&rest[..length]).ok()?));
        }
        Some(keys)
    }
}

/// The walk recording each function's first parameter ([`Params`]).
struct Walk<'c> {
    calls: &'c Calls,
    params: FxHashMap<FnId, Params>,
}

impl Walk<'_> {
    fn find(program: &oxc_ast::ast::Program<'_>, calls: &Calls) -> FxHashMap<FnId, Params> {
        let mut walk = Walk {
            calls,
            params: FxHashMap::default(),
        };
        walk.visit_program(program);
        walk.params
    }

    fn record(
        &mut self,
        node: oxc_syntax::node::NodeId,
        scope: Option<ScopeId>,
        arrow: bool,
        params: &FormalParameters<'_>,
    ) {
        let (Some(id), Some(scope)) = (self.calls.function(node), scope) else {
            return;
        };
        let first = match params.items.first() {
            None if params.rest.is_none() => First::None,
            None => First::Unknown,
            Some(first) if first.initializer.is_some() || !first.decorators.is_empty() => {
                First::Unknown
            }
            Some(first) => match &first.pattern {
                BindingPattern::BindingIdentifier(identifier) => identifier
                    .symbol_id
                    .get()
                    .map_or(First::Unknown, First::Identifier),
                BindingPattern::ObjectPattern(pattern) if pattern.rest.is_none() => pattern
                    .properties
                    .iter()
                    .map(|property| {
                        property
                            .key
                            .static_name()
                            .and_then(|name| name.as_str().map(CompactStr::from))
                    })
                    .collect::<Option<FxHashSet<_>>>()
                    .map_or(First::Unknown, First::Keys),
                _ => First::Unknown,
            },
        };
        self.params.insert(
            id,
            Params {
                scope,
                arrow,
                first,
            },
        );
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    /// The scaling gate's work counter (`solid_kernel::work`): one unit per node entered.
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.body.is_some() {
            self.record(
                function.node_id(),
                function.scope_id.get(),
                false,
                &function.params,
            );
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.record(arrow.node_id(), arrow.scope_id.get(), true, &arrow.params);
        walk::walk_arrow_function_expression(self, arrow);
    }
}
