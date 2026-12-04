//! `solid/components-return-once`: an early return, or a conditional return, in a component
//! (eslint-plugin-solid's `components-return-once`).
//!
//! A component runs once: which branch it returned is never decided again. A condition inside
//! the JSX is (the compiler memoizes it: a `<Show>`, or a conditional in a fragment). Each early
//! `return` is reported; a final `return cond ? a : b`, `return cond && a` or `return a || b` is
//! reported with fixes that move the condition into JSX: always a fragment around it
//! (`<>{cond ? a : b}</>`, same rendering, now reactive), and `<Show>` or `<Switch>`/`<Match>`
//! when those names can render the runtime's built-ins there (`CheckCx::built_ins_for_fix`: the
//! fix imports one the file does not, so TypeScript resolves it too) and every branch they make a child is
//! never a function ([`never_function`]: a function child is a render callback, called with the
//! condition's accessor, where the returned function is called with no argument). An early return is fixed the same way
//! when it is a guard: the only one, `if (cond) return a;` (no `else`, nothing else in it)
//! written directly before a final `return b;` that is not conditional itself, so nothing runs
//! between them: the pair becomes `return <Show when={cond} fallback={b}>a</Show>;` or
//! `return <>{cond ? a : b}</>;`. Any other early return has no fix (what runs between it and
//! the final return would run conditionally in the original).
//!
//! Not reported: a return decided by conditions whose value never changes (the evaluation
//! fact's `Reruns::No(Settled::Constant)`, `CheckCx::reruns`: `typeof window`, `isServer`, a
//! `const` literal, a member of closed data nothing writes, an imported `const` a project host's
//! module summaries prove; or the build's environment, `import.meta.env.NAME` or a `const`
//! holding it (imported too: `CheckCx::environment`), or a member of the component's props
//! object (the parameter, an alias, `merge`/`omit` of it) at a key constant at every render
//! site (the per-prop constancy fact, `CheckCx::props_member_constant`: a component only this
//! module's tags render, each passing a constant, text children or nothing there, no spread;
//! asked last, of a leaf nothing else decides), and `!`, `&&`, `||`, `??` and comparisons
//! over these: [`never_changes`]), an early return inside `if`s only, each test such a condition, or a final
//! conditional whose every test (a ternary chain's, a logical's left) is one. There is no other
//! branch to decide: moved into JSX, the condition would be read once too (a runtime oracle saw
//! the same DOM both ways). A loop, a `switch` or a `try` around an early return decides at run
//! time, so it is reported as before.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Edit, Span, Suggestion};

use crate::built_ins::BuiltIns;
use crate::{Check, CheckCx, ComponentFn, Visits};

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
}

impl<'a> Scan<'_, '_, 'a> {
    fn component(
        &mut self,
        component: ComponentFn<'_, 'a>,
        statements: &[Statement<'a>],
        scope: Option<ScopeId>,
    ) {
        // The last statement that is not a declaration (they hoist), when it is a return.
        let last = statements
            .iter()
            .rev()
            .find(|statement| statement.as_declaration().is_none())
            .and_then(|statement| match statement {
                Statement::ReturnStatement(statement) => Some(&**statement),
                _ => None,
            });
        let cx = self.cx;
        let never_changes = |test: &Expression<'_>| never_changes(cx, component, test);
        let mut returns = Returns {
            found: Vec::new(),
            conditions: Vec::new(),
            never_changes: &never_changes,
        };
        for statement in statements {
            returns.visit_statement(statement);
        }
        let early = returns
            .found
            .iter()
            .filter(|(span, _)| last.is_none_or(|last| last.span != *span))
            .count();
        for (span, decided_once) in returns.found {
            // Behind conditions that never change, the branch taken is the only one there is.
            if decided_once {
                continue;
            }
            if last.is_none_or(|last| last.span != span) {
                let suggestions = if early == 1 {
                    self.guard(statements, last, span, scope)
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
            Expression::ConditionalExpression(conditional) => {
                let mut tests = vec![&conditional.test];
                let mut next = &conditional.alternate;
                while let Expression::ConditionalExpression(inner) = next {
                    tests.push(&inner.test);
                    next = &inner.alternate;
                }
                if tests.into_iter().all(&never_changes) {
                    return;
                }
                self.conditional(conditional, scope)
            }
            Expression::LogicalExpression(logical) => {
                if never_changes(&logical.left) {
                    return;
                }
                self.logical(logical, scope)
            }
            _ => return,
        };
        self.found.push((argument.span(), CONDITIONAL, suggestions));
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
        if guard.alternate.is_some() {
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
        if let Some(built_ins) = self.built_ins(scope, &["Show"]) {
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
            if conditions
                .iter()
                .all(|(_, consequent)| never_function(consequent))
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

/// Whether `test`'s value is the same whenever the component runs: the evaluation fact's
/// `Settled::Constant` (FACTS2 E), or `!`, `&&`, `||`, `??` and comparisons (`===`, `!==`, and
/// `==`/`!=` with a `null` side: no conversion) over operands that are such tests or reads of the
/// build's environment: `import.meta.env.NAME`, or a `const` holding one, local or imported
/// (`solid_semantic::origins::environment_read`, `CheckCx::environment`). The bundler gives
/// each one value per build; nothing at run time decides it again.
fn never_changes(
    cx: &CheckCx<'_, '_>,
    component: ComponentFn<'_, '_>,
    test: &Expression<'_>,
) -> bool {
    if cx.reruns(test).constant() {
        return true;
    }
    // One walk of this test alone: each `if`'s test is walked once, so the rule stays linear (a
    // scan of the whole source here, per test, made nested `if`s quadratic by instructions).
    let mut work = vec![test];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        let expression = expression.without_parentheses();
        let expression = match expression {
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => expression,
        };
        match expression {
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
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
                ) || (matches!(
                    binary.operator,
                    BinaryOperator::Equality | BinaryOperator::Inequality
                ) && (binary.left.is_null() || binary.right.is_null())) =>
            {
                work.push(&binary.left);
                work.push(&binary.right);
            }
            _ if solid_semantic::origins::environment_read(expression) => {}
            Expression::Identifier(identifier)
                if identifier
                    .reference_id
                    .get()
                    .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                    .is_some_and(|symbol| cx.environment(symbol)) => {}
            _ if cx.reruns(expression).constant() => {}
            // Last, the props premise: a member of one of the component's props objects, at a
            // key constant at every render site (`CheckCx::props_member_constant`).
            Expression::StaticMemberExpression(member) if constant_prop(cx, component, member) => {}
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

/// Whether `member` reads one of `component`'s props objects (the parameter, an alias,
/// `merge`/`omit` of it) at a key that is constant at every render site.
fn constant_prop(
    cx: &CheckCx<'_, '_>,
    component: ComponentFn<'_, '_>,
    member: &StaticMemberExpression<'_>,
) -> bool {
    let Expression::Identifier(object) = &member.object else {
        return false;
    };
    let Some(symbol) = object
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
    else {
        return false;
    };
    if !cx
        .calls()
        .function(component.node_id())
        .is_some_and(|id| cx.renders_alone(id))
    {
        return false;
    }
    let captures = cx.captures(component);
    captures
        .props()
        .binary_search_by_key(&symbol, |object| object.symbol)
        .is_ok()
        && cx.props_member_constant(component, &captures, symbol, &member.property.name)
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
/// whether it is decided once and for all: inside `if`s only (one at least), each test one
/// whose value never changes (`Settled::Constant`: `typeof window`, `isServer`, a `const`
/// literal). A loop, a `switch` or a `try` around it decides at run time.
struct Returns<'n> {
    found: Vec<(Span, bool)>,
    /// For each enclosing statement that decides whether the return runs: whether it never
    /// changes its mind.
    conditions: Vec<bool>,
    never_changes: &'n dyn Fn(&Expression<'_>) -> bool,
}

impl Returns<'_> {
    fn condition(&mut self, decided: bool, walk: impl FnOnce(&mut Self)) {
        self.conditions.push(decided);
        walk(self);
        self.conditions.pop();
    }
}

impl<'a> Visit<'a> for Returns<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        let decided_once = !self.conditions.is_empty() && self.conditions.iter().all(|c| *c);
        self.found.push((statement.span, decided_once));
        walk::walk_return_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.visit_expression(&statement.test);
        let decided = (self.never_changes)(&statement.test);
        self.condition(decided, |this| {
            this.visit_statement(&statement.consequent);
            if let Some(alternate) = &statement.alternate {
                this.visit_statement(alternate);
            }
        });
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.condition(false, |this| walk::walk_switch_statement(this, statement));
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        self.condition(false, |this| walk::walk_try_statement(this, statement));
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        self.condition(false, |this| walk::walk_for_statement(this, statement));
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.condition(false, |this| walk::walk_for_in_statement(this, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.condition(false, |this| walk::walk_for_of_statement(this, statement));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.condition(false, |this| walk::walk_while_statement(this, statement));
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.condition(false, |this| walk::walk_do_while_statement(this, statement));
    }

    fn visit_labeled_statement(&mut self, statement: &LabeledStatement<'a>) {
        self.condition(false, |this| walk::walk_labeled_statement(this, statement));
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}
