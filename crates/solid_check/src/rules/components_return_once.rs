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
//! (the logical's left) is one. A condition changes when it reads, whenever it is evaluated, a
//! source that changes (the evaluation fact's `Reruns::Yes`: an accessor's call, a store's
//! member, whose writer the module shows, a memo's whose value `Timing::changes` shows changes,
//! not one that re-runs to the same value, #149; through a proven `untrack(fn)` too, read once
//! there), or, under the props premise (Solid's contract: a parent may pass any prop as a
//! getter), a member of the component's props at a key not constant at every render site
//! (`CheckCx::props_member_constant`), a snapshot of such a read (a `const` holding it,
//! `Captures::snapshot`, or a `const` the component initializes from such a condition read
//! once, `const ok = u !== undefined` over `const u = props.user`: [`Evidence::aliases`],
//! #149), or a local an object pattern of a prop binds; through operators,
//! members, calls and literals evaluated whenever the condition is. Not reported (audit 3, item
//! 8, "Unknown stays silent"): a condition nothing shows can change (`matchMedia(…).matches`,
//! `localStorage`, a module `let`, an imported context or flag, a global: it may hold the same
//! value forever, and the branch taken is then the only one); a truthiness settled whatever
//! the unknown parts hold ([`settled_at`]: `x && false`, `x || FORCE`, `[s()]`, `typeof x`;
//! through a `const` of the component's too, `const ok = props.v || FORCE`, #149); a
//! branch the constants never take; a return a finalizer that always completes abruptly
//! overrides; a function only ever called directly with primitives, or (per-prop constancy,
//! #159) used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For
//! each={ROWS}>{Row}</For>`: its parameter holds those items, no getters); and code after the first statement at the top of the body that
//! always completes abruptly (a `return`, a `throw`, an `if`/`else` that always does: the
//! final return when it is one).
//!
//! The fixes move the condition into JSX: always a fragment around it (`<>{cond ? a : b}</>`,
//! same rendering, now reactive), and `<Show>` or `<Switch>`/`<Match>` when those names can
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

use std::cell::OnceCell;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_ast::match_member_expression;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::calls::{SolidPrimitive, Tracked};
use solid_semantic::evaluation::Reruns;
use solid_semantic::snapshots::Captures;

use crate::built_ins::BuiltIns;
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
    /// union a `<Show>` fix would lose the narrowing of ([`not_a_union`]), asked only for a fix.
    fn needs(&self) -> Needs {
        Needs::COVERAGE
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
            props: Vec::new(),
            props_read: false,
        }
        .component(component, component.statements(), component.scope());
        for (span, message, suggestions) in found {
            cx.report(span, message, suggestions);
        }
    }
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    found: &'s mut Vec<(Span, &'static str, Vec<Suggestion>)>,
    /// The component's body: where [`narrowed_in`] looks for the `const`s a test reads.
    body: &'s [Statement<'a>],
    /// The component's props objects (the parameter, an alias, `merge`/`omit` of it), sorted:
    /// [`narrowed_in`]'s exception, when their type is proven not a union. Read once there is a
    /// return to fix ([`Scan::props`]).
    props: Vec<SymbolId>,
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
        let at = statements.iter().position(always_abrupt);
        let last = at.and_then(|at| match &statements[at] {
            Statement::ReturnStatement(statement) => Some(&**statement),
            _ => None,
        });
        let live = at.map_or(statements, |at| &statements[..=at]);
        let cx = self.cx;
        let evidence = Evidence::new(cx, component);
        let mut returns = Returns {
            found: Vec::new(),
            conditions: Vec::new(),
            evidence: &evidence,
        };
        for statement in live {
            returns.visit_statement(statement);
        }
        let early = returns
            .found
            .iter()
            .filter(|(span, _)| last.is_none_or(|last| last.span != *span))
            .count();
        for (span, changes) in returns.found {
            // Reported only where a condition deciding it is proven to change.
            if !changes {
                continue;
            }
            if last.is_none_or(|last| last.span != span) {
                let suggestions = if early == 1 {
                    self.props(component);
                    self.guard(statements, last, span, scope, &evidence)
                } else {
                    Vec::new()
                };
                self.found.push((span, EARLY, suggestions));
            }
        }
        let Some(argument) = last.and_then(|last| last.argument.as_ref()) else {
            return;
        };
        let suggestions = match argument {
            // The first test is evaluated whenever the return is; a later one only when the
            // tests before it are falsy, which nothing proves of a test that does not change.
            Expression::ConditionalExpression(conditional) => {
                if !evidence.decides(&conditional.test) {
                    return;
                }
                let mut tests = vec![&conditional.test];
                let mut next = &conditional.alternate;
                while let Expression::ConditionalExpression(inner) = next {
                    tests.push(&inner.test);
                    next = &inner.alternate;
                }
                if evidence.stale(&tests) {
                    Vec::new()
                } else {
                    self.props(component);
                    self.conditional(conditional, scope)
                }
            }
            Expression::LogicalExpression(logical) => {
                if !evidence.decides(&logical.left) {
                    return;
                }
                if evidence.stale(&[&logical.left]) {
                    Vec::new()
                } else {
                    self.props(component);
                    self.logical(logical, scope)
                }
            }
            _ => return,
        };
        self.found.push((argument.span(), CONDITIONAL, suggestions));
    }

    /// Reads the component's props objects into [`Scan::props`], once a fix is to be built:
    /// only when the props' type is proven not a union ([`not_a_union`]). A union's members are
    /// told apart by testing one prop (`props.ok ? props.value : props.error`), which narrows
    /// the props object, so then it is narrowed like any other object (#124).
    fn props(&mut self, component: ComponentFn<'_, 'a>) {
        if self.props_read {
            return;
        }
        self.props_read = true;
        if !not_a_union(self.cx, component) {
            return;
        }
        // The props premise's objects, not the captures' (`CheckCx::captures`): those are
        // empty where the module may be opaque, which changes nothing about types.
        let mut props: Vec<SymbolId> = solid_semantic::snapshots::props_objects(
            component.params(),
            component.statements(),
            self.cx,
        )
        .iter()
        .map(|object| object.symbol)
        .collect();
        props.sort_unstable();
        self.props = props;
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
        if guard.alternate.is_some() || evidence.stale(&[&guard.test]) {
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

    fn logical(&self, logical: &LogicalExpression<'a>, scope: Option<ScopeId>) -> Vec<Suggestion> {
        let mut suggestions = Vec::new();
        if logical.operator == LogicalOperator::And
            && never_function(&logical.right)
            && !narrowed_in(
                self.cx,
                &self.props,
                self.body,
                &[&logical.left],
                &[&logical.right],
            )
            && let Some(built_ins) = self.built_ins(scope, &["Show"])
        {
            let tag = &built_ins.tags[0];
            suggestions.push(Suggestion::new(
                "Render it with <Show>",
                built_ins.edits(Edit::new(
                    logical.span,
                    format!(
                        "<{tag} when={{{}}}>{}</{tag}>",
                        self.cx.text(&logical.left),
                        self.child(&logical.right)
                    ),
                )),
            ));
        }
        suggestions.push(self.fragment_of(logical.span));
        suggestions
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
    /// `x || FORCE`, `[s()]`, a folded `const`), and [`Evidence::changes`].
    fn decides(&self, test: &Expression<'_>) -> bool {
        self.settled(test).is_none() && self.changes(test)
    }

    /// Whether `expression`'s value is proven able to change: it reads, whenever it is
    /// evaluated, a source that changes. The evaluation fact's `Reruns::Yes` (an accessor's,
    /// a memo's or a store's read that changes, `CheckCx::reruns`); or, through the operators,
    /// members, calls and literals evaluated whenever the expression is (not a logical's right
    /// or a conditional's branch the constants do not select, nothing after a `?.`, nothing
    /// inside a function), a member of one of the component's props objects not proven
    /// constant at every render site (the props premise, `CheckCx::props_member_constant`), a
    /// snapshot (`Captures::snapshot`: a `const` holding such a read once; not one a type
    /// decides, of a computed source that does not change, or of props constant at every site,
    /// `CheckCx::snapshot_constant`), or a local the props parameter's pattern binds at a key
    /// not constant at every render site. The props premise does not hold of a function only
    /// ever called directly with primitives. One walk of the expression.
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
        if self.changing_read(expression) {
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
            ) && self.changing_read(node)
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
                Expression::SequenceExpression(sequence) => {
                    work.extend(sequence.expressions.iter())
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
                            if accessor
                                .reference_id
                                .get()
                                .and_then(|reference| {
                                    cx.facts.scoping.get_reference(reference).symbol_id()
                                })
                                .is_some_and(|symbol| match cx.calls().tracked(symbol) {
                                    Some(Tracked::Accessor) => cx.calls().changes(symbol),
                                    Some(Tracked::Memo) => self.memo_changes(symbol),
                                    _ => false,
                                }) =>
                        {
                            return true;
                        }
                        _ => {}
                    }
                }
                Expression::CallExpression(call) => {
                    work.push(&call.callee);
                    work.extend(call.arguments.iter().map(|argument| match argument {
                        Argument::SpreadElement(spread) => &spread.argument,
                        argument => argument.to_expression(),
                    }));
                }
                Expression::ChainExpression(chain) => {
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
                    if self.props_member(member) {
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
        false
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
    /// evaluation fact's `Reruns::Yes`, but a memo's call only when its value is shown to change
    /// ([`Evidence::memo_changes`]: a memo that re-runs to the same value, `createMemo(() => {
    /// s(); return "x"; })`, changes nothing, as `Captures` holds of a snapshot of it; #149).
    fn changing_read(&self, expression: &Expression<'_>) -> bool {
        match self.cx.reruns(expression) {
            Reruns::Yes(evidence) if evidence.kind == Tracked::Memo => {
                self.memo_changes(evidence.symbol)
            }
            Reruns::Yes(_) => true,
            _ => false,
        }
    }

    /// Whether `test`, an `if`'s test, is as a whole one direct read of a plain signal that
    /// never changes though its setter is named ([`solid_semantic::calls::Calls::narrowed`]:
    /// no use of the setter that can run may write another value, #162): `a()`, `!a()`, or
    /// `a() === literal` / `a() !== literal` (strict: no coercion runs code), through
    /// parentheses and TypeScript's wrappers. Nothing else is read beside or behind it, so
    /// the test decides the same way on every run. Only the test as a whole: an operand of a
    /// larger test keeps the evaluation fact's answer, since a read it decides may change
    /// (#166).
    fn narrowed_read(&self, test: &Expression<'_>) -> bool {
        let cx = self.cx;
        let mut node = super::unwrap_ts(test);
        loop {
            match node {
                Expression::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::LogicalNot =>
                {
                    node = super::unwrap_ts(&unary.argument);
                }
                Expression::BinaryExpression(binary)
                    if matches!(
                        binary.operator,
                        BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                    ) =>
                {
                    let (left, right) = (
                        super::unwrap_ts(&binary.left),
                        super::unwrap_ts(&binary.right),
                    );
                    node = if primitive_literal(right) {
                        left
                    } else if primitive_literal(left) {
                        right
                    } else {
                        return false;
                    };
                    break;
                }
                _ => break,
            }
        }
        let Expression::CallExpression(call) = node else {
            return false;
        };
        if call.optional || !call.arguments.is_empty() {
            return false;
        }
        let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
            return false;
        };
        let calls = cx.calls();
        callee
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| {
                calls.tracked(symbol) == Some(Tracked::Accessor) && calls.narrowed(symbol)
            })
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
                if let Some(truthy) = settled_at(self.cx, init, SETTLED_DEPTH, Some(&settled)) {
                    settled.insert(symbol, truthy);
                }
            }
            settled
        })
    }

    /// [`settled_at`], through the component's `const`s ([`Evidence::truthiness`]).
    fn settled(&self, test: &Expression<'_>) -> Option<bool> {
        settled_at(self.cx, test, SETTLED_DEPTH, Some(self.truthiness()))
    }

    fn aliases(&self) -> &FxHashMap<SymbolId, bool> {
        self.aliases.get_or_init(|| {
            let found = self.consts();
            let captures = self.captures();
            let mut decided = FxHashMap::default();
            for &(symbol, init) in found {
                if captures.snapshot(symbol).is_some() {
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
        if !snapshot.candidates.is_empty() {
            return false;
        }
        if let Some(computed) = snapshot.pending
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
/// one at its top level, an `if` with an `else` whose branches both do. Followed
/// [`SETTLED_DEPTH`] deep (past it: not known to).
fn always_abrupt(statement: &Statement<'_>) -> bool {
    always_abrupt_at(statement, SETTLED_DEPTH)
}

fn always_abrupt_at(statement: &Statement<'_>, depth: usize) -> bool {
    solid_kernel::work::tick();
    let Some(depth) = depth.checked_sub(1) else {
        return false;
    };
    match statement {
        Statement::ReturnStatement(_) | Statement::ThrowStatement(_) => true,
        Statement::BlockStatement(block) => block
            .body
            .iter()
            .any(|statement| always_abrupt_at(statement, depth)),
        Statement::IfStatement(guard) => {
            guard
                .alternate
                .as_ref()
                .is_some_and(|alternate| always_abrupt_at(alternate, depth))
                && always_abrupt_at(&guard.consequent, depth)
        }
        // A finalizer that does, or a block and a handler that both do.
        Statement::TryStatement(attempt) => {
            let all = |body: &[Statement<'_>]| {
                body.iter()
                    .any(|statement| always_abrupt_at(statement, depth))
            };
            attempt
                .finalizer
                .as_ref()
                .is_some_and(|finalizer| all(&finalizer.body))
                || (all(&attempt.block.body)
                    && attempt
                        .handler
                        .as_ref()
                        .is_none_or(|handler| all(&handler.body.body)))
        }
        _ => false,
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
fn settled_at(
    cx: &CheckCx<'_, '_>,
    test: &Expression<'_>,
    depth: usize,
    bindings: Option<&FxHashMap<SymbolId, bool>>,
) -> Option<bool> {
    solid_kernel::work::tick();
    let test = super::unwrap_ts(test.without_parentheses());
    if let Some(truthy) = cx.values().of(&cx.facts.scoping, test).truthy() {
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
    let at = |node: &Expression<'_>| settled_at(cx, node, depth, bindings);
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

/// Whether the type of `component`'s props is proven not a union, so that testing a prop's
/// truthiness narrows only that prop (`props.open && …props.children`): a file TypeScript does
/// not check (`CheckCx::type_scope`), or the props parameter's written type is an object type
/// literal, an interface of the module, or an intersection of these; with no type written, a
/// `function` declaration in a TypeScript file (no contextual type: `any`). Anything else (a
/// type alias, an imported or generic type, `Component<P>` typing an arrow) may be a union.
fn not_a_union(cx: &CheckCx<'_, '_>, component: ComponentFn<'_, '_>) -> bool {
    let Some(parameter) = component.params().items.first() else {
        return true;
    };
    let proven = match &parameter.type_annotation {
        Some(annotation) => object_type(cx, &annotation.type_annotation),
        // No type written: `any` for a plain parameter of a `function` declaration (no
        // contextual type). A default gives the parameter the default's type, a union maybe.
        None => {
            cx.module.program.source_type.is_typescript()
                && matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
                && parameter.initializer.is_none()
                && matches!(component, ComponentFn::Function(function) if function.is_declaration())
        }
    };
    proven || cx.type_scope() == crate::types::TypeScope::Unchecked
}

/// The type aliases [`object_type`] follows for one answer, at most (an alias chain, or a
/// cycle, longer than that is not followed).
const ALIAS_STEPS: usize = 8;

/// `ty` is an object type: a type literal, an interface of the module (by its binding), a type
/// alias written at the module's top level whose type is one, or an intersection of these.
fn object_type(cx: &CheckCx<'_, '_>, ty: &TSType<'_>) -> bool {
    let program = &cx.module.program;
    let scoping = &cx.facts.scoping;
    let mut aliases = 0;
    let mut work = vec![ty];
    while let Some(ty) = work.pop() {
        solid_kernel::work::tick();
        match ty {
            TSType::TSTypeLiteral(_) => {}
            TSType::TSParenthesizedType(inner) => work.push(&inner.type_annotation),
            TSType::TSIntersectionType(intersection) => work.extend(intersection.types.iter()),
            TSType::TSTypeReference(reference) if reference.type_arguments.is_none() => {
                let TSTypeName::IdentifierReference(name) = &reference.type_name else {
                    return false;
                };
                let Some(symbol) = name
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                else {
                    return false;
                };
                let flags = scoping.symbol_flags(symbol);
                if flags.is_interface() {
                    continue;
                }
                if !flags.is_type_alias() || aliases == ALIAS_STEPS {
                    return false;
                }
                aliases += 1;
                // The top-level statement holding the alias's name, found by its span (the
                // statements are in source order): no walk of the module.
                let span = scoping.symbol_span(symbol);
                let body = &program.body;
                let at = body.partition_point(|statement| statement.span().end <= span.start);
                let alias = match body.get(at) {
                    Some(Statement::TSTypeAliasDeclaration(alias)) => Some(&**alias),
                    Some(Statement::ExportDeclaration(export)) => match &export.declaration {
                        Declaration::TSTypeAliasDeclaration(alias) => Some(&**alias),
                        _ => None,
                    },
                    _ => None,
                };
                match alias {
                    Some(alias) if alias.id.span == span && alias.type_parameters.is_none() => {
                        work.push(&alias.type_annotation);
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
    }
    true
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
    evidence: &'n Evidence<'s, 'c, 'a, 'f>,
}

impl Returns<'_, '_, '_, '_, '_> {
    /// Whether a return of `statement` (not of a function inside it) returns a conditional or
    /// logical expression (`?:`, `&&`, `||`, `??`) that [`Evidence::changes`] holds.
    fn changing_choice(&self, statement: &Statement<'_>) -> bool {
        struct Choices<'n, 's, 'c, 'a, 'f> {
            evidence: &'n Evidence<'s, 'c, 'a, 'f>,
            found: bool,
        }
        impl<'a> Visit<'a> for Choices<'_, '_, '_, '_, '_> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }
            fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
                if let Some(argument) = &statement.argument
                    && matches!(
                        super::unwrap_ts(argument.without_parentheses()),
                        Expression::ConditionalExpression(_) | Expression::LogicalExpression(_)
                    )
                    && self.evidence.changes(argument)
                {
                    self.found = true;
                }
            }
            fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
            fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
            fn visit_class(&mut self, _: &Class<'a>) {}
        }
        let mut choices = Choices {
            evidence: self.evidence,
            found: false,
        };
        choices.visit_statement(statement);
        choices.found
    }

    fn condition(&mut self, changes: bool, walk: impl FnOnce(&mut Self)) {
        self.conditions.push(changes);
        walk(self);
        self.conditions.pop();
    }
}

impl<'a> Visit<'a> for Returns<'_, '_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        let changes = self.conditions.iter().any(|changes| *changes);
        self.found.push((statement.span, changes));
        walk::walk_return_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.visit_expression(&statement.test);
        let truthy = self.evidence.settled(&statement.test);
        // A narrowed test decides the same way on every run, so its branch runs as plain code,
        // unless a return there is itself a conditional or logical choice that may change:
        // only the early return's report covers that stale choice (review of #166, round 4).
        let changes = truthy.is_none()
            && self.evidence.changes(&statement.test)
            && !(self.evidence.narrowed_read(&statement.test)
                && !self.changing_choice(&statement.consequent)
                && !statement
                    .alternate
                    .as_ref()
                    .is_some_and(|alternate| self.changing_choice(alternate)));
        self.condition(changes, |this| {
            if truthy != Some(false) {
                this.visit_statement(&statement.consequent);
            }
            if let Some(alternate) = &statement.alternate
                && truthy != Some(true)
            {
                this.visit_statement(alternate);
            }
        });
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        // The discriminant decides only against a `case` test: `default` alone always runs.
        let changes = statement.cases.iter().any(|case| case.test.is_some())
            && self.evidence.changes(&statement.discriminant);
        self.condition(changes, |this| walk::walk_switch_statement(this, statement));
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A finalizer that always completes abruptly replaces whatever the block or the
        // handler returned: their returns never decide what the component returns.
        if let Some(finalizer) = &statement.finalizer
            && finalizer.body.iter().any(always_abrupt)
        {
            self.visit_block_statement(finalizer);
            return;
        }
        walk::walk_try_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        let changes = statement
            .test
            .as_ref()
            .is_some_and(|test| self.evidence.changes(test));
        self.condition(changes, |this| walk::walk_for_statement(this, statement));
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        let changes = self.evidence.changes(&statement.right);
        self.condition(changes, |this| walk::walk_for_in_statement(this, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        // An array literal of plain elements runs the body as many times whatever they hold.
        let fixed = matches!(super::unwrap_ts(&statement.right), Expression::ArrayExpression(array)
        if array.elements.iter().all(|element| {
            !matches!(element, ArrayExpressionElement::SpreadElement(_))
        }));
        let changes = !fixed && self.evidence.changes(&statement.right);
        self.condition(changes, |this| walk::walk_for_of_statement(this, statement));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        let changes = self.evidence.changes(&statement.test);
        self.condition(changes, |this| walk::walk_while_statement(this, statement));
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        // The body's first pass runs whatever the test: a return the test alone decides is
        // reached on the first pass, or after the test was read as it is then.
        self.condition(false, |this| walk::walk_do_while_statement(this, statement));
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

/// What a reference names: a binding, a global by name, or `this`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Root<'a> {
    Symbol(SymbolId),
    Global(&'a str),
    This,
}

/// A reference TypeScript can narrow: an identifier or `this`, then static members
/// (`props.icon`, `a?.["b"]`).
#[derive(Clone, PartialEq, Eq)]
struct Path<'a> {
    root: Root<'a>,
    members: Vec<&'a str>,
}

fn root<'a>(cx: &CheckCx<'_, 'a>, identifier: &IdentifierReference<'a>) -> Root<'a> {
    match identifier
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
    {
        Some(symbol) => Root::Symbol(symbol),
        None => Root::Global(identifier.name.as_str()),
    }
}

/// `node` as a [`Path`], when it is one. One step per member, no recursion.
fn path<'a>(cx: &CheckCx<'_, 'a>, node: &Expression<'a>) -> Option<Path<'a>> {
    let mut members = Vec::new();
    let mut node = node;
    loop {
        solid_kernel::work::tick();
        let member = match super::unwrap_ts(node) {
            Expression::Identifier(identifier) => {
                members.reverse();
                return Some(Path {
                    root: root(cx, identifier),
                    members,
                });
            }
            Expression::ThisExpression(_) => {
                members.reverse();
                return Some(Path {
                    root: Root::This,
                    members,
                });
            }
            Expression::ChainExpression(chain) => chain.expression.member_expression()?,
            node => node.as_member_expression()?,
        };
        members.push(member.static_property_name()?.as_str()?);
        node = member.object();
    }
}

/// The [`Path`]s an expression reads, each at its longest (`a.b.c`, not `a` and `a.b` too),
/// functions inside it included.
struct Reads<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    found: Vec<Path<'a>>,
    /// Reading a test: a call's result is never narrowed (it is no reference), only its
    /// arguments (a type guard's, `isX(x)`) and a method's object (`this is X`:
    /// `shape.isCircle()` narrows `shape`).
    test: bool,
    /// In a test, the members compared with a literal (`x.kind === "a"`): a discriminant.
    compared: Vec<Path<'a>>,
    /// The component's props objects whose type is proven not a union ([`narrowed_in`]).
    props: &'s [SymbolId],
}

impl<'a> Reads<'_, '_, 'a> {
    fn jsx_member(&mut self, member: &JSXMemberExpression<'a>) -> Option<Path<'a>> {
        let mut members = vec![member.property.name.as_str()];
        let mut object = &member.object;
        let root = loop {
            solid_kernel::work::tick();
            match object {
                JSXMemberExpressionObject::IdentifierReference(identifier) => {
                    break root(self.cx, identifier);
                }
                JSXMemberExpressionObject::MemberExpression(inner) => {
                    members.push(inner.property.name.as_str());
                    object = &inner.object;
                }
                JSXMemberExpressionObject::ThisExpression(_) => break Root::This,
            }
        };
        members.reverse();
        Some(Path { root, members })
    }
}

impl<'a> Visit<'a> for Reads<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, node: &Expression<'a>) {
        match path(self.cx, node) {
            Some(path) => self.found.push(path),
            None => walk::walk_expression(self, node),
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.test {
            return walk::walk_call_expression(self, call);
        }
        match path(self.cx, &call.callee) {
            // A method may be a `this is X` guard: its object is narrowed.
            Some(mut method) if !method.members.is_empty() => {
                method.members.pop();
                // Not a props object proven not a union: a guard narrows a union only.
                if !(method.members.is_empty()
                    && matches!(method.root, Root::Symbol(symbol)
                        if self.props.binary_search(&symbol).is_ok()))
                {
                    self.found.push(method);
                }
            }
            Some(_) => {}
            None => self.visit_expression(&call.callee),
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if self.test && binary.operator.is_equality() {
            for (side, other) in [(&binary.left, &binary.right), (&binary.right, &binary.left)] {
                if literal(other)
                    && let Some(path) = path(self.cx, side)
                    && !path.members.is_empty()
                {
                    self.compared.push(path);
                }
            }
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        self.found.push(Path {
            root: root(self.cx, identifier),
            members: Vec::new(),
        });
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        match self.jsx_member(member) {
            Some(path) => self.found.push(path),
            None => walk::walk_jsx_member_expression(self, member),
        }
    }
}

/// The paths a set of tests narrows, as a trie of their members by root: a read overlaps a
/// narrowed path (one is the other or a member of it) when its walk down the trie meets the
/// end of a narrowed path, or ends on a node some narrowed path goes through. Each insertion
/// and each question costs the path's length (no comparison with every narrowed path: #161
/// S6). The locals narrowed whole, by their declaration, for [`Narrowed::reads`]' destructured
/// siblings.
#[derive(Default)]
struct Narrowed<'a> {
    roots: FxHashMap<Root<'a>, u32>,
    children: FxHashMap<(u32, &'a str), u32>,
    /// Whether each node ends a narrowed path.
    ends: Vec<bool>,
    /// For each declaration holding a narrowed local: one such local, and whether another one
    /// of the same declaration is narrowed too.
    locals: FxHashMap<NodeId, (SymbolId, bool)>,
}

impl<'a> Narrowed<'a> {
    fn node(&mut self) -> u32 {
        self.ends.push(false);
        u32::try_from(self.ends.len() - 1).expect("fewer nodes than u32::MAX")
    }

    fn insert(&mut self, cx: &CheckCx<'_, 'a>, path: &Path<'a>) {
        let mut node = match self.roots.get(&path.root) {
            Some(&node) => node,
            None => {
                let node = self.node();
                self.roots.insert(path.root, node);
                node
            }
        };
        for member in &path.members {
            solid_kernel::work::tick();
            node = match self.children.get(&(node, *member)) {
                Some(&child) => child,
                None => {
                    let child = self.node();
                    self.children.insert((node, *member), child);
                    child
                }
            };
        }
        self.ends[node as usize] = true;
        if let (Root::Symbol(symbol), true) = (path.root, path.members.is_empty()) {
            let declaration = cx.facts.scoping.symbol_declaration(symbol);
            self.locals
                .entry(declaration)
                .and_modify(|(first, more)| *more |= *first != symbol)
                .or_insert((symbol, false));
        }
    }

    /// Whether `read` overlaps a narrowed path, or is rooted at another local of the
    /// declaration that holds a narrowed one (`const { kind, payload } = action`: TypeScript
    /// narrows every local of a destructured discriminated union by a test of one of them).
    fn reads(&self, cx: &CheckCx<'_, 'a>, read: &Path<'a>) -> bool {
        if let Root::Symbol(symbol) = read.root
            && let Some(&(first, more)) = self
                .locals
                .get(&cx.facts.scoping.symbol_declaration(symbol))
            && (more || first != symbol)
        {
            return true;
        }
        let Some(&(mut node)) = self.roots.get(&read.root) else {
            return false;
        };
        for member in &read.members {
            solid_kernel::work::tick();
            if self.ends[node as usize] {
                return true;
            }
            match self.children.get(&(node, *member)) {
                Some(&child) => node = child,
                None => return false,
            }
        }
        // The read's whole path is in the trie: a narrowed path ends there or goes through it.
        true
    }
}

/// The aliases a test is followed through ([`narrowed_in`]), at most: TypeScript follows five.
const ALIASES: usize = 8;

/// What a `const` a test reads holds, for TypeScript's narrowing through an aliased condition
/// (`const none = !props.user; none ? … : props.user.name`, TS 4.4).
enum Alias<'b, 'a> {
    /// Not a `const` declared by a plain name: nothing aliased (a destructured local is
    /// [`Narrowed`]'s sibling case).
    None,
    Init(&'b Expression<'a>),
    /// A `const` declared where it is not looked for: it may alias a condition.
    Unknown,
}

/// The initializer of the `const` `symbol`, found by its span among the component's own
/// statements (`body`) or the module's: the statement holding it by binary search (statements
/// are in source order), then its declarators. No walk.
fn alias<'b, 'a>(
    cx: &CheckCx<'_, 'a>,
    body: &'b [Statement<'a>],
    module: &'b [Statement<'a>],
    symbol: SymbolId,
) -> Alias<'b, 'a> {
    let scoping = &cx.facts.scoping;
    if !scoping.symbol_flags(symbol).is_const_variable() {
        return Alias::None;
    }
    let span = scoping.symbol_span(symbol);
    for statements in [body, module] {
        let at = statements.partition_point(|statement| statement.span().end <= span.start);
        let declaration = match statements.get(at) {
            Some(Statement::VariableDeclaration(declaration)) => &**declaration,
            Some(Statement::ExportDeclaration(export)) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) => &**declaration,
                _ => continue,
            },
            _ => continue,
        };
        for declarator in &declaration.declarations {
            solid_kernel::work::tick();
            if declarator.span.start > span.start || declarator.span.end < span.end {
                continue;
            }
            return match (&declarator.id, &declarator.init) {
                (BindingPattern::BindingIdentifier(id), Some(init)) if id.span == span => {
                    Alias::Init(init)
                }
                _ => Alias::None,
            };
        }
    }
    Alias::Unknown
}

/// Whether TypeScript's narrowing by `tests` may reach a read in `branches`. In
/// `<Show when={x}>{x.y}</Show>` the child is no longer behind the condition for TypeScript (it
/// is a JSX child of a component, typed alone), so `x` is no longer narrowed there, where the
/// conditional kept in a fragment, `<>{x ? x.y : null}</>`, still narrows it (#124).
///
/// A test narrows each reference it reads ([`Path`]: `x`, `props.icon`, `r.kind`; a call's result
/// is none, its arguments are: a type guard's; a method's object: a `this is X` guard's), and
/// the object holding a member it reads when that member may be a discriminant: compared with
/// a literal (`r.kind === "a"`), or tested at all, except on the component's props objects
/// (`props`: those whose type is proven not a union, [`not_a_union`]; `props.open &&
/// …props.children`). A `const` the test reads is followed to its initializer, which
/// narrows as the test would (TypeScript's aliased conditions); one not found among the
/// component's or the module's statements, or past [`ALIASES`], withholds the fix. A branch that
/// reads one of these, a member of it or what holds it (`<C {...props} />`), or another local
/// of the destructuring that declared a narrowed one ([`Narrowed::reads`]), is narrowed there;
/// so is a later test of a chain (each `<Match when>` is typed alone). Linear in what the tests
/// and branches read.
fn narrowed_in<'a>(
    cx: &CheckCx<'_, 'a>,
    props: &[SymbolId],
    body: &[Statement<'a>],
    tests: &[&Expression<'a>],
    branches: &[&Expression<'a>],
) -> bool {
    let module = &cx.module.program.body[..];
    let mut reads = Reads {
        cx,
        found: Vec::new(),
        test: true,
        compared: Vec::new(),
        props,
    };
    let mut narrowed = Narrowed::default();
    let mut followed: Vec<SymbolId> = Vec::new();
    for (at, test) in tests.iter().enumerate() {
        // Each `<Match when>` is typed alone too: a later test loses what the earlier ones
        // narrowed (`!props.user ? … : props.user.admin ? …`).
        if at > 0 && reads_narrowed(cx, &mut reads, &narrowed, test) {
            return true;
        }
        reads.test = true;
        reads.found.clear();
        reads.compared.clear();
        let mut pending = vec![*test];
        while let Some(expression) = pending.pop() {
            let start = reads.found.len();
            reads.visit_expression(expression);
            for read in &reads.found[start..] {
                let Root::Symbol(symbol) = read.root else {
                    continue;
                };
                if !read.members.is_empty() || followed.contains(&symbol) {
                    continue;
                }
                match alias(cx, body, module, symbol) {
                    Alias::None => {}
                    Alias::Unknown => return true,
                    Alias::Init(init) => {
                        if followed.len() == ALIASES {
                            return true;
                        }
                        followed.push(symbol);
                        pending.push(init);
                    }
                }
            }
        }
        let found = std::mem::take(&mut reads.found);
        let compared = std::mem::take(&mut reads.compared);
        let object = |path: &Path<'a>| Path {
            root: path.root,
            members: path.members[..path.members.len() - 1].to_vec(),
        };
        for path in &found {
            solid_kernel::work::tick();
            // `x !== undefined` narrows `x`, not `undefined`.
            if !(path.members.is_empty()
                && matches!(path.root, Root::Global("undefined" | "NaN" | "Infinity")))
            {
                narrowed.insert(cx, path);
            }
            // The object of a member tested may be told apart by it (not the props objects').
            if !path.members.is_empty()
                && !matches!(path.root, Root::Symbol(symbol)
                    if path.members.len() == 1 && props.binary_search(&symbol).is_ok())
            {
                narrowed.insert(cx, &object(path));
            }
        }
        // A member compared with a literal is a discriminant, on the props objects too.
        for path in &compared {
            solid_kernel::work::tick();
            narrowed.insert(cx, &object(path));
        }
    }
    branches
        .iter()
        .any(|branch| reads_narrowed(cx, &mut reads, &narrowed, branch))
}

/// Whether `node` reads what is [`Narrowed`].
fn reads_narrowed<'a>(
    cx: &CheckCx<'_, 'a>,
    reads: &mut Reads<'_, '_, 'a>,
    narrowed: &Narrowed<'a>,
    node: &Expression<'a>,
) -> bool {
    reads.test = false;
    reads.found.clear();
    reads.visit_expression(node);
    let found = reads.found.iter().any(|read| narrowed.reads(cx, read));
    reads.found.clear();
    found
}

/// Whether `node` is a primitive literal written as such: a boolean, a number, a string,
/// `null`, a big integer (no template: its expressions run).
fn primitive_literal(node: &Expression<'_>) -> bool {
    matches!(
        node,
        Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
    )
}

/// A literal a discriminant is compared with: a string, number, boolean, `null` or `undefined`.
fn literal(node: &Expression<'_>) -> bool {
    match super::unwrap_ts(node) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::Identifier(identifier) => identifier.name == "undefined",
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        _ => false,
    }
}
