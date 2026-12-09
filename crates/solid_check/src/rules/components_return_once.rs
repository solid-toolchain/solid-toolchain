//! `solid/components-return-once`: an early return, or a conditional return, in a component
//! (eslint-plugin-solid's `components-return-once`).
//!
//! A component runs once: which branch it returned is never decided again. A condition inside
//! the JSX is (the compiler memoizes it: a `<Show>`, or a conditional in a fragment). So a
//! return is reported when a condition deciding it changes once the component ran
//! ([`Evidence`]): an early `return` under an `if` whose test is such a condition (or a
//! `switch` whose discriminant is one, against a `case`; a loop whose test or iterated value is
//! one, but a `do … while`'s first pass and a loop over an array literal run whatever they
//! hold); a final `return cond ? a : b`, `return cond && a` or `return a || b` whose first test
//! (the logical's left) is one (TypeScript's wrappers aside: `return (c ? a : b) as T`). A
//! condition changes when it reads, whenever it is evaluated, a source that changes (the evaluation fact's certain slot, `Slots::certain`: an accessor's call, a store's
//! member, whose writer the module shows, a memo's whose value `Timing::changes` shows changes,
//! not one that re-runs to the same value, #149; through a proven `untrack(fn)` too, read once
//! there), or, under the props premise (Solid's contract: a parent may pass any prop as a
//! getter), a member of the component's props at a key not constant at every render site
//! (`CheckCx::props_member_constant`), a snapshot of such a read (a `const` holding it,
//! `Captures::snapshot`, or a `const` the component initializes from such a condition read
//! once, `const ok = u !== undefined` over `const u = props.user`: [`Evidence::aliases`],
//! #149), or a local an object pattern of a prop binds; through operators,
//! members, calls and literals evaluated whenever the condition is (of a sequence, its last
//! expression: `(s(), x)` is `x`, [`Order`], #240). Not reported (audit 3, item
//! 8, "Unknown stays silent"): a condition nothing shows can change (`matchMedia(…).matches`,
//! `localStorage`, a module `let`, an imported context or flag, a global: it may hold the same
//! value forever, and the branch taken is then the only one); a truthiness settled whatever
//! the unknown parts hold ([`settled_at`]: `x && false`, `x || FORCE`, `[s()]`, `typeof x`;
//! through a `const` of the component's too, `const ok = props.v || FORCE`, #149), or whatever
//! values its signals take (`Calls::range`: `a() && b()`, `a` only ever written `1` or `2`, is
//! always truthy, #207: [`Evidence::flips_never`]); a
//! branch the constants never take, nor one an `if`'s test never takes because a plain signal
//! proven never to change holds a literal there (`Calls::held`: `if (a()) return b() ? x : y;`,
//! `a` only ever `false`) or every value its sources can take shares one truthiness
//! (`Calls::range`; [`Evidence::taken`], #237: a test not proven so walks both); a return a finalizer that always completes abruptly
//! overrides; a function only ever called directly with primitives, or (per-prop constancy,
//! #159) used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For
//! each={ROWS}>{Row}</For>`: its parameter holds those items, no getters); and code after the first statement at the top of the body that
//! always completes abruptly (a `return`, a `throw`, an `if`/`else` that always does, an `if`
//! whose test is proven to take a branch that does, [`Evidence::branch`], #326: the final
//! return when it is one), or after one in a block or a `case`.
//!
//! A return in a branch an `if`'s test is proven to take ([`Evidence::branch`]), reached through
//! such branches alone (no loop, `switch`, `try` or label between), runs whenever the component reaches
//! the `if`, as the final return does: a choice it returns whose first test changes
//! ([`Evidence::decides`]) is reported as an early return (#327, [`Returns::chosen`]), whether or
//! not the `if`'s own test reads a source that changes. A test that reads a source that changes
//! but decides the same way on every run (narrowed, `Slots::never`, or its truthiness never
//! flips, [`Evidence::flips_never`]) runs its branch as plain code: a return there is reported
//! only where its own reach or choice changes (#332).
//!
//! A plain signal proven never to change (`Calls::held`) decides the branches it selects: when
//! nothing else is found, a prop in the test's deciding position on a branch only it opens is
//! evidence (`a() || props.f()`, `a` holding `false`, #198: [`Evidence::opened_change`]) in a
//! component the module does not render alone (`CheckCx::renders_alone`); a signal's read
//! there is not.
//!
//! A derived accessor's call (fact C7, `Slots::derived`: `const on = () => open()`) in an `if`'s
//! test is evidence only through fact F2 (`CheckCx::flips_choice`, `solid_semantic::writes`):
//! the plain signal it reads is created by the component (exported, rendered only by its
//! importer) with a primitive literal, and a write of the other truthiness provably commits
//! after the run read it (a lone pointer listener of the returned calm template, or a timer
//! the run registers), with nothing in the module able to stop the write; the run takes one
//! early `return` and, with the signal at its other literal, would take another. Each of the
//! two is reported when it is an early return and the two render different output
//! ([`outputs_differ`]: single native elements of different tags, or of one tag whose static
//! markup differs, F2-c; or one and a primitive F2 proves renders none, `return null;`; the
//! other's markup static). A final `return` of a `?:`, `&&`, `||` or `??` (TypeScript's
//! wrappers aside) whose first test calls such an accessor or
//! the signal is reported where F2 proves a run would then return the other branch from it
//! (`Choice::other_value`, F2-a; [`Scan::final_flipped`]): the compiler leaves a `return`'s
//! conditional plain JavaScript in every build, only `<>{…}</>` is memoized, and the two
//! values render different output the same way; no fix where only a timer's write is proven
//! (it commits as the first render settles). F2's premises are the owner's: the importer
//! renders the component and keeps it mounted; a user's pointer reaches the listener; the
//! unseen parent's props complete.
//!
//! The lifetime premise: every report assumes the component may still be mounted when the
//! source changes (Solid's contract: a component lives while its sources change). One its
//! parent unmounts first (a `<Show>` closed before the write) is reported too: whether a caller
//! the module does not see renders it conditionally is not decidable from the module
//! (`docs/rules/listing/components-return-once.md`, `signal_writes` `*-disposed-child`).
//!
//! The fixes move the condition into JSX: always a fragment around it (`<>{cond ? a : b}</>`,
//! same rendering, now reactive), and `<Show>` (for `a && b` only where `a` renders nothing
//! whenever it is falsy, [`Scan::blank_when_falsy`]: `{0 && x}` renders `0`, `<Show when={0}>`
//! nothing) or `<Switch>`/`<Match>` when those names can
//! render the runtime's built-ins there (`CheckCx::built_ins_for_fix`: the fix imports one the
//! file does not, so TypeScript resolves it too) and every branch they make a child is never a
//! function ([`never_function`]: a function child is a render callback, called with the
//! condition's accessor, where the returned function is called with no argument) and no
//! branch reads what the condition narrows ([`narrowed_in`]: TypeScript types a child outside
//! the condition, so `<Show when={x}>{x.y}</Show>` would lose the narrowing the conditional
//! has; the fragment keeps it; a later `<Match when>` is typed alone too; a `const` alias of
//! the condition narrows as the condition does, TS 4.4; so does a `this is` method guard on its
//! object). An early return is
//! fixed the same way when it is a guard: the only one, `if (cond) return a;` (no `else`,
//! nothing else in it) written directly before a final `return b;` that is not conditional
//! itself, so nothing runs between them: the pair becomes `return <Show when={cond}
//! fallback={b}>a</Show>;` or `return <>{cond ? a : b}</>;`. Any other early return has no fix
//! (what runs between it and the final return would run conditionally in the original).
//!
//! No fix where the condition reads a binding holding a snapshot as a whole
//! ([`Evidence::stale`]: `const ok = !props.user`, `({ on }) => …`): in JSX it reads the same
//! snapshot, so the fix would change nothing at run time and only silence the report (#149).
//! The report stands: the source it was read from is what to move into JSX.
//!
//! No fix where code that may run before the first render settles may write what the test
//! reads ([`Scan::settle_writes`], #318, #343, #345: a timer, a microtask, an effect, a memo,
//! a ref, a component's setup, the run itself, the module body, a component's props, an
//! exported setter or writer, a listener the module may dispatch to or the browser may fire
//! on its own): the write
//! commits at the first flush, after the run read the value, so the fix would change what
//! that render settles to (the fix check compares that state). A test of plain signals asks
//! only their setters; any other, every setter of the module. The report stands.
//!
//! No fix where a branch runs code of its own while it is built ([`builds_alone`], #384): the
//! fixes build each branch in a computation, so a branch that calls a function
//! (`props.when._h(props)`, `render()`, a listener made by a call) would re-run when that code
//! reads a source that changes, though the condition did not. A branch is JSX the renderer
//! builds on its own, or reads values (a prop, a store member, a signal's accessor) whose change
//! it renders. The report stands.
//!
//! No fix where the module visibly replaces or observes a built-in (fact F4,
//! `CheckCx::builtins_intact`, #350): the branch the component returned is built when it runs,
//! the fix's `<Show>` or fragment builds it in a computation, so the first render runs more of
//! the runtime (a patched `Array.prototype.push` counts other calls) with no prop changing
//! (`solid_fuzz/tests/fixes.rs`, `a_patched_built_in_withholds_the_fixes_that_move_creation`).
//! The fix-offer gate withholds them (`FixOutput`, #232 part A). The report stands.
//!
//! # Code that never runs (ruling M, #260)
//!
//! Reported unless the facts prove the return never runs ([`CheckCx::dead`]: a path the build
//! folds away, Solid's control flow with a literal condition, a loop never entered, code after
//! `return`, `break label;` or a certain throw (caught or not), a component never rendered or a
//! function never called, a slot a local component never reads, an empty array's callback),
//! and then neither reported nor fixed. Not "proven to run": the claim is about the branch
//! decided when the component runs, true wherever it does, whoever renders it. Silent only
//! where neither build runs the return: one the server alone runs is still decided once there,
//! where a condition in JSX would be decided again when async data it read settles (Solid
//! 2.0.4's server build runs a computation again then); one the client alone runs is the case
//! the report describes. Asked only for a finding: the fact is computed once per module on the
//! first ask, then binary searches; it reads the imports' constants, so a project rechecks the
//! file when they change. `solid_check/tests/support/cro_dead_forms.rs` lists each dead form
//! beside a twin a token apart, and the forms still reported where no fact proves them dead;
//! `solid_equiv/tests/components_return_once.rs` runs them under Solid 2.0.4.

use std::cell::OnceCell;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_ast::match_member_expression;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::calls::{Changes, SolidPrimitive, Tracked};
use solid_semantic::host::Build;
use solid_semantic::snapshots::Captures;
use solid_semantic::writes::{
    Choice, QUIET_TAGS, RENDERS, Returned, Via, branches_differ, static_markup,
};

use super::narrowing::{Props, narrowed_in, union_free_props};
use crate::built_ins::BuiltIns;
use crate::types::Question;
use crate::{Check, CheckCx, ComponentFn, Needs, Visits};

pub struct ComponentsReturnOnce;

const EARLY: &str = "Solid components run once, so an early return breaks reactivity: the branch is never decided again. Move the condition inside JSX, such as a fragment or <Show />";
const CONDITIONAL: &str = "Solid components run once, so a conditional return breaks reactivity: the branch is never decided again. Move the condition inside JSX, such as a fragment or <Show />";

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&ComponentsReturnOnce, crate::Presets::all(1));

impl Check for ComponentsReturnOnce {
    fn rule(&self) -> &'static str {
        "solid/components-return-once"
    }

    fn description(&self) -> &'static str {
        "an early or conditional return in a component, which runs once"
    }

    /// The coverage: whether TypeScript checks the file decides whether a props type may be a
    /// union a `<Show>` fix would lose the narrowing of (`narrowing::union_free_props`), asked only for a fix.
    /// The type layer: a `<Show>` fix a type grant offers ([`crate::CheckCx::never_blank_renders`]).
    fn needs(&self) -> Needs {
        Needs::COVERAGE | Needs::TYPES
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
        let mut found = Vec::new();
        Scan {
            cx: &*cx,
            found: &mut found,
            body: component.statements(),
            props: Props::default(),
            props_read: false,
        }
        .component(component, component.statements(), component.scope());
        // PR2 X1: an exported component this module renders alone but for its export
        // (`PropConstancy::foreign`). The scan again, its props read as the sites here and the
        // importers' would keep them (`CheckCx::assuming_foreign`): a return it no longer finds
        // is reported unless the project host proves every importer's site it rested on.
        let mut assumed: Option<(Vec<Span>, Vec<Question>)> = None;
        if !found.is_empty()
            && cx
                .calls()
                .function(component.node_id())
                .is_some_and(|id| cx.prop_constancy().foreign(id))
        {
            let (still, questions) = cx.assuming_foreign(|| {
                let mut again = Vec::new();
                let mut scan = Scan {
                    cx: &*cx,
                    found: &mut again,
                    body: component.statements(),
                    props: Props::default(),
                    props_read: false,
                };
                scan.component(component, component.statements(), component.scope());
                again.iter().map(|(span, ..)| *span).collect::<Vec<Span>>()
            });
            if !questions.is_empty() {
                assumed = Some((still, questions));
            }
        }
        for (span, message, suggestions, granted) in found {
            // Ruling M (the module documentation, "Code that never runs"): silent, and so
            // unfixed, only where neither build runs the return.
            if cx.dead(span, Build::Client) && cx.dead(span, Build::Server) {
                continue;
            }
            if let Some((still, questions)) = &assumed
                && !still.contains(&span)
            {
                match granted {
                    Some((fix, grant)) => cx.report_granting_unless(
                        span,
                        message,
                        suggestions,
                        fix,
                        grant,
                        questions.clone(),
                    ),
                    None => {
                        let diagnostic = cx.diagnostic(span, message, suggestions);
                        cx.ask(
                            questions.clone(),
                            None,
                            Some(diagnostic.clone()),
                            Some(diagnostic),
                        );
                    }
                }
                continue;
            }
            match granted {
                Some((fix, grant)) => cx.report_granting(span, message, suggestions, fix, grant),
                None => cx.report(span, message, suggestions),
            }
        }
    }
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    /// Each report: its span, message and suggestions, and a suggestion offered only where a
    /// type grant's questions all answer yes ([`CheckCx::never_blank_renders`]).
    #[allow(clippy::type_complexity)]
    found: &'s mut Vec<(
        Span,
        &'static str,
        Vec<Suggestion>,
        Option<(Suggestion, crate::cx::Grant)>,
    )>,
    /// The component's body: where [`narrowed_in`] looks for the `const`s a test reads.
    body: &'s [Statement<'a>],
    /// The component's props objects (the parameter, an alias, `merge`/`omit` of it), sorted:
    /// [`narrowed_in`]'s exception, when their type is proven not a union. Read once there is a
    /// return to fix ([`Scan::props`]).
    props: Props,
    props_read: bool,
}

impl<'a> Scan<'_, '_, 'a> {
    fn component(
        &mut self,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        scope: Option<ScopeId>,
    ) {
        // The final return: the first statement at the top of the body that always completes
        // abruptly (a `return`, a `throw`, an `if`/`else` both of whose branches do), when it is
        // a return. What follows it never runs (function declarations hoist, and their returns
        // are their own).
        // An `if` whose test is proven to take a branch that always does is one (#326): the
        // code after it never runs.
        let cx = self.cx;
        let evidence = Evidence::new(cx, component);
        let taken = |test: &Expression<'_>| evidence.branch(test);
        let at = statements
            .iter()
            .position(|statement| leaves(statement, &taken));
        let last = at.and_then(|at| match &statements[at] {
            Statement::ReturnStatement(statement) => Some(&**statement),
            _ => None,
        });
        let live = at.map_or(statements, |at| &statements[..=at]);
        // The guard's final return: the first return at the top of the body after which nothing
        // runs whatever the tests hold. Behind an `if` proven to take a branch that always leaves
        // (#326) it never runs, and the guard's fix keeps it as a fallback that never shows:
        // the same output, the choice moved into JSX.
        let guarded = last.or_else(|| {
            let plain = statements
                .iter()
                .position(|statement| leaves(statement, &|_| None))?;
            match &statements[plain] {
                Statement::ReturnStatement(statement) => Some(&**statement),
                _ => None,
            }
        });
        let mut returns = Returns {
            found: Vec::new(),
            conditions: Vec::new(),
            derived: Vec::new(),
            flip_candidates: FxHashSet::default(),
            getters: Vec::new(),
            asked: FxHashSet::default(),
            reached: true,
            steady: 0,
            evidence: &evidence,
        };
        for statement in live {
            returns.visit_statement(statement);
        }
        let flipped = self.flipped(
            component,
            statements,
            &returns.flip_candidates,
            &returns.getters,
        );
        let early = returns
            .found
            .iter()
            .filter(|(span, _)| last.is_none_or(|last| last.span != *span))
            .count();
        for (span, changes) in returns.found {
            // Reported only where a condition deciding it is proven to change, or where fact
            // F2 proves the run would now take another `return` ([`Scan::flipped`]).
            if !changes && !flipped.contains(&span) {
                continue;
            }
            if last.is_none_or(|last| last.span != span) {
                let suggestions = if early == 1 {
                    self.props(component);
                    self.guard(statements, guarded, span, scope, &evidence)
                } else {
                    Vec::new()
                };
                self.found.push((span, EARLY, suggestions, None));
            }
        }
        let Some((last, argument)) =
            last.and_then(|last| Some((last, super::unwrap_ts(last.argument.as_ref()?))))
        else {
            return;
        };
        let mut granted = None;
        let suggestions = match argument {
            // The first test is evaluated whenever the return is; a later one only when the
            // tests before it are falsy, which nothing proves of a test that does not change.
            Expression::ConditionalExpression(conditional) => {
                let Some(fixable) =
                    self.final_evidence(&evidence, component, statements, last, &conditional.test)
                else {
                    return;
                };
                let mut tests = vec![&conditional.test];
                let mut next = &conditional.alternate;
                while let Expression::ConditionalExpression(inner) = next {
                    tests.push(&inner.test);
                    next = &inner.alternate;
                }
                if !fixable
                    || evidence.stale(&tests)
                    || self.settle_writes(&tests)
                    || !conditional_branches(conditional)
                        .all(|branch| builds_alone(self.cx, &evidence.props_objects(), branch))
                {
                    Vec::new()
                } else {
                    self.props(component);
                    self.conditional(conditional, scope)
                }
            }
            Expression::LogicalExpression(logical) => {
                let Some(fixable) =
                    self.final_evidence(&evidence, component, statements, last, &logical.left)
                else {
                    return;
                };
                if !fixable
                    || evidence.stale(&[&logical.left])
                    || self.settle_writes(&[&logical.left])
                    || !builds_alone(self.cx, &evidence.props_objects(), &logical.right)
                {
                    Vec::new()
                } else {
                    self.props(component);
                    let (suggestions, grant) = self.logical(logical, scope, component);
                    granted = grant;
                    suggestions
                }
            }
            _ => return,
        };
        self.found
            .push((argument.span(), CONDITIONAL, suggestions, granted));
    }

    /// The early returns fact F2 proves a flip moves the run to or from (`CheckCx::flips_choice`,
    /// `solid_semantic::writes`): of `candidates` (each under an `if` whose test calls a
    /// derived accessor reading one of `getters`, [`Returns::derived`]), the `return` the
    /// component's first run takes and the different one a run would take once the signal's
    /// write committed, a write F2 proves runs after the run read it (a pointer listener of the
    /// returned template, a timer). Only where both `return`s render different output
    /// ([`outputs_differ`]): the stale branch shows. One F2 question per signal, asked only
    /// when there is a candidate; each reads the component's own code (F2 shares the rest of
    /// the module between its questions: `solid_semantic::writes::Module`).
    fn flipped(
        &self,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        candidates: &FxHashSet<Span>,
        getters: &[SymbolId],
    ) -> FxHashSet<Span> {
        let mut flipped = FxHashSet::default();
        if candidates.is_empty() {
            return flipped;
        }
        let cx = self.cx;
        let Some(owner) = cx.calls().function(component.node_id()) else {
            return flipped;
        };
        for &getter in getters {
            let Some(choice) = cx.flips_choice(getter, owner) else {
                continue;
            };
            // Two `return`s: one returning both values is the final conditional's
            // ([`Scan::final_flipped`]).
            if choice.taken == choice.other || !outputs_differ(cx, statements, &choice) {
                continue;
            }
            flipped.extend(
                [choice.taken, choice.other]
                    .into_iter()
                    .filter(|span| candidates.contains(span)),
            );
        }
        flipped
    }

    /// Whether the final `return`'s first `test` is evidence ([`Evidence::decides`], else
    /// [`Scan::final_flipped`]), and whether a fix may then be offered: not where only F2's
    /// timer write is proven (`Via::Timer`): it commits as the page settles after the first
    /// render, so the fix would change what the first render settles to (the fix check's
    /// contract compares that state).
    fn final_evidence(
        &self,
        evidence: &Evidence<'_, '_, 'a, '_>,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        last: &ReturnStatement<'a>,
        test: &Expression<'a>,
    ) -> Option<bool> {
        if evidence.decides(test) {
            return Some(true);
        }
        self.final_flipped(component, statements, last, test)
            .map(|via| via != Via::Timer)
    }

    /// The way the write runs, where fact F2 proves the final `return`'s choice stale
    /// (`CheckCx::flips_choice`, `solid_semantic::writes::Returned`): `test`, its
    /// conditional's first test or its
    /// logical's left, calls a plain signal's getter, or a derived accessor reading one
    /// (`Slots::derived`, fact C7), through `!`; F2 proves a write of the other truthiness
    /// commits after the run read it, and a run would then return another value from this
    /// same `return` (the other branch); the two values render different output
    /// ([`outputs_differ`]). The compiler leaves a `return`'s conditional plain JavaScript in
    /// every build, and Solid 2.0.4 runs the component once: the branch stays.
    fn final_flipped(
        &self,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        last: &ReturnStatement<'a>,
        test: &Expression<'a>,
    ) -> Option<Via> {
        let cx = self.cx;
        let owner = cx.calls().function(component.node_id())?;
        let slots = cx.slots(test);
        let derived = slots
            .derived
            .filter(|evidence| evidence.kind == Tracked::Accessor)
            .map(|evidence| evidence.symbol);
        let direct = solid_semantic::writes::decides(test, &cx.facts.scoping);
        [derived, direct].into_iter().flatten().find_map(|getter| {
            cx.flips_choice(getter, owner)
                .filter(|choice| {
                    choice.taken == last.span
                        && choice.other == last.span
                        && outputs_differ(cx, statements, choice)
                })
                .map(|choice| choice.flip.via)
        })
    }

    /// Reads the component's props objects into [`Scan::props`], once a fix is to be built:
    /// only when the props' type is proven not a union (`narrowing::union_free_props`; in a file
    /// TypeScript does not check, always).
    fn props(&mut self, component: ComponentFn<'_, 'a>) {
        if self.props_read {
            return;
        }
        self.props_read = true;
        let unchecked = self.cx.type_scope() == crate::types::TypeScope::Unchecked;
        self.props = union_free_props(self.cx, component, unchecked);
    }

    /// The fixes of a guard, the one early return: `if (test) return a;` (no `else`, the
    /// return alone in it) written directly before the final `return b;`, which is not
    /// conditional itself. The pair becomes one return whose condition is in JSX:
    /// `<Show when={test} fallback={b}>a</Show>` (when `Show` is the built-in there) or
    /// `<>{test ? a : b}</>`; nothing runs between them, so nothing else changes.
    fn guard(
        &self,
        statements: &[Statement<'a>],
        last: Option<&ReturnStatement<'a>>,
        early: Span,
        scope: Option<ScopeId>,
        evidence: &Evidence<'_, '_, 'a, '_>,
    ) -> Vec<Suggestion> {
        let Some(last) = last else {
            return Vec::new();
        };
        let Some(position) = statements
            .iter()
            .position(|statement| statement.span() == last.span)
        else {
            return Vec::new();
        };
        // The statement before it, past empty ones (`if (a) { return x; };`).
        let Some(Statement::IfStatement(guard)) = statements[..position]
            .iter()
            .rev()
            .find(|statement| !matches!(statement, Statement::EmptyStatement(_)))
        else {
            return Vec::new();
        };
        if guard.alternate.is_some()
            || evidence.stale(&[&guard.test])
            || self.settle_writes(&[&guard.test])
        {
            return Vec::new();
        }
        let early_return = match &guard.consequent {
            Statement::ReturnStatement(statement) => &**statement,
            Statement::BlockStatement(block) => match block.body.as_slice() {
                [Statement::ReturnStatement(statement)] => &**statement,
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        if early_return.span != early {
            return Vec::new();
        }
        let otherwise = last.argument.as_ref();
        if matches!(
            otherwise,
            Some(Expression::ConditionalExpression(_) | Expression::LogicalExpression(_))
        ) {
            return Vec::new();
        }
        let then = early_return.argument.as_ref();
        // #384: both branches move into a computation.
        let props = evidence.props_objects();
        if !then
            .into_iter()
            .chain(otherwise)
            .all(|branch| builds_alone(self.cx, &props, branch))
        {
            return Vec::new();
        }
        let text = |node: &Expression<'a>| self.cx.text(node);
        let operand = |node: Option<&Expression<'a>>| match node {
            None => "undefined".to_owned(),
            Some(node @ Expression::SequenceExpression(_)) => format!("({})", text(node)),
            Some(node) => text(node).to_owned(),
        };
        let test = match &guard.test {
            test @ (Expression::AssignmentExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::YieldExpression(_)) => format!("({})", text(test)),
            test => text(test).to_owned(),
        };
        let span = Span::new(guard.span.start, last.span.end);
        let nothing = |node: Option<&Expression<'a>>| node.is_none_or(is_nothing);
        let mut suggestions = Vec::new();
        let branches: Vec<&Expression<'a>> = then.into_iter().chain(otherwise).collect();
        if !narrowed_in(self.cx, &self.props, self.body, &[&guard.test], &branches)
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            let show = match (nothing(then), nothing(otherwise)) {
                (true, true) => None,
                (true, false) if !otherwise.is_some_and(never_function) => None,
                (false, _) if !then.is_some_and(never_function) => None,
                (true, false) => Some(format!(
                    "<{tag} when={{!({})}}>{}</{tag}>",
                    text(&guard.test),
                    self.child(otherwise.expect("not nothing"))
                )),
                (false, true) => Some(format!(
                    "<{tag} when={{{test}}}>{}</{tag}>",
                    self.child(then.expect("not nothing"))
                )),
                (false, false) => Some(format!(
                    "<{tag} when={{{test}}} fallback={{{}}}>{}</{tag}>",
                    operand(otherwise),
                    self.child(then.expect("not nothing"))
                )),
            };
            if let Some(show) = show {
                suggestions.push(Suggestion::new(
                    "Render the branches with <Show>",
                    built_ins.edits(Edit::new(span, format!("return {show};"))),
                ));
            }
        }
        suggestions.push(Suggestion::new(
            "Return one fragment with the condition inside",
            vec![Edit::new(
                span,
                format!(
                    "return <>{{{test} ? {} : {}}}</>;",
                    operand(then),
                    operand(otherwise)
                ),
            )],
        ));
        suggestions
    }

    /// How the fix writes Solid's `names` (`CheckCx::built_ins_for_fix`), when it can.
    fn built_ins(&self, scope: Option<ScopeId>, names: &[&str]) -> Option<BuiltIns> {
        self.cx
            .built_ins_for_fix(scope.unwrap_or(ScopeId::new(0)), names)
    }

    /// `node` as a JSX child: as written when it is an element or fragment.
    fn child(&self, node: &Expression<'a>) -> String {
        let text = self.cx.text(node);
        match node {
            Expression::JSXElement(_) | Expression::JSXFragment(_) => text.to_owned(),
            _ => format!("{{{text}}}"),
        }
    }

    fn conditional(
        &self,
        conditional: &ConditionalExpression<'a>,
        scope: Option<ScopeId>,
    ) -> Vec<Suggestion> {
        let mut conditions = vec![(&conditional.test, &conditional.consequent)];
        let mut fallback = &conditional.alternate;
        while let Expression::ConditionalExpression(next) = fallback {
            conditions.push((&next.test, &next.consequent));
            fallback = &next.alternate;
        }
        let span = conditional.span;
        let text = |node: &Expression<'a>| self.cx.text(node);
        let fallback_attribute = |fallback: &Expression<'a>| {
            if is_nothing(fallback) {
                String::new()
            } else {
                format!(" fallback={{{}}}", text(fallback))
            }
        };
        let mut suggestions = Vec::new();
        // A child that may be a function would be a render callback (called with the
        // condition's accessor), where the original returns it for the runtime to call bare.
        let child = if is_nothing(&conditional.consequent) {
            &conditional.alternate
        } else {
            &conditional.consequent
        };
        if conditions.len() >= 2 {
            let tests: Vec<&Expression<'a>> = conditions.iter().map(|(test, _)| *test).collect();
            let branches: Vec<&Expression<'a>> = conditions
                .iter()
                .map(|(_, consequent)| *consequent)
                .chain([fallback])
                .collect();
            if conditions
                .iter()
                .all(|(_, consequent)| never_function(consequent))
                && !narrowed_in(self.cx, &self.props, self.body, &tests, &branches)
                && let Some(built_ins) = self.built_ins(scope, &["Switch", "Match"])
            {
                let [switch, case] = [&built_ins.tags[0], &built_ins.tags[1]];
                let matches: Vec<String> = conditions
                    .iter()
                    .map(|(test, consequent)| {
                        format!(
                            "<{case} when={{{}}}>{}</{case}>",
                            text(test),
                            self.child(consequent)
                        )
                    })
                    .collect();
                suggestions.push(Suggestion::new(
                    "Render the branches with <Switch> and <Match>",
                    built_ins.edits(Edit::new(
                        span,
                        format!(
                            "<{switch}{}>\n{}\n</{switch}>",
                            fallback_attribute(fallback),
                            matches.join("\n")
                        ),
                    )),
                ));
            }
        } else if conditions.len() == 1
            && never_function(child)
            && !narrowed_in(
                self.cx,
                &self.props,
                self.body,
                &[&conditional.test],
                &[&conditional.consequent, &conditional.alternate],
            )
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            let replacement = if is_nothing(&conditional.consequent) {
                format!(
                    "<{tag} when={{!({})}}>{}</{tag}>",
                    text(&conditional.test),
                    self.child(&conditional.alternate)
                )
            } else {
                format!(
                    "<{tag} when={{{}}}{}>{}</{tag}>",
                    text(&conditional.test),
                    fallback_attribute(&conditional.alternate),
                    self.child(&conditional.consequent)
                )
            };
            suggestions.push(Suggestion::new(
                "Render the branches with <Show>",
                built_ins.edits(Edit::new(span, replacement)),
            ));
        }
        suggestions.push(self.fragment_of(span));
        suggestions
    }

    /// The fixes of a final `return left && right` or `left || right`: always the fragment;
    /// `<Show when={left}>right</Show>` for `&&` only where `left` renders nothing whenever it
    /// is falsy: `{0 && x}` renders `0` (and `""` a text node), where `<Show when={0}>` renders
    /// nothing. The facts prove it ([`Scan::blank_when_falsy`]), or else a type grant does
    /// ([`CheckCx::never_blank_renders`]: `props.open` typed `boolean`, the T-gates): then the
    /// `<Show>` is returned apart, with the grant's questions, offered only where every one of
    /// them answers yes.
    #[allow(clippy::type_complexity)]
    fn logical(
        &self,
        logical: &LogicalExpression<'a>,
        scope: Option<ScopeId>,
        component: ComponentFn<'_, 'a>,
    ) -> (Vec<Suggestion>, Option<(Suggestion, crate::cx::Grant)>) {
        let mut suggestions = Vec::new();
        let mut granted = None;
        if logical.operator == LogicalOperator::And && never_function(&logical.right) {
            let grant = if self.blank_when_falsy(&logical.left) {
                None
            } else {
                match self.cx.never_blank_renders(&logical.left, component) {
                    Some(grant) => Some(grant),
                    None => return (vec![self.fragment_of(logical.span)], None),
                }
            };
            if !narrowed_in(
                self.cx,
                &self.props,
                self.body,
                &[&logical.left],
                &[&logical.right],
            ) && let Some(built_ins) = self.built_ins(scope, &["Show"])
            {
                let tag = &built_ins.tags[0];
                let show = Suggestion::new(
                    "Render it with <Show>",
                    built_ins.edits(Edit::new(
                        logical.span,
                        format!(
                            "<{tag} when={{{}}}>{}</{tag}>",
                            self.cx.text(&logical.left),
                            self.child(&logical.right)
                        ),
                    )),
                );
                match grant {
                    Some(grant) => granted = Some((show, grant)),
                    None => suggestions.push(show),
                }
            }
        }
        suggestions.push(self.fragment_of(logical.span));
        (suggestions, granted)
    }

    /// Whether every falsy value `expression` can take renders nothing as a JSX child
    /// (`false`, `null`, `undefined`; never `0`, `-0`, `0n`, `NaN` or `""`): a boolean (`!`, a
    /// comparison, `in`, `instanceof`, `Boolean(x)` of the global, a boolean literal), `null`,
    /// a call with no argument of a source whose every value is a primitive literal none of
    /// which is `0` or `""` (`Calls::range`, `Range::blank`: a signal's first literal and every
    /// write's, a memo's), or of one of the component's derived accessors (a `const` arrow with
    /// no parameter and an expression body, written at the top of its body) whose body is one
    /// (followed once). TypeScript's wrappers aside. Anything else may be `0` or `""`.
    fn blank_when_falsy(&self, expression: &Expression<'a>) -> bool {
        let cx = self.cx;
        let scoping = &cx.facts.scoping;
        let mut node = expression;
        for _ in 0..2 {
            node = super::unwrap_ts(node);
            match node {
                Expression::UnaryExpression(unary)
                    if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
                {
                    return true;
                }
                Expression::BinaryExpression(binary) => {
                    return binary.operator.is_equality()
                        || binary.operator.is_compare()
                        || matches!(
                            binary.operator,
                            BinaryOperator::In | BinaryOperator::Instanceof
                        );
                }
                Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => return true,
                Expression::CallExpression(call) if !call.optional => {
                    let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
                        return false;
                    };
                    let symbol = callee
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id());
                    let Some(symbol) = symbol else {
                        return callee.name == "Boolean"
                            && matches!(call.arguments.as_slice(), [argument] if argument.as_expression().is_some());
                    };
                    if !call.arguments.is_empty() {
                        return false;
                    }
                    if let Some(range) = cx.calls().range(symbol) {
                        return range.blank;
                    }
                    let Some(body) = self.accessor_body(symbol) else {
                        return false;
                    };
                    node = body;
                }
                _ => return false,
            }
        }
        false
    }

    /// Whether code that may run before the first render settles may change what `tests` read
    /// (#318, #343): such a write commits at the first flush, after the component's run read
    /// the value, so a fix moving the tests into JSX would change what that render settles to.
    /// Where the tests read nothing but plain signals ([`Scan::plain_reads`]), only those
    /// signals' setters are asked (`CheckCx::settle_writes_of`); otherwise any setter of the
    /// module (`CheckCx::settle_writes`: a memo, a derived accessor, a prop or a context may
    /// carry another signal's write into the test).
    fn settle_writes(&self, tests: &[&Expression<'a>]) -> bool {
        match self.plain_reads(tests) {
            Some(setters) => setters
                .into_iter()
                .any(|setter| self.cx.settle_writes_of(setter)),
            None => self.cx.settle_writes(),
        }
    }

    /// The setters of the plain signals `tests` read (`Calls::plain_signal`: each value only
    /// its setter's calls change; none for a signal proven never to change, `Calls::never`),
    /// when the tests are made of nothing else: such a signal's read (`a()`, no argument),
    /// a call of the component's derived accessor whose body is made of the same
    /// ([`Scan::accessor_body`]), a boolean, number, string or `null` literal, `!`, a logical
    /// operator, `===` and `!==` (no conversion: no code of the value's runs). `None` otherwise.
    fn plain_reads(&self, tests: &[&Expression<'a>]) -> Option<Vec<SymbolId>> {
        let cx = self.cx;
        let calls = cx.calls();
        let mut setters = Vec::new();
        let mut accessors = FxHashSet::default();
        let mut work: Vec<&Expression<'a>> = tests.to_vec();
        while let Some(expression) = work.pop() {
            solid_kernel::work::tick();
            match super::unwrap_ts(expression) {
                Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::StringLiteral(_) => {}
                Expression::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::LogicalNot =>
                {
                    work.push(&unary.argument);
                }
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    work.push(&logical.right);
                }
                Expression::BinaryExpression(binary)
                    if matches!(
                        binary.operator,
                        BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                    ) =>
                {
                    work.push(&binary.left);
                    work.push(&binary.right);
                }
                Expression::CallExpression(call) if call.arguments.is_empty() => {
                    let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
                        return None;
                    };
                    let symbol = callee.reference_id.get().and_then(|reference| {
                        cx.facts.scoping.get_reference(reference).symbol_id()
                    })?;
                    if calls.plain_signal(symbol) {
                        if calls.never(symbol).is_none() {
                            setters.extend(calls.setter(symbol));
                        }
                    } else if accessors.insert(symbol) {
                        work.push(self.accessor_body(symbol)?);
                    }
                }
                _ => return None,
            }
        }
        Some(setters)
    }

    /// The body of the component's derived accessor bound to `symbol`: a `const` declarator at
    /// the top of the component's body whose initializer is an arrow with no parameter, not
    /// `async`, with an expression body.
    fn accessor_body(&self, symbol: SymbolId) -> Option<&Expression<'a>> {
        self.body.iter().find_map(|statement| {
            solid_kernel::work::tick();
            let Statement::VariableDeclaration(declaration) = statement else {
                return None;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                return None;
            }
            declaration.declarations.iter().find_map(|declarator| {
                let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                    return None;
                };
                if binding.symbol_id.get() != Some(symbol) {
                    return None;
                }
                match declarator.init.as_ref().map(super::unwrap_ts) {
                    Some(Expression::ArrowFunctionExpression(arrow))
                        if !arrow.r#async
                            && arrow.params.items.is_empty()
                            && arrow.params.rest.is_none() =>
                    {
                        arrow.get_expression()
                    }
                    _ => None,
                }
            })
        })
    }

    fn fragment_of(&self, span: Span) -> Suggestion {
        let text = &self.cx.source()[span.start as usize..span.end as usize];
        Suggestion::new(
            "Wrap the condition in a fragment",
            vec![Edit::new(span, format!("<>{{{text}}}</>"))],
        )
    }
}

/// Whether a condition of `component` is proven able to change once the component ran
/// ([`Evidence::decides`]): the rule reports only those (an unknown condition, `matchMedia(…)`,
/// `localStorage`, a module `let`, an imported context, may never change: silent).
struct Evidence<'s, 'c, 'a, 'f> {
    cx: &'s CheckCx<'c, 'a>,
    component: ComponentFn<'f, 'a>,
    /// The component's props objects and snapshots (`CheckCx::captures`), on first use.
    captures: OnceCell<Rc<Captures>>,
    /// The props premise holds: not every use of the function is a direct call with
    /// primitives (`FunctionUse::primitive_calls_only`): its parameter then holds values
    /// nothing changes (rows of a `const` list of constants, `ROWS.map(Row)` and `<For
    /// each={ROWS}>{Row}</For>`, are per-prop constancy's: `CheckCx::props_member_constant`).
    /// On first use.
    premise: OnceCell<bool>,
    /// The locals an object pattern of a prop binds, each with its key and the props object
    /// read (`None`: the parameter's own pattern, `({ on }) => …`): a prop's value read once.
    /// Sorted, on first use.
    destructured: OnceCell<Vec<(SymbolId, &'f str, Option<SymbolId>)>>,
    /// The `const`s the component's own run initializes that the captures hold no snapshot
    /// of (a plain binding with an initializer, in its body, not in a function inside it:
    /// `const ok = u !== undefined` over `const u = props.user`), each with whether its
    /// initializer, read once there, is proven able to change ([`Evidence::changes`], the
    /// `const`s declared before followed the same way; #149). On first use, in source order,
    /// each initializer walked once.
    aliases: OnceCell<FxHashMap<SymbolId, bool>>,
    /// [`Evidence::consts`], on first use.
    consts: OnceCell<Vec<(SymbolId, &'f Expression<'a>)>>,
    /// [`Evidence::truthiness`], on first use.
    truthiness: OnceCell<FxHashMap<SymbolId, bool>>,
}

impl<'s, 'c, 'a, 'f> Evidence<'s, 'c, 'a, 'f> {
    fn new(cx: &'s CheckCx<'c, 'a>, component: ComponentFn<'f, 'a>) -> Self {
        Evidence {
            cx,
            component,
            captures: OnceCell::new(),
            premise: OnceCell::new(),
            destructured: OnceCell::new(),
            aliases: OnceCell::new(),
            consts: OnceCell::new(),
            truthiness: OnceCell::new(),
        }
    }

    fn captures(&self) -> &Captures {
        self.captures
            .get_or_init(|| self.cx.captures(self.component))
    }

    fn premise(&self) -> bool {
        *self.premise.get_or_init(|| {
            let calls = self.cx.calls();
            let node = self.component.node_id();
            !calls.function_use(node).primitive_calls_only()
        })
    }

    /// Whether `test`, an `if`'s or a final conditional's test, decides differently once
    /// the component ran: its truthiness is not settled ([`settled_at`]: `x && false`,
    /// `x || FORCE`, `[s()]`, a folded `const`), [`Evidence::changes`], and some read in it
    /// can flip its truthiness ([`Evidence::flips_never`] does not hold).
    fn decides(&self, test: &Expression<'_>) -> bool {
        self.settled(test).is_none() && self.changes(test) && !self.flips_never(test)
    }

    /// Whether `expression`'s value is proven able to change: it reads, whenever it is
    /// evaluated, a source that changes. The evaluation fact's certain slot (an accessor's,
    /// a memo's or a store's read that changes, `CheckCx::slots`); or, through the operators,
    /// members, calls and literals evaluated whenever the expression is (not a logical's right
    /// or a conditional's branch the constants do not select, nothing after a `?.`, nothing
    /// inside a function), a member of one of the component's props objects not proven
    /// constant at every render site (the props premise, `CheckCx::props_member_constant`), a
    /// snapshot (`Captures::snapshot`: a `const` holding such a read once; not one a type
    /// decides, of a computed source that does not change, or of props constant at every site,
    /// `CheckCx::snapshot_constant`), or a local the props parameter's pattern binds at a key
    /// not constant at every render site. The props premise does not hold of a function only
    /// ever called directly with primitives. One walk of the expression; when it finds
    /// nothing, a branch only a signal that never changes opens may still read a prop under the
    /// props premise ([`Evidence::opened_change`], #198).
    fn changes(&self, expression: &Expression<'_>) -> bool {
        self.changes_in(expression, None)
    }

    /// [`Evidence::changes`]; `building`: [`Evidence::aliases`] while it is built (the
    /// `const`s declared before, in source order).
    fn changes_in(
        &self,
        expression: &Expression<'_>,
        building: Option<&FxHashMap<SymbolId, bool>>,
    ) -> bool {
        let cx = self.cx;
        // #240: a read in a part of a sequence whose value is discarded is no evidence.
        let order = Order::of(expression);
        if self.changing_read(expression, &order) {
            return true;
        }
        let truthy = |node: &Expression<'_>| self.settled(node);
        let mut work = vec![expression];
        while let Some(node) = work.pop() {
            solid_kernel::work::tick();
            let node = super::unwrap_ts(node.without_parentheses());
            // A tracked read of a changing source that runs whenever this part does.
            if matches!(
                node,
                Expression::CallExpression(_)
                    | Expression::StaticMemberExpression(_)
                    | Expression::ComputedMemberExpression(_)
            ) && self.changing_read(node, &order)
            {
                return true;
            }
            match node {
                Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
                Expression::UnaryExpression(unary) => work.push(&unary.argument),
                Expression::BinaryExpression(binary) => {
                    work.push(&binary.left);
                    work.push(&binary.right);
                }
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    let runs = match logical.operator {
                        LogicalOperator::And => truthy(&logical.left) == Some(true),
                        LogicalOperator::Or => truthy(&logical.left) == Some(false),
                        LogicalOperator::Coalesce => cx
                            .values()
                            .of(&cx.facts.scoping, &logical.left)
                            .candidates()
                            .is_some_and(|values| values.iter().all(|value| value.nullish())),
                    };
                    if runs {
                        work.push(&logical.right);
                    }
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.test);
                    match truthy(&conditional.test) {
                        Some(true) => work.push(&conditional.consequent),
                        Some(false) => work.push(&conditional.alternate),
                        None => {}
                    }
                }
                Expression::AssignmentExpression(assignment)
                    if assignment.operator == AssignmentOperator::Assign =>
                {
                    work.push(&assignment.right);
                }
                // Only the last expression is the sequence's value (#240): `(s(), x)` is `x`.
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.last());
                }
                Expression::TemplateLiteral(template) => work.extend(template.expressions.iter()),
                Expression::ArrayExpression(array) => {
                    for element in &array.elements {
                        match element {
                            ArrayExpressionElement::SpreadElement(spread) => {
                                work.push(&spread.argument);
                            }
                            ArrayExpressionElement::Elision(_) => {}
                            element => work.extend(element.as_expression()),
                        }
                    }
                }
                Expression::CallExpression(call) if self.untrack(call) => {
                    // `untrack(fn)` runs `fn` whenever the test runs: its value is what `fn`
                    // returns, read once there (an arrow's expression, or an accessor's call).
                    match call.arguments.first().and_then(Argument::as_expression) {
                        Some(Expression::ArrowFunctionExpression(arrow)) => {
                            work.extend(arrow.get_expression());
                        }
                        Some(Expression::Identifier(accessor))
                            if order.reads(call.span) && self.accessor_changes(accessor) =>
                        {
                            return true;
                        }
                        _ => {}
                    }
                }
                Expression::CallExpression(call) => {
                    if self.called_prop_changes(&call.callee, &order) {
                        return true;
                    }
                    work.push(&call.callee);
                    work.extend(call.arguments.iter().map(|argument| match argument {
                        Argument::SpreadElement(spread) => &spread.argument,
                        argument => argument.to_expression(),
                    }));
                }
                Expression::ChainExpression(chain) => {
                    // `props.f?.()`: the callee runs whatever, and is called when it holds a
                    // function.
                    if let ChainElement::CallExpression(call) = &chain.expression
                        && self.called_prop_changes(&call.callee, &order)
                    {
                        return true;
                    }
                    // What runs whatever the `?.`s find: the object of the first one in
                    // evaluation order (the deepest), and everything inside it.
                    let mut link = chain_link(&chain.expression);
                    let mut always = None;
                    while let Some((optional, object)) = link {
                        if optional {
                            always = Some(object);
                        }
                        link = expression_link(object);
                    }
                    work.extend(always);
                }
                node @ match_member_expression!(Expression) => {
                    let member = node.to_member_expression();
                    if self.props_member(member) && order.reads(member.span()) {
                        return true;
                    }
                    work.push(member.object());
                    if let MemberExpression::ComputedMemberExpression(computed) = member {
                        work.push(&computed.expression);
                    }
                }
                Expression::Identifier(identifier) => {
                    if let Some(symbol) = identifier
                        .reference_id
                        .get()
                        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                        && order.reads(identifier.span)
                        && (self.snapshot(symbol)
                            || self.destructured(symbol)
                            || self.alias(symbol, building))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        // `main`'s answer found nothing: a read in the test's deciding position on a branch
        // only a held signal selects (the test itself, not an alias).
        building.is_none() && self.opened_change(expression, &order)
    }

    /// Whether `accessor`, an `untrack(accessor)`'s argument, is a direct read of a signal whose
    /// write is shown (a write not shown only silences it: the test is not shown to change), or
    /// of a memo whose value changes ([`Evidence::memo_changes`]).
    fn accessor_changes(&self, accessor: &IdentifierReference<'_>) -> bool {
        let cx = self.cx;
        accessor
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| match cx.calls().tracked(symbol) {
                Some(Tracked::Accessor) => {
                    matches!(cx.calls().changes(symbol), Changes::Shown(_))
                }
                Some(Tracked::Memo) => self.memo_changes(symbol),
                _ => false,
            })
    }

    /// Whether the test `expression`'s truthiness is, through branches only a plain signal
    /// proven never to change selects (`Calls::held`, the grant of `Never`: `createSignal(false)`'s
    /// `a() || b()` is `b()` whenever it runs, #198), that of a read proven able to move it. The
    /// grant tier of research 2.2 and 2.9: asked only when [`Evidence::changes_in`] found
    /// nothing (`main`'s answer), of the test itself (not of an alias), and only in a deciding
    /// position: the test, through `!`, a logical whose left operand a held signal decides to
    /// evaluate the right (whose value the logical then is), and a conditional whose test a
    /// held signal decides (its selected branch). Anything else (an operator, a comparison, a
    /// logical the constants or nothing decide) is no evidence: `(a() || b()) === 5` never
    /// moves with `b`. The read in that position is evidence of one kind alone: a member (or a
    /// member's call) of one of the component's props objects under the props premise
    /// ([`Evidence::props_member`]), in a component the module does not render alone. A signal's read is not (nothing local proves it changes
    /// after the component read it: a write may come before the read, be cleared, reset, or
    /// write the same value). The decider's own read stays a read of a source that does not
    /// change.
    fn opened_change(&self, expression: &Expression<'_>, order: &Order) -> bool {
        let cx = self.cx;
        // Only where the props premise decides: a component the module does not render alone
        // (`CheckCx::renders_alone`), so a caller it does not see may pass a getter. Rendered
        // alone, the per-prop constancy decides, and what it cannot prove constant (a function
        // literal, a frozen object's member) is no grant.
        if cx
            .calls()
            .function(self.component.node_id())
            .is_none_or(|id| cx.renders_alone(id))
        {
            return false;
        }
        let held = |node: &Expression<'_>| {
            solid_semantic::evaluation::held(&cx.facts.scoping, || cx.calls(), node)
        };
        let mut node = expression;
        // Whether a held signal selected the branch `node` is.
        let mut opened = false;
        loop {
            solid_kernel::work::tick();
            node = super::unwrap_ts(node.without_parentheses());
            match node {
                Expression::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::LogicalNot =>
                {
                    node = &unary.argument;
                }
                Expression::LogicalExpression(logical) => {
                    let Some(held) = held(&logical.left) else {
                        return false;
                    };
                    let right = match logical.operator {
                        LogicalOperator::And => held.truthy,
                        LogicalOperator::Or => !held.truthy,
                        LogicalOperator::Coalesce => held.nullish,
                    };
                    if !right {
                        // The logical is the held read itself.
                        return false;
                    }
                    opened = true;
                    node = &logical.right;
                }
                Expression::ConditionalExpression(conditional) => {
                    let Some(held) = held(&conditional.test) else {
                        return false;
                    };
                    opened = true;
                    node = if held.truthy {
                        &conditional.consequent
                    } else {
                        &conditional.alternate
                    };
                }
                Expression::CallExpression(call) if opened => {
                    return self.called_prop_changes(&call.callee, order)
                        || matches!(
                            super::unwrap_ts(call.callee.without_parentheses()),
                            callee @ match_member_expression!(Expression)
                                if order.reads(callee.span())
                                    && self.props_member(callee.to_member_expression())
                        );
                }
                node @ match_member_expression!(Expression) if opened => {
                    return order.reads(node.span())
                        && self.props_member(node.to_member_expression());
                }
                _ => return false,
            }
        }
    }

    /// Whether a fix that moves `tests` into JSX would still read a value the component's run
    /// fixed: a binding read as a whole (not the object of a member read, nor `k in o`'s
    /// object, not a callee, not a global, which may be an accessor) that is a snapshot of a
    /// changing read or a prop's local ([`Evidence::snapshot`], [`Evidence::destructured`]:
    /// `const ok = !props.user`, `({ on }) => …`), or a member read of such a snapshot holding
    /// a primitive (`kind.length`). In JSX it reads the same value, so the fix would change
    /// nothing at run time and only silence the report (#149 B3): no fix. The report stands:
    /// the source it was read from is what to move into JSX.
    fn stale(&self, tests: &[&Expression<'_>]) -> bool {
        let cx = self.cx;
        let snapshot = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| {
                    self.snapshot(symbol) || self.destructured(symbol) || self.alias(symbol, None)
                })
        };
        let mut work: Vec<&Expression<'_>> = tests.to_vec();
        while let Some(expression) = work.pop() {
            solid_kernel::work::tick();
            match super::unwrap_ts(expression) {
                Expression::Identifier(identifier) => {
                    if snapshot(identifier) {
                        return true;
                    }
                }
                Expression::UnaryExpression(unary) => work.push(&unary.argument),
                Expression::LogicalExpression(logical) => {
                    work.push(&logical.left);
                    work.push(&logical.right);
                }
                // `k in o` reads `o`'s keys again, as a member read does.
                Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::In => {
                    work.push(&binary.left);
                }
                Expression::BinaryExpression(binary) => {
                    work.push(&binary.left);
                    work.push(&binary.right);
                }
                Expression::ConditionalExpression(conditional) => {
                    work.push(&conditional.test);
                    work.push(&conditional.consequent);
                    work.push(&conditional.alternate);
                }
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.iter());
                }
                Expression::TemplateLiteral(template) => {
                    work.extend(template.expressions.iter());
                }
                Expression::AssignmentExpression(assignment) => work.push(&assignment.right),
                // The call runs again; its arguments are read again.
                Expression::CallExpression(call) => work.extend(
                    call.arguments
                        .iter()
                        .filter_map(|argument| argument.as_expression()),
                ),
                // A member read reads its object's member again (a store's, a props getter),
                // unless the object is a snapshot the constants know as a primitive.
                expression @ match_member_expression!(Expression) => {
                    let mut object = expression;
                    while let Some(member) = object.as_member_expression() {
                        solid_kernel::work::tick();
                        if let MemberExpression::ComputedMemberExpression(computed) = member {
                            work.push(&computed.expression);
                        }
                        object = super::unwrap_ts(member.object());
                    }
                    if let Expression::Identifier(identifier) = object
                        && identifier
                            .reference_id
                            .get()
                            .and_then(|reference| {
                                cx.facts.scoping.get_reference(reference).symbol_id()
                            })
                            .is_some_and(|symbol| {
                                matches!(
                                    cx.values().binding(symbol),
                                    Some(solid_semantic::Value::OneOf(_))
                                )
                            })
                        && snapshot(identifier)
                    {
                        return true;
                    }
                }
                // Literals, functions, JSX: nothing read.
                _ => {}
            }
        }
        false
    }

    /// Whether `expression` is a proven tracked read of a source whose value changes: the
    /// evaluation fact's certain slot (`Slots::certain`: a changing read evaluated whenever the
    /// expression is; a conditional read or an unknown leaf beside it never takes its place),
    /// but a memo's call only when its value is shown to change ([`Evidence::memo_changes`]: a
    /// memo that re-runs to the same value, `createMemo(() => { s(); return "x"; })`, changes
    /// nothing, as `Captures` holds of a snapshot of it; #149). The slot holds the first such
    /// read: when it is a memo whose value does not change, [`Evidence::changes_in`] asks each
    /// part on its own.
    /// Only where the read decides the value in `order` ([`Order::reads`]: in no discarded
    /// part of a sequence, #240).
    fn changing_read(&self, expression: &Expression<'_>, order: &Order) -> bool {
        match self.cx.slots(expression).certain {
            Some(evidence) if !order.reads(evidence.span) => false,
            Some(evidence) if evidence.kind == Tracked::Memo => self.memo_changes(evidence.symbol),
            Some(_) => true,
            None => false,
        }
    }

    /// Whether `test`, an `if`'s test, never changes as a whole: every leaf it evaluates, on
    /// any branch, is invariant or a direct read of a plain signal proven never to change
    /// (`Slots::never`: [`solid_semantic::calls::Calls::never`], no use of its setter that can
    /// run may write another value, #162, or it has none; holding a primitive literal where it
    /// is converted): `a()`, `!a()`, `a() === literal`, `a() && b()` with `b` setterless. The
    /// test decides the same way on every run. An aggregate of every leaf: one leaf's proof
    /// counts only when every other leaf has one too, so a read that may change beside or
    /// behind a narrowed one keeps the evaluation fact's answer (#166; research 2.9).
    ///
    /// Of a sequence, only its last expression is the value (#240): `(setS((p) => p), s())`
    /// and `(setS(1), setS(0), s())` read a signal whose every write is ruled out (fact M1:
    /// the module's setter uses, these among them, write the value held or net to it), so the
    /// test decides the same way on every run (`solid_equiv` `signal_writes` `w240-*`: no
    /// difference). A discarded part changes the value only through a write, and every write
    /// is one of the setter uses fact M1 rules on. Through a `!` too: `!(setS(1), setS(0),
    /// s())`.
    fn narrowed_read(&self, test: &Expression<'_>) -> bool {
        let cx = self.cx;
        let mut test = test;
        loop {
            test = match super::unwrap_ts(test) {
                Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                    Some(last) => last,
                    None => return false,
                },
                Expression::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::LogicalNot
                        && matches!(
                            super::unwrap_ts(&unary.argument),
                            Expression::SequenceExpression(_) | Expression::UnaryExpression(_)
                        ) =>
                {
                    &unary.argument
                }
                _ => break,
            };
        }
        cx.slots(test)
            .never
            .is_some_and(|never| never.holds_by(|getter| cx.unchanging(getter)))
    }

    /// Whether the value of the memo `symbol` changes (`Timing::changes`: its function re-runs
    /// on a read its result is computed from).
    fn memo_changes(&self, symbol: SymbolId) -> bool {
        let cx = self.cx;
        cx.timing()
            .is_some_and(|timing| timing.changes(cx.settled(), symbol))
    }

    /// `symbol` is a `const` the component initializes whose initializer is proven able to
    /// change ([`Evidence::aliases`]).
    fn alias(&self, symbol: SymbolId, building: Option<&FxHashMap<SymbolId, bool>>) -> bool {
        let aliases = match building {
            Some(building) => building,
            None => self.aliases(),
        };
        aliases.get(&symbol).copied().unwrap_or(false)
    }

    /// The `const`s the component's own run initializes: a plain binding with an initializer,
    /// in its body or a block of it, never in a function inside it; in source order. On first
    /// use (one visit of each statement).
    fn consts(&self) -> &[(SymbolId, &'f Expression<'a>)] {
        self.consts.get_or_init(|| {
            // The body's statements and the blocks in them, never a function's: one visit of
            // each statement, in source order.
            let mut found: Vec<(SymbolId, &'f Expression<'a>)> = Vec::new();
            let mut work: Vec<&'f Statement<'a>> =
                self.component.statements().iter().rev().collect();
            while let Some(statement) = work.pop() {
                solid_kernel::work::tick();
                match statement {
                    Statement::VariableDeclaration(declaration)
                        if declaration.kind == VariableDeclarationKind::Const =>
                    {
                        for declarator in &declaration.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                                && let Some(symbol) = id.symbol_id.get()
                                && let Some(init) = &declarator.init
                            {
                                found.push((symbol, init));
                            }
                        }
                    }
                    Statement::BlockStatement(block) => work.extend(block.body.iter().rev()),
                    Statement::IfStatement(statement) => {
                        work.extend(&statement.alternate);
                        work.push(&statement.consequent);
                    }
                    Statement::LabeledStatement(statement) => work.push(&statement.body),
                    Statement::TryStatement(statement) => {
                        if let Some(finalizer) = &statement.finalizer {
                            work.extend(finalizer.body.iter().rev());
                        }
                        if let Some(handler) = &statement.handler {
                            work.extend(handler.body.body.iter().rev());
                        }
                        work.extend(statement.block.body.iter().rev());
                    }
                    Statement::SwitchStatement(statement) => {
                        for case in statement.cases.iter().rev() {
                            work.extend(case.consequent.iter().rev());
                        }
                    }
                    Statement::ForStatement(statement) => work.push(&statement.body),
                    Statement::ForInStatement(statement) => work.push(&statement.body),
                    Statement::ForOfStatement(statement) => work.push(&statement.body),
                    Statement::WhileStatement(statement) => work.push(&statement.body),
                    Statement::DoWhileStatement(statement) => work.push(&statement.body),
                    _ => {}
                }
            }
            found
        })
    }

    /// The truthiness each of the component's `const`s ([`Evidence::consts`]) has whatever its
    /// unknown parts hold ([`settled_at`] of its initializer, the `const`s declared before read
    /// the same way): `const ok = props.v || FORCE` is always truthy, as the test written in
    /// place is (#149). On first use, in source order, each initializer once.
    fn truthiness(&self) -> &FxHashMap<SymbolId, bool> {
        self.truthiness.get_or_init(|| {
            let mut settled = FxHashMap::default();
            for &(symbol, init) in self.consts() {
                if let Some(truthy) =
                    settled_at(self.cx, init, SETTLED_DEPTH, Some(&settled), false)
                {
                    settled.insert(symbol, truthy);
                }
            }
            settled
        })
    }

    /// [`settled_at`], through the component's `const`s ([`Evidence::truthiness`]).
    fn settled(&self, test: &Expression<'_>) -> Option<bool> {
        settled_at(self.cx, test, SETTLED_DEPTH, Some(self.truthiness()), false)
    }

    /// The truthiness `test`, an `if`'s that decides the same way on every run, always has:
    /// the literal a plain signal proven never to change holds, read directly or through `!`
    /// (`evaluation::held`, the grant of `Calls::never`: a write it proves never runs is no
    /// value the signal takes); or else settled by what every value of the sources it reads
    /// shares ([`settled_at`] with `Calls::range`, as [`Evidence::flips_never`] asks). `None`
    /// when neither is proven: which branch runs is then not known (research C6, #189; #237).
    fn taken(&self, test: &Expression<'_>) -> Option<bool> {
        let cx = self.cx;
        solid_semantic::evaluation::held(&cx.facts.scoping, || cx.calls(), test)
            .map(|held| held.truthy)
            .or_else(|| settled_at(cx, test, SETTLED_DEPTH, Some(self.truthiness()), true))
    }

    /// The branch an `if`'s `test` always takes, when one is proven: settled by the constants
    /// ([`Evidence::settled`]), else [`Evidence::taken`] (#237). The other branch never runs.
    fn branch(&self, test: &Expression<'_>) -> Option<bool> {
        self.settled(test).or_else(|| self.taken(test))
    }

    /// Whether `test`'s truthiness is settled by what every value of the sources it reads
    /// shares (`Calls::range`: `a() && b()`, `a` written `1` then `2`, `b` holding `2`, is
    /// always truthy), as [`settled_at`] settles it. A read that changes among values of one
    /// truthiness never decides differently. Silence only: asked of a test already proven to
    /// change ([`Evidence::changes`]), or ([`Evidence::taken`], #237) to leave unwalked the
    /// branch it never takes, never to make a read evidence (a branch it opens may hold a read
    /// that is no evidence otherwise): the branch it takes is walked as before.
    fn flips_never(&self, test: &Expression<'_>) -> bool {
        settled_at(self.cx, test, SETTLED_DEPTH, Some(self.truthiness()), true).is_some()
    }

    fn aliases(&self) -> &FxHashMap<SymbolId, bool> {
        self.aliases.get_or_init(|| {
            let found = self.consts();
            let captures = self.captures();
            let mut decided = FxHashMap::default();
            for &(symbol, init) in found {
                // A rendered choice is followed here, as before it was a snapshot
                // ([`Evidence::snapshot`]).
                if captures
                    .snapshot(symbol)
                    .is_some_and(|snapshot| !snapshot.rendered)
                {
                    continue;
                }
                let changes = self.changes_in(init, Some(&decided));
                decided.insert(symbol, changes);
            }
            decided
        })
    }

    /// `call` is Solid's `untrack`, proven (`Calls::primitive`).
    fn untrack(&self, call: &CallExpression<'_>) -> bool {
        self.cx
            .calls()
            .primitive(call.node_id())
            .is_some_and(|primitive| {
                primitive.proven && primitive.primitive == SolidPrimitive::Untrack
            })
    }

    /// `callee`, called where `order` reads it, is a member of one of the component's props
    /// objects at a key it does not hide (written in place, or a `const` of the component's own
    /// run holding exactly that member read: `const g = props.f; g()`), under the props premise,
    /// and some render site may pass there a function whose calls return different values
    /// (not [`PropConstancy::inert_method`]: an arrow or function literal of no parameter
    /// returning a constant, a primitive, nothing). Whether the member itself changes is
    /// [`Evidence::props_member`]'s; this is the call's value (PR2 P1: the props object handed
    /// to a this-free method as `this` is no longer a hand-off, so a constant function there
    /// no longer hides that its calls may change).
    ///
    /// [`PropConstancy::inert_method`]: solid_semantic::prop_constancy::PropConstancy::inert_method
    fn called_prop_changes(&self, callee: &Expression<'_>, order: &Order) -> bool {
        let cx = self.cx;
        let callee = super::unwrap_ts(callee.without_parentheses());
        if !order.reads(callee.span()) {
            return false;
        }
        let member =
            match callee {
                node @ match_member_expression!(Expression) => node.to_member_expression(),
                Expression::Identifier(identifier) => {
                    let Some(symbol) = identifier.reference_id.get().and_then(|reference| {
                        cx.facts.scoping.get_reference(reference).symbol_id()
                    }) else {
                        return false;
                    };
                    let Some((_, init)) = self.consts().iter().find(|(held, _)| {
                        solid_kernel::work::tick();
                        *held == symbol
                    }) else {
                        return false;
                    };
                    match super::unwrap_ts(init.without_parentheses()) {
                        node @ match_member_expression!(Expression) => node.to_member_expression(),
                        _ => return false,
                    }
                }
                _ => return false,
            };
        let Expression::Identifier(object) = member.object() else {
            return false;
        };
        let Some(key) = member.static_property_name() else {
            return false;
        };
        let Some(key) = key.as_str() else {
            return false;
        };
        let Some(symbol) = object
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        let captures = self.captures();
        let Ok(at) = captures
            .props()
            .binary_search_by_key(&symbol, |object| object.symbol)
        else {
            return false;
        };
        let hidden = &captures.props()[at].hidden;
        let inert = || {
            cx.calls()
                .function(self.component.node_id())
                .is_some_and(|id| cx.renders_alone(id) && cx.prop_constancy().inert_method(id, key))
        };
        hidden
            .binary_search_by(|hidden| hidden.as_str().cmp(key))
            .is_err()
            && self.premise()
            && !inert()
    }

    /// `member` reads a props object of the component at a key it does not hide, not
    /// constant at every render site.
    fn props_member(&self, member: &MemberExpression<'_>) -> bool {
        let Expression::Identifier(object) = member.object() else {
            return false;
        };
        let Some(key) = member.static_property_name() else {
            return false;
        };
        let Some(key) = key.as_str() else {
            return false;
        };
        let cx = self.cx;
        let Some(symbol) = object
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        let captures = self.captures();
        let Ok(at) = captures
            .props()
            .binary_search_by_key(&symbol, |object| object.symbol)
        else {
            return false;
        };
        let hidden = &captures.props()[at].hidden;
        hidden
            .binary_search_by(|hidden| hidden.as_str().cmp(key))
            .is_err()
            && self.premise()
            && !cx.props_member_constant(self.component, captures, symbol, key)
    }

    /// `symbol` is a snapshot of the component whose source is proven to change.
    fn snapshot(&self, symbol: SymbolId) -> bool {
        let cx = self.cx;
        let captures = self.captures();
        let Some(snapshot) = captures.snapshot(symbol) else {
            return false;
        };
        // A rendered choice (`Snapshot::rendered`) is an alias here ([`Evidence::aliases`]),
        // as before research C6 made it a snapshot.
        if snapshot.rendered {
            return false;
        }
        // A snapshot only a signal that never changes made one (`Snapshot::folded`) is no
        // evidence here: a test asks its truthiness, which nothing proves moves.
        if !snapshot.candidates.is_empty() || snapshot.folded {
            return false;
        }
        // Policy: the first computed source the snapshot waits on decides (`main`'s). A test
        // asks its truthiness: that another memo beside it changes value proves no branch
        // moves, so this reader takes no grant from the others (research 2.9: silent, never a
        // report the slots alone would add).
        if let Some(&computed) = snapshot.pending.first()
            && !cx
                .timing()
                .is_some_and(|timing| timing.changes(cx.settled(), computed))
        {
            return false;
        }
        // Made of props reads only: the props premise (and not constant at every site).
        snapshot.props.is_none()
            || (self.premise() && !cx.snapshot_constant(self.component, captures, snapshot))
    }

    /// `symbol` is bound by an object pattern of a prop, at a key not constant at every render
    /// site: the props parameter's (`({ on }) => …`), or a top-level declarator's whose
    /// initializer is one of the props objects (`const { on } = props`; a `let` none of whose
    /// locals is written). A prop's value read once.
    fn destructured(&self, symbol: SymbolId) -> bool {
        let locals = self.destructured.get_or_init(|| {
            let mut locals = Vec::new();
            if let Some(parameter) = self.component.params().items.first() {
                let pattern = match &parameter.pattern {
                    BindingPattern::AssignmentPattern(assignment) => &assignment.left,
                    pattern => pattern,
                };
                if let BindingPattern::ObjectPattern(pattern) = pattern {
                    pattern_locals(pattern, None, &mut locals);
                }
            }
            let scoping = &self.cx.facts.scoping;
            for statement in self.component.statements() {
                solid_kernel::work::tick();
                let Statement::VariableDeclaration(declaration) = statement else {
                    continue;
                };
                for declarator in &declaration.declarations {
                    let BindingPattern::ObjectPattern(pattern) = &declarator.id else {
                        continue;
                    };
                    let Some(Expression::Identifier(object)) =
                        declarator.init.as_ref().map(|init| super::unwrap_ts(init))
                    else {
                        continue;
                    };
                    let Some(object) = object
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id())
                    else {
                        continue;
                    };
                    if self
                        .captures()
                        .props()
                        .binary_search_by_key(&object, |props| props.symbol)
                        .is_err()
                    {
                        continue;
                    }
                    let start = locals.len();
                    pattern_locals(pattern, Some(object), &mut locals);
                    // A local written later holds another value: not followed.
                    if declaration.kind != VariableDeclarationKind::Const {
                        let declared = locals.split_off(start);
                        if declared.iter().all(|(local, ..)| {
                            !scoping
                                .get_resolved_references(*local)
                                .any(|reference| reference.is_write())
                        }) {
                            locals.extend(declared);
                        }
                    }
                }
            }
            locals.sort_unstable();
            locals
        });
        let Ok(at) = locals.binary_search_by_key(&symbol, |(symbol, ..)| *symbol) else {
            return false;
        };
        let (_, key, object) = locals[at];
        let cx = self.cx;
        if !self.premise() {
            return false;
        }
        match object {
            None => !cx
                .calls()
                .function(self.component.node_id())
                .is_some_and(|id| cx.renders_alone(id) && cx.prop_constant(id, key).is_constant()),
            Some(object) => {
                let captures = self.captures();
                let Ok(at) = captures
                    .props()
                    .binary_search_by_key(&object, |props| props.symbol)
                else {
                    return false;
                };
                captures.props()[at]
                    .hidden
                    .binary_search_by(|hidden| hidden.as_str().cmp(key))
                    .is_err()
                    && !cx.props_member_constant(self.component, captures, object, key)
            }
        }
    }
}

/// The parts of a test (or a `const`'s initializer) whose value is discarded (#240): every
/// expression of a sequence but its last. A read there decides nothing: `(s(), setS(1))` is the
/// setter's result, `(s(), x)` is `x`. A write before a read decides nothing either way: Solid
/// 2.0.4 stages it, so `(setS(1), s())` reads the committed value and the write commits after
/// the run (`solid_equiv` `signal_writes` `w240-*`: stale, reported). One walk of the
/// expression.
#[derive(Default)]
struct Order {
    discarded: Vec<Span>,
}

impl Order {
    fn of(expression: &Expression<'_>) -> Order {
        #[derive(Default)]
        struct Walk {
            discarded: Vec<Span>,
        }
        impl<'b> Visit<'b> for Walk {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'b>) {
                solid_kernel::work::tick();
            }
            fn visit_sequence_expression(&mut self, sequence: &SequenceExpression<'b>) {
                if let Some((_, discarded)) = sequence.expressions.split_last() {
                    self.discarded.extend(discarded.iter().map(GetSpan::span));
                }
                walk::walk_sequence_expression(self, sequence);
            }
        }
        let mut walk = Walk::default();
        walk.visit_expression(expression);
        Order {
            discarded: walk.discarded,
        }
    }

    /// Whether a read at `read` decides the value: it is in no discarded part of a sequence.
    fn reads(&self, read: Span) -> bool {
        !self
            .discarded
            .iter()
            .any(|discarded| discarded.start <= read.start && read.end <= discarded.end)
    }
}

/// The locals `pattern` binds directly at a static key (a default allowed: it applies only
/// where the prop is absent), each with its key and the props object it is read from (`None`:
/// the parameter itself).
fn pattern_locals<'f>(
    pattern: &'f ObjectPattern<'_>,
    object: Option<SymbolId>,
    locals: &mut Vec<(SymbolId, &'f str, Option<SymbolId>)>,
) {
    for property in &pattern.properties {
        solid_kernel::work::tick();
        let Some(key) = super::static_key(&property.key) else {
            continue;
        };
        let local = match &property.value {
            BindingPattern::BindingIdentifier(local) => local,
            BindingPattern::AssignmentPattern(assignment) => match &assignment.left {
                BindingPattern::BindingIdentifier(local) => local,
                _ => continue,
            },
            _ => continue,
        };
        locals.extend(local.symbol_id.get().map(|symbol| (symbol, key, object)));
    }
}

/// Whether `statement` always completes abruptly: a `return` or a `throw`, a block holding
/// one at its top level, an `if` whose branches both do, or (#326) whose test is proven to take
/// one branch (`taken`: [`Evidence::branch`]) that does; a `try` whose finalizer does, or whose
/// block and handler both do. Followed [`SETTLED_DEPTH`] deep: past it, `None` (not known), which
/// [`leaves`] counts as leaving, so what follows is never walked (#332). An
/// abrupt completion of any kind (a `break` or `continue` too) skips the rest of the statement
/// list holding it; at the top of a function body only a `return` or a `throw` can complete it
/// so (no label or loop encloses it).
fn always_abrupt(
    statement: &Statement<'_>,
    taken: &dyn Fn(&Expression<'_>) -> Option<bool>,
) -> Option<bool> {
    always_abrupt_at(statement, SETTLED_DEPTH, taken)
}

/// Whether a walk stops after `statement`: it always completes abruptly ([`always_abrupt`]), or
/// that is not known (nested past [`SETTLED_DEPTH`]): what follows may never run, and nothing
/// there is reported.
fn leaves(statement: &Statement<'_>, taken: &dyn Fn(&Expression<'_>) -> Option<bool>) -> bool {
    always_abrupt(statement, taken) != Some(false)
}

/// Three-valued `or` of `values`: `Some(true)` when one is, `Some(false)` when all are.
fn any3(values: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut all = Some(false);
    for value in values {
        match value {
            Some(true) => return Some(true),
            None => all = None,
            Some(false) => {}
        }
    }
    all
}

/// Three-valued `and`: `Some(false)` when one is, `Some(true)` when both are; `right` is not
/// asked when `left` is `Some(false)`.
fn and3(left: Option<bool>, right: impl FnOnce() -> Option<bool>) -> Option<bool> {
    if left == Some(false) {
        return Some(false);
    }
    match (left, right()) {
        (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn always_abrupt_at(
    statement: &Statement<'_>,
    depth: usize,
    taken: &dyn Fn(&Expression<'_>) -> Option<bool>,
) -> Option<bool> {
    solid_kernel::work::tick();
    let depth = depth.checked_sub(1)?;
    let at = |statement: &Statement<'_>| always_abrupt_at(statement, depth, taken);
    let alternate = |guard: &IfStatement<'_>| guard.alternate.as_ref().map_or(Some(false), at);
    match statement {
        Statement::ReturnStatement(_) | Statement::ThrowStatement(_) => Some(true),
        Statement::BlockStatement(block) => any3(block.body.iter().map(at)),
        Statement::IfStatement(guard) => match taken(&guard.test) {
            // #326: the branch the test always takes is the only one that runs.
            Some(true) => at(&guard.consequent),
            Some(false) => alternate(guard),
            None => and3(alternate(guard), || at(&guard.consequent)),
        },
        // A finalizer that does, or a block and a handler that both do.
        Statement::TryStatement(attempt) => {
            let all = |body: &[Statement<'_>]| any3(body.iter().map(at));
            let finalizer = attempt
                .finalizer
                .as_ref()
                .map_or(Some(false), |finalizer| all(&finalizer.body));
            let block = || {
                and3(all(&attempt.block.body), || {
                    attempt
                        .handler
                        .as_ref()
                        .map_or(Some(true), |handler| all(&handler.body.body))
                })
            };
            if finalizer == Some(true) {
                Some(true)
            } else {
                any3([finalizer, block()])
            }
        }
        _ => Some(false),
    }
}

/// Whether the two values of `choice` (fact F2's: what the first run returns, and what a run
/// with the signal at its other literal would; two `return` statements of the component's own
/// code, in `statements`, or one returning a branch of a conditional each) render different
/// output, in every build: one a single native element (`<b>…</b>`, through parentheses and
/// TypeScript's wrappers), its tag one of fact F2's [`RENDERS`] or [`QUIET_TAGS`] (flow and
/// phrasing elements, and a few void ones, a parser never renames or drops, whatever their
/// parent), and the other a single native element of a different tag, C8's `same_tree`
/// telling the two apart ([`branches_differ`]), or a primitive F2 proves renders no element
/// (`Returned::primitive`: nothing, or text); or both single elements of one tag, each all
/// static, whose whole markup (fact F2-c, `static_markup`: text, plain attributes, listeners
/// written in place, which render nothing) C8 tells apart. The other's element evaluates nothing
/// ([`inert_root`]): F2 proves only the entry into that `return`, so its expression must
/// complete, as a template of static markup and listener functions does; the first run's
/// template is F2's (calm). Never read off the syntax tree beyond the root tags: `<b>x</b>`
/// and `<b>{"x"}</b>` render alike.
fn outputs_differ(cx: &CheckCx<'_, '_>, statements: &[Statement<'_>], choice: &Choice) -> bool {
    // A side's root element, or `None` for a primitive; `Err` when it is neither.
    let side = |at: Span, value: Returned| -> Result<Option<&JSXElement<'_>>, ()> {
        if value.primitive {
            return Ok(None);
        }
        let mut found = ReturnAt {
            span: at,
            found: None,
        };
        for statement in statements {
            if found.found.is_some() {
                break;
            }
            found.visit_statement(statement);
        }
        match value_at(found.found.ok_or(())?, value.span) {
            Some(Expression::JSXElement(element)) => Ok(Some(element)),
            _ => Err(()),
        }
    };
    let (Ok(taken), Ok(other)) = (
        side(choice.taken, choice.taken_value),
        side(choice.other, choice.other_value),
    ) else {
        return false;
    };
    fn tag<'e>(element: &'e JSXElement<'_>) -> Option<&'e str> {
        match &element.opening_element.name {
            JSXElementName::Identifier(tag) => Some(tag.name.as_str()),
            _ => None,
        }
    }
    let render = cx.render_config();
    let rendered = |tag: &str| {
        (RENDERS.split_ascii_whitespace().any(|word| word == tag)
            || QUIET_TAGS.split_ascii_whitespace().any(|word| word == tag))
            && !cx.options.universal_tag(tag)
            && !render.may_be_universal(tag)
    };
    let markup = |element: Option<&JSXElement<'_>>| match element {
        None => Some(String::new()),
        Some(element) => tag(element)
            .filter(|tag| rendered(tag))
            .map(|tag| format!("<{tag}></{tag}>")),
    };
    let (Some(a), Some(b)) = (markup(taken), markup(other)) else {
        return false;
    };
    if !(taken.is_some() || other.is_some()) || !other.is_none_or(inert_root) {
        return false;
    }
    let context = || solid_html::content::Context::html("div");
    if branches_differ(context(), &a, &b) {
        return true;
    }
    // F2-c: one tag on both sides, each all static: their whole markup
    // ([`static_markup`]).
    let (Some(taken), Some(other)) = (taken, other) else {
        return false;
    };
    let (Some(a), Some(b)) = (
        static_markup(taken, &rendered),
        static_markup(other, &rendered),
    ) else {
        return false;
    };
    branches_differ(context(), &a, &b)
}

/// The expression of `root` (a `return`'s argument) whose span, inside parentheses and
/// TypeScript's wrappers, is `span`: `root` itself, or one in a conditional's branch or a
/// logical's operand (fact F2's selected value, `Returned::span`).
fn value_at<'b, 'a>(root: &'b Expression<'a>, span: Span) -> Option<&'b Expression<'a>> {
    let mut work = vec![root];
    while let Some(node) = work.pop() {
        solid_kernel::work::tick();
        let node = super::unwrap_ts(node);
        if node.span() == span {
            return Some(node);
        }
        if !(node.span().start <= span.start && span.end <= node.span().end) {
            continue;
        }
        match node {
            Expression::ConditionalExpression(conditional) => {
                work.push(&conditional.consequent);
                work.push(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                work.push(&logical.left);
                work.push(&logical.right);
            }
            _ => {}
        }
    }
    None
}

/// Whether evaluating `root` only creates its static markup: native elements (lower case, no
/// `-`), each attribute bare, a string, or an `on…` listener written as a function literal
/// (whose creation completes); each child text or such an element. No `ref`, spread,
/// namespaced attribute or expression child: nothing runs that could throw.
fn inert_root(root: &JSXElement<'_>) -> bool {
    let mut work = vec![root];
    while let Some(element) = work.pop() {
        solid_kernel::work::tick();
        let JSXElementName::Identifier(tag) = &element.opening_element.name else {
            return false;
        };
        let tag = tag.name.as_str();
        if !tag.starts_with(|first: char| first.is_ascii_lowercase()) || tag.contains('-') {
            return false;
        }
        for item in &element.opening_element.attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                return false;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                return false;
            };
            let name = name.name.as_str();
            let listener = name
                .get(..2)
                .is_some_and(|on| on.eq_ignore_ascii_case("on"));
            let inert = match &attribute.value {
                None | Some(JSXAttributeValue::StringLiteral(_)) => name != "ref",
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    listener
                        && matches!(
                            container.expression.as_expression().map(super::unwrap_ts),
                            Some(
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            )
                        )
                }
                Some(_) => false,
            };
            if !inert {
                return false;
            }
        }
        for child in &element.children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(child) => work.push(child),
                _ => return false,
            }
        }
    }
    true
}

impl Evidence<'_, '_, '_, '_> {
    /// The component's props objects (`super::props_objects`): the members a branch may read
    /// ([`builds_alone`]).
    fn props_objects(&self) -> FxHashSet<SymbolId> {
        super::props_objects(
            self.cx,
            self.component.params(),
            self.component.statements(),
        )
    }
}

/// The branches of a final `return`'s conditional chain: each consequent, and the last
/// alternate (the tests are the conditions the fixes move on purpose).
fn conditional_branches<'b, 'a>(
    conditional: &'b ConditionalExpression<'a>,
) -> impl Iterator<Item = &'b Expression<'a>> {
    let mut next = Some(conditional);
    let mut last = None;
    std::iter::from_fn(move || {
        if let Some(conditional) = next {
            // As the fixes split the chain: a wrapped conditional is one branch.
            match &conditional.alternate {
                Expression::ConditionalExpression(inner) => {
                    next = Some(inner);
                }
                alternate => {
                    next = None;
                    last = Some(alternate);
                }
            }
            return Some(&conditional.consequent);
        }
        last.take()
    })
}

/// What the moving fixes ask of the effects oracle about a branch: every build (#384).
const BRANCH: solid_semantic::effects::Ask = solid_semantic::effects::Ask {
    builds: solid_semantic::effects::Builds::Every,
    suspends: true,
};

/// Whether building `branch` runs no code of the component's own that a computation would
/// re-run on a change of what that code reads (#384). The moving fixes (the fragment,
/// `<Show>`, `<Switch>`) build the branch inside a computation, where every source read while
/// building it becomes a dependency; the original built it in the component's run,
/// untracked. Re-evaluating what the branch renders when a value it reads changes is what
/// the fix is for; re-running a function the branch calls is not: `props.when._h(props)`
/// calls a component, whose body reads its own signal, so its write re-runs the component
/// (a new id, a new gate) while the condition never changed (audit CRO-F1,
/// `pairs/audit-cro-call-branch`). So every part of each branch evaluated while it is built
/// is a value's read ([`BuildsAlone::read`]), and its JSX is made of parts the renderer builds
/// without running the component's code there ([`BuildsAlone::element`]).
fn builds_alone(
    cx: &CheckCx<'_, '_>,
    props: &FxHashSet<SymbolId>,
    branch: &Expression<'_>,
) -> bool {
    BuildsAlone { cx, props }.value(branch)
}

/// [`builds_alone`]'s walk.
struct BuildsAlone<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// The component's props objects (`super::props_objects`).
    props: &'c FxHashSet<SymbolId>,
}

impl BuildsAlone<'_, '_, '_> {
    /// A branch, or a part of one: JSX ([`BuildsAlone::element`]); a conditional or logical
    /// whose tests are reads and whose branches are values; else a read.
    fn value(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::unwrap_ts(expression) {
            Expression::JSXElement(element) => self.element(element),
            Expression::JSXFragment(fragment) => self.children(&fragment.children, true),
            Expression::ConditionalExpression(conditional) => {
                self.read(&conditional.test)
                    && self.value(&conditional.consequent)
                    && self.value(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.read(&logical.left) && self.value(&logical.right)
            }
            // Its elements built in order, each a value (`[<p />, () => …]`); no spread (an
            // iterator), holes allowed.
            Expression::ArrayExpression(array) => {
                array.elements.iter().all(|element| match element {
                    ArrayExpressionElement::SpreadElement(_) => false,
                    ArrayExpressionElement::Elision(_) => true,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.value(element)),
                })
            }
            expression => self.read(expression),
        }
    }

    /// A value's read: what the effects oracle proves runs no user code (`CheckCx::effects`:
    /// a literal, a binding, `!`, `===`, an object or array literal of such; a read before its
    /// binding's declaration ran is vouched for: it throws in both places, tracked or not), a
    /// member of a source ([`BuildsAlone::source`]: a prop's getter, a store's proxy: the value
    /// the parent passed or the store holds), a call with no argument of a signal's or memo's
    /// accessor (`Calls::tracked`: its value), and operators, templates and array literals over
    /// reads, each operand a conversion runs on a value it may convert
    /// ([`BuildsAlone::converted`]). No other call, no `new`, tagged template, assignment,
    /// `await` or function made there that is called (a function written there is only
    /// created). A member of any other object, or a conversion of one, may run a getter, a
    /// `toString` or a `valueOf` the module wrote (`local.x`, `` `${local}` ``): no read (review
    /// of #384).
    fn read(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        if self
            .cx
            .effects()
            .vouching(BRANCH, &|_| true, |oracle| oracle.expression(expression))
            .is_pure()
        {
            return true;
        }
        match super::unwrap_ts(expression) {
            Expression::StaticMemberExpression(member) => self.source(&member.object),
            Expression::ComputedMemberExpression(member) => {
                self.source(&member.object) && self.converted(&member.expression)
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => self.source(&member.object),
                ChainElement::ComputedMemberExpression(member) => {
                    self.source(&member.object) && self.converted(&member.expression)
                }
                ChainElement::CallExpression(call) => self.accessor_call(call),
                _ => false,
            },
            Expression::CallExpression(call) => self.accessor_call(call),
            Expression::TemplateLiteral(template) => {
                template.expressions.iter().all(|part| self.converted(part))
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::Delete => false,
                UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                    self.read(&unary.argument)
                }
                _ => self.converted(&unary.argument),
            },
            Expression::BinaryExpression(binary) => match binary.operator {
                BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
                    self.read(&binary.left) && self.read(&binary.right)
                }
                // A proxy's `has`, `Symbol.hasInstance`: the oracle's alone.
                BinaryOperator::In | BinaryOperator::Instanceof => false,
                _ => self.converted(&binary.left) && self.converted(&binary.right),
            },
            Expression::LogicalExpression(logical) => {
                self.read(&logical.left) && self.read(&logical.right)
            }
            Expression::ConditionalExpression(conditional) => {
                self.read(&conditional.test)
                    && self.read(&conditional.consequent)
                    && self.read(&conditional.alternate)
            }
            Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
                element
                    .as_expression()
                    .is_some_and(|element| self.read(element))
                    || matches!(element, ArrayExpressionElement::Elision(_))
            }),
            _ => false,
        }
    }

    /// An object whose members the branch may read ([`BuildsAlone::read`]): a component's props
    /// (the compiler's getters: the parent's expressions, which the fix is for) or a store (its
    /// proxy), and members of those. Any other object's member may be a getter of the module's
    /// own (`const o = { get x() { return render(); } }`, an import, a class instance).
    fn source(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::unwrap_ts(expression) {
            Expression::Identifier(identifier) => self.tracked_source(identifier),
            Expression::StaticMemberExpression(member) => self.source(&member.object),
            Expression::ComputedMemberExpression(member) => {
                self.source(&member.object) && self.converted(&member.expression)
            }
            _ => false,
        }
    }

    /// `identifier` is one of the component's props objects (`super::props_objects`) or a
    /// store (`Calls::tracked`).
    fn tracked_source(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| {
                self.props.contains(&symbol)
                    || matches!(
                        self.cx.calls().tracked(symbol),
                        Some(Tracked::Props | Tracked::Store)
                    )
            })
    }

    /// The host attests that the compiler binds a dynamic attribute in an effect
    /// (`RenderConfig::effect_wrapper`, known and on; a default is no attestation).
    fn effect_wrapped(&self) -> bool {
        self.cx.render_config().effect_wrapper.known() == Some(&true)
    }

    /// A native element's attribute value set where the element is made: a value a
    /// conversion may run on ([`BuildsAlone::converted`]), or an object or array literal of
    /// such (a `style` or `class` object: data properties with keys written statically or
    /// converted, no getter, method or spread).
    fn attribute_value(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::unwrap_ts(expression) {
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    // A getter or method is a `MethodProperty`.
                    ObjectPropertyKind::ObjectProperty(property) => {
                        property
                            .key
                            .as_expression()
                            .is_none_or(|key| self.converted(key))
                            && self.attribute_value(&property.value)
                    }
                    ObjectPropertyKind::SpreadProperty(_)
                    | ObjectPropertyKind::MethodProperty(_) => false,
                })
            }
            Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
                matches!(element, ArrayExpressionElement::Elision(_))
                    || element
                        .as_expression()
                        .is_some_and(|element| self.attribute_value(element))
            }),
            expression => self.converted(expression),
        }
    }

    /// A member tag rooted at a source ([`BuildsAlone::source`]): `<props.icon />`.
    fn member_tag_source(&self, member: &JSXMemberExpression<'_>) -> bool {
        let mut object = &member.object;
        loop {
            match object {
                JSXMemberExpressionObject::MemberExpression(inner) => object = &inner.object,
                JSXMemberExpressionObject::IdentifierReference(identifier) => {
                    return self.tracked_source(identifier);
                }
                JSXMemberExpressionObject::ThisExpression(_) => return false,
            }
        }
    }

    /// An operand a conversion runs on (`ToPrimitive`, `ToPropertyKey`): a read whose value is a
    /// primitive (a template, an operator's result, a value the constants know), or a source's
    /// value (a prop's or store member, an accessor's: its own conversion, as the original runs
    /// it). A binding or an object the module holds may have a `toString` or `valueOf` of its
    /// own.
    fn converted(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::unwrap_ts(expression) {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => true,
            Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::ChainExpression(_)
            | Expression::CallExpression(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_) => self.read(expression),
            Expression::ConditionalExpression(conditional) => {
                self.read(&conditional.test)
                    && self.converted(&conditional.consequent)
                    && self.converted(&conditional.alternate)
            }
            expression => {
                self.read(expression)
                    && self
                        .cx
                        .values()
                        .of(&self.cx.facts.scoping, expression)
                        .candidates()
                        .is_some()
            }
        }
    }

    /// `s()`: a signal's or memo's accessor (`Calls::tracked`), called with no argument.
    fn accessor_call(&self, call: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
            return false;
        };
        call.arguments.is_empty()
            && callee
                .reference_id
                .get()
                .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
                .and_then(|symbol| self.cx.calls().tracked(symbol))
                .is_some_and(|tracked| matches!(tracked, Tracked::Accessor | Tracked::Memo))
    }

    /// The compiler wraps `expression` in an effect of its own, or (a component's prop or
    /// child, `with_tags`) in a getter the component reads where it reads it: dynamic (a call,
    /// a member read; JSX for a getter), in a module where no comment may be a static marker
    /// (ATTACKS "Client template order": under some `staticMarker` any comment is one).
    fn wrapped(&self, expression: &Expression<'_>, with_tags: bool) -> bool {
        let jsx = self.cx.facts.jsx();
        !jsx.may_be_marked()
            && jsx.get(expression.node_id()).is_some_and(|dynamic| {
                !dynamic.marked
                    && if with_tags {
                        dynamic.with_tags
                    } else {
                        dynamic.without_tags
                    }
            })
    }

    /// An element: its tag (a member tag's object is read where the element is made: a read);
    /// no spread (merged where the element is made: a proxy's keys, a getter's call); each
    /// attribute wrapped ([`BuildsAlone::wrapped`]), else a value: a native element's `ref`,
    /// listener or attribute value is evaluated where the element is made (a ref then runs
    /// untracked: `ref` and `runRefCallback` in `@solidjs/web` 2.0.4), and so is a
    /// component's prop the compiler makes no getter of. A component runs untracked
    /// (`createComponent`).
    fn element(&self, element: &JSXElement<'_>) -> bool {
        let name = &element.opening_element.name;
        if matches!(name, JSXElementName::ThisExpression(_)) || member_tag_this(name) {
            return false;
        }
        // A member tag's object is read where the element is made: a source's member only
        // (`<props.icon />`), never a getter the module wrote (`<local.Tag />`).
        if let JSXElementName::MemberExpression(member) = name
            && !self.member_tag_source(member)
        {
            return false;
        }
        let native = !solid_semantic::jsx::is_component_tag(name);
        let attributes = &element.opening_element.attributes;
        // A component's one spread, with no child, is its props object as it is
        // (`createComponent(Card, props)`): read, not merged.
        if let [JSXAttributeItem::SpreadAttribute(spread)] = attributes.as_slice()
            && !native
            && element.children.is_empty()
        {
            return self.read(&spread.argument);
        }
        for attribute in attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                return false;
            };
            if let JSXAttributeName::NamespacedName(name) = &attribute.name
                && native
                && !matches!(
                    name.namespace.name.as_str(),
                    "on" | "prop" | "attr" | "bool"
                )
            {
                // `use:` and other namespaces may call code where the element is made.
                return false;
            }
            let ok = match &attribute.value {
                None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => false,
                Some(JSXAttributeValue::ExpressionContainer(container)) => container
                    .expression
                    .as_expression()
                    .is_none_or(|expression| {
                        if !native {
                            return self.wrapped(expression, true) || self.value(expression);
                        }
                        // A native element's `ref` and listeners are evaluated where it is
                        // made, whatever they are (`var _ref$ = h();`,
                        // `addEvent(el, "click", mk())`).
                        if eager_attribute(attribute) {
                            return self.value(expression);
                        }
                        // Another attribute: in an effect of its own only where the host
                        // attests `effectWrapper` (ATTACKS "Client template order": without
                        // one it is set where the element is made); else set there, its value
                        // converted (`class={local}` runs `local.toString`; a style object's
                        // members are read).
                        self.effect_wrapped() && self.wrapped(expression, false)
                            || self.attribute_value(expression)
                    }),
            };
            if !ok {
                return false;
            }
        }
        self.children(&element.children, native)
    }

    fn children(&self, children: &[JSXChild<'_>], native: bool) -> bool {
        children.iter().all(|child| {
            solid_kernel::work::tick();
            match child {
                JSXChild::Text(_) => true,
                // A component's child element is its getter's.
                JSXChild::Element(element) => !native || self.element(element),
                JSXChild::Fragment(fragment) => !native || self.children(&fragment.children, true),
                JSXChild::ExpressionContainer(container) => container
                    .expression
                    .as_expression()
                    .is_none_or(|expression| {
                        self.wrapped(expression, !native) || self.value(expression)
                    }),
                JSXChild::Spread(_) => false,
            }
        })
    }
}

/// A native element's attribute the compiler evaluates where the element is made, whatever
/// its value: `ref` (any case) and a listener (`on…`, `on:…`; a lower-case `onclick={…}` is an
/// attribute the compiler wraps, counted here all the same).
fn eager_attribute(attribute: &JSXAttribute<'_>) -> bool {
    match &attribute.name {
        JSXAttributeName::Identifier(name) => {
            let name = name.name.as_str();
            name.eq_ignore_ascii_case("ref") || (name.len() > 2 && name.starts_with("on"))
        }
        JSXAttributeName::NamespacedName(name) => name.namespace.name == "on",
    }
}

/// A member tag rooted at `this` (`<this.Icon />`).
fn member_tag_this(name: &JSXElementName<'_>) -> bool {
    let JSXElementName::MemberExpression(member) = name else {
        return false;
    };
    let mut object = &member.object;
    loop {
        match object {
            JSXMemberExpressionObject::MemberExpression(inner) => object = &inner.object,
            JSXMemberExpressionObject::ThisExpression(_) => return true,
            JSXMemberExpressionObject::IdentifierReference(_) => return false,
        }
    }
}

/// The argument of the `return` statement at `span`, in the component's own code (not a
/// function's inside it).
struct ReturnAt<'b, 'a> {
    span: Span,
    found: Option<&'b Expression<'a>>,
}

impl<'b, 'a> ReturnAt<'b, 'a> {
    fn visit_statement(&mut self, statement: &'b Statement<'a>) {
        let mut work = vec![statement];
        while let Some(statement) = work.pop() {
            solid_kernel::work::tick();
            if !(statement.span().start <= self.span.start && self.span.end <= statement.span().end)
            {
                continue;
            }
            match statement {
                Statement::ReturnStatement(ret) if ret.span == self.span => {
                    self.found = ret.argument.as_ref().map(super::unwrap_ts);
                    return;
                }
                Statement::BlockStatement(block) => work.extend(&block.body),
                Statement::IfStatement(branch) => {
                    work.push(&branch.consequent);
                    work.extend(&branch.alternate);
                }
                Statement::LabeledStatement(labeled) => work.push(&labeled.body),
                _ => {}
            }
        }
    }
}

/// The deepest an expression is followed for [`settled_at`]: past it, not settled.
const SETTLED_DEPTH: usize = 32;

/// The truthiness `test` has whatever its unknown parts hold, when it has one: the constants'
/// ([`Values`]); `!` of a settled one; `x && y` falsy when either side is, `x || y` truthy when
/// either side is, the other side's when one is settled the other way; a conditional whose
/// selected branch, or both, settle; a sequence's last operand; an assignment's value; always
/// truthy: an array, object, function, class or regular expression literal, `new`, `typeof`,
/// a template with text; `void` always falsy. Followed [`SETTLED_DEPTH`] deep (a worklist is
/// not needed: each level is one node).
///
/// `bindings`: the truthiness of the component's `const`s ([`Evidence::truthiness`]), read
/// where `test` is one of them as a whole (#149: `const ok = props.v || FORCE; if (ok)` is as
/// settled as `if (props.v || FORCE)`).
///
/// `ranges`: a call of a signal's or a memo's accessor whose every value the module knows
/// (`Calls::range`) has the truthiness they all share. A fact about values, not about which
/// reads are evidence: only [`Evidence::flips_never`] asks it (a branch a range opens may read
/// what is no evidence otherwise).
fn settled_at(
    cx: &CheckCx<'_, '_>,
    test: &Expression<'_>,
    depth: usize,
    bindings: Option<&FxHashMap<SymbolId, bool>>,
    ranges: bool,
) -> Option<bool> {
    solid_kernel::work::tick();
    let test = super::unwrap_ts(test.without_parentheses());
    if let Some(truthy) = cx.values().of(&cx.facts.scoping, test).truthy() {
        return Some(truthy);
    }
    if ranges
        && let Expression::CallExpression(_) = test
        && let Some(truthy) =
            solid_semantic::evaluation::range(&cx.facts.scoping, || cx.calls(), test)
                .and_then(|range| range.truthy)
    {
        return Some(truthy);
    }
    if let Expression::Identifier(identifier) = test {
        return identifier
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| bindings?.get(&symbol).copied());
    }
    let depth = depth.checked_sub(1)?;
    let at = |node: &Expression<'_>| settled_at(cx, node, depth, bindings, ranges);
    match test {
        Expression::UnaryExpression(unary) => match unary.operator {
            UnaryOperator::LogicalNot => at(&unary.argument).map(|truthy| !truthy),
            UnaryOperator::Typeof => Some(true),
            UnaryOperator::Void => Some(false),
            _ => None,
        },
        Expression::LogicalExpression(logical) => {
            let left = at(&logical.left);
            match logical.operator {
                LogicalOperator::And => match left {
                    Some(false) => Some(false),
                    Some(true) => at(&logical.right),
                    None => (at(&logical.right) == Some(false)).then_some(false),
                },
                LogicalOperator::Or => match left {
                    Some(true) => Some(true),
                    Some(false) => at(&logical.right),
                    None => (at(&logical.right) == Some(true)).then_some(true),
                },
                LogicalOperator::Coalesce => None,
            }
        }
        Expression::ConditionalExpression(conditional) => match at(&conditional.test) {
            Some(true) => at(&conditional.consequent),
            Some(false) => at(&conditional.alternate),
            None => {
                let consequent = at(&conditional.consequent)?;
                (at(&conditional.alternate) == Some(consequent)).then_some(consequent)
            }
        },
        Expression::SequenceExpression(sequence) => at(sequence.expressions.last()?),
        Expression::AssignmentExpression(assignment)
            if assignment.operator == AssignmentOperator::Assign =>
        {
            at(&assignment.right)
        }
        Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_)
        | Expression::RegExpLiteral(_)
        | Expression::NewExpression(_) => Some(true),
        Expression::TemplateLiteral(template) => template
            .quasis
            .iter()
            .any(|quasi| {
                quasi
                    .value
                    .cooked
                    .as_ref()
                    .is_some_and(|text| !text.is_empty())
            })
            .then_some(true),
        _ => None,
    }
}

/// A link of an optional chain, as written at its top: whether it is optional itself (`?.`),
/// and its object or callee.
fn chain_link<'b, 'a>(element: &'b ChainElement<'a>) -> Option<(bool, &'b Expression<'a>)> {
    match element {
        ChainElement::CallExpression(call) => Some((call.optional, &call.callee)),
        ChainElement::TSNonNullExpression(inner) => Some((false, &inner.expression)),
        element => element
            .as_member_expression()
            .map(|member| (member.optional(), member.object())),
    }
}

/// [`chain_link`] of a link below the top (a call or a member inside the chain).
fn expression_link<'b, 'a>(node: &'b Expression<'a>) -> Option<(bool, &'b Expression<'a>)> {
    match node.without_parentheses() {
        Expression::CallExpression(call) => Some((call.optional, &call.callee)),
        Expression::TSNonNullExpression(inner) => Some((false, &inner.expression)),
        node => node
            .as_member_expression()
            .map(|member| (member.optional(), member.object())),
    }
}

/// Whether `node`'s value is never a function: JSX, a literal, an array or object literal, an
/// operator's primitive result, or a conditional of these. A function as `<Show>`'s or
/// `<Match>`'s child is a render callback, called with the condition's accessor, where the
/// component's return value is a function the runtime calls with no argument; the branches'
/// other values render alike in both places.
fn never_function(node: &Expression<'_>) -> bool {
    match super::unwrap_ts(node) {
        Expression::JSXElement(_)
        | Expression::JSXFragment(_)
        | Expression::NullLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::UnaryExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_) => true,
        Expression::ConditionalExpression(conditional) => {
            never_function(&conditional.consequent) && never_function(&conditional.alternate)
        }
        _ => false,
    }
}

/// What renders nothing: `null`, `false`, `""`, or an empty fragment.
fn is_nothing(node: &Expression<'_>) -> bool {
    match node {
        Expression::NullLiteral(_) => true,
        Expression::BooleanLiteral(literal) => !literal.value,
        Expression::StringLiteral(literal) => literal.value.is_empty(),
        Expression::JSXFragment(fragment) => fragment.children.is_empty(),
        _ => false,
    }
}

/// The return statements of a function body, not of the functions inside it, each with
/// whether a condition deciding whether it runs is proven able to change ([`Evidence`]): an
/// enclosing `if`'s test, a `switch`'s discriminant, a loop's test or the iterated value. A
/// branch the constants show is never taken is not walked (its returns never run).
struct Returns<'n, 's, 'c, 'a, 'f> {
    found: Vec<(Span, bool)>,
    /// For each enclosing statement that decides whether the return runs: whether what decides
    /// it is proven able to change.
    conditions: Vec<bool>,
    /// For each enclosing `if` no changing condition decides whose test calls a derived
    /// accessor reading a plain signal (fact C7, `Slots::derived`): that signal, for fact F2.
    derived: Vec<SymbolId>,
    /// The returns under such an `if` ([`Returns::derived`]) and no changing condition, and
    /// the signals read there: F2's candidates ([`Scan::flipped`]).
    flip_candidates: FxHashSet<Span>,
    getters: Vec<SymbolId>,
    /// [`Returns::getters`], as a set: each signal asked once, in the order first met.
    asked: FxHashSet<SymbolId>,
    /// Whether every enclosing statement that decides whether a return here runs is an `if`
    /// walked only in the branch its test is proven to take ([`Evidence::branch`]): a return
    /// here runs as surely as the component's final one (#327).
    reached: bool,
    /// How many enclosing `if`s read a source that changes in a test that still decides the
    /// same way on every run (narrowed), the branch it takes not proven: a return under one is
    /// reported where its own choice is stale ([`Returns::stale_choice`]), wherever it is
    /// reached from (review of #166, round 4; #332).
    steady: usize,
    evidence: &'n Evidence<'s, 'c, 'a, 'f>,
}

impl Returns<'_, '_, '_, '_, '_> {
    /// Walks a statement list up to the first statement that always completes abruptly: what
    /// follows never runs (#326: an `if` whose test is proven to take a branch that does, too).
    fn statements<'a>(&mut self, statements: &[Statement<'a>]) {
        let evidence = self.evidence;
        let taken = |test: &Expression<'_>| evidence.branch(test);
        for statement in statements {
            self.visit_statement(statement);
            if leaves(statement, &taken) {
                break;
            }
        }
    }

    /// Walks a statement whether a return of which runs `changes` decides; `reached`: whether
    /// it runs whenever the enclosing one does ([`Returns::reached`]).
    fn condition(&mut self, changes: bool, reached: bool, walk: impl FnOnce(&mut Self)) {
        self.conditions.push(changes);
        let outer = self.reached;
        self.reached = outer && reached;
        walk(self);
        self.reached = outer;
        self.conditions.pop();
    }

    /// Whether `statement`, a return under an `if` only ever walked in the branch its test is
    /// proven to take ([`Returns::reached`]), returns a choice its first test decides
    /// differently once the component ran ([`Returns::stale_choice`]). It runs whenever the
    /// component reaches the `if`, and the choice it returns is made once (#327).
    fn chosen(&self, statement: &ReturnStatement<'_>) -> bool {
        self.reached && !self.conditions.is_empty() && self.stale_choice(statement)
    }

    /// Whether `statement` returns a choice its first test decides differently once the
    /// component ran ([`Evidence::decides`], as of the final return's: a conditional's test, a
    /// logical's left; TypeScript's wrappers aside).
    fn stale_choice(&self, statement: &ReturnStatement<'_>) -> bool {
        match statement
            .argument
            .as_ref()
            .map(|argument| super::unwrap_ts(argument.without_parentheses()))
        {
            Some(Expression::ConditionalExpression(conditional)) => {
                self.evidence.decides(&conditional.test)
            }
            Some(Expression::LogicalExpression(logical)) => self.evidence.decides(&logical.left),
            _ => false,
        }
    }

    /// The plain signal `test` reads through a derived accessor's call whenever it runs
    /// (`Slots::derived`, fact C7), where no certain read of a changing source is found
    /// (main's evidence, [`Evidence::changes`], is not): an accessor's, never a memo's or a
    /// store's. Fact F2 then decides ([`Scan::flipped`]).
    fn derived_getter(&self, test: &Expression<'_>) -> Option<SymbolId> {
        let slots = self.evidence.cx.slots(test);
        if slots.certain.is_some() {
            return None;
        }
        slots
            .derived
            .filter(|evidence| evidence.kind == Tracked::Accessor)
            .map(|evidence| evidence.symbol)
    }
}

impl<'a> Visit<'a> for Returns<'_, '_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
        self.statements(&block.body);
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        if let Some(test) = &case.test {
            self.visit_expression(test);
        }
        self.statements(&case.consequent);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        let changes = self.conditions.iter().any(|changes| *changes)
            || self.chosen(statement)
            || (self.steady > 0 && self.stale_choice(statement));
        if !changes && !self.derived.is_empty() {
            self.flip_candidates.insert(statement.span);
            for &getter in &self.derived {
                if self.asked.insert(getter) {
                    self.getters.push(getter);
                }
            }
        }
        self.found.push((statement.span, changes));
        walk::walk_return_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.visit_expression(&statement.test);
        let truthy = self.evidence.settled(&statement.test);
        // The branch the test can take (#237): where the constants settle it, or where a plain
        // signal proven never to change holds a literal, or every value its sources can take
        // shares one truthiness ([`Evidence::taken`], C6's), the other branch never runs, and
        // nothing in it is walked. Anything less proven walks both.
        let taken = truthy.or_else(|| self.evidence.taken(&statement.test));
        // A narrowed test, or one whose truthiness never flips whatever values its sources
        // take ([`Evidence::flips_never`]), decides the same way on every run, so its branch
        // runs as plain code, not because the test reads a source that changes (#332: `if (w())
        // { if (unknown()) return <x/>; … }`, `w` written `1` then `2`, reports nothing of
        // `return <x/>;`). Where the branch it takes is proven ([`Evidence::taken`]), a changing
        // choice a return there makes is reported only where it is reached as surely as the
        // final return ([`Returns::chosen`], #327), as under a test that reads no source that
        // changes; where it is not, a return there is reported where its own choice is stale
        // ([`Returns::steady`], review of #166, round 4). A choice in the branch the test never
        // takes is never walked.
        let read = truthy.is_none() && self.evidence.changes(&statement.test);
        let same = read
            && (self.evidence.narrowed_read(&statement.test)
                || self.evidence.flips_never(&statement.test));
        let steady = same && taken.is_none();
        let changes = read && !same;
        let derived = if changes || truthy.is_some() {
            None
        } else {
            self.derived_getter(&statement.test)
        };
        if let Some(getter) = derived {
            self.derived.push(getter);
        }
        self.steady += usize::from(steady);
        self.condition(changes, taken.is_some(), |this| {
            if taken != Some(false) {
                this.visit_statement(&statement.consequent);
            }
            if let Some(alternate) = &statement.alternate
                && taken != Some(true)
            {
                this.visit_statement(alternate);
            }
        });
        self.steady -= usize::from(steady);
        if derived.is_some() {
            self.derived.pop();
        }
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        // The discriminant decides only against a `case` test: `default` alone always runs.
        let changes = statement.cases.iter().any(|case| case.test.is_some())
            && self.evidence.changes(&statement.discriminant);
        self.condition(changes, false, |this| {
            walk::walk_switch_statement(this, statement)
        });
    }

    fn visit_labeled_statement(&mut self, statement: &LabeledStatement<'a>) {
        // A `break` to the label skips what follows it inside, and [`always_abrupt`] does not
        // count one (`l: { if (a()) break l; if (a()) return c ? x : y; }`): a return in it is
        // not reached as surely as the final one ([`Returns::reached`]).
        let outer = std::mem::replace(&mut self.reached, false);
        walk::walk_labeled_statement(self, statement);
        self.reached = outer;
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A finalizer that always completes abruptly replaces whatever the block or the
        // handler returned: their returns never decide what the component returns.
        let evidence = self.evidence;
        let taken = |test: &Expression<'_>| evidence.branch(test);
        if let Some(finalizer) = &statement.finalizer {
            match any3(
                finalizer
                    .body
                    .iter()
                    .map(|statement| always_abrupt(statement, &taken)),
            ) {
                Some(true) => {
                    self.visit_block_statement(finalizer);
                    return;
                }
                // Not known past [`SETTLED_DEPTH`] (#332): the block's and the handler's returns
                // may be overridden, so none is walked, and the finalizer's are not reached as
                // surely as the final one.
                None => {
                    let outer = std::mem::replace(&mut self.reached, false);
                    self.visit_block_statement(finalizer);
                    self.reached = outer;
                    return;
                }
                Some(false) => {}
            }
        }
        // A return in it runs only as far as nothing before it throws: not reached as surely
        // as the final one ([`Returns::reached`]).
        let outer = std::mem::replace(&mut self.reached, false);
        walk::walk_try_statement(self, statement);
        self.reached = outer;
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        let changes = statement
            .test
            .as_ref()
            .is_some_and(|test| self.evidence.changes(test));
        self.condition(changes, false, |this| {
            walk::walk_for_statement(this, statement)
        });
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        let changes = self.evidence.changes(&statement.right);
        self.condition(changes, false, |this| {
            walk::walk_for_in_statement(this, statement)
        });
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        // An array literal of plain elements runs the body as many times whatever they hold.
        let fixed = matches!(super::unwrap_ts(&statement.right), Expression::ArrayExpression(array)
        if array.elements.iter().all(|element| {
            !matches!(element, ArrayExpressionElement::SpreadElement(_))
        }));
        let changes = !fixed && self.evidence.changes(&statement.right);
        self.condition(changes, false, |this| {
            walk::walk_for_of_statement(this, statement)
        });
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        let changes = self.evidence.changes(&statement.test);
        self.condition(changes, false, |this| {
            walk::walk_while_statement(this, statement)
        });
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        // The body's first pass runs whatever the test: a return the test alone decides is
        // reached on the first pass, or after the test was read as it is then.
        self.condition(false, false, |this| {
            walk::walk_do_while_statement(this, statement)
        });
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}
