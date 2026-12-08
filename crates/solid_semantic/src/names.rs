//! The names a generated binding must not take, and the names user code assigns to.
//!
//! Both are whole-program and position-blind, like Babel's `generateUid` collision set and the
//! legacy `scan_taken_names` they reproduce: every binding and every identifier reference counts
//! as taken (at any depth, types included), and every identifier that is the target of an
//! assignment or update counts as reassigned. Labels, JSX tag names written in lower case,
//! member and property names do not count.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use rustc_hash::FxHashSet;

/// Every name a binding or reference in the module spells that the JSX transform could
/// generate: one that starts with `_`, as nearly all of them do (`_el$`, `_tmpl$2`, …), or one
/// of the [`PLAIN_BASES`] with its number (and a few that only start like one, `e2x`: see
/// [`recorded`]). The others can never collide.
#[derive(Debug, Default)]
pub struct TakenNames(FxHashSet<String>);

/// The bases of the names the JSX transform generates without a leading `_`, as Babel's
/// plugin writes them: a component ref method's parameter (`ref(r$) {…}`) and a bound
/// listener's event (`e => handler(data, e)`). Each is taken fresh when the module spells it
/// (`r$2`, `e2`, …; #362).
pub const PLAIN_BASES: [&str; 2] = ["r$", "e"];

/// Whether `name` may be a generated name: it starts with `_`, or it is one of the
/// [`PLAIN_BASES`], bare or followed by a number.
fn generated_shape(name: &str) -> bool {
    name.starts_with('_')
        || PLAIN_BASES.iter().any(|base| {
            name.strip_prefix(base)
                .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        })
}

/// Whether the scan records `name`: it starts with `_`, or with one of the [`PLAIN_BASES`]
/// followed by nothing or a digit. A superset of the [`generated_shape`]s (`e2x` too), which
/// answers every [`TakenNames::contains`] the same: only generated names are asked for. Only
/// the byte after the base is read, so the check costs the same for every name, however many
/// digits it carries: validating them all charged a module of `e0`…`e255` the digits each
/// name gains at items 10 and 100 (+139 counter curvature in the scaling gate's `e{i}` shapes).
fn recorded(name: &str) -> bool {
    let rest = match name.as_bytes() {
        [b'_', ..] => return true,
        [b'r', b'$', rest @ ..] | [b'e', rest @ ..] => rest,
        _ => return false,
    };
    rest.first().is_none_or(u8::is_ascii_digit)
}

impl TakenNames {
    /// Whether the module spells `name`, a generated name (it starts with `_`, or is one of
    /// the [`PLAIN_BASES`] with its number).
    pub fn contains(&self, name: &str) -> bool {
        debug_assert!(generated_shape(name), "not a generated name: {name}");
        self.0.contains(name)
    }
}

/// The taken names and the reassigned names, in one walk. Legacy scans after `<Show>` is
/// lowered: a lowered callback's parameter and its reads are gone by then.
pub(crate) fn scan(
    program: &Program<'_>,
    show: Option<&crate::ShowFacts>,
) -> (TakenNames, FxHashSet<String>) {
    let mut scan = Scan::default();
    if let Some(show) = show {
        scan.lowered_callbacks = show.callback_containers().collect();
        scan.lowered_reads = show
            .substitutions()
            .map(|(call, _)| call)
            .chain(show.bare_reads())
            .collect();
    }
    scan.visit_program(program);
    (TakenNames(scan.taken), scan.reassigned)
}

#[derive(Default)]
struct Scan {
    taken: FxHashSet<String>,
    reassigned: FxHashSet<String>,
    /// The lowered `<Show>` callbacks, whose parameters the lowering removes.
    lowered_callbacks: FxHashSet<oxc_syntax::node::NodeId>,
    /// Their `u()` calls, which become copies of `when`, and bare reads, which become arrows
    /// returning one.
    lowered_reads: FxHashSet<oxc_syntax::node::NodeId>,
    /// The scaling gate's reference mutants (`solid_kernel::work::mutant`): every reference's
    /// name so far, as a list and as one text.
    #[cfg(solid_scaling)]
    mutant_names: Vec<String>,
    #[cfg(solid_scaling)]
    mutant_text: String,
    #[cfg(solid_scaling)]
    mutant_arrows: usize,
}

impl Scan {
    fn take(&mut self, name: &str) {
        if recorded(name) && !self.taken.contains(name) {
            self.taken.insert(name.to_owned());
        }
    }
}

impl<'a> Visit<'a> for Scan {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        // The scaling gate's `corpus-slowdown` mutant (`solid_kernel::work::mutant`): a
        // constant factor on ordinary code (8 units per node, linear everywhere), which only
        // the corpus gate sees.
        #[cfg(solid_scaling)]
        if solid_kernel::work::mutant("corpus-slowdown") {
            solid_kernel::work::add(8);
        }
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        // The scaling gate's `pinned-growth` mutant (`solid_kernel::work::mutant`): a second,
        // counted quadratic (16 units per earlier arrow) in the nested-callback shapes, pinned
        // for oxc's semantic analysis of them.
        #[cfg(solid_scaling)]
        if solid_kernel::work::mutant("pinned-growth") {
            solid_kernel::work::add(16 * self.mutant_arrows);
            self.mutant_arrows += 1;
        }
        if self.lowered_callbacks.contains(&it.node_id()) {
            return self.visit_arrow_function_body(&it.body);
        }
        walk::walk_arrow_function_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if !self.lowered_reads.contains(&it.node_id()) {
            walk::walk_call_expression(self, it);
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.take(&it.name);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        #[cfg(solid_scaling)]
        {
            use solid_kernel::work::mutant;
            // The list cloned per reference (an allocation per name: the allocation meter's).
            if mutant("reference-copy") {
                self.mutant_names.push(it.name.to_string());
                std::hint::black_box(self.mutant_names.clone());
            }
            // The list searched per reference by `slice::contains` (a closure-free scan in
            // std: the instruction gate's only). Each entry distinct and the one searched for
            // the last, so the scan runs the whole list (the same name every time would match
            // the first entry: no scan at all in the shapes that repeat one name).
            if mutant("reference-contains") {
                let name = format!("{}#{:06}", it.name, self.mutant_names.len());
                self.mutant_names.push(name.clone());
                std::hint::black_box(self.mutant_names.contains(&name));
            }
            // The text copied per reference (one allocation, a memcpy that grows: the
            // instruction gate's only). A line per reference, as a text of the module's
            // references would hold (the name alone, a few bytes, copies too little at the
            // catalog's sizes for a ratio to show).
            if mutant("reference-raw-copy") {
                self.mutant_text
                    .push_str(&format!("{:<255}\n", format!("reference {}", it.name)));
                std::hint::black_box(self.mutant_text.clone());
            }
        }
        if self.lowered_reads.is_empty() || !self.lowered_reads.contains(&it.node_id()) {
            self.take(&it.name);
        }
    }

    // Only a target that is itself an identifier counts: `a = 1`, `[a] = x`, `for (a of x)`.
    // A shorthand property in a destructuring assignment (`({ a } = x)`) reaches the visitor as
    // a reference, not a target, and does not.
    fn visit_assignment_target(&mut self, it: &AssignmentTarget<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = it {
            self.reassigned.insert(identifier.name.to_string());
        }
        walk::walk_assignment_target(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = &it.argument {
            self.reassigned.insert(identifier.name.to_string());
        }
        walk::walk_update_expression(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_records_every_generated_shape_and_few_others() {
        // Every name a query may ask for is recorded, for every plain base.
        for base in PLAIN_BASES.iter().copied().chain(["_el$"]) {
            for suffix in ["", "2", "12", "100", "x", "2x"] {
                let name = format!("{base}{suffix}");
                assert!(!generated_shape(&name) || recorded(&name), "{name}");
            }
        }
        // A superset only where a digit follows the base, never what user code spells most.
        for name in ["e2x", "r$9a"] {
            assert!(recorded(name) && !generated_shape(name), "{name}");
        }
        for name in ["effect", "el", "event", "r", "ref", "r$x", "$", "", "E2"] {
            assert!(!recorded(name), "{name}");
        }
    }
}
