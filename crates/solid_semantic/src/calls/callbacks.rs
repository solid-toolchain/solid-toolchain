//! When callbacks passed by name run (fact C4, [`Calls::when`]), and which functions may reach
//! themselves ([`Calls::reaches_itself`]).
//!
//! [`Calls::runs`] gives a function literal written in place as the first argument of a
//! proven `onCleanup`, a global timer, `queueMicrotask` or a global observer's constructor its
//! role ([`When::Scheduled`]), and answers [`When::Unknown`] for a function passed by name:
//! `const tick = () => …; setTimeout(tick)`. [`Calls::when`] gives that function the role a
//! literal written there gets, where the module shows the binding hands it nowhere else; every
//! other function keeps [`Calls::runs`]' answer, and so does every reader that asks
//! [`Calls::runs`] (an opt-in: no reader's answer changes unless it asks [`Calls::when`]).
//!
//! **By-name callbacks**: a `const` initialized with a function literal, used nowhere but as
//! the first argument of a proven `onCleanup` ([`Scheduled::Cleanup`]), an unshadowed global
//! timer ([`Scheduled::Timer`]), `queueMicrotask` ([`Scheduled::Microtask`]) or a global
//! observer's constructor ([`Scheduled::Observer`]), registered in the code of the function
//! the `const` is declared in (its holder). One use: not exported, not called, not aliased, not
//! passed anywhere else. Not a function that may reach itself (below).
//!
//! **Functions that may reach themselves** ([`Calls::reaches_itself`]): a named function
//! expression (`const fn = function tick() { … }`: the name `tick` holds the function inside
//! its own code, which may hand it to anything, `setState(() => tick())`, and no use of the
//! `const` shows it), and every function expression (not an arrow, which has no `arguments`
//! of its own) in a module that reads `arguments` (`arguments.callee`, in sloppy code).
//!
//! The roles rest on the host's timers, `queueMicrotask` and observers being the host's own
//! (the call facts' premise, as for a literal written in place): a reader that needs them
//! native checks the module itself (`no-store-mutation-outside-setter` is silent where the
//! module writes a timer global or names the global object). An opaque module answers
//! [`Calls::runs`]' answer for every function.
//!
//! The candidates are recorded by the walk's use pass (each a push), decided on the first
//! question behind a `OnceLock`: linear in the candidates. Held to the development build by
//! `solid_equiv/tests/pure_writes.rs`.

use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;

use super::{Calls, Escape, FnId, FunctionKind, Scheduled, SymbolId, Unrun, When};

/// What the walk records for [`Calls::reaches_itself`].
#[derive(Debug, Default)]
pub(super) struct Recorded {
    /// The named function expressions, and the other function expressions (not arrows).
    pub named: Vec<NodeId>,
    pub plain: Vec<NodeId>,
    /// The module reads `arguments`.
    pub arguments: bool,
}

/// The candidates [`Calls::when`] decides on its first question.
#[derive(Debug, Default)]
pub(super) struct Candidates {
    /// A use of a `const` as the first argument of a callback-taking host function or a proven
    /// `onCleanup`: the function, the binding as written, the role, and the function whose code
    /// holds the use.
    pub by_name: Vec<(FnId, SymbolId, Scheduled, FnId)>,
}

impl Calls {
    /// When `id` runs, relative to the function it is written in, with fact C4's answer for a
    /// callback passed by name (see `callbacks`' documentation): a literal's role for a `const`
    /// function passed to `onCleanup`, a timer, `queueMicrotask` or an observer and used
    /// nowhere else. Every other function: its [`Calls::runs`] answer. Decided for every
    /// candidate on the first question (a `OnceLock`), then constant time; independent of the
    /// order of questions.
    pub fn when(&self, id: FnId) -> When {
        let base = self.runs[id.index()].when;
        if self.opaque {
            return base;
        }
        self.refined
            .get_or_init(|| self.refine())
            .get(&id)
            .copied()
            .unwrap_or(base)
    }

    /// Whether `id` may reach itself: a named function expression (its name holds it inside
    /// its own code, which may hand it to anything), or a function expression (not an arrow)
    /// in a module that reads `arguments` (`arguments.callee`). [`Calls::when`] decides none;
    /// a reader that trusts where a function written in place runs ([`Calls::runs`]) declines
    /// it where its own code could hand it elsewhere.
    pub fn reaches_itself(&self, id: FnId) -> bool {
        self.reaching.contains(&id)
    }

    fn refine(&self) -> FxHashMap<FnId, When> {
        let mut refined = FxHashMap::default();
        for &(id, symbol, role, from) in &self.candidates.by_name {
            solid_kernel::work::tick();
            let function = &self.functions[id.index()];
            if function.kind == FunctionKind::Function
                && !function.hoisted
                && !self.reaching.contains(&id)
                && function.parent == Some(from)
                && self.sites(id).is_empty()
                && self.runs[id.index()].when == When::Unknown(Unrun::Escapes(Escape::Passed))
                && self.bindings.get(&symbol) == Some(&id)
                && self.uses(symbol).len() == 1
            {
                refined.insert(id, When::Scheduled(role));
            }
        }
        refined
    }
}
