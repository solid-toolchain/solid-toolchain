//! The Solid built-ins the lowering generates (`<For>` for `@for`, `<Show>` for `@if`, `<Switch>`
//! and `<Match>` for `@switch` and `@else if`, `<Errored>` and `<Loading>` for `@try`, `<Dynamic>`
//! for `<{expr}>`) and the names it writes them under.
//!
//! A generated tag is a plain JSX tag, so the compile resolves it like an authored one: a binding
//! of the same name in scope captures it (`import { Show } from "./mine"`, a `Switch` prop), and
//! the build calls the user's component where the projection type-checks Solid's. When the module
//! binds a generated built-in's name anywhere (position-blind, like the compiler's other generated
//! names), the lowering writes that built-in under an alias no authored word takes (`_Show`) and
//! imports it from the module the compile imports built-ins from. Otherwise it writes the
//! built-in's own name, which the compile imports as it imports any built-in tag.

use std::cell::Cell;

use oxc_ast::ast::{BindingIdentifier, Program, Statement};
use oxc_ast_visit::{Visit, walk};

use crate::build::Builder;

/// The built-ins the lowering may generate, in import order.
const GENERATED: [&str; 7] = [
    "For", "Show", "Switch", "Match", "Errored", "Loading", "Dynamic",
];

/// The name the lowering writes each generated built-in under, and which aliases it used.
pub(crate) struct BuiltinTags {
    /// Per generated built-in, its alias when the module binds its name.
    aliases: [Option<String>; GENERATED.len()],
    /// Which aliases a generated tag was written under.
    used: Cell<[bool; GENERATED.len()]>,
}

impl BuiltinTags {
    /// The names for a module whose scaffold parse is `program` and whose text is `source`.
    pub(crate) fn new(program: &Program<'_>, source: &str) -> Self {
        let mut aliases = [const { None }; GENERATED.len()];
        // Most modules spell none of the names: no walk.
        if GENERATED
            .iter()
            .any(|name| crate::occurs_as_name(source, name))
        {
            let mut bound = BoundNames::default();
            bound.visit_program(program);
            for (index, name) in GENERATED.iter().enumerate() {
                if bound.0[index] {
                    aliases[index] = Some(crate::unused_name(source, &format!("_{name}")));
                }
            }
        }
        Self {
            aliases,
            used: Cell::new([false; GENERATED.len()]),
        }
    }

    /// The name to write a generated `built_in` tag under (recording the alias's use).
    pub(crate) fn name(&self, built_in: &'static str) -> &str {
        let index = index_of(built_in);
        match &self.aliases[index] {
            Some(alias) => {
                let mut used = self.used.get();
                used[index] = true;
                self.used.set(used);
                alias
            }
            None => built_in,
        }
    }

    /// Whether `name` is a generated `built_in` tag's name, without recording a use.
    pub(crate) fn is(&self, name: &str, built_in: &'static str) -> bool {
        name == self.aliases[index_of(built_in)]
            .as_deref()
            .unwrap_or(built_in)
    }

    /// `import { Show as _Show, … } from "<module_name>";` for the aliases used, generated (empty
    /// spans); `None` when none was.
    pub(crate) fn import<'a>(&self, ast: Builder<'a>, module_name: &str) -> Option<Statement<'a>> {
        let used = self.used.get();
        let specifiers = GENERATED
            .iter()
            .zip(&self.aliases)
            .zip(used)
            .filter_map(|((name, alias), used)| Some((*name, alias.as_deref().filter(|_| used)?)))
            .collect::<Vec<_>>();
        (!specifiers.is_empty()).then(|| ast.statement_import(&specifiers, module_name))
    }
}

fn index_of(built_in: &str) -> usize {
    GENERATED
        .iter()
        .position(|name| *name == built_in)
        .expect("a generated built-in")
}

/// Which generated built-ins' names the module binds, anywhere.
#[derive(Default)]
struct BoundNames([bool; GENERATED.len()]);

impl<'a> Visit<'a> for BoundNames {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(index) = GENERATED.iter().position(|name| *name == it.name.as_str()) {
            self.0[index] = true;
        }
        walk::walk_binding_identifier(self, it);
    }
}
