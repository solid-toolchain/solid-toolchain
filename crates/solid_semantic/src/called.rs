//! Mode reachability through the call graph (research C3 (a)): in which build a function of the
//! module is proven never to run, because every way it can run is a site of this module that
//! never runs in that build.
//!
//! **Question.** For a function and a build: is it never run there?
//!
//! **Answer.** Per function, per build, `never` or nothing claimed. [`Called::reach`] composes
//! it with the mode facts ([`crate::modes`]): a node in the body of a function never run in a
//! build is [`Run::Never`] there; every other answer is the mode facts' own, so `Runs` keeps its
//! meaning ("runs whenever its function's body runs to it") and nothing but `Never` is added.
//!
//! # The confident core
//!
//! A function is never run in a build when:
//!
//! - **every way it runs is a site of this module**: it does not escape ([`FnInfo::escape`]:
//!   not exported, not passed to a function or used as a callback but in a role Solid's own
//!   primitive gives it without exposing it, not read as a member (`.call`, `.apply`,
//!   `.bind`), not stored in an object, not reassigned, not constructed, not `async` or a
//!   generator; [`Called::find_every`] given the closed world ([`crate::closed`], M10) also
//!   counts a function literal no code can obtain as one with no way to run, an `async`
//!   function or a generator as escaping by nothing but its sites, and a dropped call of a
//!   generator with plain parameters as no site), in a module that is not opaque (no `eval`, no `with`, no classic script: there
//!   `arguments.callee` and `f.caller` could hand a function out unnamed; a module whose text
//!   says `callee` at all is not read either);
//! - **and each of those sites never runs there**: the mode facts answer [`Run::Never`] for it
//!   in that build, or it is written in a function (at any depth) already proven never run
//!   there. A function with no site at all, not escaping, is never run.
//!
//! The proof is inductive, on a worklist (no recursion): a function joins once its last site
//! is ruled out, and rules out the sites written in its own body and in every function it
//! holds. A site inside the function itself (recursion), or a cycle of functions calling one
//! another, is never ruled out by the functions of the cycle: such a function is proven only
//! if the mode facts rule out its sites in the cycle themselves. Every other function claims
//! nothing.
//!
//! **What crosses builds.** A server function (a `"use server"` directive, or the host's own
//! directive) runs in the server build when the client calls it, and a `"use client"`
//! component is run by the other side's renderer: a module whose text holds any such directive
//! is not read (nothing claimed). Where the host's directive is not known (a pass may extract
//! functions under any directive the project names), a module with any directive but
//! `"use strict"`, on the program or on a function's body, is not read either.
//!
//! [`Called::find_every`] alone reads a module the host's known pass runs on, where it extracts
//! functions written in the module's code (not a module-level directive; still nothing where
//! `"use client"`, `callee` or a `"use server"` the pass does not read is written): the client
//! build replaces each extracted function with a reference that fetches, so it never runs there,
//! nor anything it holds; the server build registers it and runs it whenever a reference to it
//! is called, from either build (registering runs nothing: ruling R), so there it claims
//! nothing, neither through the function that creates it nor at its sites, and no site in its
//! body is ruled out (the mode facts there carry where it is created, not where it runs). For the
//! same reason [`Called::reach`] does not take the mode facts' server `Never` for a node in such
//! a body (at any depth), unless the extracted function is created in neither build: there no
//! reference exists to call it (fact C's limit, kept out of the dead answer).
//!
//! **The head of a function** (`async function name`, an arrow's own start) is created where
//! it is written: an offset there takes the answer of the function holding it
//! ([`Modes::in_body`]).
//!
//! # Cost
//!
//! [`Called::find`] reads only a module where the mode facts answer [`Run::Never`] somewhere;
//! [`Called::find_every`] reads any (a function with no site needs no `Never`). Once per
//! module: per build, one pass over the functions and their sites, each function and each site
//! visited once. Kept only where it claims more than the mode facts
//! do at a function's creation; a query is then a binary search ([`Calls::enclosing`]) and one
//! look-up.

use oxc_ast::AstKind;
use oxc_ast::ast::{FunctionBody, Program};
use oxc_ast_visit::{Visit, walk};

use crate::calls::{Calls, Escape, FnId, FnInfo, FunctionKind, Site, SiteKind};
use crate::closed::Closed;
use crate::host::Known;
use crate::modes::{Mode, Modes, Reach, Run, Why};

/// Which functions are proven never run, per build (see the module documentation).
#[derive(Debug, PartialEq, Eq)]
pub struct Called {
    /// By function: bit 0 never run in the client build, bit 1 in the server build.
    never: Vec<u8>,
    /// By function, under the host's pass ([`Called::find_every`]): the extracted function it is
    /// or is held in, at any depth ([`NONE`]: neither); empty when nothing is extracted.
    owner: Vec<u32>,
}

/// The texts that keep a module out (see the module documentation): a directive whose
/// function runs across builds, and `callee`.
const CROSSING: [&str; 3] = ["use server", "use client", "callee"];

const BUILDS: [(u8, Mode); 2] = [(1, Mode::Client), (2, Mode::Server)];

/// [`Called::owner`] of a function neither extracted nor held in an extracted one.
const NONE: u32 = u32::MAX;

/// Whether `info`'s every way to run is one of its sites; with `unloaded`, an export is not one
/// (the module's body never completes, and it is sealed: [`Called::find_every`]). With `world`
/// (the closed world, [`Called::find_every`]), being `async` or a generator is not a way to run
/// ([`Escape::Deferred`] is the only escape then): its body starts at a call, and resumes only
/// once it started.
fn closed(info: &FnInfo, unloaded: bool, exported_only: bool, world: bool) -> bool {
    info.kind == FunctionKind::Function
        && (info.escape.is_none()
            || (unloaded && exported_only)
            || (world && info.escape == Some(Escape::Deferred)))
        && info.node.is_some()
}

/// Whether `program` holds a directive but `"use strict"`, on itself or on a function's body
/// (one walk; the caller's depth gate bounds its nesting).
fn foreign_directive(program: &Program<'_>) -> bool {
    struct Find {
        found: bool,
    }
    impl<'a> Visit<'a> for Find {
        fn enter_node(&mut self, _: AstKind<'a>) {
            solid_kernel::work::tick();
        }
        fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
            if self.found {
                return;
            }
            self.found = body
                .directives
                .iter()
                .any(|entry| entry.directive != "use strict");
            walk::walk_function_body(self, body);
        }
    }
    if program
        .directives
        .iter()
        .any(|entry| entry.directive != "use strict")
    {
        return true;
    }
    let mut find = Find { found: false };
    find.visit_program(program);
    find.found
}

impl Called {
    /// The functions of `calls` proven never run, on `modes` (both `program`'s), `directive`
    /// the host's server-function directive (`None`: no pass runs on the module). `None` when
    /// nothing can be: an opaque module, a module the mode facts rule nothing out in, or one
    /// holding a directive that crosses builds.
    pub fn find(
        program: &Program<'_>,
        modes: &Modes,
        calls: &Calls,
        directive: Known<Option<&str>>,
    ) -> Option<Called> {
        if !modes.any_never() {
            return None;
        }
        Called::find_inner(program, modes, calls, directive, false, false, None)
    }

    /// [`Called::find`] in a module the mode facts rule nothing out in too: a function that
    /// does not escape and has no site is never run (research D0). Asked on demand, for a
    /// question that needs it (`solid_check`'s `CheckCx::dead`).
    ///
    /// A module whose body never completes in a build ([`Modes::load`]: it certainly throws at
    /// load, research D2) and that is `sealed` (no module can read its bindings while its body
    /// runs, nor after it fails: the caller's proof, [`crate::imports::acyclic`] and a loader
    /// that rethrows a failed evaluation) is never imported there: an export is then no way to
    /// run (the converse of ruling L).
    ///
    /// With `closed` (research M10, [`crate::closed`]), the closed world on function values: a
    /// function literal no code can obtain has no way to run; an `async` function or a
    /// generator escapes by nothing but its sites ([`closed`]); and a call that drops a
    /// generator's iterator, where the call evaluates nothing of the generator's own
    /// ([`Closed::generators`]), is no site of its body.
    pub fn find_every(
        program: &Program<'_>,
        modes: &Modes,
        calls: &Calls,
        directive: Known<Option<&str>>,
        sealed: bool,
        closed: Option<&Closed>,
    ) -> Option<Called> {
        Called::find_inner(program, modes, calls, directive, true, sealed, closed)
    }

    fn find_inner(
        program: &Program<'_>,
        modes: &Modes,
        calls: &Calls,
        directive: Known<Option<&str>>,
        load: bool,
        sealed: bool,
        world: Option<&Closed>,
    ) -> Option<Called> {
        let source = program.source_text;
        // The host's pass on the module, read by [`Called::find_every`] alone (see "What crosses
        // builds"): its directive's text is then no crossing of its own.
        let pass = match directive {
            Known::Known(Some(directive)) if load && source.contains(directive) => Some(directive),
            _ => None,
        };
        if calls.opaque()
            || CROSSING
                .iter()
                .any(|&text| source.contains(text) && pass != Some(text))
        {
            return None;
        }
        let extracted = match pass {
            // Nothing extracted: a module-level directive (its exports run across builds), or
            // the text in a place the pass does not read: not read either.
            Some(directive) => match crate::server::extracted_from(program, source, directive) {
                sites if sites.is_empty() => return None,
                sites => sites.into_iter().collect(),
            },
            None => {
                let crossing = match directive {
                    Known::Known(Some(directive)) => source.contains(directive),
                    Known::Known(None) => false,
                    Known::Unknown => foreign_directive(program),
                };
                if crossing {
                    return None;
                }
                rustc_hash::FxHashSet::default()
            }
        };
        let functions = calls.functions();
        let count = functions.len();
        // Each function's extracted owner: itself where the pass extracts it, else its parent's,
        // at any depth (a parent precedes the functions it holds).
        let mut owner = vec![NONE; count];
        if !extracted.is_empty() {
            for id in calls.ids() {
                solid_kernel::work::tick();
                let info = calls.get(id);
                owner[id.index()] = if info.node.is_some_and(|node| extracted.contains(&node)) {
                    id.index() as u32
                } else {
                    info.parent.map_or(NONE, |parent| owner[parent.index()])
                };
            }
        }
        let is_extracted = |id: FnId| owner[id.index()] == id.index() as u32;
        // The functions each one holds, by parent (offsets into `held`).
        let mut held_at = vec![0u32; count + 1];
        for info in functions {
            if let Some(parent) = info.parent {
                held_at[parent.index() + 1] += 1;
            }
        }
        for index in 0..count {
            held_at[index + 1] += held_at[index];
        }
        let mut held = vec![FnId::MODULE; functions.len().saturating_sub(1)];
        let mut fill = held_at.clone();
        for id in calls.ids() {
            if let Some(parent) = calls.get(id).parent {
                held[fill[parent.index()] as usize] = id;
                fill[parent.index()] += 1;
            }
        }
        let mut never = vec![0u8; count];
        for (bit, mode) in BUILDS {
            let unloaded = load && sealed && modes.load().of(mode) == Run::Never;
            let server = mode == Mode::Server;
            // An extracted function runs (on the server) whenever a reference to it is called,
            // from either build, not at its sites: none is counted. The client never runs it
            // (below); on the server it claims nothing, and since the mode facts in its body
            // carry where it is created, no site in it is ruled out there.
            // A function literal the closed world proves no code obtains: no way to run, its
            // sites (none can run it) not counted.
            let unreachable = |id: FnId| {
                world.is_some_and(|world| {
                    calls
                        .get(id)
                        .node
                        .is_some_and(|node| world.unreachable.contains(&node))
                })
            };
            let closed = |id: FnId| {
                !is_extracted(id)
                    && (unreachable(id)
                        || closed(
                            calls.get(id),
                            unloaded,
                            calls.exported_only(id),
                            world.is_some(),
                        ))
            };
            // A call that drops a generator's iterator runs nothing of its body.
            let dropped = |site: &Site| {
                site.kind == SiteKind::Call
                    && world.is_some_and(|world| {
                        world.dropped.contains(&site.span)
                            && calls
                                .get(site.to)
                                .node
                                .is_some_and(|node| world.generators.contains(&node))
                    })
            };
            let open = |site: &Site| {
                !unreachable(site.to)
                    && !dropped(site)
                    && ((server && owner[site.from.index()] != NONE)
                        || modes.of(site.span).of(mode) != Run::Never)
            };
            // The sites not yet ruled out, for each function whose every way to run is one.
            let mut pending = vec![0u32; count];
            let mut work = Vec::new();
            for id in calls.ids() {
                solid_kernel::work::tick();
                // The client build replaces an extracted function with a reference that
                // fetches: its body never runs there.
                if !server && is_extracted(id) {
                    work.push(id);
                    continue;
                }
                if !closed(id) {
                    continue;
                }
                let left = calls.sites(id).iter().filter(|site| open(site)).count() as u32;
                pending[id.index()] = left;
                if left == 0 {
                    work.push(id);
                }
            }
            let mut stack = Vec::new();
            while let Some(id) = work.pop() {
                stack.push(id);
                // It, and every function it holds, never runs: their sites are ruled out.
                while let Some(function) = stack.pop() {
                    solid_kernel::work::tick();
                    if never[function.index()] & bit != 0 {
                        continue;
                    }
                    never[function.index()] |= bit;
                    for site in calls.sites_from(function) {
                        solid_kernel::work::tick();
                        let to = site.to.index();
                        if open(site) && closed(site.to) && never[to] & bit == 0 {
                            pending[to] -= 1;
                            if pending[to] == 0 {
                                work.push(site.to);
                            }
                        }
                    }
                    let range =
                        held_at[function.index()] as usize..held_at[function.index() + 1] as usize;
                    // Not, on the server, an extracted function it creates: the client may
                    // create its reference and call it.
                    stack.extend(
                        held[range]
                            .iter()
                            .filter(|&&held| !(server && is_extracted(held))),
                    );
                }
            }
        }
        // A claim the mode facts already make where the function is created adds nothing
        // (its body is `Never` there too): dropped, which leaves the mode facts' own answer.
        // With none left, nothing is kept, and a query costs no look-up.
        let mut any = false;
        for id in calls.ids() {
            let bits = &mut never[id.index()];
            if *bits == 0 {
                continue;
            }
            solid_kernel::work::tick();
            let created = modes.at(calls.get(id).span.start);
            for (bit, mode) in BUILDS {
                if created.of(mode) == Run::Never {
                    *bits &= !bit;
                }
            }
            any |= *bits != 0;
        }
        // Under the host's pass the answers in an extracted body are this fact's own (see
        // `Called::reach`): kept even with no claim.
        (any || !extracted.is_empty()).then(|| Called {
            never,
            owner: if extracted.is_empty() {
                Vec::new()
            } else {
                owner
            },
        })
    }

    /// Whether the function `id` is proven never run in the build `mode`.
    pub fn never(&self, id: FnId, mode: Mode) -> bool {
        let bit = match mode {
            Mode::Client => 1,
            Mode::Server => 2,
        };
        self.never
            .get(id.index())
            .is_some_and(|bits| bits & bit != 0)
    }

    /// `reach`, the mode facts' answer at `offset` ([`Modes::at`]), with each build in which
    /// the function holding `offset` is proven never run answered [`Run::Never`].
    pub fn reach(&self, modes: &Modes, calls: &Calls, offset: u32, reach: Reach) -> Reach {
        let mut id = calls.enclosing(offset);
        // In a function's head: created where it is written, by the function holding it.
        loop {
            let info = calls.get(id);
            match info.parent {
                Some(parent)
                    if info.kind == FunctionKind::Function
                        && !modes.in_body(info.span.start, offset) =>
                {
                    id = parent;
                }
                _ => break,
            }
        }
        let run = |mode: Mode, run: Run| {
            if self.never(id, mode) {
                Run::Never
            } else {
                run
            }
        };
        // In an extracted body (at any depth), the server build runs it whenever a reference
        // from either build is called, wherever the function is created: the mode facts'
        // `Never` there carries the creation's condition (fact C), not where the body runs. It
        // stands only where the extracted function is created in neither build (no reference
        // exists: ruling R); otherwise a request decides.
        let server = match (reach.server, self.owner.get(id.index())) {
            (Run::Never, Some(&owner)) if owner != NONE => {
                let span = calls.functions()[owner as usize].span;
                let start = span.start;
                // Its head: answered by the function creating it, outside every extracted body.
                let head = self.reach(modes, calls, start, modes.at(start));
                if head.client == Run::Never && head.server == Run::Never {
                    Run::Never
                } else {
                    Run::Unknown(Why::Data(span))
                }
            }
            (server, _) => server,
        };
        Reach {
            client: run(Mode::Client, reach.client),
            server: run(Mode::Server, server),
        }
    }
}
