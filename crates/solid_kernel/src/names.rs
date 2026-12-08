//! Generated names and helper imports, shared by every root a pass emits.

use std::cell::RefCell;

use oxc_ast::ast::Expression;
use oxc_ast::builder::AstBuilder;
use oxc_span::Span;
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};

/// Allocates generated local names: `base`, then `base2`, `base3`... (Babel's `generateUid`
/// numbering). A candidate the module already spells, or one handed out before (under any
/// base), is skipped and still consumes its number. Each base counts on its own and never
/// resets, so names follow the order they are asked for.
#[derive(Clone)]
pub struct Names<'t> {
    taken: &'t dyn Fn(&str) -> bool,
    counters: FxHashMap<String, u32>,
    generated: FxHashSet<String>,
    /// [`Names::parameter`]'s answers, by base.
    parameters: FxHashMap<String, String>,
}

impl<'t> Names<'t> {
    pub fn new(taken: &'t dyn Fn(&str) -> bool) -> Self {
        Self {
            taken,
            counters: FxHashMap::default(),
            generated: FxHashSet::default(),
            parameters: FxHashMap::default(),
        }
    }

    /// Whether this allocator handed `name` out.
    pub fn generated(&self, name: &str) -> bool {
        self.generated.contains(name)
    }

    /// The parameter every generated function of one kind binds (a component's `ref(r$) {…}`):
    /// `base` when the module spells no such name, else one fresh name ([`Names::fresh`]) that
    /// all of them share. Each such function is its own scope and reads only module code and
    /// its own temps, so one name serves them all; a fresh one keeps the parameter from
    /// shadowing a user binding the function reads (`ref={o[r$]}`, #362). Babel's plugin, and
    /// upstream 2.0.3, write `base` always.
    pub fn parameter(&mut self, base: &str) -> String {
        if let Some(name) = self.parameters.get(base) {
            return name.clone();
        }
        let name = if (self.taken)(base) {
            self.fresh(base)
        } else {
            base.to_owned()
        };
        self.parameters.insert(base.to_owned(), name.clone());
        name
    }

    pub fn fresh(&mut self, base: &str) -> String {
        if !self.counters.contains_key(base) {
            self.counters.insert(base.to_owned(), 0);
        }
        let counter = self.counters.get_mut(base).expect("inserted above");
        loop {
            *counter += 1;
            let candidate = if *counter == 1 {
                base.to_owned()
            } else {
                format!("{base}{counter}")
            };
            if !self.generated.contains(&candidate) && !(self.taken)(&candidate) {
                self.generated.insert(candidate.clone());
                return candidate;
            }
        }
    }
}

/// One named helper import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub module: String,
    pub imported: String,
    pub local: String,
}

/// Helper imports requested while emitting, each once. They print in ascending `rank` (the
/// order an output mode fixes for its helpers), then in the order they were requested at that
/// rank: an import requested again at a lower rank moves there, as if requested only then.
#[derive(Clone, Debug, Default)]
pub struct Imports {
    entries: Vec<(u32, Import)>,
}

impl Imports {
    pub fn request(&mut self, rank: u32, module: &str, imported: &str, local: &str) {
        self.request_parts(rank, module, imported, &[local]);
    }

    /// [`Imports::request`] of a helper under its generated local, `_$` + `imported` +
    /// `suffix`. The name is built only when the import is new: a helper is requested at every
    /// use, and nearly always already imported.
    pub fn request_helper(&mut self, rank: u32, module: &str, imported: &str, suffix: &str) {
        self.request_parts(rank, module, imported, &["_$", imported, suffix]);
    }

    /// [`Imports::request`] with the local name in parts, joined only to store it.
    fn request_parts(&mut self, rank: u32, module: &str, imported: &str, local: &[&str]) {
        let spells = |name: &str| {
            let mut rest = name;
            for part in local {
                match rest.strip_prefix(part) {
                    Some(after) => rest = after,
                    None => return false,
                }
            }
            rest.is_empty()
        };
        let known = self.entries.iter().position(|(_, import)| {
            import.module == module && import.imported == imported && spells(&import.local)
        });
        match known {
            Some(index) if self.entries[index].0 > rank => {
                let (_, import) = self.entries.remove(index);
                self.entries.push((rank, import));
            }
            Some(_) => {}
            None => self.entries.push((
                rank,
                Import {
                    module: module.to_owned(),
                    imported: imported.to_owned(),
                    local: local.concat(),
                },
            )),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a helper of this imported name was requested.
    pub fn contains(&self, imported: &str) -> bool {
        self.entries
            .iter()
            .any(|(_, import)| import.imported == imported)
    }

    /// Whether some import's local is `name`.
    pub fn has_local(&self, name: &str) -> bool {
        self.entries.iter().any(|(_, import)| import.local == name)
    }

    /// The fresh locals of the helpers whose generated local the module already spells (a user
    /// import, a binding at any depth, a parameter, or a global the module reads): `_$insert`
    /// becomes `_$insert2`, …, skipping every name taken, generated, or another import's local.
    /// `also` are locals the emitter may still request while building. Empty on every module
    /// that spells no helper's local, which is every real one.
    pub fn colliding_locals(
        &self,
        also: &[&str],
        names: &mut Names<'_>,
    ) -> FxHashMap<String, String> {
        let mut renames = FxHashMap::default();
        let locals = self
            .entries
            .iter()
            .map(|(_, import)| import.local.as_str())
            .chain(also.iter().copied());
        for local in locals {
            if renames.contains_key(local) || !(names.taken)(local) {
                continue;
            }
            let fresh = loop {
                let candidate = names.fresh(local);
                if !self.has_local(&candidate) && !also.contains(&candidate.as_str()) {
                    break candidate;
                }
            };
            renames.insert(local.to_owned(), fresh);
        }
        renames
    }

    /// The imports in print order.
    pub fn sorted(&self) -> Vec<&Import> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by_key(|(rank, _)| *rank);
        entries.into_iter().map(|(_, import)| import).collect()
    }
}

thread_local! {
    /// The helper locals renamed while a pass builds ([`HelperRenames`]); empty otherwise.
    static HELPER_RENAMES: RefCell<FxHashMap<String, String>> = RefCell::default();
}

/// The helper locals [`Imports::colliding_locals`] renamed, in force while it lives: every
/// helper reference ([`helper`]) and helper import binding ([`helper_local`]) built meanwhile
/// spells the fresh name. Dropping it restores the renames in force before.
#[must_use = "the renames end when the guard drops"]
pub struct HelperRenames {
    previous: FxHashMap<String, String>,
}

impl HelperRenames {
    pub fn install(renames: FxHashMap<String, String>) -> Self {
        let previous =
            HELPER_RENAMES.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), renames));
        Self { previous }
    }
}

impl Drop for HelperRenames {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.previous);
        HELPER_RENAMES.with(|cell| *cell.borrow_mut() = previous);
    }
}

/// `f` of the local a helper's generated local `name` is printed as: `name`, unless the module
/// spells it ([`HelperRenames`]).
pub fn helper_local<R>(name: &str, f: impl FnOnce(&str) -> R) -> R {
    HELPER_RENAMES.with(|cell| {
        let renames = cell.borrow();
        match renames.get(name) {
            Some(fresh) => f(fresh),
            None => f(name),
        }
    })
}

/// A reference to the helper whose generated local is `name` (`_$insert`), spanned `span`, as
/// [`helper_local`] prints it. Only a helper's reference is built here, never the user's own
/// identifier: a tag or a value that spells the same name keeps it.
pub fn helper<'a>(ast: &AstBuilder<'a>, span: Span, name: &str) -> Expression<'a> {
    helper_local(name, |local| {
        Expression::new_identifier(span, Ident::from_str_in(local, ast), ast)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_skip_taken_candidates_and_count_per_base() {
        let taken = |name: &str| name == "_el$2";
        let mut names = Names::new(&taken);
        assert_eq!(names.fresh("_el$"), "_el$");
        assert_eq!(names.fresh("_tmpl$"), "_tmpl$");
        assert_eq!(names.fresh("_el$"), "_el$3");
        assert_eq!(names.fresh("_tmpl$"), "_tmpl$2");
    }

    #[test]
    fn colliding_locals_skip_taken_generated_and_other_imports() {
        let taken = |name: &str| matches!(name, "_$insert" | "_$insert2" | "_$ssr" | "_$p");
        let mut names = Names::new(&taken);
        assert_eq!(names.fresh("_el$"), "_el$");
        let mut imports = Imports::default();
        imports.request(0, "m", "insert", "_$insert");
        // The universal renderer's `insert` in dynamic mode: a local a fresh name must not take.
        imports.request(0, "u", "insert", "_$insert3");
        imports.request(0, "m", "template", "_$template");
        let renames = imports.colliding_locals(&["_$ssr", "_$escape"], &mut names);
        assert_eq!(renames.len(), 2);
        assert_eq!(renames["_$insert"], "_$insert4");
        assert_eq!(renames["_$ssr"], "_$ssr2");
        let none = Imports::default().colliding_locals(&[], &mut names);
        assert!(none.is_empty());
    }

    #[test]
    fn helper_renames_apply_while_installed() {
        let mut renames = FxHashMap::default();
        renames.insert("_$insert".to_owned(), "_$insert2".to_owned());
        {
            let _guard = HelperRenames::install(renames);
            assert_eq!(helper_local("_$insert", str::to_owned), "_$insert2");
            assert_eq!(helper_local("_$template", str::to_owned), "_$template");
            {
                let _inner = HelperRenames::install(FxHashMap::default());
                assert_eq!(helper_local("_$insert", str::to_owned), "_$insert");
            }
            assert_eq!(helper_local("_$insert", str::to_owned), "_$insert2");
        }
        assert_eq!(helper_local("_$insert", str::to_owned), "_$insert");
    }

    #[test]
    fn a_parameter_is_its_base_unless_the_module_spells_it() {
        let free = |_: &str| false;
        let mut names = Names::new(&free);
        assert_eq!(names.parameter("r$"), "r$");
        assert_eq!(names.parameter("r$"), "r$");
        // Nothing else is consumed: `_ref$` still starts at its base.
        assert_eq!(names.fresh("_ref$"), "_ref$");

        let taken = |name: &str| name == "r$" || name == "r$2";
        let mut names = Names::new(&taken);
        assert_eq!(names.parameter("r$"), "r$3");
        // Shared by every function that binds it.
        assert_eq!(names.parameter("r$"), "r$3");
    }

    #[test]
    fn imports_print_by_rank_then_first_request() {
        let mut imports = Imports::default();
        imports.request(5, "m", "insert", "_$insert");
        imports.request(0, "m", "template", "_$template");
        imports.request(9, "m", "For", "_$For");
        imports.request(9, "m", "Show", "_$Show");
        imports.request(0, "m", "template", "_$template");
        // Requested again at a lower rank: it moves there, after what was requested at it.
        imports.request(10, "m", "Dynamic", "_$Dynamic");
        imports.request(9, "m", "Dynamic", "_$Dynamic");
        let order: Vec<_> = imports
            .sorted()
            .iter()
            .map(|i| i.imported.as_str())
            .collect();
        assert_eq!(order, ["template", "insert", "For", "Show", "Dynamic"]);
    }
}
