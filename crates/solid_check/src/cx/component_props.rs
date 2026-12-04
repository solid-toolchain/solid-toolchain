//! The JSX a user component is handed as props and may not insert in place
//! ([`CheckCx::in_props_not_in_place`]): the elements written in a component element's
//! children or attribute values, at any depth, unless the component is one of the runtime's
//! control flow built-ins that renders its children in place (`<Show>`, `<Switch>`, `<Match>`,
//! `<For>`, `<Repeat>`), or a component proven to insert that prop in place: one of this module
//! (#118, below) or an imported one a module summary proves (#134). The walk and the proofs are
//! [`solid_semantic::in_place`]'s, shared with the summaries (`solid_summary::in_place`).
//!
//! A component decides when, and whether, what it is handed is created and inserted: it may
//! resolve its children (`children(() => props.children)`, or read the getter) and insert them
//! later, elsewhere or never. During hydration the elements created while outside the document
//! claim the server's hydration keys at a different time than the server rendered them, so two
//! forms that create their elements at different moments (`.map`'s rows when the children are
//! read, `<For>`'s when its accessor is) hydrate the module's later elements differently
//! (`solid/prefer-for`, crates/solid_fuzz README F3).
//!
//! # Inserted in place (#118)
//!
//! A prop `key` of a component `C` is **inserted in place** when the getter is read only where
//! the compiler inserts it, so that whatever reading it creates is created inside that
//! insertion, as `<For>`'s rows are:
//!
//! - The tag names `C`'s binding and the call graph holds the function it is bound to
//!   ([`solid_semantic::Calls::bound`]: a declaration or a plain `const`, through plain
//!   aliases; nothing in an opaque module: a classic script, `eval`, `with`), under Solid's JSX
//!   transform ([`solid_semantic::Calls::solid_jsx`]); not `async` and no generator. The tag
//!   has no spread attribute (a spread merges the props object).
//! - The function has one parameter, a plain identifier (no pattern: destructuring reads every
//!   getter it names when the component runs; no default, no rest), and every use of it is a
//!   static member read (`props.title`): never passed, spread, aliased, written, read at a
//!   computed key or as a tag. Nor reached another way: a `function` whose code reads
//!   `arguments` (`arguments[0]` is the props object; arrows inside it share it, nested
//!   `function`s have their own: `solid_semantic::origins::reads_arguments`' rule, #135 B1) is
//!   not proven.
//! - `props.key` is read at most once, and that read is the whole expression of a JSX child
//!   (`<div>{props.children}</div>`, parentheses and TypeScript wrappers aside) whose parent is
//!   a native element, or that sits in the children or an attribute of a component proven for
//!   that prop, possibly through in-place built-ins' children
//!   (`<Inner><Show when={…}>{props.children}</Show></Inner>`: equal to inlining the read into
//!   `Inner`'s own in-place slot; at the root, `<div><Show>{props.children}</Show></div>` is
//!   not proven), written in the function's own code (no nested function), in JSX the
//!   function returns (an arrow's expression body, or a `return` statement of its body's own
//!   statements) through native elements, fragments, the children of the in-place built-ins,
//!   and the props of components this rule proves for that prop, transitively (at most
//!   [`solid_semantic::in_place::MAX_HOPS`] components deep; a cycle is not proven). Not read anywhere else: no
//!   `children()` helper, no `.map` over it, no read in an effect, a memo, a condition, an
//!   attribute or a callback. Never read at all is in place too (neither form creates
//!   anything).
//!
//! The compiler inserts such a child with `insert(el, () => props.key)`: the getter runs
//! inside the insertion's render effect, where `.map`'s rows are created, and where `<For>` is
//! created and its rows read, in both programs at the same point of the owner tree.
//!
//! Across modules (#134): a tag that names an import (`import { Container } from "./ui"`, not
//! a namespace import, not a member tag such as `<Dialog.Root>`) is proven for a prop when the
//! host's module summaries prove the export it resolves to inserts that prop in place
//! ([`solid_semantic::values::Exported::InPlace`]: the exporting module's own proof, by this
//! rule with local transitivity only; the host resolves the import as it does an exported
//! constant, #115/#125: a relative specifier or an alias every host maps alike, one candidate
//! file, re-exports and stars followed, no `"use server"` module). A package's component stays
//! opaque (no summary proves it).
//!
//! # Cost
//!
//! One walk of the module on first use (asked by `solid/prefer-for` only once it has a fix to
//! offer), with the call graph ([`CheckCx::calls`]); one proof per (component, key) a region
//! names, memoized; then outermost ranges, binary search. Past the depth gate
//! ([`CheckCx::depth`]: the walk recurses on the tree) nothing is walked and every span counts
//! as handed to a component.

use std::cell::OnceCell;

use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::Span;
use solid_semantic::in_place::{InPlace, Tags};
use solid_semantic::values::Exported;

use crate::CheckCx;
use crate::model::built_in_in_scope;

pub(crate) type Cells = OnceCell<Vec<Span>>;

impl CheckCx<'_, '_> {
    /// Whether `span` lies in a user component element's children or attribute values, unless
    /// that component is proven to insert the prop in place (see the module documentation).
    pub fn in_props_not_in_place(&self, span: Span) -> bool {
        let ranges = self.shared.component_props.get_or_init(|| {
            // The walk recurses on the tree: past the depth gate, every span is withheld.
            if self.depth().is_err() {
                return vec![Span::new(0, u32::MAX)];
            }
            let calls = self.calls();
            let tags = CheckTags { cx: self };
            InPlace::find(
                &self.module.program,
                &self.facts.scoping,
                calls.solid_jsx(),
                &tags,
            )
            .unproven(&tags)
        });
        let at = ranges.partition_point(|range| range.start <= span.start);
        at > 0 && ranges[at - 1].end >= span.end
    }
}

/// Tags as the check binds them: the call graph's functions, the built-ins in scope under the
/// check's options, and the imports the host's module summaries prove.
struct CheckTags<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
}

impl Tags for CheckTags<'_, '_, '_> {
    fn local(&self, symbol: SymbolId) -> Option<oxc_span::Span> {
        let calls = self.cx.calls();
        calls.bound(symbol).map(|id| calls.get(id).span)
    }

    fn built_in(&self, scope: ScopeId, name: &str) -> bool {
        let cx = self.cx;
        built_in_in_scope(
            &cx.facts.scoping,
            cx.imports(),
            cx.options.built_ins,
            scope,
            name,
        )
    }

    fn imported(&self, symbol: SymbolId, key: &str) -> bool {
        // Asked of the host once per (tag, key): the proofs memoize. A namespace import, or
        // no summaries, is no answer (`CheckCx::imported_component`).
        matches!(
            self.cx.imported_component(symbol),
            Some(Exported::InPlace(keys)) if keys.iter().any(|proven| proven == key)
        )
    }
}
