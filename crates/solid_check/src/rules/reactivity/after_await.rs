//! The after-`await` kind of `solid/reactivity`: a reactive source read after an `await` in an
//! async computation. Solid 2.0.4 tracks what a computation reads while its function's call
//! runs; an `async` function returns at its first `await`, and the rest of its body runs later,
//! from a microtask, where nothing is tracking. A read there subscribes nothing: the
//! computation does not run again when that source changes (the development build warns
//! `UNTRACKED_READ_AFTER_AWAIT` at run time).
//!
//! Reported, narrowly, from the facts:
//!
//! - **The computation**: created by a top-level statement of a component's body (`f(…);`, or
//!   one declarator `const v = f(…);`: not in another computation's function, a callback, an
//!   IIFE, a branch or JSX, so that only the component's own run creates it), the first
//!   argument, written in place, of a proven `createMemo`, or of a proven
//!   `createEffect`/`createRenderEffect` given its effect function too (the compute function):
//!   an `async` arrow or function expression, not a generator, whose parameters are plain
//!   names (a default or a pattern runs in the tracked part, and only on some runs)
//!   ([`Calls::primitive`](solid_semantic::Calls::primitive), `PrimitiveCall::proven`).
//! - **After an `await`**: the read is in a top-level statement of the function's body that
//!   follows a top-level statement that awaits whenever it completes (`await x;`, or one
//!   declarator `const v = await x;`). A later statement runs only after that one completed, so
//!   after the `await` resumed.
//! - **The read**: a call of a signal's accessor, in that statement's own code (not in a
//!   function, class or JSX written there: a callback runs when its callee decides, and the
//!   compiler wraps JSX expressions in their own computations), run in the client build
//!   whenever the function's body runs to it ([`CheckCx::reach`] is `Run::Runs`: not after an
//!   unconditional `return`, `throw` or `break`, not in a branch the mode facts rule out or do
//!   not decide). Not a prop's member, a store's or a memo's: each may be computed from a
//!   source a tracker outside the component reads, which can recreate the component.
//! - **A signal of the same body**: `const [getter, setter] = createSignal(literal);`, a
//!   top-level statement of the same component's body before the computation's, a proven
//!   `createSignal` given one primitive literal and nothing else (no options: Solid's default
//!   `equals`). The getter does not escape ([`CheckCx::escaped`]) and every use of it is a
//!   direct call outside a component's props (not passed as a prop, returned, stored, aliased or
//!   put in a context). Every use of the setter is a direct call in the own code of a native
//!   element's event handler (`Scheduled::Handler`: the DOM runs it at a dispatch, never a call
//!   of the module's own, so never while the body runs), given one primitive literal other than
//!   the initial one: a write that runs changes the value. No tracker another function owns
//!   reads the signal, and a run of the body that creates the computation again creates the
//!   signal again too.
//! - **Nothing tracked before**: the code before the `await` (the statements before it and
//!   the awaited statement, up to the `await`) reads no tracked source. One it reads keeps the
//!   computation current whenever it is written with the source read after (a trigger set in
//!   the same handler). The effects oracle ([`CheckCx::effects`], every build, a resuming
//!   `await` not counted) answers what that code runs, and accepts (`Oracle::allow`) only the
//!   read of a binding it does not prove initialized (`Kind::Uninitialized`, not ambient: it
//!   throws, or reads the binding, which runs nothing). That binding is named, with the binding
//!   it plainly aliases ([`Calls::canonical`](solid_semantic::Calls::canonical)), and a read
//!   rooted at either is silent. Any other step silences the computation: an accessor's call,
//!   a member read, any call (code the module does not see may read a source too), a
//!   conversion, an `await` of anything but a primitive literal. One walk, in evaluation
//!   order, stopped at the first step not accepted.
//! - **Main's walk too** (`Prefix`, as on `main`): that code, nested functions included (the
//!   oracle does not look inside a function it creates), is at most [`PREFIX`] nodes (silent
//!   past it), runs no code of the module's (a call of a binding it declares but a signal's
//!   accessor, a member read of a binding it declares that is not a source), and names
//!   neither the read's accessor nor a plain alias of it. So every report is one `main` makes,
//!   at the same span with the same message; the reads the oracle alone would add (an uncalled
//!   function that names the signal, a long prefix that runs nothing) wait for a later change.
//! - **Not run again by hand**: a computation's run after the write reads the source fresh, so
//!   a module that may rerun it is silent, by a module-level check: it imports Solid's
//!   `refresh` or `Errored` under any name or a namespace of a Solid module, or names `Errored`
//!   unbound (the compiler's built-in); an `Errored` boundary's reset reruns the computation
//!   that failed. Not `Loading`: it has no reset, and runs nothing again. A memo kept by no
//!   plain binding, or whose binding escapes ([`CheckCx::escaped`]), may be refreshed
//!   elsewhere.
//!
//! Silent where no write of the signal can change it (fact M1, `CheckCx::changes`: every use of
//! the setter dead in both builds, as a writer after a call of a helper that always throws, or
//! under `<Show when={false}>`, #246 shapes 1 and 3).
//!
//! **The stale value shows (#246)**: reported only where each of these is proven, silent
//! otherwise (the issue's shapes 2, 4, 5, 6 and 7 among the silent):
//!
//! - **The value changes with the read** ([`returned_read`], shape 7): the first top-level
//!   statement after the `await`'s (local signal reads aside: [`local_read`]) is a `return` of
//!   the read whole (not of a boolean signal: Solid renders no boolean), joined to a string
//!   literal (`"m:" + s()`), or as a template's only substitution; and every write is of the
//!   initial value's type ([`Writes`]), so the two values print differently. The memo is
//!   given no options (an `equals` may keep the old value). `s() ? "x" : "x"`, `s() + 1`, a read in
//!   a branch: silent.
//! - **A memo, shown** ([`stale_shows`], shape 4): an effect's compute is not reported (its
//!   effect half is not proven to complete or to observe anything); the memo is created (F1)
//!   in a component kept mounted ([`mounted`]: an exported entry, or a local component an
//!   entry returns whole), whose returned template shows it as the whole child `{m()}` of a
//!   native element that F1 creates, every other part of whose template completes (M6 P1) and
//!   whose owner lives on (M6 P2). A memo read once, never, or by an effect: silent.
//! - **The write delivered** (shapes 2, 5, 6): a setter call that an `onClick` handler written
//!   in place on an element of that template runs first whenever it fires ([`first_call`]: its
//!   expression body or first statement, no generator; the element's only `onClick`), F1
//!   proving its tag created and M6 P2 its owner kept, no `disabled`, `inert`, `hidden`,
//!   `popover`, `style`, `ref`, spread or namespaced attribute on it or its template ancestors
//!   (nor on the read's: a hidden read shows nothing), only plain flow tags on the way (no
//!   `form`, `label`, `dialog`...; a `button` of `type` `"button"` or none); in a module whose
//!   code reaches no element and leaves the listeners and the DOM intact
//!   ([`CheckCx::may_reach_elements`]). A writer never mounted, disabled, behind a branch or a
//!   call that may throw, or behind a `ref` that may stop the click: silent. A writer after the
//!   read in the template is not proven (F1 does not prove the read's insert completes before
//!   the handler is set): silent.
//!
//! Premises: the importer renders an exported component and keeps it mounted (F1's, F2's);
//! the awaited promise fulfills (premise gap: a local `async` helper that always rejects,
//! awaited by the statement that awaits); a user can click an element the page shows (no page style hides
//! it). Runtime twins: `solid_equiv/tests/stale_captures.rs`'s `#246` rows (the reported shape
//! is stale against the read moved before the `await`; each silent shape runs the same).
//!
//! The message states only what is always true: this read, after an `await`, does not make
//! the computation run again. No fix: moving a read before the `await` changes when it, and
//! its getter, runs, which is not provably the same program but for the freshness.

use std::cell::RefCell;

use oxc_ast::ast::{
    Argument, ArrowFunctionBody, ArrowFunctionExpression, AssignmentTarget, AwaitExpression,
    BindingPattern, CallExpression, Class, Expression, FormalParameters, Function,
    IdentifierReference, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild,
    JSXElement, JSXElementName, JSXFragment, MemberExpression, NewExpression,
    SimpleAssignmentTarget, Statement, TaggedTemplateExpression, UnaryExpression, UnaryOperator,
    VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{SymbolFlags, SymbolId};
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{Changes, Scheduled, SolidPrimitive, Tracked, UseKind, When};
use solid_semantic::effects::{Ask, Builds, Effect, Kind};
use solid_semantic::modes::Run;

use crate::CheckCx;
use crate::model::ComponentFn;

/// The most nodes the code before the `await` is walked for (nested functions included);
/// past it the computation is not looked at. Bounds the walk of a prefix that holds other
/// computations' functions, which their own checks walk again.
const PREFIX: usize = 256;

/// What the code before the `await` is asked: its own evaluation, in every build; an `await`
/// that resumes (of a primitive literal) runs nothing there.
const ASK: Ask = Ask {
    builds: Builds::Every,
    suspends: false,
};

/// The after-`await` kind (see the module documentation) for the computations created by a
/// top-level statement of `component`'s body.
pub(super) fn after_await(cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
    let statements = component.statements();
    // Cheap first, from the tree alone (no fact built for a body without one): a top-level
    // statement that calls with an `async` function written in place.
    if !statements.iter().any(|statement| {
        solid_kernel::work::tick();
        created(statement).is_some()
    }) {
        return;
    }
    // The signals the body's top-level statements create, by statement (one pass).
    let mut body = Body {
        component,
        signals: FxHashMap::default(),
        changes: FxHashMap::default(),
        writes: None,
        shown: None,
    };
    for (index, statement) in statements.iter().enumerate() {
        solid_kernel::work::tick();
        if let Some((getter, signal)) = local_signal(cx, statement) {
            body.signals.insert(getter, (index, signal));
        }
    }
    if body.signals.is_empty() {
        return;
    }
    // Module-level, asked once: a module that can run a computation again by hand, or too
    // deep for the walks below.
    let mut silent = None;
    for (index, statement) in statements.iter().enumerate() {
        solid_kernel::work::tick();
        let Some(call) = created(statement) else {
            continue;
        };
        if *silent.get_or_insert_with(|| reruns(cx) || cx.depth().is_err()) {
            return;
        }
        computation(cx, &mut body, index, call);
    }
}

/// What one component's check keeps across its computations: each asked once, so the work is
/// linear in the body however many computations and reads it holds.
struct Body<'b, 'a> {
    component: ComponentFn<'b, 'a>,
    /// The signals its top-level statements create ([`local_signal`]), with the statement's
    /// index: a computation reads only those created before its own statement.
    signals: FxHashMap<SymbolId, (usize, Signal<'a>)>,
    /// Whether each signal changes by a write the body hands no one else ([`delivered`]).
    changes: FxHashMap<SymbolId, bool>,
    /// Each setter's calls given a primitive literal other than its initial value, counted in
    /// one walk of the body on first need ([`Writes`]).
    writes: Option<FxHashMap<SymbolId, usize>>,
    /// What the component's returned template shows and lets a user click ([`shown`]), on
    /// first need; `None` inside where it is not one this check reads.
    shown: Option<Option<Shown>>,
}

/// The call a top-level statement is, when its first argument is an `async` function written
/// in place: `f(async () => …);`, or one declarator `const v = f(async () => …);`.
fn created<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s CallExpression<'a>> {
    let expression = match statement {
        Statement::ExpressionStatement(statement) => &statement.expression,
        Statement::VariableDeclaration(declaration) => match declaration.declarations.as_slice() {
            [declarator] => declarator.init.as_ref()?,
            _ => return None,
        },
        _ => return None,
    };
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    match call
        .arguments
        .first()?
        .as_expression()?
        .without_parentheses()
    {
        Expression::ArrowFunctionExpression(arrow) if arrow.r#async => Some(call),
        Expression::FunctionExpression(function) if function.r#async => Some(call),
        _ => None,
    }
}

/// The computation `call`, the top-level statement `index` of the body.
fn computation(
    cx: &mut CheckCx<'_, '_>,
    body: &mut Body<'_, '_>,
    index: usize,
    call: &CallExpression<'_>,
) {
    let Some(argument) = call
        .arguments
        .first()
        .and_then(|argument| argument.as_expression())
    else {
        return;
    };
    let (parameters, statements) = match argument.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => (&arrow.params, &body.statements),
            _ => return,
        },
        Expression::FunctionExpression(function) if function.r#async && !function.generator => {
            let Some(body) = &function.body else {
                return;
            };
            (&function.params, &body.statements)
        }
        _ => return,
    };
    let Some(at) = statements
        .iter()
        .position(|statement| awaited(statement).is_some())
    else {
        return;
    };
    if at + 1 == statements.len() || !plain(parameters) {
        return;
    }
    let (what, result) = {
        let Some(primitive) = cx.calls().primitive(call.node_id()) else {
            return;
        };
        if !primitive.proven {
            return;
        }
        let what = match primitive.primitive {
            // #246: no options (an `equals` may keep the old value), no spread.
            SolidPrimitive::CreateMemo if !primitive.spread && primitive.arity == Some(1) => "memo",
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect
                if !primitive.spread && primitive.arity >= Some(2) =>
            {
                "effect"
            }
            _ => return,
        };
        (what, primitive.getter.or(primitive.result))
    };
    // A memo the module can refresh: its run after the write reads fresh.
    if what == "memo" && result.is_none_or(|memo| cx.escaped(memo)) {
        return;
    }
    // #246: only a memo whose staleness shows ([`stale_shows`]); an effect's is not proven
    // (its effect half may observe nothing).
    let Some(memo) = result.filter(|_| what == "memo") else {
        return;
    };
    // The signals created by a top-level statement of the same body before it.
    if !body.signals.values().any(|&(at, _)| at < index) {
        return;
    }
    // Main's view of the code before the `await` too (`Prefix`, unchanged): at most `PREFIX`
    // nodes, nested functions included, running no code of the module's; what it names, under
    // any name, is silent. Every report is then one main makes (C5's gains wait for a later
    // change).
    let mut walked = Prefix {
        cx,
        named: FxHashSet::default(),
        runs: false,
        foreign: false,
        nodes: 0,
    };
    for statement in &statements[..=at] {
        walked.visit_statement(statement);
    }
    if walked.nodes > PREFIX || walked.runs {
        return;
    }
    let Prefix {
        named: mentioned,
        foreign,
        ..
    } = walked;
    // The bindings the code before the `await` names (it reads nothing tracked, or `None`).
    let Some(named) = prefix(cx, &statements[..=at]) else {
        return;
    };
    // The reads after it.
    let mut reads = Reads {
        cx,
        signals: &body.signals,
        before: index,
        found: Vec::new(),
    };
    for statement in &statements[at + 1..] {
        reads.visit_statement(statement);
    }
    let found = reads.found;
    if found.is_empty() {
        return;
    }
    // #246 shape 7: the value the memo computes changes with the read only where it returns
    // it whole, or joined to a string literal ([`returned_read`]), as a top-level statement
    // after the `await` (each written literal is another value of the initial one's type, so
    // it prints differently too: [`Writes`]).
    // The `return` is the first statement after the `await`'s but for reads of the body's
    // local signals (`l();`, which cannot throw): nothing between them may throw or await a
    // promise that rejects (a later `await fail()` leaves the memo errored, showing no value).
    let returned: Option<(Span, bool)> = statements[at + 1..]
        .iter()
        .find(|statement| !local_read(cx, &body.signals, statement))
        .and_then(|statement| match statement {
            Statement::ReturnStatement(statement) => statement
                .argument
                .as_ref()
                .and_then(|argument| returned_read(argument.get_inner_expression())),
            _ => None,
        });
    let mut reports = Vec::new();
    for read in found {
        if named.contains(&read.root)
            || mentioned.contains(&read.root)
            || mentioned.contains(&cx.calls().canonical(read.root))
            || (foreign && cx.escaped(read.root))
            || cx.reach(read.span).client != Run::Runs
            || super::never_runs(cx, read.span)
            || !delivered(cx, body, read.root)
            || !returned.is_some_and(|(span, whole)| {
                // A boolean returned whole renders nothing (Solid's insert omits `true` and
                // `false`): nothing stale shows. Joined to a string it prints.
                span == read.span
                    && !(whole
                        && body.signals.get(&read.root).is_some_and(|(_, signal)| {
                            matches!(signal.initial, Literal::Boolean(_))
                        }))
            })
            || !stale_shows(cx, body, call, memo, read.root)
        {
            continue;
        }
        let text = &cx.module.program.source_text[read.span.start as usize..read.span.end as usize];
        let quoted = if text.len() <= 80 {
            text.to_owned()
        } else {
            let mut end = 79;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        };
        reports.push((
            read.span,
            format!(
                "`{quoted}` is read after an `await`: Solid tracks an async {what}'s reads only until its first `await`, so this read does not make the {what} run again when it changes. Read it before the first `await` (or wrap it in `untrack()` if a one-time value is meant)"
            ),
        ));
    }
    for (span, message) in reports {
        cx.report(span, message, Vec::new());
    }
}

/// The span of the read a returned `expression` changes with every value of the signal
/// (#246 shape 7): the expression itself, the other operand of a `+` with a string literal
/// (`"m:" + s()`, `s() + "!"`), or a template literal's only substitution (`` `m:${s()}` ``).
/// Two values of one primitive type convert to two strings, so the result differs too.
/// Whether `statement` is `l();`, a call of a local signal's getter: it cannot throw.
fn local_read(
    cx: &CheckCx<'_, '_>,
    signals: &FxHashMap<SymbolId, (usize, Signal<'_>)>,
    statement: &Statement<'_>,
) -> bool {
    matches!(statement, Statement::ExpressionStatement(statement)
        if matches!(statement.expression.get_inner_expression(), Expression::CallExpression(call)
            if call.arguments.is_empty()
                && !call.optional
                && matches!(&call.callee, Expression::Identifier(callee)
                    if symbol(cx, callee).is_some_and(|getter| signals.contains_key(&getter)))))
}

/// `true` with the span when the read is returned whole.
fn returned_read(expression: &Expression<'_>) -> Option<(Span, bool)> {
    match expression {
        Expression::BinaryExpression(binary)
            if binary.operator == oxc_syntax::operator::BinaryOperator::Addition =>
        {
            match (
                binary.left.get_inner_expression(),
                binary.right.get_inner_expression(),
            ) {
                (Expression::StringLiteral(_), read) | (read, Expression::StringLiteral(_)) => {
                    Some((read.span(), false))
                }
                _ => None,
            }
        }
        Expression::TemplateLiteral(template) => match template.expressions.as_slice() {
            [read] => Some((read.get_inner_expression().span(), false)),
            _ => None,
        },
        _ => Some((expression.span(), true)),
    }
}

/// Whether the memo's stale value shows (#246 shapes 2, 4, 5 and 6), each step a fact or a
/// check of the tree:
///
/// - **The memo is created**: F1 proves its call runs in the client build
///   ([`CheckCx::executes`]), in a component kept mounted ([`mounted`]).
/// - **It is shown**: its getter is called as the whole child `{m()}` of a native element of
///   the component's returned template ([`shown`]), whose tag F1 proves created
///   ([`CheckCx::executes`]), whose every other part completes (M6 P1, [`CheckCx::template`])
///   and whose owner lives on (M6 P2, [`CheckCx::survives`]): the insert computes again on a
///   change of the memo, so the page shows what the memo holds.
/// - **The write is delivered**: one of the setter's calls is in the own code of an `onClick`
///   handler written in place on an element of that template (a tag of [`FOLLOWED`]; a
///   `button`'s `type` absent or `"button"`),
///   whose tag F1 proves created (its handler set with it) and whose owner lives on (M6 P2), that neither it nor an ancestor of the template makes inert
///   (`disabled`, `inert`, `hidden`, `popover`, a `ref`, a spread, a namespaced attribute; an
///   ancestor's content property: `innerHTML`, `textContent`, `innerText`, `children`; only
///   tags of [`FOLLOWED`] on the way), in a module whose own code reaches no element and leaves the listeners and the DOM
///   intact ([`CheckCx::may_reach_elements`]: shape 6's `ref` with a capture listener). A
///   premise: a user can click a button the page shows (no page style hides it).
fn stale_shows(
    cx: &CheckCx<'_, '_>,
    body: &mut Body<'_, '_>,
    call: &CallExpression<'_>,
    memo: SymbolId,
    getter: SymbolId,
) -> bool {
    use solid_semantic::executes::Exec;
    use solid_semantic::host::Build;
    let calls = cx.calls();
    let Some(component) = calls.function(body.component.node_id()) else {
        return false;
    };
    if !mounted(cx, component) {
        return false;
    }
    if cx.executes(call.span, Build::Client) != Exec::Proven || cx.may_reach_elements() {
        return false;
    }
    let Some(&(_, Signal { setter, .. })) = body.signals.get(&getter) else {
        return false;
    };
    let component = body.component;
    let Some(shown) = body.shown.get_or_insert_with(|| shown(cx, component)) else {
        return false;
    };
    // Created, and kept while its owner lives (M6 P2).
    let kept = |node: NodeId, tag: Span| {
        cx.executes(tag, Build::Client) == Exec::Proven && cx.survives(node).is_none()
    };
    // The read's insert computes at creation too, every other part of its template completing
    // (M6 P1).
    let read = shown.reads.iter().any(|&(symbol, node, tag, read)| {
        solid_kernel::work::tick();
        symbol == memo && kept(node, tag) && cx.template(node, Some(read)).is_none()
    });
    read && calls.uses(setter).iter().any(|(_, used)| {
        shown.clicks.iter().any(|&(handler, node, tag)| {
            solid_kernel::work::tick();
            // The setter is that call's callee (not a call nested in its arguments).
            handler == used.span && kept(node, tag)
        })
    })
}

/// Whether the component `id` is rendered and kept mounted, under the owner's premise (F1's,
/// F2's: an importer renders an exported component and keeps it mounted): an exported entry
/// held by a plain binding whose only escape is the export; or a component that does not
/// escape, one of whose render sites (a tag, outside any component's props or children) is
/// the whole JSX such an entry returns as its last word ([`CheckCx::returned_root`]), run
/// there whenever its body runs ([`CheckCx::reach`]) and proven to run by F1
/// ([`CheckCx::executes`]).
fn mounted(cx: &CheckCx<'_, '_>, id: solid_semantic::calls::FnId) -> bool {
    use solid_semantic::calls::{Escape, FnId, Role, SiteKind};
    use solid_semantic::executes::Exec;
    use solid_semantic::host::Build;
    let calls = cx.calls();
    let entry =
        |id: FnId| calls.get(id).escape == Some(Escape::Exported) && calls.exported_only(id);
    match calls.get(id).escape {
        Some(_) => entry(id),
        None => calls.sites(id).iter().any(|site| {
            solid_kernel::work::tick();
            if site.kind != SiteKind::Callback(Role::Render) || site.props {
                return false;
            }
            let holder = calls.enclosing(site.span.start);
            holder != FnId::MODULE
                && entry(holder)
                // The site is the tag's name: the root element's, written right after its `<`.
                && cx
                    .returned_root(calls.get(holder).span.start)
                    .is_some_and(|root| root.start + 1 == site.span.start && site.span.end <= root.end)
                && cx.reach(site.span).client == Run::Runs
                && cx.executes(site.span, Build::Client) == Exec::Proven
        }),
    }
}

/// What a component's returned template shows and lets a user click ([`stale_shows`]).
struct Shown {
    /// Each getter called as the whole child `{m()}` of a native element: the getter, the
    /// element's node, its tag's span and the call's (M6 P1 judges every other part).
    reads: Vec<(SymbolId, NodeId, Span, Span)>,
    /// Each `onClick` handler written in place on an element nothing makes inert: the span of
    /// the call it runs first whenever it fires ([`first_call`]), the element's node and its
    /// tag's span.
    clicks: Vec<(Span, NodeId, Span)>,
}

/// The tags the walk follows (an allowlist): in flow, each drawn with its content and
/// hit-tested, none submitting, activating, hiding or replacing what it holds (no `form`,
/// `label`, `a`, `dialog`, `details`, `select`, `template`, media or custom element). A click
/// handler is read on any of them; a `button` is also given no `type` but `"button"`.
const FOLLOWED: [&str; 25] = [
    "article", "aside", "b", "button", "code", "div", "em", "footer", "h1", "h2", "h3", "h4", "h5",
    "h6", "header", "i", "li", "main", "nav", "ol", "p", "section", "span", "strong", "ul",
];

/// [`Shown`] of `component`: its last top-level statement is `return <…>;` (an element or a
/// fragment), run whenever the body runs ([`CheckCx::reach`]); the template is walked through
/// fragments and the native elements of [`FOLLOWED`] only (a component element's children
/// run as it decides).
fn shown(cx: &CheckCx<'_, '_>, component: ComponentFn<'_, '_>) -> Option<Shown> {
    let Some(Statement::ReturnStatement(statement)) = component.statements().last() else {
        return None;
    };
    if cx.reach(statement.span).client != Run::Runs {
        return None;
    }
    let mut shown = Shown {
        reads: Vec::new(),
        clicks: Vec::new(),
    };
    match statement.argument.as_ref()?.get_inner_expression() {
        Expression::JSXElement(element) => walk_shown(cx, element, true, &mut shown),
        Expression::JSXFragment(fragment) => {
            walk_children(cx, &fragment.children, None, true, &mut shown);
        }
        _ => return None,
    }
    Some(shown)
}

fn walk_shown(cx: &CheckCx<'_, '_>, element: &JSXElement<'_>, clean: bool, shown: &mut Shown) {
    solid_kernel::work::tick();
    let opening = &element.opening_element;
    let JSXElementName::Identifier(tag) = &opening.name else {
        return;
    };
    let tag_name = tag.name.as_str();
    if !FOLLOWED.contains(&tag_name) {
        return;
    }
    let mut clean = clean;
    let mut emptied = false;
    let mut click = None;
    let mut typed = true;
    let mut clicks = 0;
    for item in &opening.attributes {
        solid_kernel::work::tick();
        let JSXAttributeItem::Attribute(attribute) = item else {
            clean = false;
            continue;
        };
        let JSXAttributeName::Identifier(name) = &attribute.name else {
            clean = false;
            continue;
        };
        let name = name.name.as_str();
        if ["ref", "disabled", "inert", "hidden", "popover"]
            .iter()
            .any(|blocked| name.eq_ignore_ascii_case(blocked))
        {
            clean = false;
        }
        // A content property (`innerHTML`, `textContent`, `innerText`, `children`) replaces
        // what the element holds: a read or a handler inside may never show; the element
        // itself still does. This was F4's to silence while any such attribute made the module
        // opaque; markup-free text no longer does (#232 part A).
        if ["innerhtml", "textcontent", "innertext", "children"]
            .iter()
            .any(|content| name.eq_ignore_ascii_case(content))
        {
            emptied = true;
        }
        if name.eq_ignore_ascii_case("type") {
            typed = matches!(
                &attribute.value,
                Some(JSXAttributeValue::StringLiteral(value)) if value.value == "button"
            );
        }
        if name.eq_ignore_ascii_case("style") {
            // An inline style may hide it (`display: none`); the page's own styles are the
            // premise's.
            clean = false;
        }
        if name.eq_ignore_ascii_case("onclick") {
            // A second `onClick` (or `onclick`) replaces the first: none is read then.
            clicks += 1;
            click = (name == "onClick")
                .then_some(attribute.value.as_ref())
                .flatten()
                .and_then(|value| match value {
                    JSXAttributeValue::ExpressionContainer(container) => {
                        container.expression.as_expression()
                    }
                    _ => None,
                })
                .and_then(|expression| first_call(expression.without_parentheses()));
        }
    }
    if clean
        && clicks == 1
        && (typed || tag_name != "button")
        && let Some(handler) = click
    {
        shown
            .clicks
            .push((handler, element.node_id(), opening.name.span()));
    }
    walk_children(
        cx,
        &element.children,
        Some((element.node_id(), opening.name.span())),
        clean && !emptied,
        shown,
    );
}

/// The callee's span of the call a click handler written in place runs first, whenever it fires (#246):
/// an arrow's expression body that is a call, or the call that is the first statement of its
/// body (nothing runs before it: no branch, no `try`, no earlier call that may throw). A
/// generator runs none of its body when called; an `async` function runs up to its first
/// `await`, which comes after its first statement.
fn first_call(handler: &Expression<'_>) -> Option<Span> {
    let statements = match handler {
        Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => &body.statements,
            body => return body.as_expression().and_then(call_span),
        },
        Expression::FunctionExpression(function) if !function.generator => {
            &function.body.as_ref()?.statements
        }
        _ => return None,
    };
    match statements.first() {
        Some(Statement::ExpressionStatement(statement)) => call_span(&statement.expression),
        _ => None,
    }
}

fn call_span(expression: &Expression<'_>) -> Option<Span> {
    match expression.get_inner_expression() {
        Expression::CallExpression(call)
            if !call.optional && matches!(call.callee, Expression::Identifier(_)) =>
        {
            Some(call.callee.span())
        }
        _ => None,
    }
}

fn walk_children(
    cx: &CheckCx<'_, '_>,
    children: &[JSXChild<'_>],
    parent: Option<(NodeId, Span)>,
    clean: bool,
    shown: &mut Shown,
) {
    for child in children {
        solid_kernel::work::tick();
        match child {
            JSXChild::Element(element) => walk_shown(cx, element, clean, shown),
            JSXChild::Fragment(fragment) => {
                walk_children(cx, &fragment.children, parent, clean, shown);
            }
            JSXChild::ExpressionContainer(container) => {
                if let Some((node, tag)) = parent
                    && clean
                    && let Some(Expression::CallExpression(call)) =
                        container.expression.as_expression()
                    && call.arguments.is_empty()
                    && !call.optional
                    && let Expression::Identifier(callee) = &call.callee
                    && let Some(getter) = symbol(cx, callee)
                {
                    shown.reads.push((getter, node, tag, call.span));
                }
            }
            _ => {}
        }
    }
}

/// A primitive literal's value, compared as `===` compares it (Solid's default `equals`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Literal<'a> {
    String(&'a str),
    Number(f64),
    Boolean(bool),
}

impl<'a> Literal<'a> {
    fn of(expression: &Expression<'a>) -> Option<Self> {
        match expression.without_parentheses() {
            Expression::StringLiteral(literal) => literal.value.as_str().map(Self::String),
            Expression::NumericLiteral(literal) => Some(Self::Number(literal.value)),
            Expression::BooleanLiteral(literal) => Some(Self::Boolean(literal.value)),
            _ => None,
        }
    }
}

/// A signal created in the computation's own body: its setter and its initial value.
struct Signal<'a> {
    setter: SymbolId,
    initial: Literal<'a>,
}

/// The signal a top-level statement of a component's body creates, by its getter:
/// `const [getter, setter] = createSignal(literal);`, a proven `createSignal` given one
/// primitive literal and nothing else (no options: Solid's default `equals`).
fn local_signal<'a>(
    cx: &CheckCx<'_, '_>,
    statement: &Statement<'a>,
) -> Option<(SymbolId, Signal<'a>)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Const {
        return None;
    }
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let (BindingPattern::ArrayPattern(_), Some(Expression::CallExpression(call))) = (
        &declarator.id,
        declarator
            .init
            .as_ref()
            .map(Expression::get_inner_expression),
    ) else {
        return None;
    };
    let primitive = cx.calls().primitive(call.node_id())?;
    if !primitive.proven
        || primitive.primitive != SolidPrimitive::CreateSignal
        || primitive.spread
        || primitive.arity != Some(1)
        || call.arguments.len() != 1
    {
        return None;
    }
    let initial = call.arguments[0].as_expression().and_then(Literal::of)?;
    Some((
        primitive.getter?,
        Signal {
            setter: primitive.setter?,
            initial,
        },
    ))
}

/// Whether the signal `getter` (one of [`local_signal`]'s) changes after the computation read
/// it, by a write the module hands no one else, and whether the function that creates both is
/// the only one that holds it: the getter does not escape ([`CheckCx::escaped`]) and every use
/// of it is a direct call outside a component's props (not passed as a prop, returned, stored,
/// aliased or put in a context: no tracker another function owns reads it through a getter the
/// compiler wrote); every use of the setter is a direct call, in the own code of a
/// native element's event handler (`Scheduled::Handler`: run by the DOM at a dispatch, never
/// by a call of the module's own, so never while the body that creates the computation runs),
/// given one primitive literal other than the initial one, so a write that runs changes the
/// value (no write of the same value, no batch netting to it, no `equals`). Asked once per
/// signal.
fn delivered(cx: &CheckCx<'_, '_>, body: &mut Body<'_, '_>, getter: SymbolId) -> bool {
    if let Some(&changes) = body.changes.get(&getter) {
        return changes;
    }
    let changes = changes_by_handler(cx, body, getter);
    body.changes.insert(getter, changes);
    changes
}

/// [`delivered`]'s answer, first asked.
fn changes_by_handler(cx: &CheckCx<'_, '_>, body: &mut Body<'_, '_>, getter: SymbolId) -> bool {
    let Some(&(_, Signal { setter, .. })) = body.signals.get(&getter) else {
        return false;
    };
    let calls = cx.calls();
    if calls.tracked(getter) != Some(Tracked::Accessor)
        || !matches!(cx.changes(getter), Changes::Shown(_))
        || cx.escaped(getter)
        || !calls.uses(getter).iter().all(|(_, used)| {
            solid_kernel::work::tick();
            matches!(used.kind, UseKind::Call { .. }) && !used.props
        })
    {
        return false;
    }
    let uses = calls.uses(setter);
    if uses.is_empty()
        || !uses.iter().all(|(_, used)| {
            solid_kernel::work::tick();
            matches!(used.kind, UseKind::Call { .. })
                && calls.runs(used.from).when == When::Scheduled(Scheduled::Handler)
        })
    {
        return false;
    }
    // Each of those calls given a literal other than the initial one (the setter is then
    // used nowhere else: it does not escape either).
    let writes = body.writes.get_or_insert_with(|| {
        let initials = body
            .signals
            .values()
            .map(|(_, signal)| (signal.setter, signal.initial))
            .collect();
        let mut writes = Writes {
            cx,
            initials,
            counts: FxHashMap::default(),
        };
        for statement in body.component.statements() {
            writes.visit_statement(statement);
        }
        writes.counts
    });
    writes.get(&setter).copied().unwrap_or(0) == uses.len()
}

/// Counts, for each local signal's setter, its direct calls given one primitive literal other
/// than the signal's initial value, of the same type (a string for a string, ...): distinct
/// values of one type also convert to distinct strings.
struct Writes<'c, 'x, 'y, 'a> {
    cx: &'c CheckCx<'x, 'y>,
    initials: FxHashMap<SymbolId, Literal<'a>>,
    counts: FxHashMap<SymbolId, usize>,
}

impl<'a> Visit<'a> for Writes<'_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(identifier) = call.callee.without_parentheses()
            && let Some(setter) = symbol(self.cx, identifier)
            && let Some(&initial) = self.initials.get(&setter)
            && let [
                Argument::StringLiteral(_)
                | Argument::NumericLiteral(_)
                | Argument::BooleanLiteral(_),
            ] = call.arguments.as_slice()
            && call.arguments[0]
                .as_expression()
                .and_then(Literal::of)
                .is_some_and(|written| {
                    // #246: of the initial value's type too, so that the two print differently
                    // (`1` and `"1"` are other values, and the same text).
                    written != initial
                        && std::mem::discriminant(&written) == std::mem::discriminant(&initial)
                })
        {
            *self.counts.entry(setter).or_default() += 1;
        }
        walk::walk_call_expression(self, call);
    }
}

/// The `await` a top-level statement of an async function's body ends with whenever it
/// completes: `await x;`, or a declaration of one declarator `… = await x`.
fn awaited<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s AwaitExpression<'a>> {
    let expression = match statement {
        Statement::ExpressionStatement(statement) => &statement.expression,
        Statement::VariableDeclaration(declaration) => match declaration.declarations.as_slice() {
            [declarator] => declarator.init.as_ref()?,
            _ => return None,
        },
        _ => return None,
    };
    match expression.without_parentheses() {
        Expression::AwaitExpression(expression) => Some(expression),
        _ => None,
    }
}

/// Whether every parameter is a plain name: no default, no pattern, no rest.
fn plain(parameters: &FormalParameters<'_>) -> bool {
    parameters.rest.is_none()
        && parameters.items.iter().all(|parameter| {
            parameter.initializer.is_none() && parameter.pattern.is_binding_identifier()
        })
}

/// Whether the module can run a computation again by hand (see the module documentation): it
/// imports Solid's `refresh` or `Errored` under any name, or a namespace of a Solid module, or
/// names `Errored` unbound (the compiler's built-in). Constant in the
/// module's imports.
fn reruns(cx: &CheckCx<'_, '_>) -> bool {
    const NAMES: [&str; 3] = ["refresh", "Errored", "*"];
    let unresolved = cx.facts.scoping.root_unresolved_references();
    cx.imports().imports_solid(&NAMES) || unresolved.contains_key("Errored")
}

/// The effects oracle's answer for `statements` (the code before the `await`, the awaiting
/// statement last), with only a read of a binding it does not prove initialized accepted: the
/// bindings so read, each with the binding it aliases; `None` when it stops at any other step.
fn prefix(cx: &CheckCx<'_, '_>, statements: &[Statement<'_>]) -> Option<FxHashSet<SymbolId>> {
    let named = RefCell::new(FxHashSet::default());
    let allow = |kind: &Kind, expression: &Expression<'_>| {
        let (Kind::Uninitialized, Expression::Identifier(identifier)) = (kind, expression) else {
            return false;
        };
        let Some(symbol) = symbol(cx, identifier) else {
            return false;
        };
        // An ambient binding is a global's lookup: its getter may read anything.
        if cx
            .facts
            .scoping
            .symbol_flags(symbol)
            .contains(SymbolFlags::Ambient)
        {
            return false;
        }
        let mut named = named.borrow_mut();
        named.insert(symbol);
        named.insert(cx.calls().canonical(symbol));
        true
    };
    let effect = cx
        .effects()
        .allowing(ASK, &allow, |oracle| oracle.statements(statements));
    match effect {
        Effect::Pure => Some(named.into_inner()),
        Effect::Runs(_) => None,
    }
}

/// The binding `identifier` resolves to; `None` for a global.
fn symbol(cx: &CheckCx<'_, '_>, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    cx.facts
        .scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// A signal's read after the `await`.
struct Read {
    span: Span,
    /// The signal's accessor.
    root: SymbolId,
}

/// The calls of the local signals' accessors in the own code of the statements after the
/// `await`.
struct Reads<'c, 'x, 'y, 's, 'a> {
    cx: &'c CheckCx<'x, 'y>,
    signals: &'s FxHashMap<SymbolId, (usize, Signal<'a>)>,
    /// The computation's statement: only a signal created before it.
    before: usize,
    found: Vec<Read>,
}

impl<'a> Visit<'a> for Reads<'_, '_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // Not the function's own code: they run when something else decides.
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    // The compiler reads JSX expressions in their own computations.
    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {}

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {}

    // Written, not read.
    fn visit_assignment_target(&mut self, _: &AssignmentTarget<'a>) {}

    fn visit_simple_assignment_target(&mut self, _: &SimpleAssignmentTarget<'a>) {}

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator != UnaryOperator::Delete {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(identifier) = call.callee.without_parentheses()
            && let Some(root) = symbol(self.cx, identifier)
            && self
                .signals
                .get(&root)
                .is_some_and(|&(at, _)| at < self.before)
        {
            self.found.push(Read {
                span: call.span,
                root,
            });
        }
        walk::walk_call_expression(self, call);
    }
}

/// What the code before the `await` may read a source through, nested functions included, up
/// to [`PREFIX`] nodes (see the module documentation).
struct Prefix<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// The bindings it names, and the binding each one aliases
    /// ([`Calls::canonical`](solid_semantic::Calls::canonical)).
    named: FxHashSet<SymbolId>,
    /// It may run code of the module's: a call of it, or a member read that may be a getter.
    runs: bool,
    /// It may run code the module does not see: a call of a global's or an import's (or of a
    /// callee that is no name), or a member read of one (a getter).
    foreign: bool,
    nodes: usize,
}

impl Prefix<'_, '_, '_> {
    /// The binding `expression` names, through member chains (`a.b.c` → `a`).
    fn root(&self, mut expression: &Expression<'_>) -> Option<SymbolId> {
        loop {
            expression = expression.without_parentheses();
            match expression {
                Expression::Identifier(identifier) => {
                    return self
                        .cx
                        .facts
                        .scoping
                        .get_reference(identifier.reference_id.get()?)
                        .symbol_id();
                }
                _ => expression = expression.as_member_expression()?.object(),
            }
        }
    }

    /// The binding `expression` is rooted at, when the module declares it (not an import; an
    /// unresolved root is a global).
    fn declared(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        self.root(expression).filter(|&symbol| {
            !self
                .cx
                .facts
                .scoping
                .symbol_flags(symbol)
                .contains(SymbolFlags::Import)
        })
    }

    /// A call, `new` or tagged template of `callee`: code of the module's unless its root is
    /// unresolved (a global), an import, or a signal's accessor called by name.
    fn called(&mut self, callee: &Expression<'_>) {
        if self.runs {
            return;
        }
        let Some(symbol) = self.declared(callee) else {
            // A global's or an import's, or not a name (`(a || b)()`, `f()()`): code this
            // module does not see may run, and read what the module handed out.
            self.foreign = true;
            return;
        };
        let accessor = matches!(callee.without_parentheses(), Expression::Identifier(_))
            && self.cx.calls().tracked(symbol) == Some(Tracked::Accessor);
        if !accessor {
            self.runs = true;
        }
    }
}

impl<'a> Visit<'a> for Prefix<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        self.nodes += 1;
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
        {
            self.named.insert(symbol);
            self.named.insert(self.cx.calls().canonical(symbol));
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        // The innermost member of a chain: its object is the root's own value.
        if !self.runs
            && let Expression::Identifier(_) = member.object().without_parentheses()
        {
            match self.declared(member.object()) {
                Some(symbol) => {
                    if self.cx.calls().tracked(symbol).is_none() {
                        self.runs = true;
                    }
                }
                // A global's or an import's member: its getter is code this module does not
                // see.
                None => self.foreign = true,
            }
        }
        walk::walk_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.called(&call.callee);
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.called(&new.callee);
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.called(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }
}
