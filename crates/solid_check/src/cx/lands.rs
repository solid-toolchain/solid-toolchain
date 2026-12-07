//! Lands (#230): [`CheckCx::lands`], whether a node runs whenever an entry runs, with no
//! condition a build leaves undecided on the way.

use std::cell::RefCell;

use rustc_hash::FxHashMap;
use solid_kernel::Span;
use solid_semantic::calls::{Escape, FnId, FunctionKind, Role, SiteKind};
use solid_semantic::host::Build;
use solid_semantic::modes::{Mode, Run};

use crate::CheckCx;

/// Each function's answer, per build (client, server), kept once a walk decided it.
#[derive(Default)]
pub(crate) struct Cells {
    functions: [RefCell<FxHashMap<FnId, bool>>; 2],
}

/// How many functions one walk enters before it gives up (silent).
const MAX_FUNCTIONS: usize = 64;

impl CheckCx<'_, '_> {
    /// Whether the node at `span` lands in `build` (#230): it runs whenever an entry runs, with
    /// no condition the build leaves undecided on the way. `false` is "not proven", never
    /// "does not run". Each step: the mode facts prove the node runs whenever its function's
    /// body runs to it ([`CheckCx::reach`] is [`Run::Runs`]: no data or environment
    /// condition, no component element's props or children, which run only as that component
    /// reads them: a `<Show>`, a `<For>`, a wrapper that drops its children; not in the
    /// function's head, where a default runs only for a missing argument), and the dead-code
    /// fact does not prove it never runs ([`CheckCx::dead`], ruling M). Then its function's
    /// invocation:
    ///
    /// - the module body: a build that loads the module runs it;
    /// - a function that escapes only by an export, neither `async` nor a generator nor in a
    ///   derived class's constructor (ruling M's premise, F1's for an exported component: an
    ///   importer renders or calls it);
    /// - a function that does not escape, from one of its sites that lands in turn: a tag
    ///   rendering it (Solid's `createComponent` calls it at once) or a direct call, neither in
    ///   a foreign component's props or children.
    ///
    /// Any other function is undecided: an array method's or `<For>`'s callback, an event
    /// handler, a function passed (`<Dynamic component={L}>`, a router's `component:`) or
    /// stored, any function of an opaque module (`eval`, `with`, a possible classic script).
    ///
    /// The built-ins are taken as intact, unlike F1's [`CheckCx::executes`], which cannot
    /// vouch for them in a module that spells a `javascript:` URL (F4 reads it as code): only
    /// for a rule whose own claim already rests on them (`jsx-no-script-url`'s printed text).
    ///
    /// Cost: a walk of the call graph's sites from the node's function, each function entered
    /// once; its answer kept per function (a walk that fails decides every function it
    /// entered), so a question is then the node's reach and two lookups.
    pub fn lands(&self, span: Span, build: Mode) -> bool {
        let built = match build {
            Mode::Client => Build::Client,
            Mode::Server => Build::Server,
        };
        if !self.runs_in_body(span, build, built) {
            return false;
        }
        let calls = self.calls();
        if calls.opaque() {
            return false;
        }
        let start = calls.enclosing(span.start);
        if start == FnId::MODULE {
            return true;
        }
        let cell = &self.shared.lands.functions[match built {
            Build::Client => 0,
            Build::Server => 1,
        }];
        if let Some(&known) = cell.borrow().get(&start) {
            return known;
        }
        let mut entered: Vec<FnId> = Vec::new();
        let mut pending = vec![start];
        let mut found = false;
        'walk: while let Some(id) = pending.pop() {
            solid_kernel::work::tick();
            if entered.contains(&id) {
                continue;
            }
            if entered.len() >= MAX_FUNCTIONS {
                // Undecided past the bound: nothing is kept but the answer asked for.
                cell.borrow_mut().insert(start, false);
                return false;
            }
            entered.push(id);
            match cell.borrow().get(&id) {
                Some(true) => {
                    found = true;
                    break 'walk;
                }
                Some(false) => continue,
                None => {}
            }
            let info = calls.get(id);
            if info.kind != FunctionKind::Function || info.deferred || info.derived {
                continue;
            }
            match info.escape {
                Some(Escape::Exported) if calls.exported_only(id) => {
                    found = true;
                    break 'walk;
                }
                Some(_) => continue,
                None => {}
            }
            for site in calls.sites(id) {
                solid_kernel::work::tick();
                let invokes = !site.props
                    && match site.kind {
                        SiteKind::Callback(Role::Render) => true,
                        SiteKind::Call => site.direct,
                        SiteKind::Callback(_) => false,
                    };
                if !invokes || !self.runs_in_body(site.span, build, built) {
                    continue;
                }
                let from = calls.enclosing(site.span.start);
                if from == FnId::MODULE {
                    found = true;
                    break 'walk;
                }
                pending.push(from);
            }
        }
        let mut cell = cell.borrow_mut();
        if found {
            cell.insert(start, true);
        } else {
            // No function entered reaches an entry: each is decided.
            for id in entered {
                cell.insert(id, false);
            }
        }
        found
    }

    /// The node at `span` runs whenever its function's body runs to it, in `build`, and is not
    /// proven dead there ([`CheckCx::lands`]' first step).
    fn runs_in_body(&self, span: Span, mode: Mode, build: Build) -> bool {
        if self.reach(span).of(mode) != Run::Runs || self.dead(span, build) {
            return false;
        }
        let calls = self.calls();
        let id = calls.enclosing(span.start);
        id == FnId::MODULE || self.modes().in_body(calls.get(id).span.start, span.start)
    }
}
