//! How deep a module's tree is, against the recursion of the walks behind the module-wide facts
//! (the gate of [`CheckCx::render`], [`CheckCx::values`] and [`CheckCx::calls`]).
//!
//! [`CheckCx::render`]: crate::CheckCx::render
//! [`CheckCx::values`]: crate::CheckCx::values
//! [`CheckCx::calls`]: crate::CheckCx::calls

use oxc_ast::ast::Program;

/// The deepest nesting of a module's syntax tree (oxc AST nodes) whose render facts
/// ([`CheckCx::render`](crate::CheckCx::render)), constants
/// ([`CheckCx::values`](crate::CheckCx::values)) and call graph
/// ([`CheckCx::calls`](crate::CheckCx::calls)) answer. The planner, the constants' walk and the
/// call graph's walk recurse on the tree's children: a `+` chain or nested elements thousands of
/// levels deep would overflow the stack and abort the whole run, where a check without them
/// survives. Beyond this depth those facts answer nothing, with the reason
/// ([`TooDeep`](crate::TooDeep)): every rule reading them is silent (fail closed). Written code
/// stays far below it (the deepest corpus module is 57 levels deep, solid-primitives'
/// `event-listener/src/types.ts`), while the deepest shape just under it (nested elements)
/// needs at most 1 MB of stack in a release build: an 8× margin on the 8 MB threads a run
/// checks on (the main thread, and `solid_project::parallel_map`'s workers), 2× on a 2 MB
/// thread.
pub const MAX_PLANNED_DEPTH: usize = 256;

/// Whether `program`'s tree is at most [`MAX_PLANNED_DEPTH`] deep: one walk of the module that
/// stops descending past that depth ([`solid_semantic::depth::within`]), so measuring it
/// recurses at most about as deep as planning a module the gate lets through, wherever the
/// check asks from.
pub(crate) fn plannable(program: &Program<'_>) -> bool {
    solid_semantic::depth::within(program, MAX_PLANNED_DEPTH)
}
