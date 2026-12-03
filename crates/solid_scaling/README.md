# solid_scaling

## Purpose

The scaling gate (FACTS2 Z): every shape of a catalog under every workload at n, 2n and 4n,
its work measured exactly (never timed), linear or pinned. It is the gate against super-linear
cost for every PR (CI job `scaling gate`), and its nesting shapes are the stack-safety check.

## Layer

Harness (dev-only). Nothing depends on it. It turns on `solid_kernel`'s `count-work` feature,
which a shipped build never has.

## Depends on / Used by

- **Depends on:** `solid_compile`, `solid_project`, `solid_kernel` (`count-work`).
- **Used by:** CI: `.github/workflows/ci.yml`'s `scaling` job on every pull request (the work
  gate, the catalog's validity, crash parity: `cargo test -p solid_scaling --release`), and
  `.github/workflows/scaling-instructions.yml`, the instruction gate (below).

## When to run the instruction gate

The work gate runs on every pull request and protects every one: every walk and the
instrumented scans count, exactly, on any platform. The instruction gate (callgrind) sees every
loop, counted or not, but takes several minutes of valgrind, so it is not on every pull request.
Run it:

- on a pull request that changes a fact, a pass or an emitter's cost (a perf or facts PR);
- before merging a change to `pins/instructions.tsv` (a fix that removes pins, a new pin);
- weekly on main (the workflow's schedule, Mondays).

How:

- in CI, on `ubuntu-24.04-arm`: `gh workflow run scaling-instructions.yml --ref <branch>`
  (verify), or with `-f mode=record` (prints the pin lines of every super-linear case and
  uploads them as the `instructions-record` artifact);
- locally, in arm64 Linux (an `ubuntu:24.04` container on an Apple-silicon Mac, with `valgrind`
  and the pinned toolchain): `cargo run -p solid_scaling --release -- instructions` (verify) or
  `… -- instructions --record`.

## Key types and entry points

- `shapes`: the catalog. A shape is a construct (what grows: n siblings, n-deep nesting, n
  references to one thing, one item of size n) in a context (where it is written: the top
  level, a function, a component, an effect, an attribute, a `class`, a child, a `Show`
  callback, a memo, a handler, an element, a `For`, a fragment, a native element's, a
  component's, a spread element's, an SVG element's, an input's or a custom element's
  attributes), named `pattern/construct@context` (unique): 546 shapes. Sizes: 64 items (siblings,
  references), 256 levels (nesting: past the facts' depth gate at every size, which bounds what
  they do below it and would otherwise make the growth jump), 8,192 characters (size).
- `workloads::Workload`: `dom`, `dom-hydratable`, `dom-lower-show`, `ssr`, `ssr-hydratable`,
  `universal` (`transform`, the refresh pass on) and `check` (`solid_project::Project` with every
  rule: what `solid-check` does for one file, the module summary and the cross-module rules
  included).
- `Case`, `Growth` (the three counts, the ratios), `Pins` (`pins/work.tsv`,
  `pins/instructions.tsv`: workload, shape, ratio, why), `MAX_RATIO` (2.2), `measure_all`.
- `valgrind`: the client requests (callgrind's zero and dump).
- The meters: `work` (`solid_kernel::work`: every walk of the compiler and the checker, and the
  instrumented scans; any platform) and `instructions` (callgrind, Linux: every loop), both over
  every workload.
- Binary `solid-scaling`: `work` (the work counter, any platform), `instructions` (runs itself
  under valgrind's callgrind, one process per case, each size twice, the fewer counting; it logs
  one line per case as it ends, `[done/total] case  W(n) / W(2n) / W(4n) | ratios  verdict`
  (linear, super-linear and pinned, or not pinned: a failure), the elapsed time and what is
  left every 5%, and valgrind's own output only for a case that fails), `list`, `run <workload> <shape> <size>` (one case once, for a profiler: under `valgrind
  --tool=callgrind` at n and 4n, the functions whose self cost grows about 16× are the cause);
  `--filter`, `--verbose`, `--record`, `--unjudged`. `SOLID_SCALING_SCALE=<k>` multiplies
  every size (to look at a case further out; the gate and the pins are at 1).

## Invariants

- A case is linear when W(2n) ≤ 2.2·W(n), W(4n) ≤ 2.2·W(2n) and W(4n) − W(2n) ≤ 2.2·(W(2n) − W(n))
  (the last unjudged when that growth is under 10% of W(4n): the size-dependent work is then too
  small beside the module's constant cost for the instruction counts' run-to-run variation, about
  1%, not to swamp it; the gate reports how many cases are unjudged, `--unjudged` lists them). Every case is linear or pinned; a
  pinned case may not exceed its pinned ratio by more than 5%; a pin on a case now at most 2.05
  fails (remove it: between 2.05 and 2.2 it stays, so a ratio near the threshold cannot flip
  the gate); a pin naming no shape, or a workload its meter does not judge, fails.
- Deterministic: the work counter is exact. The instruction counts are made exact by removing
  every input that varies between runs: each case runs in a valgrind process of its own (a
  case's count depends on the allocator's state the work before it left, by up to about 10%
  after other cases), on the process's main thread (callgrind counts every thread, and a second
  one adds what the host's scheduling decides), with every random seed fixed (the binary defines
  `getrandom`/`getentropy`: std's hash tables probe by their seed); each size runs twice after a
  warm-up, the fewer counting (a run pays about 1% for the state the run before left). Two
  runs, at any `--jobs`, give identical counts. The instruction pins are arm64's: the CI job
  runs on `ubuntu-24.04-arm` (valgrind 3.22); record/verify pins locally in arm64 Linux (matches
  CI's ubuntu-24.04-arm), e.g. an `ubuntu:24.04` container on an Apple-silicon Mac with
  `valgrind` and the pinned toolchain, `cargo run -p solid_scaling --release -- instructions
  --record`. x86-64's counts differ by up to about 7%.
- Every shape is a module every compile accepts (`tests/shapes.rs`).

## Tests

`tests/gate.rs` (the work gate), `tests/shapes.rs` (every shape compiles at every measured
size), `tests/crash_parity.rs` (every nesting shape: every rule on survives every depth no rule
survives, on 2 MB and 8 MB threads, through the project store and `check`): release only,
`cargo test -p solid_scaling --release`. The instruction gate: `cargo run -p solid_scaling
--release -- instructions` (Linux, valgrind).
