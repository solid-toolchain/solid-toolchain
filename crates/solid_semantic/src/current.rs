//! Whether a scoping kept across a change that changed nothing is still the tree's: what
//! `solid_compile::Session` asserts in debug builds before it lets a new generation of the tree
//! start with the scoping of the one before.
//!
//! [`crate::build_scoping`] is a function of the tree alone: it reads no id cell (it writes them
//! all), so two builds over trees that are equal in content give equal scopings and write equal
//! ids. [`check`] builds the scoping of a copy of the tree (a copy carries no ids) and requires
//! both the kept scoping and the ids in the tree to be what that build gives.

use oxc_allocator::{Allocator, CloneIn};
use oxc_semantic::Scoping;
use solid_syntax::Module;

use crate::stamps::Stamps;

/// `Ok` when `scoping`, and every id cell of `module`'s tree, are what building the scoping of
/// the tree as it is now gives; otherwise the first difference.
pub fn check(module: &Module<'_>, scoping: &Scoping) -> Result<(), String> {
    let allocator = Allocator::default();
    let copy = module.program.clone_in(&allocator);
    let rebuilt = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&copy)
        .semantic
        .into_scoping();
    let (kept, fresh) = (summary(scoping), summary(&rebuilt));
    if let Some((kept, fresh)) = kept.iter().zip(&fresh).find(|(kept, fresh)| kept != fresh) {
        return Err(format!("kept scoping has `{kept}`, a rebuild `{fresh}`"));
    }
    if kept.len() != fresh.len() {
        return Err(format!(
            "kept scoping has {} entries, a rebuild {}",
            kept.len(),
            fresh.len()
        ));
    }
    if Stamps::record(&module.program, 0) != Stamps::record(&copy, 0) {
        return Err("the tree's ids are not the ones a rebuild writes".to_owned());
    }
    Ok(())
}

/// Every table of a scoping, one line per entry, in id order (bindings and unresolved names
/// sorted, as their maps have no order of their own).
fn summary(scoping: &Scoping) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "root {:?} labels-unresolved {}",
        scoping.root_scope_flags(),
        scoping.has_unresolved_labels()
    ));
    for symbol in scoping.symbol_ids() {
        let references = scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .map(|&reference| format!("{reference:?} {:?}", scoping.get_reference(reference)))
            .collect::<Vec<_>>();
        lines.push(format!(
            "symbol {symbol:?} {} {:?} {:?} {:?} {:?} {:?} {:?} catch {:?}",
            scoping.symbol_name(symbol),
            scoping.symbol_flags(symbol),
            scoping.symbol_span(symbol),
            scoping.symbol_scope_id(symbol),
            scoping.symbol_declaration(symbol),
            scoping.symbol_redeclarations(symbol),
            references,
            scoping.catch_var_binding(symbol),
        ));
    }
    for scope in scoping.scope_descendants_from_root() {
        let mut bindings = scoping
            .get_bindings(scope)
            .iter()
            .map(|(name, symbol)| format!("{name}={symbol:?}"))
            .collect::<Vec<_>>();
        bindings.sort_unstable();
        lines.push(format!(
            "scope {scope:?} {:?} {:?} {:?} {bindings:?}",
            scoping.scope_parent_id(scope),
            scoping.scope_flags(scope),
            scoping.get_node_id(scope),
        ));
    }
    let mut unresolved = scoping
        .root_unresolved_references()
        .iter()
        .map(|(name, references)| {
            let references = references
                .iter()
                .map(|&reference| format!("{reference:?} {:?}", scoping.get_reference(reference)))
                .collect::<Vec<_>>();
            format!("unresolved {name} {references:?}")
        })
        .collect::<Vec<_>>();
    unresolved.sort_unstable();
    lines.extend(unresolved);
    for label in scoping.label_ids() {
        lines.push(format!(
            "label {label:?} {} {}",
            scoping.label_name(label),
            scoping.label_depth(label)
        ));
    }
    let mut pure = scoping
        .no_side_effects()
        .iter()
        .map(|symbol| format!("no-side-effects {symbol:?}"))
        .collect::<Vec<_>>();
    pure.sort_unstable();
    lines.extend(pure);
    lines.push(format!(
        "counts {} {} {}",
        scoping.symbols_len(),
        scoping.references_len(),
        scoping.scopes_len()
    ));
    lines
}
