//! `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child (eslint-plugin-solid's
//! `prefer-for`).
//!
//! The compiler inserts the mapped array as one expression in an effect: every change of what it
//! reads re-runs the map and creates every element again. Reported only where the compiler's
//! facts say so: the child is re-evaluated (it reads something reactive, and no `/*@static*/`
//! marks it) and holds JSX (a map to strings creates no elements), and the list is not a plain
//! list ([`plain_list`]: a literal of constants, `["sm", "md"].map(...)`, or a `const`
//! holding one, `SIZES.map(...)`; a fresh array the built-ins make from values that read
//! nothing, `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`; #386, under a
//! premise for silence only, the module's own data literals and their rows, handed on or not,
//! `Array.from({ length: item.lines })` inside `ITEMS.map((item) => …)`, a relative namespace
//! import's entries, a spread a plain object's member chooses): evaluating it
//! subscribes to nothing, and re-running is never triggered by its mutation (a plain array is
//! no reactive source), so Solid 2.0.4 runs each row of such a `.map` once, as `<For>` does
//! (audit 3, item 9): there is nothing `<For>` keeps. Where the callback's own reads re-run
//! the child, `<For>` would keep stale rows instead.
//! `<For each={items}>{item => <li />}</For>` keeps the elements of the items that stay.
//!
//! The fix is offered when `<For>` written there can render the runtime's built-in
//! ([`CheckCx::built_ins_for_fix`]: it is imported from Solid, under its name or another, or it
//! is unbound and one of `builtIns`, and the fix then imports it so TypeScript resolves it too)
//! and the callback can be `<For>`'s child: no
//! parameter or the item alone as written; with an index (`(item, i)`), each read of `i`
//! becomes `i()`, since `<For>` passes the index as an accessor (a shorthand `{ i }` becomes
//! `{ i: i() }`). Not with a rest, a third parameter (`.map`'s array), an index that is a
//! pattern, has a default or is written, or a `function` that reads `arguments`.
//!
//! And only when the rows show after an update what `.map`'s show (#146, the third audit's
//! FP-PF1 to FP-PF4; `Proof`): `.map` runs the callback again on every run of the child, inside
//! its effect, which tracks whatever the callback's own code reads, and hands it the current
//! index; `<For>` runs it once per item, untracked, and keeps the row. So the callback's own
//! code (outside what its JSX tracks itself) must do the same on every run: the effects oracle
//! ([`CheckCx::effects`]) proves it runs no user code (no call, getter, conversion, iterator
//! or write), every binding it reads holds one value (a `const`, a `let`, function, class or
//! catch parameter nothing writes, the callback's own `var`, a Solid import; not a `var` or
//! parameter declared outside it, which reads `undefined` until its initializer runs), no
//! function is made there; statements only as a range the oracle proves,
//! then one `return`; JSX as the value, a `?:` branch or the right of a logical operator), and
//! every read of the index must sit where the compiler tracks `i()`: a
//! native element's child or attribute (not `ref`, a spread, a namespace but
//! `prop:`/`attr:`/`bool:`, nor marked `/*@static*/`), or the own code of an event handler
//! written there (it runs on the current row). Not in a component's props or children (the
//! component may read the getter once), setup code (`const n = i + 1`), or a function a handler
//! makes. Nor with a pattern (but of names over plain data the list makes: an array literal of
//! array or object literals, `Object.entries(…)`) or a default for the item (it reads the
//! item's members once, a store item's included), a
//! type written on the index (`i: number`: TypeScript rejects the accessor `<For>` passes), or a
//! `function` reading `this` (`.map` passes none). A module with `eval` or `with`, or a classic
//! script, proves nothing the same (`Calls::opaque`). The report stays, with the same message.
//! Not inside JSX a user component is handed (its children or an attribute's value, at any
//! depth: [`CheckCx::in_props_not_in_place`]): the component may read its children without
//! inserting them, and during hydration `.map` creates its rows when the children are read,
//! `<For>` when its accessor is, so the module's later elements claim other hydration keys (a
//! later list's row then sets a `prop:` binding the original's hydration skips; Solid 2.0.4,
//! the official compiler alike: crates/solid_fuzz README, F3), and a component that reads the
//! value sees the rows or the accessor. Unless the component is one of this module's proven to
//! insert that prop in place (#118: `<div>{props.children}</div>`, read nowhere else): the
//! getter is then read only inside the compiler's insertion, where both forms create their rows.
//!
//! Nor where the row's code can tell the two forms apart (#232). `.map` evaluates every slot of
//! the row again for every row it makes again; `<For>` once per row. So:
//!
//! - **(a) a tracked slot's code runs no user code** ([`RowCode`]): a call only of a Solid
//!   accessor (`Origins::accessor`, a plain signal's getter: `Calls::plain_signal`) or of a
//!   pure built-in given primitives (`String`, `Number`, `Boolean`, `Math`'s `abs`, `ceil`,
//!   `floor`, `max`, `min`, `round`, `sign`, `sqrt`, `trunc`: the fix-offer gate already
//!   requires every built-in intact); a conversion (arithmetic, relational, `+`, a template's
//!   part) only of primitives; no `new`, tagged template, assignment, update, `delete`, `in`,
//!   `instanceof`, `await`, `yield`, spread, `import()` or class. `title={(console.log(x), x)}`
//!   logs once per run of `.map`. A member read only where the effects oracle proves it runs
//!   no getter (`sel() === o.v` with `get v()`, `sel() === x.id` over items not proven plain
//!   data: each `.map` run reads it again).
//! - **(b) every slot's value converts no user code** ([`Prims::safe`]): JSX, or a value proven
//!   primitive (a literal, a template or operator's result, the index, the item of a list of
//!   primitives, a binding a `typeof` test narrows, a value the constants know, a literal
//!   list's row member, a signal proven to hold a literal for good, a pure built-in's result),
//!   or a plain array or object literal of those (`style={{ width: w }}`). `title={x}` with an
//!   object `x` runs its `toString` per run (a `using` resource's `Symbol.toPrimitive` after
//!   its disposal); a function child is called. With the type layer, the item itself over
//!   `Array.from(props.items)` or `[...props.items]` where TypeScript proves the member declared
//!   an array of primitives ([`CheckCx::primitive_items_grant`], the T-gates): the fix is then
//!   gated on the grant's questions (withheld with no type layer), under TypeScript's soundness
//!   as a premise (a caller passing `any` or a cast is the residual, `docs/rules/prefer-for.md`).
//!   `{item.name}` over `props.items` is reported without a fix (a member read, (a)).
//! - **(c) under hydration** (unless the host attests `hydratable: false` or no server render),
//!   no value may differ between the server's build and the client's: the module reads no
//!   environment outside the event handlers written in place on its native elements
//!   ([`CheckCx::hydration`]: `isServer`, `import.meta`, a host global; such a handler runs on
//!   an event, in the client, after hydration), and the callback reads no import but Solid's
//!   and no global but `undefined`, `NaN`, `Infinity` and the pure built-ins called (an
//!   imported component may read `isServer`), a native element's event handlers aside
//!   ([`BuildNames`]). Nor may the list's items: the receiver reads only what the callback may
//!   (no function or class of the module: its own callbacks run), the globals' dense-array
//!   makers, and list signals ([`list_signal`]: a plain signal seeded alike, written by event
//!   handlers written in place only); not a prop (`props.rows()`), an import
//!   (`createSignal(LIST)`), a signal a timer or an effect writes. `<For>` keeps the hydrated
//!   rows with the server's value after an update, where `.map` makes them again with the
//!   client's (the client's item at an index adopts the server's row there).
//!
//! What the fix does change is its purpose: `<For>` keeps each row's DOM identity (an
//! uncontrolled input's state, focus, a running transition, a `ref`'s target, a hydrated node)
//! where `.map` makes the row again (`docs/rules/prefer-for.md`).
//!
//! Runtime twins of each: `solid_equiv/tests/prefer_for_fix.rs`. And the fix-offer gate
//! (`FixOutput`, #232 part A): a module that patches or observes a built-in (fact F4) gets no
//! fix (`<For>` stops calling `Array.prototype.map` and pushes other runtime work).
//!
//! The fix only over a receiver the facts prove a **dense** array made where it is written
//! (`Origins::dense_array`, #171): an array literal without a hole (spreads leave none),
//! `Array.from(…)`, `Object.keys`/`values`/`entries(…)`, `Array(a, b)`/`Array.of(a, b)` (not one
//! argument: `Array(3)` is three holes), or an array method of one (`[...items()].filter(f)`).
//! `<For>` over anything else (a custom collection's own `.map`, an observable, a typed array)
//! renders nothing, and over a sparse array renders a row for each hole `.map` skips (Solid
//! 2.0.4's `<For>` calls the child for a missing index). No type is trusted for the fix, nor any
//! binding followed: a value declared `string[]` may come through a local function, a cast, an
//! ambient declaration, `JSON.parse`, a namespace import or an unchecked caller, and a local
//! array may be made sparse (`rows.length = 1`).
//!
//! Any other receiver is reported **without a fix**, and only where the file's canonical
//! pragmas leave TypeScript checking it ([`checked`]: no `// @ts-nocheck`, no pragma TypeScript
//! versions read apart): when the facts prove it an array (`Origins::is_array`: a `const`
//! holding one, `Array(n)`, an array-typed assertion, ...), unasked; otherwise when the type
//! layer (ARCHITECTURE.md D12) answers that the `.map` is the standard library's `Array` (or
//! `ReadonlyArray`) method (`Ask::ArrayMap`, asked at the `map` token), that a project checks
//! the module (`Ask::Checked`, asked with it: no `noCheck`, `checkJs` for JavaScript, which the
//! module's own canonical `// @ts-check` stands for, #188), and that every name the receiver is
//! read through is declared where TypeScript checks it (`Ask::Declared` at each, research T3's
//! declaration form: not in a declaration file, under `declare`, or in JavaScript TypeScript
//! does not check, whose JSDoc `@type` states what nothing checked; `declared_tokens`). Without a
//! type layer, in a file TypeScript does not check, or one whose coverage is unknowable, such a
//! receiver is not reported (`props.items.map(...)`, `items().map(...)`: a miss, never a broken
//! fix).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use solid_kernel::{Edit, Span, Suggestion};

use oxc_semantic::SymbolId;
use oxc_syntax::symbol::SymbolFlags;
use solid_semantic::calls::SolidComponent;
use solid_semantic::effects::{Ask as Effects, Builds};
use solid_semantic::jsx::is_component_tag;
use solid_semantic::origins::Origins;
use solid_semantic::snapshots::Sources;

use super::static_key;
use crate::types::{Ask, Question};
use crate::{Check, CheckCx, Needs, Visits};
use oxc_syntax::scope::ScopeId;

pub struct PreferFor;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta = crate::RuleMeta::new(&PreferFor, crate::Presets::all(2));

impl Check for PreferFor {
    fn rule(&self) -> &'static str {
        "solid/prefer-for"
    }

    fn description(&self) -> &'static str {
        "`array.map(...)` as a JSX child: use `<For>`, which keeps the elements of unchanged items"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_children: true,
            ..Visits::default()
        }
    }

    fn jsx_child(&self, cx: &mut CheckCx<'_, '_>, child: &JSXChild<'_>, scope: ScopeId) {
        let JSXChild::ExpressionContainer(container) = child else {
            return;
        };
        let Some(expression) = container.expression.as_expression() else {
            return;
        };
        let Some((array, callback, call, method)) = map_call(expression) else {
            return;
        };
        if !re_evaluated_with_jsx(cx, expression) || plain_list(cx, array) {
            return;
        }
        // The fix needs the receiver proven a dense array by the facts alone
        // (`Origins::dense_array`: made where it is written, no hole): `<For>` over anything
        // else (a custom collection's own `.map`, an observable) renders nothing, and over a
        // sparse array renders a row for each hole `.map` skips. Any other receiver is reported
        // without a fix, and only in a file TypeScript may check as its canonical pragmas say
        // ([`checked`], #171): an array the facts prove (`Origins::is_array`), unasked; else
        // on the type layer's `Ask::ArrayMap` yes, with `Ask::Checked` yes. Disproven or
        // unknown: nothing.
        let dense = Origins::dense_array(&cx.facts.scoping, array);
        let report = |cx: &mut CheckCx<'_, '_>, diagnostic: solid_kernel::Diagnostic| {
            if dense {
                cx.report(diagnostic.span, diagnostic.message, diagnostic.suggestions);
                return;
            }
            // No fix here: it is offered only over a dense array (`in_place` below).
            debug_assert!(diagnostic.suggestions.is_empty());
            if !checked(cx) {
                return;
            }
            if cx.origins().is_array(&cx.facts.scoping, array) {
                cx.report(diagnostic.span, diagnostic.message, Vec::new());
            } else if let Some(tokens) = declared_tokens(array) {
                // Each name the receiver is read through declared where TypeScript checks it
                // (`Ask::Declared`, #171): an array type JSDoc states in unchecked JavaScript,
                // or a declaration file states, is no proof.
                let mut questions = vec![Question::new(Ask::ArrayMap, method), Question::checked()];
                questions.extend(
                    tokens
                        .into_iter()
                        .map(|token| Question::new(Ask::Declared, token)),
                );
                cx.ask(questions, Some(diagnostic), None, None);
            }
        };
        let Some(body) = callback_for(cx, array, callback) else {
            let diagnostic = cx.diagnostic(
                call,
                "`.map` re-creates every element whenever the array changes: use Solid's `<For>` (its index is an accessor), or `<For keyed={false}>` for an index-keyed list",
                Vec::new(),
            );
            report(cx, diagnostic);
            return;
        };
        let indexed = body.text.is_some();
        // Inside JSX a user component is handed, the rows may be created outside the document
        // during hydration: `.map` creates them when the children are read, `<For>` when its
        // accessor is, so the module's later elements claim other hydration keys. Not when the
        // component is proven to insert that prop in place (#118). Asked last: one walk of the
        // module, only once a fix is otherwise offered.
        let in_place = dense && body.proven && !cx.in_props_not_in_place(call);
        let fix = in_place
            .then(|| cx.built_ins_for_fix(scope, &["For"]))
            .flatten()
            .map(|built_ins| {
                let callback = body.text.unwrap_or_else(|| cx.text(callback).to_owned());
                let tag = &built_ins.tags[0];
                Suggestion::new(
                    if indexed {
                        "Render the list with <For>, reading its index accessor"
                    } else {
                        "Render the list with <For>"
                    },
                    built_ins.edits(Edit::new(
                        container.span,
                        format!("<{tag} each={{{}}}>{{{callback}}}</{tag}>", cx.text(array)),
                    )),
                )
            });
        let message = if indexed {
            "`.map` re-creates every element whenever the array changes: Solid's `<For>` keeps the elements of the items that stay (its index is an accessor: `i` becomes `i()`)"
        } else {
            "`.map` re-creates every element whenever the array changes: Solid's `<For>` keeps the elements of the items that stay"
        };
        // A fix only the type layer proves (#232 (b)): offered where every question of its
        // grant answers yes, withheld otherwise (with no type layer, too).
        if let (Some(fix), Some(grant)) = (&fix, body.grant) {
            cx.report_granting(call, message, Vec::new(), fix.clone(), grant);
            return;
        }
        let diagnostic = cx.diagnostic(call, message, fix.into_iter().collect());
        report(cx, diagnostic);
    }
}

/// Whether a report over a receiver not proven dense (#171) may stand: the file's canonical
/// pragmas leave TypeScript checking it (no `// @ts-nocheck`, no pragma TypeScript versions read
/// apart: `CheckCx::file_type_scope`). A report on the type layer's answer asks `Ask::Checked`
/// with it besides (a project holds the module and checks it: no `noCheck`, `checkJs` for
/// JavaScript), and `Ask::Declared` at each name the receiver is read through (an import from
/// unchecked JavaScript, a declaration file, an ambient `declare`: not reported, #171). The
/// report only: a declared `string[]` may still be a value TypeScript never checked against
/// what runs (a cast, `JSON.parse`, a binding declared here whose value came from elsewhere), a
/// custom collection whose own `.map` renders where `<For>` renders nothing, so no fix rests
/// on it.
fn checked(cx: &CheckCx<'_, '_>) -> bool {
    !matches!(
        cx.file_type_scope(),
        Some(crate::types::TypeScope::Unchecked | crate::types::TypeScope::Unknown)
    )
}

/// The most names a receiver is read through for its report (`declared_tokens`): one
/// question each.
const MAX_DECLARED: usize = 16;

/// The name tokens the receiver's value is read through, for `Ask::Declared` (#171): each
/// identifier, member name and private name along its spine (`props.items` gives `props` and
/// `items`; `rows().filter(f)` gives `rows` and `filter`; `a ?? b` and `c ? a : b` both values),
/// through parentheses, `!`, optional chains and calls (the callee: what declares the call's
/// result). An array literal or `this` adds none. `None` (no report) for any other shape: a
/// computed member (its key names no token), a cast (`as`, `satisfies`: the type is the cast's,
/// declared nowhere), `await`, `new`, an assignment, a sequence, or more than
/// [`MAX_DECLARED`] names. A worklist: no recursion on the input's nesting.
fn declared_tokens(receiver: &Expression<'_>) -> Option<Vec<Span>> {
    let mut tokens = Vec::new();
    let mut work = vec![receiver];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        if tokens.len() > MAX_DECLARED {
            return None;
        }
        match expression.without_parentheses() {
            Expression::Identifier(identifier) => tokens.push(identifier.span),
            Expression::StaticMemberExpression(member) => {
                tokens.push(member.property.span);
                work.push(&member.object);
            }
            Expression::PrivateFieldExpression(member) => {
                tokens.push(member.field.span);
                work.push(&member.object);
            }
            Expression::CallExpression(call) => work.push(&call.callee),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => work.push(&call.callee),
                ChainElement::StaticMemberExpression(member) => {
                    tokens.push(member.property.span);
                    work.push(&member.object);
                }
                ChainElement::PrivateFieldExpression(member) => {
                    tokens.push(member.field.span);
                    work.push(&member.object);
                }
                ChainElement::TSNonNullExpression(non_null) => work.push(&non_null.expression),
                _ => return None,
            },
            Expression::TSNonNullExpression(non_null) => work.push(&non_null.expression),
            Expression::LogicalExpression(logical) => {
                work.push(&logical.left);
                work.push(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                work.push(&conditional.consequent);
                work.push(&conditional.alternate);
            }
            Expression::ArrayExpression(_) | Expression::ThisExpression(_) => {}
            _ => return None,
        }
    }
    (tokens.len() <= MAX_DECLARED).then_some(tokens)
}

/// Whether the compiler re-evaluates the child and it holds JSX: only then does a re-run create
/// elements again. Two layers: the placement (the JSX facts: the compiler wraps it, it holds
/// JSX, no static marker) and the subscription (the evaluation fact, FACTS2 E: not proven
/// `Reruns::No`; a `.map` call is never `No`, so this is what a future `.map` model narrows).
fn re_evaluated_with_jsx(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    cx.facts
        .jsx()
        .get(expression.node_id())
        .is_some_and(|dynamic| dynamic.has_jsx && dynamic.without_tags && !dynamic.marked)
        && !cx.reruns(expression).is_no()
}

/// Whether `array` is a plain list: an ordinary array whose evaluation subscribes to nothing
/// (evaluating it reads no reactive source, iterating it runs no getter), whose mutation (a
/// member, `push`, `sort`, `Object.assign` of its source) re-runs nothing either: a plain array
/// is no reactive source. One of:
///
/// - an array literal of constants, or a `const` holding one (`Origins::constant_array`); an
///   array (`Origins::is_array`) whose value the evaluation fact proves never changes
///   (`Reruns::never_changes`: a `const` never written holding an array literal, closed data,
///   a `const` holding one of several arrays chosen once, #149): iterating an array runs no
///   getter of its own;
/// - a fresh array the realm's built-ins make in place (`Origins::built_array`): an array
///   literal whose elements read nothing (`Reruns::No`) and whose spreads iterate such a list;
///   `Array(n)`, `new Array(n)`, `Array.of(…)` of values that read nothing; `Array.from(x)` (no
///   map function) or `Object.keys/values/entries(x)` of such a list or of an object literal
///   written there with data properties only (no getter, setter, method, spread, computed key
///   or `__proto__`) that reads nothing; and `Object.keys(o)` of a `const` holding an object or
///   array literal (`Origins::literal_object`: an ordinary object, whose own keys are
///   enumerated without running code); a value read from a member of a literal list's row
///   ([`row_read`]: `Array.from({ length: item.lines })` inside `ITEMS.map((item) => …)`);
/// - a `const` array literal, or another fresh array the built-ins make there
///   (`["a", "b"].map((label) => ({ label }))`), only `.map` callbacks reach ([`literal_list`],
///   `as const` too);
/// - a `const` snapshot of a plain signal ([`signal_snapshot`]: silence, see there);
/// - #386, silence only: the module's own data ([`held`]: a `const` holding a data literal of
///   primitives, a row of one, a member chain of either, `section.children ?? []`), iterated or
///   given to `Array.from`/`Object.keys/values/entries`, or whose members fill such a list
///   (`Array.from({ length: item.lines })`, `[...Array(item.lines)]`); a namespace import of a
///   relative module given to `Object.keys/values/entries` ([`namespace`]); a list chosen by a
///   conditional or a logical operator whose test reads nothing ([`reads_nothing`]:
///   `...(auth.status === "loggedOut" ? [login] : [])`, `auth` a plain object of the module),
///   each list it may give being plain. Under `CheckCx::module_data`'s premise: no code makes
///   the module's own literals reactive (a component, a hook or an importer handed them
///   installs no accessor and stores no reactive value in them); what the module itself does
///   through the binding or its rows is checked.
///
/// The realm's built-ins are intact (the evaluation fact's premise). One walk of the list.
fn plain_list(cx: &CheckCx<'_, '_>, array: &Expression<'_>) -> bool {
    use solid_semantic::origins::{BuiltArray, Origins};
    let scoping = &cx.facts.scoping;
    let origins = cx.origins();
    // A value stored (an element, an argument of `Array(…)`): it reads nothing. A value
    // converted (`Array.from({ length: v })`): it is besides a primitive or a data literal.
    let item = |node: &Expression<'_>| {
        cx.reruns(node).is_no() || row_read(cx, node) || reads_nothing(cx, node)
    };
    let datum = |node: &Expression<'_>| {
        cx.reruns(node).is_no() || row_read(cx, node) || held(cx, node) == Some(Held::Data)
    };
    let mut work = vec![array];
    while let Some(list) = work.pop() {
        solid_kernel::work::tick();
        // The evaluation fact settles which value a binding holds, not what reading it
        // runs: only an array (no accessor of its own) is iterated without running code.
        if origins.constant_array(scoping, list)
            || (origins.is_array(scoping, list) && cx.reruns(list).never_changes())
            || signal_snapshot(cx, list)
            || literal_list(cx, list)
            || data_list(cx, list)
        {
            continue;
        }
        // A list chosen by a test that reads nothing (`...(auth.status === "out" ? [a] : [])`,
        // #386): each list it may give.
        match super::unwrap_ts(list) {
            Expression::ConditionalExpression(conditional) => {
                if !reads_nothing(cx, &conditional.test) {
                    return false;
                }
                work.push(&conditional.consequent);
                work.push(&conditional.alternate);
                continue;
            }
            Expression::LogicalExpression(logical) => {
                // `a && list` gives `a` only when it is falsy (no list: spreading it throws).
                if logical.operator == LogicalOperator::And {
                    if !reads_nothing(cx, &logical.left) {
                        return false;
                    }
                } else {
                    work.push(&logical.left);
                }
                work.push(&logical.right);
                continue;
            }
            _ => {}
        }
        let built = Origins::built_array(scoping, list);
        match built {
            Some(BuiltArray::Literal(literal)) => {
                for element in &literal.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(spread) => {
                            work.push(&spread.argument);
                        }
                        ArrayExpressionElement::Elision(_) => {}
                        element => {
                            if !element.as_expression().is_some_and(item) {
                                return false;
                            }
                        }
                    }
                }
            }
            Some(BuiltArray::Values(arguments)) => {
                if !arguments
                    .iter()
                    .all(|argument| argument.as_expression().is_some_and(item))
                {
                    return false;
                }
            }
            Some(BuiltArray::Keys(arguments) | BuiltArray::Read(arguments)) => {
                let keys = matches!(built, Some(BuiltArray::Keys(_)));
                // `Object.keys/values/entries`, not `Array.from` (which reads a `length`).
                let of_object = matches!(super::unwrap_ts(list),
                    Expression::CallExpression(call) if matches!(&call.callee,
                        Expression::StaticMemberExpression(member) if matches!(&member.object,
                            Expression::Identifier(object) if object.name == "Object")));
                let [argument] = arguments else {
                    return false;
                };
                let Some(source) = argument.as_expression() else {
                    return false;
                };
                match super::unwrap_ts(source) {
                    Expression::ObjectExpression(object) => {
                        // Its values each read nothing: the evaluation fact's answer for the
                        // literal, or a row's member (`{ length: item.lines }`).
                        let values = || {
                            object.properties.iter().all(|property| match property {
                                ObjectPropertyKind::ObjectProperty(property) => {
                                    datum(&property.value)
                                }
                                _ => false,
                            })
                        };
                        if !data_only(object) || !(cx.reruns(source).is_no() || values()) {
                            return false;
                        }
                    }
                    // `Object.keys` enumerates own keys only (strings): no getter of the
                    // literal's runs.
                    Expression::Identifier(identifier)
                        if keys
                            && cx.reruns(source).is_no()
                            && identifier
                                .reference_id
                                .get()
                                .and_then(|reference| scoping.get_reference(reference).symbol_id())
                                .is_some_and(|symbol| origins.literal_object(symbol)) => {}
                    // A namespace object: its own keys and values run no code (#386).
                    Expression::Identifier(identifier)
                        if of_object && namespace(cx, identifier) => {}
                    // The module's own data: data properties of ordinary objects (#386).
                    _ if data_list(cx, source) => {}
                    _ => work.push(source),
                }
            }
            None => return false,
        }
    }
    true
}

/// Whether `list` is a `const` holding one read of a plain signal (`const inv = list()`,
/// [`CheckCx::call_snapshot`]; `Calls::plain_signal`: a proven `createSignal` given a value,
/// never a function, an optimistic signal or a store). The binding never changes, so the
/// child re-runs only if the value the signal held then is itself reactive (a store's array a
/// setter wrote, an array given a getter): no fact proves that, nor the converse (fact C2's
/// `Calls::kind` refuses an accessor's result bound to a name, `Unkinded::Shared`), so this is
/// silence, not a grant (recall-map §3, triage B's `b.tsx:11`; recall-map/fp1.jsx: the same
/// nodes after the signal and an unrelated one change).
fn signal_snapshot(cx: &CheckCx<'_, '_>, list: &Expression<'_>) -> bool {
    let Expression::Identifier(binding) = super::unwrap_ts(list) else {
        return false;
    };
    binding
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        .and_then(|symbol| cx.call_snapshot(symbol))
        .is_some_and(|getter| cx.calls().plain_signal(getter))
}

/// Whether `list` names a literal list ([`CheckCx::literal_list`]): a `const` array literal
/// only `.map` callbacks reach (`as const` too), whose iteration reads what the literal made.
fn literal_list(cx: &CheckCx<'_, '_>, list: &Expression<'_>) -> bool {
    let Expression::Identifier(binding) = super::unwrap_ts(list) else {
        return false;
    };
    binding
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        .is_some_and(|symbol| cx.literal_list(symbol))
}

/// Whether `node` reads a member of a literal list's row (`item.lines` in
/// `ITEMS.map((item) => …)`, [`CheckCx::literal_row`]): a primitive the literal wrote, the same at
/// every read, read without running code.
fn row_read(cx: &CheckCx<'_, '_>, node: &Expression<'_>) -> bool {
    let Expression::StaticMemberExpression(member) = super::unwrap_ts(node) else {
        return false;
    };
    let Expression::Identifier(row) = &member.object else {
        return false;
    };
    !member.optional
        && row
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| cx.literal_row(symbol))
}

/// What a value read from the module's own data is (#386; silence only, never a fix:
/// [`CheckCx::module_data`]'s premise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// Read without running code or subscribing, and a primitive, a data literal of
    /// primitives, or a member the intact built-ins give: converting it, iterating it or
    /// reading its members runs no user code and subscribes to nothing.
    Data,
    /// Read without running code or subscribing (a plain object's member,
    /// [`CheckCx::plain_object`]): whatever it holds, which may only be compared (`===`) or
    /// tested.
    Read,
}

/// What `node` reads, when it reads the module's own data ([`Held`]): a primitive literal, a
/// data literal of primitives written there (`?? []`); a binding of the module's data
/// ([`CheckCx::module_data`]: a `const` holding a data literal of primitives, or a row of one,
/// `item` in `items.map((item) => …)`); a member chain of static keys of such data (not a member
/// `Object.prototype` gives, `item.lines`, `section.children`); a member of a plain object
/// (`auth.status`, [`Held::Read`]); a logical operator or a conditional of these (a conditional's
/// test reading nothing, [`reads_nothing`]). Nothing in an opaque module or past the depth gate.
fn held(cx: &CheckCx<'_, '_>, node: &Expression<'_>) -> Option<Held> {
    if cx.depth().is_err() || cx.calls().opaque() {
        return None;
    }
    held_in(cx, node)
}

fn held_in(cx: &CheckCx<'_, '_>, node: &Expression<'_>) -> Option<Held> {
    solid_kernel::work::tick();
    let least = |a: Held, b: Held| if a == b { a } else { Held::Read };
    match super::unwrap_ts(node) {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => Some(Held::Data),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            Some(Held::Data)
        }
        literal @ (Expression::ArrayExpression(_) | Expression::ObjectExpression(_)) => {
            cx.data_literal(literal).then_some(Held::Data)
        }
        Expression::Identifier(identifier) => symbol_of(cx, identifier)
            .is_some_and(|symbol| cx.module_data(symbol))
            .then_some(Held::Data),
        Expression::StaticMemberExpression(member) => {
            member_held(cx, &member.object, member.property.name.as_str())
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => {
                member_held(cx, &member.object, member.property.name.as_str())
            }
            _ => None,
        },
        Expression::LogicalExpression(logical) => Some(least(
            held_in(cx, &logical.left)?,
            held_in(cx, &logical.right)?,
        )),
        Expression::ConditionalExpression(conditional) => {
            if !reads_nothing(cx, &conditional.test) {
                return None;
            }
            Some(least(
                held_in(cx, &conditional.consequent)?,
                held_in(cx, &conditional.alternate)?,
            ))
        }
        _ => None,
    }
}

/// [`held`] of `object.key`: the module's data's member is data; a plain object's is read.
fn member_held(cx: &CheckCx<'_, '_>, object: &Expression<'_>, key: &str) -> Option<Held> {
    if OBJECT_PROTOTYPE.contains(&key) {
        return None;
    }
    if held_in(cx, object) == Some(Held::Data) {
        return Some(Held::Data);
    }
    match super::unwrap_ts(object) {
        Expression::Identifier(identifier) => symbol_of(cx, identifier)
            .is_some_and(|symbol| cx.plain_object(symbol))
            .then_some(Held::Read),
        _ => None,
    }
}

/// `Object.prototype`'s members: what they give is the object itself, its prototype, `Object`
/// or a function that changes it, not the module's data.
const OBJECT_PROTOTYPE: [&str; 12] = [
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// Whether evaluating `node` reads nothing reactive and runs no code (#386; silence only):
/// the evaluation fact's `Reruns::No`, a value [`held`] from the module's own data, or a
/// strict (in)equality, a `!`, a logical operator or a conditional of such values (none of
/// which converts by user code: `===` compares, `!` and a test convert to a boolean).
fn reads_nothing(cx: &CheckCx<'_, '_>, node: &Expression<'_>) -> bool {
    solid_kernel::work::tick();
    if cx.reruns(node).is_no() {
        return true;
    }
    if cx.depth().is_err() {
        return false;
    }
    // An operator's arms ask each operand once (they hold whatever [`held`] would of the whole):
    // one walk of the expression.
    match super::unwrap_ts(node) {
        Expression::BinaryExpression(binary)
            if matches!(
                binary.operator,
                BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
            ) =>
        {
            reads_nothing(cx, &binary.left) && reads_nothing(cx, &binary.right)
        }
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
            reads_nothing(cx, &unary.argument)
        }
        Expression::LogicalExpression(logical) => {
            reads_nothing(cx, &logical.left) && reads_nothing(cx, &logical.right)
        }
        Expression::ConditionalExpression(conditional) => {
            reads_nothing(cx, &conditional.test)
                && reads_nothing(cx, &conditional.consequent)
                && reads_nothing(cx, &conditional.alternate)
        }
        _ => held(cx, node).is_some(),
    }
}

/// Whether `list` is a binding or a member chain of the module's own data ([`held`]): an array
/// (or object) iterated or enumerated without running code. Asked of names and chains only, so
/// the list's walk ([`plain_list`]) asks each operator and literal once itself.
fn data_list(cx: &CheckCx<'_, '_>, list: &Expression<'_>) -> bool {
    matches!(
        super::unwrap_ts(list),
        Expression::Identifier(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ChainExpression(_)
    ) && held(cx, list) == Some(Held::Data)
}

/// Whether `identifier` names a namespace import of a relative module, not CommonJS by its
/// extension (`import * as platform from "../src/index.js"`, #386): a module namespace object,
/// whose own keys are the module's exports and whose values are its bindings, read without
/// running code (a bundler's emulation reads the binding in a getter of its own) and never a
/// reactive source. Premise: the module is an ES module (a CommonJS module's `module.exports`,
/// which a bundler's interop reads through, is outside; a `.cjs` or `.cts` one declines).
fn namespace(cx: &CheckCx<'_, '_>, identifier: &IdentifierReference<'_>) -> bool {
    // `with` may resolve the name to a member of its object.
    if cx.calls().opaque() {
        return false;
    }
    symbol_of(cx, identifier)
        .and_then(|symbol| cx.imports().get(symbol))
        .is_some_and(|import| {
            let source = import.source.split(['?', '#']).next().unwrap_or_default();
            let lower = source.to_ascii_lowercase();
            import.is_namespace()
                && (source.starts_with("./") || source.starts_with("../"))
                && !lower.ends_with(".cjs")
                && !lower.ends_with(".cts")
        })
}

/// The symbol a reference resolves to.
fn symbol_of(cx: &CheckCx<'_, '_>, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    identifier
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
}

/// An object literal of data properties only: static keys (not `__proto__`), no getter,
/// setter, method, spread or computed key. Reading its members, or iterating it, runs no code.
fn data_only(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| match property {
        // A computed key is no static one.
        ObjectPropertyKind::ObjectProperty(property) => {
            static_key(&property.key).is_some_and(|key| key != "__proto__")
        }
        ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => false,
    })
}

/// The `.map` call a child expression is, through an optional chain: the array, the callback,
/// the call's span and the `map` token's.
fn map_call<'b, 'a>(
    expression: &'b Expression<'a>,
) -> Option<(&'b Expression<'a>, &'b Expression<'a>, Span, Span)> {
    let call = match expression {
        Expression::CallExpression(call) => &**call,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => &**call,
            _ => return None,
        },
        _ => return None,
    };
    let Expression::StaticMemberExpression(member) = &call.callee else {
        return None;
    };
    if member.property.name != "map" || call.arguments.len() != 1 {
        return None;
    }
    let callback = call.arguments[0].as_expression()?;
    matches!(
        callback,
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
    )
    .then_some((
        &member.object,
        callback,
        expression.span(),
        member.property.span,
    ))
}

/// The callback as `<For>`'s child: `None` when it cannot be written so (a rest, a pattern or a
/// default for the index, a third parameter, a write of the index, `arguments`); else its
/// text, `None` as written (no parameter, or the item alone) or with the index read as the
/// accessor `<For>` passes (`(item, i)`, each read of `i` becoming `i()`), and whether that
/// child keeps the program but for the elements kept ([`Callback::proven`]).
fn callback_for(
    cx: &CheckCx<'_, '_>,
    array: &Expression<'_>,
    callback: &Expression<'_>,
) -> Option<Callback> {
    let (params, body) = match callback {
        Expression::ArrowFunctionExpression(arrow) => (&arrow.params, Some(Body::Arrow(arrow))),
        Expression::FunctionExpression(function) => (
            &function.params,
            function.body.as_deref().map(Body::Function),
        ),
        _ => return None,
    };
    if params.rest.is_some() || params.items.len() > 2 {
        return None;
    }
    // `.map` passes a third argument, `<For>` does not: a `function` reading its `arguments`
    // (as the scopes resolve it) would see it. A lookup in the module's set, built once
    // (`CheckCx::reads_arguments`), not a scan of every `arguments` reference per callback.
    if let Expression::FunctionExpression(function) = callback
        && function
            .scope_id
            .get()
            .is_some_and(|scope| cx.reads_arguments().contains(&scope))
    {
        return None;
    }
    let proven = || -> Option<(Proof<'_, '_, '_>, Option<crate::cx::Grant>)> {
        let body = body?;
        // Past the depth gate the evaluation fact proves nothing, and the walks below are not
        // run on its nesting.
        if cx.depth().is_err() {
            return None;
        }
        // The item as a plain binding: a pattern or a default reads it once, where the callback
        // runs (a store item's member, which `.map` re-reads on every run and `<For>` never).
        // A pattern of names over items that are plain data made with the list (`[["a", 1]]`,
        // `Object.entries(x)`) reads values, which a new list makes new.
        if let Some(item) = params.items.first()
            && (item.initializer.is_some()
                || !(matches!(item.pattern, BindingPattern::BindingIdentifier(_))
                    || plain_pattern(&item.pattern) && plain_items(cx, array)))
        {
            return None;
        }
        match body {
            // `.map` calls a `function` with `this` undefined, `<For>` with its own.
            Body::Function(body) => {
                let mut this = UsesThis(false);
                this.visit_function_body(body);
                if this.0 {
                    return None;
                }
            }
            Body::Arrow(arrow) if arrow.r#async => return None,
            Body::Arrow(_) => {}
        }
        // A type written on the index (`i: number`) stays on the parameter `<For>` passes an
        // accessor to: TypeScript rejects the fixed call.
        let index = params.items.get(1);
        if index.is_some_and(|index| index.type_annotation.is_some() || index.optional) {
            return None;
        }
        let symbol = index.and_then(|index| match &index.pattern {
            BindingPattern::BindingIdentifier(index) => index.symbol_id.get(),
            _ => None,
        });
        let item = params.items.first().and_then(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(item) => item.symbol_id.get(),
            _ => None,
        });
        // #232 (c): under hydration, a row whose value may differ between the server's build
        // and the client's (`isServer`, `import.meta`, a host global anywhere in the module)
        // is kept by `<For>` with the server's value after an update, where `.map` makes it
        // again with the client's.
        let hydrates = hydrates(cx);
        if hydrates && cx.hydration(seed_same_in_both_builds).environment {
            return None;
        }
        // Nor a list whose items may differ between the builds (an import's, a prop's, a
        // signal seeded or written with one): the client's item at an index adopts the
        // server's row, `<For>` keeps it, `.map` makes it again with the client's value.
        if hydrates && !BuildNames::new(cx, array.span(), Names::List).same(array) {
            return None;
        }
        let proof = |primitive_items: bool| {
            let mut proof = Proof::new(cx, symbol, callback.span());
            proof.item = item;
            proof.primitive_items = primitive_items;
            proof.hydrates = hydrates;
            proof
        };
        let facts = item.is_some() && primitive_items(cx, array);
        let mut first = proof(facts);
        if hydrates && !first.same_in_both_builds(callback) {
            return None;
        }
        if first.body(body) {
            return Some((first, None));
        }
        // #232 (b) granted by the type layer: the rows hold once the item is a primitive, and
        // the props member the receiver copies is declared an array of primitives
        // (`CheckCx::primitive_items_grant`): the fix is then gated on the grant's questions.
        if facts || item.is_none() || !cx.types || cx.copied_props_member(array).is_none() {
            return None;
        }
        let mut granted = proof(true);
        if !granted.body(body) {
            return None;
        }
        let grant = cx.primitive_items_grant(array)?;
        Some((granted, Some(grant)))
    };
    let Some(index) = params.items.get(1) else {
        let (proven, grant) = match proven() {
            Some((_, grant)) => (true, grant),
            None => (false, None),
        };
        return Some(Callback {
            text: None,
            proven,
            grant,
        });
    };
    let (BindingPattern::BindingIdentifier(index), None) = (&index.pattern, &index.initializer)
    else {
        return None;
    };
    if index.name == "arguments" {
        return None;
    }
    let scoping = &cx.facts.scoping;
    let symbol = index.symbol_id.get()?;
    // Every read of the index where the compiler tracks it once it is `i()`: `.map` makes the
    // row again with the new index, `<For>` keeps it and updates only what tracks `i()`.
    let (proven, grant) = match proven() {
        Some((proof, grant))
            if proof.tracked == scoping.get_resolved_reference_ids(symbol).len() =>
        {
            (true, grant)
        }
        _ => (false, None),
    };
    if scoping
        .get_resolved_references(symbol)
        .any(|reference| reference.is_write())
    {
        return None;
    }
    let mut references = References {
        scoping,
        symbol,
        found: Vec::new(),
    };
    references.visit_expression(callback);
    let mut spans = references.found;
    if spans.len() != scoping.get_resolved_reference_ids(symbol).len() {
        return None;
    }
    spans.sort_by_key(|(span, _)| span.start);
    let start = callback.span().start;
    let text = cx.text(callback);
    let mut out = String::with_capacity(text.len() + 2 * spans.len());
    let mut at = 0usize;
    for (span, shorthand) in spans {
        let from = (span.start - start) as usize;
        let to = (span.end - start) as usize;
        out.push_str(&text[at..from]);
        if shorthand {
            out.push_str(&format!("{0}: {0}()", index.name));
        } else {
            out.push_str(&format!("{}()", index.name));
        }
        at = to;
    }
    out.push_str(&text[at..]);
    Some(Callback {
        text: Some(out),
        proven,
        grant,
    })
}

/// [`callback_for`]'s answer.
struct Callback {
    /// The callback with the index read as an accessor; `None`: as written.
    text: Option<String>,
    /// [`Proof`] holds (and nothing else differs: no hole in a literal receiver, the item a
    /// plain binding, no `this` in a `function`, no type written on the index): the fix is
    /// offered.
    proven: bool,
    /// The type grant the fix is gated on, where only it proves the item a primitive (#232
    /// (b), `CheckCx::primitive_items_grant`).
    grant: Option<crate::cx::Grant>,
}

/// The references to `symbol`, by span, and whether each is a shorthand property's value
/// (`{ i }`).
struct References<'s> {
    scoping: &'s oxc_semantic::Scoping,
    symbol: oxc_semantic::SymbolId,
    found: Vec<(Span, bool)>,
}

impl References<'_> {
    fn resolves(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            == Some(self.symbol)
    }
}

impl<'a> Visit<'a> for References<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Expression::Identifier(value) = &property.value
            && self.resolves(value)
        {
            self.found.push((value.span, true));
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.resolves(identifier) {
            self.found.push((identifier.span, false));
        }
    }
}

/// A pattern of names only: no default, no computed key (nothing it evaluates but its reads).
fn plain_pattern(pattern: &BindingPattern<'_>) -> bool {
    solid_kernel::work::tick();
    match pattern {
        BindingPattern::BindingIdentifier(_) => true,
        BindingPattern::ArrayPattern(array) => {
            array
                .elements
                .iter()
                .filter_map(ArrayPatternElement::as_binding_pattern)
                .all(|element| plain_pattern(element))
                && array
                    .rest
                    .as_ref()
                    .is_none_or(|rest| plain_pattern(&rest.argument))
        }
        BindingPattern::ObjectPattern(object) => {
            object.properties.iter().all(|property| {
                static_key(&property.key).is_some() && plain_pattern(&property.value)
            }) && object
                .rest
                .as_ref()
                .is_none_or(|rest| plain_pattern(&rest.argument))
        }
        BindingPattern::AssignmentPattern(_) => false,
    }
}

/// Whether every item of the receiver is plain data the receiver's own evaluation makes: an
/// array literal (TypeScript's wrappers aside) of array literals and object literals of plain
/// `key: value` properties (no spread, accessor, method or computed key), or `Object.entries`
/// of anything (the global's, unshadowed: fresh `[key, value]` pairs). Destructuring such an
/// item reads values, no getter.
fn plain_items(cx: &CheckCx<'_, '_>, array: &Expression<'_>) -> bool {
    let mut array = array;
    loop {
        array = match array {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => break,
        };
    }
    match array {
        Expression::ArrayExpression(literal) => literal.elements.iter().all(|element| {
            solid_kernel::work::tick();
            match element {
                ArrayExpressionElement::ArrayExpression(item) => item
                    .elements
                    .iter()
                    .all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_))),
                // `__proto__: x` sets the prototype, whose getters a pattern would run.
                ArrayExpressionElement::ObjectExpression(item) => {
                    item.properties.iter().all(|property| {
                        matches!(property, ObjectPropertyKind::ObjectProperty(property)
                            if static_key(&property.key).is_some_and(|key| key != "__proto__"))
                    })
                }
                _ => false,
            }
        }),
        Expression::CallExpression(call) => {
            let Expression::StaticMemberExpression(callee) = &call.callee else {
                return false;
            };
            let Expression::Identifier(object) = &callee.object else {
                return false;
            };
            object.name == "Object"
                && callee.property.name == "entries"
                && !call.optional
                && object.reference_id.get().is_some_and(|reference| {
                    cx.facts
                        .scoping
                        .get_reference(reference)
                        .symbol_id()
                        .is_none()
                })
        }
        _ => false,
    }
}

/// The callback's body.
#[derive(Clone, Copy)]
enum Body<'b, 'a> {
    Arrow(&'b ArrowFunctionExpression<'a>),
    Function(&'b FunctionBody<'a>),
}

/// Whether a `function`'s own code reads `this` (not a nested `function`'s; an arrow's is its
/// own).
struct UsesThis(bool);

impl<'a> Visit<'a> for UsesThis {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.0 = true;
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

/// Whether `<For>` given the callback shows, after an update, what `.map` shows (FP-PF1,
/// FP-PF2 of the third audit). `.map` runs the callback again on every run of the child, whose
/// effect tracks what the callback reads as it runs; `<For>` runs it once per item, untracked,
/// and updates only what the row tracks itself. So the rows are the same only when:
///
/// - the callback's own code, outside what the compiler tracks inside its JSX, does the same on
///   every run ([`Proof::own_code`]): it runs no user code (the effects oracle,
///   [`CheckCx::effects`]: no call, getter, conversion, iterator or write, so nothing a second
///   run would do again and no read of a source), and every binding it reads holds the same
///   value whenever it runs ([`stable`]); a body of statements is a range the oracle proves
///   pure followed by one `return`; JSX only where it is the value (the returned value, a
///   branch of `?:` or the right of `&&`/`||`/`??`);
/// - every read of the index sits where the compiler tracks it once it is `i()`: an expression
///   in a native element's child or attribute (not an event handler, `ref`, a namespace other
///   than `prop:`/`attr:`/`bool:`, a spread, nor a function written there) that no
///   `/*@static*/` marks. Not in a component's props or children (the component may read the
///   getter once, where `.map`'s row read the number it was made with), nor in setup code.
///
/// What the row's JSX tracks itself (a native element's dynamic child or attribute, a
/// component's props, read where the component reads them) runs alike under both. An event
/// handler written on a native element runs later, untracked, under both.
struct Proof<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    index: Option<SymbolId>,
    /// The callback: a `var` declared outside it is not [`stable`].
    callback: Span,
    /// The index reads proven tracked.
    tracked: usize,
    /// A tracked expression's walk found JSX that is not proven.
    refused: bool,
    /// The item, a plain binding (#232 (b): primitive when [`Proof::primitive_items`]).
    item: Option<SymbolId>,
    /// The receiver is proven to hold primitives only ([`primitive_items`]).
    primitive_items: bool,
    /// The output may hydrate server-rendered markup ([`hydrates`], #232 (c)).
    hydrates: bool,
}

impl<'c, 'x, 'y> Proof<'c, 'x, 'y> {
    fn new(cx: &'c CheckCx<'x, 'y>, index: Option<SymbolId>, callback: Span) -> Self {
        Self {
            cx,
            index,
            callback,
            tracked: 0,
            refused: false,
            item: None,
            primitive_items: false,
            hydrates: false,
        }
    }

    /// #232 (c): no name the callback reads (its nested functions' too, and the component
    /// tags it renders) may hold another value in the server's build than in the client's: an
    /// import of a module other than Solid's (it may read `isServer`), or a global the module
    /// does not bind (`window`, `navigator`, `Date`), but `undefined`, `NaN`, `Infinity` and
    /// the pure built-ins [`pure_built_in`] calls.
    fn same_in_both_builds(&self, callback: &Expression<'_>) -> bool {
        BuildNames::new(self.cx, callback.span(), Names::Row).same(callback)
    }

    /// The facts [`primitive`] and [`safe`] read.
    fn prims(&self) -> Prims<'_, 'x, 'y> {
        Prims {
            cx: self.cx,
            index: self.index,
            item: self.item.filter(|_| self.primitive_items),
            narrowed: Vec::new(),
        }
    }

    fn body(&mut self, body: Body<'_, '_>) -> bool {
        let statements = match body {
            Body::Arrow(arrow) => match arrow.get_expression() {
                Some(expression) => return self.value(expression),
                None => match &arrow.body {
                    ArrowFunctionBody::FunctionBody(body) => &body.statements,
                    _ => return false,
                },
            },
            Body::Function(body) => &body.statements,
        };
        // Setup the oracle proves pure, then the row: the one `return`, last.
        let [setup @ .., Statement::ReturnStatement(ret)] = statements.as_slice() else {
            return false;
        };
        (setup.is_empty()
            || self
                .cx
                .effects()
                .vouching(OWN_CODE, &vouched, |oracle| oracle.statements(setup))
                .is_pure()
                && setup.iter().all(|statement| {
                    let mut stable = Stable::new(self.cx, self.index, self.callback);
                    stable.visit_statement(statement);
                    stable.stable
                }))
            && ret
                .argument
                .as_ref()
                .is_none_or(|argument| self.value(argument))
    }

    /// An expression the callback's own code evaluates: JSX where it is the value, anything
    /// else [`Proof::own_code`].
    fn value(&mut self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match expression.without_parentheses() {
            Expression::JSXElement(element) => self.element(element),
            Expression::JSXFragment(fragment) => self.children(&fragment.children),
            Expression::ConditionalExpression(conditional) => {
                self.own_code(&conditional.test)
                    && self.value(&conditional.consequent)
                    && self.value(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.own_code(&logical.left) && self.value(&logical.right)
            }
            expression => self.own_code(expression),
        }
    }

    /// Evaluated by the callback's own code, and the same on every run: the effects oracle
    /// proves it runs no user code (no call, getter, conversion or write: no source read
    /// either), and every binding it reads is [`stable`], with no function, class or JSX in it
    /// (a function made there is called later with what it captured). An index read here is
    /// not stable (a stale read).
    fn own_code(&self, expression: &Expression<'_>) -> bool {
        let mut stable = Stable::new(self.cx, self.index, self.callback);
        stable.visit_expression(expression);
        stable.stable
            && self
                .cx
                .effects()
                .vouching(OWN_CODE, &vouched, |oracle| oracle.expression(expression))
                .is_pure()
    }

    fn element(&mut self, element: &JSXElement<'_>) -> bool {
        let native = !is_component_tag(&element.opening_element.name);
        // A user component's body is user code: `.map` runs it for every row it makes again,
        // `<For>` once per row (#232: `function Row() { console.log("row"); … }`). Solid's own
        // components run none but what they are given (`Dynamic` the component it is given).
        if !native
            && self
                .cx
                .calls()
                .component(element.node_id())
                .is_none_or(|component| component == SolidComponent::Dynamic)
        {
            return false;
        }
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            let attribute = match attribute {
                JSXAttributeItem::Attribute(attribute) => attribute,
                // A native element's spread is read where it is set; a component's is merged
                // into its props, read where the component reads them.
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if native || !self.own_code(&spread.argument) {
                        return false;
                    }
                    continue;
                }
            };
            let Some(value) = &attribute.value else {
                continue;
            };
            let ok = match value {
                JSXAttributeValue::StringLiteral(_) => true,
                JSXAttributeValue::Element(element) => native && self.element(element),
                JSXAttributeValue::Fragment(fragment) => {
                    native && self.children(&fragment.children)
                }
                JSXAttributeValue::ExpressionContainer(container) => {
                    let Some(expression) = container.expression.as_expression() else {
                        continue;
                    };
                    if native {
                        self.native_attribute(&attribute.name, expression)
                    } else {
                        self.lazy(expression)
                    }
                }
            };
            if !ok {
                return false;
            }
        }
        if native {
            self.children(&element.children)
        } else {
            element.children.iter().all(|child| match child {
                JSXChild::ExpressionContainer(container) => container
                    .expression
                    .as_expression()
                    .is_none_or(|expression| self.lazy(expression)),
                JSXChild::Spread(_) => false,
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => true,
            })
        }
    }

    /// A component's prop or child: a getter the component reads where it reads it, under both
    /// forms alike. An index read in it is not counted (the component may read it once). Marked
    /// `/*@static*/`, it is evaluated where the element is made.
    fn lazy(&self, expression: &Expression<'_>) -> bool {
        !self.marked(expression) || self.own_code(expression)
    }

    fn native_attribute(
        &mut self,
        name: &JSXAttributeName<'_>,
        expression: &Expression<'_>,
    ) -> bool {
        let handler = match name {
            JSXAttributeName::NamespacedName(name) => match name.namespace.name.as_str() {
                "prop" | "attr" | "bool" => false,
                "on" => true,
                _ => return self.own_code(expression),
            },
            JSXAttributeName::Identifier(name) => {
                let name = name.name.as_str();
                if name == "ref" {
                    return self.own_code(expression);
                }
                name.len() > 2 && name.starts_with("on")
            }
        };
        if handler {
            // A function written there runs on an event, untracked, under both forms, while
            // its element is in the document: its row is the current one, made (`.map`) or
            // updated (`<For>`) with the current index. An index read in its own code, which
            // runs then, is the same (`i()` once fixed); one in a function it makes may run
            // later, after the list changed, and is not counted. Anything else is evaluated
            // where the element is made.
            let mut reads = ReadsIndex {
                scoping: &self.cx.facts.scoping,
                index: self.index,
                found: 0,
            };
            match expression.without_parentheses() {
                Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
                    ArrowFunctionBody::FunctionBody(body) => {
                        reads.visit_function_body(body);
                    }
                    body => {
                        if let Some(expression) = body.as_expression() {
                            reads.visit_expression(expression);
                        }
                    }
                },
                Expression::FunctionExpression(function)
                    if !function.r#async && !function.generator =>
                {
                    if let Some(body) = &function.body {
                        reads.visit_function_body(body);
                    }
                }
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                    return true;
                }
                _ => return self.own_code(expression),
            }
            self.tracked += reads.found;
            return true;
        }
        self.slot(expression)
    }

    fn children(&mut self, children: &[JSXChild<'_>]) -> bool {
        children.iter().all(|child| match child {
            JSXChild::Text(_) => true,
            JSXChild::Element(element) => self.element(element),
            JSXChild::Fragment(fragment) => self.children(&fragment.children),
            JSXChild::ExpressionContainer(container) => container
                .expression
                .as_expression()
                .is_none_or(|expression| self.slot(expression)),
            JSXChild::Spread(_) => false,
        })
    }

    /// A native element's child or attribute value: tracked by an effect of its own when the
    /// compiler wraps it (dynamic, unmarked; with an index read it is a call once fixed), else
    /// evaluated where the element is made.
    ///
    /// #232: `.map` evaluates the slot again for every row it makes again, `<For>` once per
    /// row. So the slot's value must be one whose conversion runs no user code
    /// ([`Prims::safe`]: a primitive, JSX, a plain literal of those; (b): `title={x}` with an
    /// object `x` calls its `toString` per run), and a tracked slot's code may call only a
    /// Solid accessor or a pure built-in, and convert only primitives ([`RowCode`], (a):
    /// `title={(console.log(x), x)}` logs per run).
    fn slot(&mut self, expression: &Expression<'_>) -> bool {
        if !self.prims().safe(expression) {
            return false;
        }
        let facts = self.cx.facts.jsx().get(expression.node_id());
        let marked = facts.is_none_or(|dynamic| dynamic.marked);
        let wrapped = !marked
            && (facts.is_some_and(|dynamic| dynamic.without_tags) || self.reads_index(expression));
        if !wrapped {
            return self.value(expression);
        }
        let mut code = RowCode {
            prims: self.prims(),
            callback: self.callback,
            dividing: 0,
            ok: true,
        };
        code.visit_expression(expression);
        if !code.ok {
            return false;
        }
        self.visit_expression(expression);
        !std::mem::take(&mut self.refused)
    }

    fn marked(&self, expression: &Expression<'_>) -> bool {
        self.cx
            .facts
            .jsx()
            .get(expression.node_id())
            .is_none_or(|dynamic| dynamic.marked)
    }

    /// Whether the index is read in `expression`, outside a function written in it.
    fn reads_index(&self, expression: &Expression<'_>) -> bool {
        if self.index.is_none() {
            return false;
        }
        let mut reads = ReadsIndex {
            scoping: &self.cx.facts.scoping,
            index: self.index,
            found: 0,
        };
        reads.visit_expression(expression);
        reads.found > 0
    }

    fn resolves_index(&self, identifier: &IdentifierReference<'_>) -> bool {
        self.index.is_some()
            && identifier
                .reference_id
                .get()
                .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
                == self.index
    }
}

/// A tracked expression: an index read counts, outside a function written in it; JSX in it
/// is proven as JSX the callback makes.
impl<'a> Visit<'a> for Proof<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.resolves_index(identifier) {
            self.tracked += 1;
        }
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if !self.element(element) {
            self.refused = true;
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if !self.children(&fragment.children) {
            self.refused = true;
        }
    }
}

/// What the callback's own code is asked as ([`Proof::own_code`]): every build (a branch is
/// followed only where each build runs it), a suspension counted.
const OWN_CODE: Effects = Effects {
    builds: Builds::Every,
    suspends: true,
};

/// The bindings the callback's own code may read before their declaration ran, vouched for the
/// effects oracle (`Effects::vouching`): every one. Such a read throws, and the uninitialized
/// span of a binding only ends, so a read that completed once never throws again: it throws
/// at a row's first run, where `.map` and `<For>` run the callback alike (the child's first
/// evaluation, or an item's first appearance), or never. What it reads is [`stable`]'s.
///
/// It names every import too, initialized or not: safe only because [`stable`] accepts no
/// import but Solid's (initialized, `Oracle::ready`), so the answer for any other rests on that.
fn vouched(_: SymbolId) -> bool {
    true
}

/// Whether `symbol` holds the same value whenever the callback's own code reads it: in a
/// module that is not opaque (`Calls::opaque`: `eval` or `with` may write any binding, a classic
/// script shares its top-level ones with other scripts), a `const`; a `let`, a function, a class
/// or a catch parameter no reference writes nor a JSX `ref` assigns (`Sources::written`); a
/// `var` of the callback's own; an import of Solid's own packages; none declared twice. Any other import may be a
/// binding its module writes (`export let`). A `var` (or a parameter, which this crate's scopes
/// do not tell apart from one) declared outside the callback is not: it reads `undefined` until
/// its initializer runs, no write reference, and a row made before that keeps it under `<For>`
/// while `.map` reads the initialized value on its next run (no uninitialized span to throw, as
/// a `let` has). The callback reads its outer bindings through the scopes around the child,
/// which re-running the child does not enter again.
fn stable(cx: &CheckCx<'_, '_>, symbol: SymbolId, callback: Span) -> bool {
    if cx.calls().opaque() {
        return false;
    }
    let scoping = &cx.facts.scoping;
    let flags = scoping.symbol_flags(symbol);
    if flags.is_import() {
        return cx.imports().from_solid(symbol);
    }
    // Declared again (`var x` twice, a `var` beside a `function`, `catch (e) { var e = 1 }`):
    // a later declarator's initializer writes it with no write reference.
    if !scoping.symbol_redeclarations(symbol).is_empty() {
        return false;
    }
    // A catch parameter is bound when its clause is entered, before any code in it.
    if flags.contains(SymbolFlags::FunctionScopedVariable)
        && !flags.contains(SymbolFlags::CatchVariable)
    {
        let declared = scoping.symbol_span(symbol);
        if !(callback.start <= declared.start && declared.end <= callback.end) {
            return false;
        }
    }
    flags.is_const_variable() || !Sources::written(cx, symbol)
}

/// Whether every binding the own code reads is [`stable`], the index none of them (a stale
/// read), with no function, class or JSX in it.
struct Stable<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    index: Option<SymbolId>,
    callback: Span,
    stable: bool,
}

impl<'c, 'x, 'y> Stable<'c, 'x, 'y> {
    fn new(cx: &'c CheckCx<'x, 'y>, index: Option<SymbolId>, callback: Span) -> Self {
        Self {
            cx,
            index,
            callback,
            stable: true,
        }
    }
}

impl<'a> Visit<'a> for Stable<'_, '_, '_> {
    fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        if matches!(
            kind,
            oxc_ast::AstKind::JSXElement(_)
                | oxc_ast::AstKind::JSXFragment(_)
                | oxc_ast::AstKind::Function(_)
                | oxc_ast::AstKind::ArrowFunctionExpression(_)
                | oxc_ast::AstKind::Class(_)
        ) {
            self.stable = false;
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            self.stable = false;
            return;
        };
        // A global: the oracle stops at its read (`undefined`, `NaN` and `Infinity` aside).
        if let Some(symbol) = self.cx.facts.scoping.get_reference(reference).symbol_id()
            && (Some(symbol) == self.index || !stable(self.cx, symbol, self.callback))
        {
            self.stable = false;
        }
    }
}

/// The index's reads, outside a function.
struct ReadsIndex<'s> {
    scoping: &'s oxc_semantic::Scoping,
    index: Option<SymbolId>,
    found: usize,
}

impl<'a> Visit<'a> for ReadsIndex<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            == self.index
            && self.index.is_some()
        {
            self.found += 1;
        }
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

/// Whether the output may hydrate server-rendered markup: unless the host attests it does not
/// (`hydratable: false`) or that no server render exists (#232 (c)).
fn hydrates(cx: &CheckCx<'_, '_>) -> bool {
    let config = cx.render_config();
    config.hydratable.known() != Some(&false) && config.server_render.known() != Some(&false)
}

/// Whether every item of the receiver is a primitive (#232 (b)): an array literal (through
/// TypeScript's wrappers) whose elements are each [`Prims::primitive`] (no spread), or
/// `Object.keys(…)` of the global `Object` (strings).
fn primitive_items(cx: &CheckCx<'_, '_>, array: &Expression<'_>) -> bool {
    match super::unwrap_ts(array) {
        Expression::ArrayExpression(literal) => {
            let prims = Prims {
                cx,
                index: None,
                item: None,
                narrowed: Vec::new(),
            };
            literal.elements.iter().all(|element| match element {
                ArrayExpressionElement::SpreadElement(_) => false,
                ArrayExpressionElement::Elision(_) => true,
                element => element
                    .as_expression()
                    .is_some_and(|element| prims.primitive(element)),
            })
        }
        Expression::CallExpression(call) => {
            let Expression::StaticMemberExpression(callee) = &call.callee else {
                return false;
            };
            let Expression::Identifier(object) = &callee.object else {
                return false;
            };
            object.name == "Object"
                && callee.property.name == "keys"
                && !call.optional
                && unbound(cx, object)
        }
        _ => false,
    }
}

/// Whether `identifier` resolves to no binding of the module (a global).
fn unbound(cx: &CheckCx<'_, '_>, identifier: &IdentifierReference<'_>) -> bool {
    identifier.reference_id.get().is_some_and(|reference| {
        cx.facts
            .scoping
            .get_reference(reference)
            .symbol_id()
            .is_none()
    })
}

/// The global functions a row's tracked code may call (#232 (a)): with every built-in intact
/// (the fix-offer gate's premise, `FixOutput`), each runs no user code given primitives
/// and returns a primitive. `Boolean` converts nothing; the others convert their arguments,
/// which must be primitives.
fn pure_built_in(cx: &CheckCx<'_, '_>, callee: &Expression<'_>) -> Option<bool> {
    const MATH: &str = "abs ceil floor max min round sign sqrt trunc";
    match callee.without_parentheses() {
        Expression::Identifier(name) if unbound(cx, name) => match name.name.as_str() {
            "Boolean" => Some(false),
            "String" | "Number" => Some(true),
            _ => None,
        },
        Expression::StaticMemberExpression(member) => match &member.object {
            Expression::Identifier(object)
                if object.name == "Math"
                    && unbound(cx, object)
                    && MATH
                        .split(' ')
                        .any(|name| name == member.property.name.as_str()) =>
            {
                Some(true)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether `call` reads a Solid accessor (#232 (a)): a call of no argument of a binding
/// declared from one of Solid's accessor primitives (`Origins::accessor`) or a plain
/// signal's getter (`Calls::plain_signal`). It reads the value; no user code runs.
fn accessor_call(cx: &CheckCx<'_, '_>, call: &CallExpression<'_>) -> Option<SymbolId> {
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return None;
    };
    if !call.arguments.is_empty() || call.optional {
        return None;
    }
    let symbol = cx
        .facts
        .scoping
        .get_reference(callee.reference_id.get()?)
        .symbol_id()?;
    (cx.origins().accessor(symbol, cx.imports()) == solid_semantic::origins::Accessor::Yes
        || cx.calls().plain_signal(symbol))
    .then_some(symbol)
}

/// What a row's values are proven to be (#232 (b)).
struct Prims<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// The index (a number).
    index: Option<SymbolId>,
    /// The item, where the receiver holds primitives only.
    item: Option<SymbolId>,
    /// The bindings a `typeof` test proves primitive where the walk is.
    narrowed: Vec<SymbolId>,
}

impl Prims<'_, '_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    /// The binding a test proves primitive when it holds (`typeof x === "string"`, with
    /// `"number"`, `"boolean"` or `"bigint"`), and when it fails (`!==`).
    fn typeof_test(&self, test: &Expression<'_>) -> Option<(SymbolId, bool)> {
        let Expression::BinaryExpression(binary) = test.without_parentheses() else {
            return None;
        };
        let holds = match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => true,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => false,
            _ => return None,
        };
        let ((Expression::UnaryExpression(unary), Expression::StringLiteral(kind))
        | (Expression::StringLiteral(kind), Expression::UnaryExpression(unary))) = (
            binary.left.without_parentheses(),
            binary.right.without_parentheses(),
        )
        else {
            return None;
        };
        if unary.operator != UnaryOperator::Typeof
            || !kind
                .value
                .as_str()
                .is_some_and(|kind| ["string", "number", "boolean", "bigint"].contains(&kind))
        {
            return None;
        }
        let Expression::Identifier(name) = unary.argument.without_parentheses() else {
            return None;
        };
        Some((self.symbol(name)?, holds))
    }

    /// `branch` with `symbol` narrowed to a primitive when `narrow`.
    fn narrowing<R>(&mut self, narrow: Option<SymbolId>, branch: impl FnOnce(&mut Self) -> R) -> R {
        let pushed = narrow.is_some();
        self.narrowed.extend(narrow);
        let result = branch(self);
        if pushed {
            self.narrowed.pop();
        }
        result
    }

    /// Whether every value `expression` may give is a primitive (#232 (b)): a literal, a
    /// template, an operator's result, the index, the item of a list of primitives, a binding
    /// a `typeof` test narrows, a value the constants know (`CheckCx::value`), a literal list
    /// row's member (`CheckCx::literal_row`), a plain signal held a literal for good
    /// (`Calls::held`), a pure built-in's result; through `?:`, `&&`, `||`, `??` and `,`.
    fn primitive(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        let expression = super::unwrap_ts(expression);
        match expression {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_) => true,
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) => {
                    Some(symbol) == self.index
                        || Some(symbol) == self.item
                        || self.narrowed.contains(&symbol)
                        || self.known(expression)
                }
                None => matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity"),
            },
            Expression::LogicalExpression(logical) => match logical.operator {
                // A falsy left side is a primitive.
                LogicalOperator::And => {
                    let narrow = self
                        .typeof_test(&logical.left)
                        .and_then(|(symbol, holds)| holds.then_some(symbol));
                    let mut inner = self.clone_narrowed();
                    inner.narrowing(narrow, |prims| prims.primitive(&logical.right))
                }
                LogicalOperator::Or | LogicalOperator::Coalesce => {
                    self.primitive(&logical.left) && self.primitive(&logical.right)
                }
            },
            Expression::ConditionalExpression(conditional) => {
                let test = self.typeof_test(&conditional.test);
                let mut inner = self.clone_narrowed();
                inner.narrowing(
                    test.and_then(|(symbol, holds)| holds.then_some(symbol)),
                    |prims| prims.primitive(&conditional.consequent),
                ) && inner.narrowing(
                    test.and_then(|(symbol, holds)| (!holds).then_some(symbol)),
                    |prims| prims.primitive(&conditional.alternate),
                )
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.primitive(last)),
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(row) = &member.object else {
                    return false;
                };
                !member.optional
                    && self
                        .symbol(row)
                        .is_some_and(|symbol| self.cx.literal_row(symbol))
            }
            Expression::CallExpression(call) => {
                accessor_call(self.cx, call)
                    .is_some_and(|getter| self.cx.calls().held(getter).is_some())
                    || pure_built_in(self.cx, &call.callee).is_some()
            }
            _ => false,
        }
    }

    /// The constants know every value `expression` may give, none an array.
    fn known(&self, expression: &Expression<'_>) -> bool {
        use solid_semantic::Value;
        use solid_semantic::values::Const;
        match self.cx.value(expression) {
            Value::Known(value) => !matches!(value, Const::Array(_)),
            Value::OneOf(values) => values.iter().all(|value| !matches!(value, Const::Array(_))),
            _ => false,
        }
    }

    fn clone_narrowed(&self) -> Prims<'_, '_, '_> {
        Prims {
            cx: self.cx,
            index: self.index,
            item: self.item,
            narrowed: self.narrowed.clone(),
        }
    }

    /// Whether a slot given `expression` converts nothing that may run user code (#232 (b)):
    /// JSX (a node), a [`Prims::primitive`], an array literal of such values, an object
    /// literal of plain properties holding primitives (a `style` or `class` object: Solid
    /// writes each value), through `?:`, `&&`, `||` and `??`.
    fn safe(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::unwrap_ts(expression) {
            Expression::JSXElement(_) | Expression::JSXFragment(_) => true,
            Expression::ConditionalExpression(conditional) => {
                let test = self.typeof_test(&conditional.test);
                let mut inner = self.clone_narrowed();
                inner.narrowing(
                    test.and_then(|(symbol, holds)| holds.then_some(symbol)),
                    |prims| prims.safe(&conditional.consequent),
                ) && inner.narrowing(
                    test.and_then(|(symbol, holds)| (!holds).then_some(symbol)),
                    |prims| prims.safe(&conditional.alternate),
                )
            }
            Expression::LogicalExpression(logical) => match logical.operator {
                LogicalOperator::And => {
                    let narrow = self
                        .typeof_test(&logical.left)
                        .and_then(|(symbol, holds)| holds.then_some(symbol));
                    let mut inner = self.clone_narrowed();
                    inner.narrowing(narrow, |prims| prims.safe(&logical.right))
                }
                LogicalOperator::Or | LogicalOperator::Coalesce => {
                    self.primitive(&logical.left) && self.safe(&logical.right)
                }
            },
            Expression::ArrayExpression(array) => {
                array.elements.iter().all(|element| match element {
                    ArrayExpressionElement::SpreadElement(_) => false,
                    ArrayExpressionElement::Elision(_) => true,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.safe(element)),
                })
            }
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        static_key(&property.key).is_some_and(|key| key != "__proto__")
                            && self.primitive(&property.value)
                    }
                    ObjectPropertyKind::MethodProperty(_)
                    | ObjectPropertyKind::SpreadProperty(_) => false,
                })
            }
            expression => self.primitive(expression),
        }
    }
}

/// A tracked slot's own code (#232 (a)): `.map` runs it again for every row it makes again,
/// `<For>` once per row, so it may run no user code: a call only of a Solid accessor
/// ([`accessor_call`]) or a pure built-in given primitives ([`pure_built_in`]); a conversion
/// (an arithmetic, relational or bitwise operator, `+`, a unary `+`, `-` or `~`, a template's
/// part) only of primitives; no `new`, tagged template, `import()`, assignment, update,
/// `delete`, `in`, `instanceof`, `await`, `yield`, spread or class; a member read only where
/// the effects oracle proves it runs no getter (`o.v` of `{ get v() { … } }`; an item not
/// proven plain data). Functions and JSX written in it are not its own code (the proof walks
/// the JSX). No `/` or `**` of a binding the callback declares but the index (the item, an
/// alias of it): `<For>` keeps a row whose new item is `===` its own (`-0` for `0`), which
/// only they tell apart (`1 / -0` is `-Infinity`), while `.map` makes it again.
struct RowCode<'c, 'x, 'y> {
    prims: Prims<'c, 'x, 'y>,
    /// The callback: a binding declared in it may hold the item.
    callback: Span,
    /// Inside an operand of `/` or `**`.
    dividing: usize,
    ok: bool,
}

impl<'a> Visit<'a> for RowCode<'_, '_, '_> {
    /// A member read may run a getter (`o.v` of `{ get v() { … } }`, an item that is a class
    /// instance): only one the effects oracle proves runs no user code is taken.
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if (expression.is_member_expression()
            || matches!(expression, Expression::ChainExpression(_)))
            && !self.plain_read(expression)
            && !self
                .prims
                .cx
                .effects()
                .vouching(OWN_CODE, &vouched, |oracle| oracle.expression(expression))
                .is_pure()
        {
            self.ok = false;
            return;
        }
        walk::walk_expression(self, expression);
    }

    fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        use oxc_ast::AstKind;
        if matches!(
            kind,
            AstKind::NewExpression(_)
                | AstKind::TaggedTemplateExpression(_)
                | AstKind::ImportExpression(_)
                | AstKind::AssignmentExpression(_)
                | AstKind::UpdateExpression(_)
                | AstKind::AwaitExpression(_)
                | AstKind::YieldExpression(_)
                | AstKind::SpreadElement(_)
                | AstKind::Class(_)
        ) {
            self.ok = false;
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if accessor_call(self.prims.cx, call).is_some() {
            return;
        }
        match pure_built_in(self.prims.cx, &call.callee) {
            Some(converts) => {
                if converts
                    && !call.arguments.iter().all(|argument| {
                        argument
                            .as_expression()
                            .is_some_and(|argument| self.prims.primitive(argument))
                    })
                {
                    self.ok = false;
                }
                for argument in &call.arguments {
                    self.visit_argument(argument);
                }
            }
            None => self.ok = false,
        }
    }

    /// A binding the callback declares, other than the index (the item, an alias of it), read
    /// in an operand of `/` or `**`.
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.dividing == 0 {
            return;
        }
        let scoping = &self.prims.cx.facts.scoping;
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        let declared = scoping.symbol_span(symbol);
        if Some(symbol) != self.prims.index
            && self.callback.start <= declared.start
            && declared.end <= self.callback.end
        {
            self.ok = false;
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {}
            BinaryOperator::In | BinaryOperator::Instanceof => self.ok = false,
            BinaryOperator::Division | BinaryOperator::Exponential => {
                if !(self.prims.primitive(&binary.left) && self.prims.primitive(&binary.right)) {
                    self.ok = false;
                }
                // Its operands' identifiers are checked as the walk reaches them
                // (`visit_identifier_reference`).
                self.dividing += 1;
                walk::walk_binary_expression(self, binary);
                self.dividing -= 1;
                return;
            }
            _ => {
                if !(self.prims.primitive(&binary.left) && self.prims.primitive(&binary.right)) {
                    self.ok = false;
                }
            }
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        match unary.operator {
            UnaryOperator::Delete => self.ok = false,
            UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus | UnaryOperator::BitwiseNot
                if !self.prims.primitive(&unary.argument) =>
            {
                self.ok = false;
            }
            _ => {}
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        if !template
            .expressions
            .iter()
            .all(|part| self.prims.primitive(part))
        {
            self.ok = false;
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.visit_expression(&conditional.test);
        let test = self.prims.typeof_test(&conditional.test);
        let narrow =
            |holds: bool| test.and_then(|(symbol, when)| (when == holds).then_some(symbol));
        self.narrowed(narrow(true), |code| {
            code.visit_expression(&conditional.consequent)
        });
        self.narrowed(narrow(false), |code| {
            code.visit_expression(&conditional.alternate)
        });
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.visit_expression(&logical.left);
        let narrow = (logical.operator == LogicalOperator::And)
            .then(|| self.prims.typeof_test(&logical.left))
            .flatten()
            .and_then(|(symbol, holds)| holds.then_some(symbol));
        self.narrowed(narrow, |code| code.visit_expression(&logical.right));
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {}

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {}
}

impl RowCode<'_, '_, '_> {
    /// A static member read the facts prove runs no getter: of an object literal of data
    /// properties only (`{ index }.index`), or of a literal list's row
    /// (`CheckCx::literal_row`); a key it lacks is `Object.prototype`'s, intact under the
    /// fix-offer gate.
    fn plain_read(&self, expression: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = expression else {
            return false;
        };
        !member.optional
            && match member.object.without_parentheses() {
                Expression::ObjectExpression(object) => data_only(object),
                Expression::Identifier(row) => self
                    .prims
                    .symbol(row)
                    .is_some_and(|symbol| self.prims.cx.literal_row(symbol)),
                _ => false,
            }
    }

    fn narrowed(&mut self, narrow: Option<SymbolId>, visit: impl FnOnce(&mut Self)) {
        let pushed = narrow.is_some();
        self.prims.narrowed.extend(narrow);
        visit(self);
        if pushed {
            self.prims.narrowed.pop();
        }
    }
}

/// The names a callback reads that may hold another value in the server's build than in the
/// client's (#232 (c), [`Proof::same_in_both_builds`]).
///
/// A binding declared outside the callback holds what its initializer or its writes gave it,
/// which may be an import's (`const L = LABEL`, `createSignal(LABEL)`): only one the constants
/// know (`CheckCx::value`), a plain signal's accessor that holds a literal for good
/// (`Calls::held`), a function, a class or a Solid import is taken (review opus-232).
struct BuildNames<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// The span walked (the callback, the receiver, a signal's first argument): a binding
    /// declared inside is its own.
    callback: Span,
    names: Names,
    same: bool,
}

/// What [`BuildNames`] walks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    /// The callback: a function or a class it names is taken (its code runs only where the
    /// row's proof lets a call through: none of a user function's).
    Row,
    /// The receiver (#232 (c)): its own callbacks (`.filter(f)`) run, so a function or class
    /// declared outside is not taken; besides [`Names::Seed`]'s, a dense array's maker
    /// (`Array.from`, `Array.of`, `Array(…)`, `Object.keys`/`values`/`entries` of the globals)
    /// and a plain signal [`list_signal`] proves.
    List,
    /// A plain signal's first argument ([`seed_same_in_both_builds`]): as [`Names::List`] but
    /// for other list signals (asked while [`CheckCx::hydration`] is being found).
    Seed,
}

impl<'c, 'x, 'y> BuildNames<'c, 'x, 'y> {
    fn new(cx: &'c CheckCx<'x, 'y>, callback: Span, names: Names) -> Self {
        Self {
            cx,
            callback,
            names,
            same: true,
        }
    }

    fn same(mut self, expression: &Expression<'_>) -> bool {
        self.visit_expression(expression);
        self.same
    }

    /// The binding `identifier` resolves to, when it is declared outside the walked span and
    /// is not an import (asked apart), nor, in the callback, a function or a class.
    fn outer(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let scoping = &self.cx.facts.scoping;
        let symbol = scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        let flags = scoping.symbol_flags(symbol);
        let span = scoping.symbol_span(symbol);
        (!flags.is_import()
            && !(self.names == Names::Row
                && flags.intersects(SymbolFlags::Function | SymbolFlags::Class))
            && !(self.callback.start <= span.start && span.end <= self.callback.end))
            .then_some(symbol)
    }
}

/// Whether a plain signal's first argument is the same in both builds (#232 (c),
/// [`CheckCx::hydration`]'s seed test): [`BuildNames`] over it, [`Names::Seed`].
fn seed_same_in_both_builds(cx: &CheckCx<'_, '_>, seed: &Expression<'_>) -> bool {
    BuildNames::new(cx, seed.span(), Names::Seed).same(seed)
}

/// Whether the plain signal `getter` holds the same list in both builds whenever a row the
/// server rendered is hydrated (#232 (c)): its first argument is the same in both
/// ([`seed_same_in_both_builds`]), and every use of its setter sits in an event handler written
/// in place on a native element ([`CheckCx::hydration`]).
fn list_signal(cx: &CheckCx<'_, '_>, getter: SymbolId) -> bool {
    cx.calls().plain_signal(getter) && cx.hydration(seed_same_in_both_builds).seeded(getter)
}

/// Whether `callee` is one of the globals' dense-array makers (`Origins::dense_array`'s):
/// `Array`, `Array.from`, `Array.of`, `Object.keys`/`values`/`entries`. With every built-in
/// intact (the fix-offer gate), each makes its array of what it is given and runs no other
/// code of its own.
fn array_maker(cx: &CheckCx<'_, '_>, callee: &Expression<'_>) -> bool {
    match callee.without_parentheses() {
        Expression::Identifier(name) => name.name == "Array" && unbound(cx, name),
        Expression::StaticMemberExpression(member) => match &member.object {
            Expression::Identifier(object) if unbound(cx, object) => matches!(
                (object.name.as_str(), member.property.name.as_str()),
                ("Array", "from" | "of") | ("Object", "keys" | "values" | "entries")
            ),
            _ => false,
        },
        _ => false,
    }
}

impl<'a> Visit<'a> for BuildNames<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    /// An outer binding read as a value: one the constants know.
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Expression::Identifier(identifier) = expression
            && self.outer(identifier).is_some()
        {
            use solid_semantic::Value;
            if !matches!(self.cx.value(expression), Value::Known(_) | Value::OneOf(_)) {
                self.same = false;
            }
            return;
        }
        walk::walk_expression(self, expression);
    }

    /// A native element's event handler runs on an event, in the client, under both forms:
    /// what it reads makes no row's value.
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let opening = &element.opening_element;
        if is_component_tag(&opening.name) {
            walk::walk_jsx_element(self, element);
            return;
        }
        for attribute in &opening.attributes {
            if let JSXAttributeItem::Attribute(attribute) = attribute
                && crate::cx::handler_name(&attribute.name)
            {
                continue;
            }
            self.visit_jsx_attribute_item(attribute);
        }
        for child in &element.children {
            self.visit_jsx_child(child);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        // A plain signal that holds a literal for good holds it in both builds; in the
        // receiver, a list signal seeded alike and written by event handlers only.
        if accessor_call(self.cx, call).is_some_and(|getter| {
            self.cx.calls().held(getter).is_some()
                || (self.names == Names::List && list_signal(self.cx, getter))
        }) {
            return;
        }
        // A dense array's maker is the same in both builds (the receiver and a seed).
        if self.names != Names::Row && !call.optional && array_maker(self.cx, &call.callee) {
            for argument in &call.arguments {
                self.visit_argument(argument);
            }
            return;
        }
        // A pure built-in's callee is the same in both builds.
        if pure_built_in(self.cx, &call.callee).is_some() {
            for argument in &call.arguments {
                self.visit_argument(argument);
            }
            return;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let scoping = &self.cx.facts.scoping;
        match identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
        {
            Some(symbol) => {
                // An outer binding named other than as a value (a tag, a shorthand).
                if (scoping.symbol_flags(symbol).is_import()
                    && !self.cx.imports().from_solid(symbol))
                    || self.outer(identifier).is_some()
                {
                    self.same = false;
                }
            }
            None => {
                if !matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") {
                    self.same = false;
                }
            }
        }
    }
}
