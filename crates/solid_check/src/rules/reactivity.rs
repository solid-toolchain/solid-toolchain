//! `solid/reactivity`, a narrow and precise subset of eslint-plugin-solid's `reactivity`: a
//! value read once in a component's body, then shown in JSX where the compiler would have
//! tracked the read itself, or read by code that runs later (a stale capture).
//!
//! Every decision comes from the facts layer (`solid_semantic::snapshots`, [`CheckCx::snapshots`]):
//!
//! - **What is read once**: a `const` at the top level of a component's body that holds a
//!   [`Snapshot`]: a value read once from a source that can change, proven by the evaluation
//!   fact (`Reruns::Yes`: a signal's or a memo's call, a store's member, each shown to change by
//!   `Calls::changes`), by a memo whose own function re-runs (`Snapshots::reruns`), or by the
//!   props premise (a component's props, and what `merge`/`omit`/`splitProps` derive from them,
//!   may change: whoever renders it may pass a getter); with the type layer (ARCHITECTURE.md
//!   D12), a call the fact names a candidate is a source when every candidate's callee is
//!   proven one of Solid's accessor types (`Ask::Accessor`; without a type layer it is silent).
//!   Operators, templates, constants and globals may surround the reads; a read on a branch that
//!   may not run is not decided. Snapshots spelled as such on purpose are not reported
//!   (`initial*`, `default*`, `static[A-Z]*`, `props.children`), nor is a signal nothing writes.
//! - **Where it is stale**: a use as a whole value or a shorthand property (not read through:
//!   `node.kind`, `ctx.format()` may read a store or a props object, whose members stay
//!   reactive however reached), not marked `/*@static*/`,
//!   - in a tracked position of the component's JSX (an attribute that is not an event handler
//!     or a `ref`, a child; not inside a function written there): the compiler inserts the
//!     identifier once and never again;
//!   - in the own code of a function Solid runs as a computation (`Snapshots::tracking`: a
//!     memo's or an effect's compute function, a derived signal's or store's function, a native
//!     element's function child): it re-runs only on what it tracks, and reading the source
//!     there would have tracked it;
//!   - in a function that runs after the component's body returned (`Snapshots::after`, its
//!     anchor the component or a function inside it): a native element's event handler (and a
//!     helper it calls), a timer's or an observer's callback, `onCleanup`, an effect whose
//!     compute re-runs, code inside a computation that re-runs, and what those hold. It reads the
//!     value the body read, not the current one.
//!
//! Each use is reported with the fix that reads the source there (`{name}` becomes
//! `{props.name}`, `select(id)` becomes `select(props.id)`, `{ id }` becomes `{ id: props.id }`,
//! a computed value is inlined in parentheses) when every name the read refers to means the
//! same binding at the use.
//!
//! Destructuring the props object or a prop's value (`const { a } = props.inbox`) is
//! `solid/no-destructure`'s: it is about props, which that rule owns, parameter and body alike,
//! and it reports the pattern once rather than each use.
//!
//! Not reported: `let` (reassigned later), a destructured property with a default, a nested
//! pattern or a rest (what the local holds is not one read), and every use whose timing the
//! facts do not decide: a callback passed to a component or another function (the callee decides
//! when it runs), `queueMicrotask` (it runs in the same task, before Solid's scheduled flush
//! commits a later write, unless that task calls `flush()` itself),
//! `promise.then`, a stored or returned function, code that runs once (an IIFE, `untrack` or
//! `onSettled` in the body, a native `ref`, an effect whose compute does not re-run).
//! eslint-plugin-solid reports most of those as untracked reads.

use oxc_semantic::SymbolId;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::calls::Scheduled;
use solid_semantic::snapshots::{Member, Snapshot, Source};

use super::member_access;
use super::tracked::{TrackedUses, Use};
use crate::model::{Import, is_solid_module};
use crate::types::{Ask, Question};
use crate::{Check, CheckCx, ComponentFn, Needs, Visits};

pub struct Reactivity;

impl Check for Reactivity {
    fn rule(&self) -> &'static str {
        "solid/reactivity"
    }

    fn description(&self) -> &'static str {
        "a prop, store or signal read once in a component's body, then shown in JSX or read by code that runs later: it never sees a change"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        if !component.has_block() {
            return;
        }
        let found = scan(cx, component);
        for (span, message, suggestion, questions) in found {
            if questions.is_empty() {
                cx.report(span, message, suggestion.into_iter().collect());
            } else {
                // Read once only if every callee asked about is an accessor.
                let diagnostic = cx.diagnostic(span, message, suggestion.into_iter().collect());
                for asked in &questions {
                    if let Some(import) = &asked.import {
                        cx.imported_token(asked.span, import);
                    }
                }
                let questions = questions
                    .into_iter()
                    .map(|asked| Question::new(Ask::Accessor, asked.span))
                    .collect();
                cx.ask(questions, Some(diagnostic), None, None);
            }
        }
    }
}

type Found = Vec<(Span, String, Option<Suggestion>, Vec<Asked>)>;

/// A callee the type layer is asked to prove an accessor: its token, and the import it reads
/// (the callee itself, or a namespace's member) when it is one, for the project host to decide
/// from the module summaries first (D8).
#[derive(Clone)]
struct Asked {
    span: Span,
    import: Option<Import>,
}

/// Where a use of a snapshot reads it.
#[derive(Clone, Copy)]
enum Stale {
    /// A tracked position of the component's JSX.
    Jsx,
    /// The own code of a computation or a function child: a tracked position.
    Tracked(Scheduled),
    /// Code that runs after the component's body returned, in this role.
    Later(Scheduled),
}

/// The uses of the component's snapshots where they are stale.
fn scan(cx: &CheckCx<'_, '_>, component: ComponentFn<'_, '_>) -> Found {
    let captures = cx.captures(component);
    if !captures.iter().any(|(_, snapshot)| !snapshot.intended) {
        return Vec::new();
    }
    // Every use, in one walk; whether each is stale is decided after it.
    let mut uses: Vec<(SymbolId, Span, bool, ScopeId, bool)> = Vec::new();
    let mut walk = TrackedUses::new(
        cx,
        |symbol| {
            captures
                .snapshot(symbol)
                .is_some_and(|snapshot| !snapshot.intended)
        },
        |symbol, at, scope, top| match at {
            Use::Whole(span) => uses.push((symbol, span, false, scope, top)),
            Use::Shorthand(span) => uses.push((symbol, span, true, scope, top)),
            // Read through: the value may be a store or a props object, whose members stay
            // reactive however reached.
            Use::Through(_) => {}
        },
    )
    .everywhere();
    component.visit(&mut walk);
    if uses.is_empty() {
        return Vec::new();
    }
    // When code inside the component runs, and which computed sources change: needed for a use
    // inside a function, or a snapshot of a computed source.
    let needs_timing = uses.iter().any(|&(.., top)| !top)
        || captures
            .iter()
            .any(|(_, snapshot)| snapshot.pending.is_some());
    let timing = if needs_timing {
        cx.timing(component)
    } else {
        None
    };
    let settled = timing.as_ref().map(|_| cx.settled());
    let calls = timing.as_ref().map(|_| cx.calls());
    let holds = |snapshot: &Snapshot| match snapshot.pending {
        None => true,
        Some(computed) => match (&timing, settled) {
            (Some(timing), Some(settled)) => timing.changes(settled, computed),
            _ => false,
        },
    };
    let stale = |at: Span| -> Option<Stale> {
        let (timing, settled, calls) = (timing.as_ref()?, settled?, calls?);
        let id = calls.enclosing(at.start);
        if !timing.contains(id) || calls.function(component.node_id()) == Some(id) {
            return None;
        }
        if let Some(role) = settled.tracking(id) {
            return Some(Stale::Tracked(role));
        }
        let after = timing.after(id)?;
        timing
            .contains(after.anchor)
            .then_some(Stale::Later(after.role))
    };
    let mut found = Vec::new();
    for (symbol, span, shorthand, scope, top) in uses {
        let snapshot = captures.snapshot(symbol).expect("wanted");
        if !holds(snapshot) {
            continue;
        }
        let kind = if top { Some(Stale::Jsx) } else { stale(span) };
        if let Some(kind) = kind {
            found.push(report(cx, symbol, snapshot, scope, span, shorthand, kind));
        }
    }
    found
}

/// The read a snapshot holds, as written (`props.name`, `count()`, `pair()[0]`).
fn read(cx: &CheckCx<'_, '_>, snapshot: &Snapshot) -> String {
    let text = cx.module.program.source_text
        [snapshot.read.start as usize..snapshot.read.end as usize]
        .to_owned();
    match &snapshot.member {
        None => text,
        Some(Member::Key(key)) => format!("{text}{}", member_access(key)),
        Some(Member::Index(index)) => format!("{text}[{index}]"),
    }
}

/// The type questions a snapshot's candidates ask.
fn asked(cx: &CheckCx<'_, '_>, snapshot: &Snapshot) -> Vec<Asked> {
    snapshot
        .candidates
        .iter()
        .map(|candidate| {
            let import =
                cx.imports()
                    .get(candidate.symbol)
                    .and_then(|import| match &candidate.property {
                        None => Some(import.clone()),
                        Some(property)
                            if import.is_namespace() && !is_solid_module(&import.source) =>
                        {
                            Some(Import {
                                source: import.source.clone(),
                                imported: property.clone(),
                                kind: import.kind,
                            })
                        }
                        Some(_) => None,
                    });
            Asked {
                span: candidate.span,
                import,
            }
        })
        .collect()
}

fn report(
    cx: &CheckCx<'_, '_>,
    symbol: SymbolId,
    snapshot: &Snapshot,
    scope: ScopeId,
    span: Span,
    shorthand: bool,
    kind: Stale,
) -> (Span, String, Option<Suggestion>, Vec<Asked>) {
    let scoping = &cx.facts.scoping;
    let name = scoping.symbol_name(symbol);
    let source_text = cx.module.program.source_text;
    let same_root = snapshot.roots.iter().all(|(root, binding)| {
        let root = &source_text[root.start as usize..root.end as usize];
        scoping.find_binding(scope, Ident::from(root)) == *binding
    });
    let read = read(cx, snapshot);
    let inlined = if snapshot.derived {
        format!("({read})")
    } else {
        read.clone()
    };
    let replacement = if shorthand {
        format!("{name}: {inlined}")
    } else {
        inlined
    };
    let what = match snapshot.source {
        Source::Props => "the prop's value",
        Source::Store => "the store's value",
        Source::Signal => "the signal's value",
        Source::Memo => "the memo's value",
        Source::Accessor => "the accessor's value",
    };
    let holds = if snapshot.derived {
        format!("computed from {what}")
    } else {
        what.to_owned()
    };
    let message = match kind {
        Stale::Jsx => format!(
            "`{name}` holds `{read}`, {holds} when the component ran: this JSX shows it once and never updates. Read `{read}` here, where the compiler tracks it (or name it `initial{}` if a snapshot is meant)",
            capitalized(name)
        ),
        Stale::Tracked(role) => {
            let what = match role {
                Scheduled::Inserted => "this function child",
                _ => "this computation",
            };
            format!(
                "`{name}` holds `{read}`, {holds} when the component ran: {what} re-runs only on what it tracks, and this value is not tracked. Read `{read}` here (or name it `initial{}` if a snapshot is meant)",
                capitalized(name)
            )
        }
        Stale::Later(role) => {
            let runs = match role {
                Scheduled::Handler => "this event handler runs later",
                Scheduled::Timer => "this timer callback runs later",
                Scheduled::Observer => "this observer callback runs later",
                Scheduled::Cleanup => "this cleanup runs later",
                Scheduled::Inserted => "this function child runs again later",
                Scheduled::Effect | Scheduled::RenderEffect => "this effect runs again later",
                _ => "this computation runs again later",
            };
            format!(
                "`{name}` holds `{read}`, {holds} when the component ran: {runs} and reads that value, not the current one. Read `{read}` here (or name it `initial{}` if a snapshot is meant)",
                capitalized(name)
            )
        }
    };
    let suggestion = same_root.then(|| {
        Suggestion::new(
            format!("Read `{read}` here"),
            vec![Edit::new(span, replacement)],
        )
    });
    (span, message, suggestion, asked(cx, snapshot))
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
