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
  gate, the catalog's validity, the pins' validity, crash parity on one shape per construct:
  `cargo test -p solid_scaling --release`; the log has the gate's one-line summary, `work: 3822
  cases, 3538 linear, 284 pinned, 0 NEW super-linear, …`),
  `.github/workflows/scaling-instructions.yml`, the instruction gate (below; weekly, it also runs
  crash parity on every nesting shape), and `.github/workflows/scaling-report.yml`, the report
  (below).

## What the per-PR gate sees

The work counter counts what is instrumented: every `oxc_ast_visit` walk's nodes (`enter_node`)
and the scans charged by hand (`solid_kernel::work::add`). A super-linear loop, copy or string
scan that charges nothing is invisible to it, and only the instruction gate (manual, weekly)
sees it. The `size/*` shapes (one item of n characters) count about the same at every size by
work units, since a long string is one node: their per-character cost is the instruction
gate's. (How to close this per pull request is open: PR #47's review round 2.)

## The report

`scaling-report.yml` (manual, `gh workflow run scaling-report.yml --ref <branch> [-f
engine=instructions]`) measures every case with one engine, `work` (the work counter, a minute
on `ubuntu-latest`) or `instructions` (callgrind, several minutes on `ubuntu-24.04-arm`), and
writes to the job's summary:

- the totals: linear, pinned, NEW super-linear (not pinned: fails), pins to drop (the case is
  linear), pins grown past (fails), and for work units pins to record again (the super-linear
  term fell under 90% of the pin's), for instructions the pinned cases in the noise band;
- a table by cause (a pin's reason, or "NEW: not pinned"): its cases, worst ratio and modes,
  failing causes first;
- every super-linear case: mode, shape, counts at n, 2n and 4n, ratios, verdict;

and uploads every case's line as the `scaling-report-<engine>` artifact (TSV: meter, workload,
shape, the three counts, the three ratios, the second difference, verdict, pin, cause). The job
does not fail on the gate's verdict; the summary says it. Locally: `cargo run -p solid_scaling
--release -- work --report report.md --tsv work.tsv`.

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
- `Case`, `Growth` (the three counts, the ratios, the second difference), `Pins`
  (`pins/work.tsv`: workload, shape, W(n), W(2n), W(4n), why; `pins/instructions.tsv`: workload,
  shape, ratio, why; validated: a workload or a shape that does not exist, a case pinned twice, a
  ratio that is not a finite number are errors that fail the gate), `Verdict` (the one judgement
  of a case: the gate's failures, the progress lines, the summary and the report all print it),
  `Judgement` (the verdicts, the failures, the summary line), `report` (the Markdown report, the
  TSV), `MAX_RATIO` (2.2), `measure_all`.
- `valgrind`: the client requests (callgrind's zero and dump).
- The meters: `work` (`solid_kernel::work`: every walk of the compiler and the checker, and the
  instrumented scans; any platform) and `instructions` (callgrind, Linux: every loop), both over
  every workload.
- Binary `solid-scaling`: `work` (the work counter, any platform), `instructions` (runs itself
  under valgrind's callgrind, one process per case, each size twice, the fewer counting; it logs
  one line per case as it ends, `[done/total] case  W(n) / W(2n) / W(4n) | ratios  verdict`,
  the verdict the gate gives, the elapsed time and what is left every 5%, and valgrind's own
  output with any failure of a case's measure: a nonzero exit, a dump missing or malformed),
  `list`, `run <workload> <shape> <size>` (one case once, for a profiler: under `valgrind
  --tool=callgrind` at n and 4n, the functions whose self cost grows about 16× are the cause);
  `--filter`, `--verbose`, `--record` (work: rewrites `pins/work.tsv`, the reasons kept;
  instructions: prints the pin lines), `--report <md>`, `--tsv <file>`, `--unjudged`
  (instructions), `--dumps <dir>` (instructions: the run's dumps go in a new directory of its own
  inside it). Every run prints one summary line per meter. `SOLID_SCALING_SCALE=<k>` multiplies
  every size (to look at a case further out; the gate and the pins are at 1).

## Invariants

- A case is linear when W(2n) ≤ 2.2·W(n), W(4n) ≤ 2.2·W(2n) and W(4n) − W(2n) ≤ 2.2·(W(2n) − W(n)).
  Work units judge all three for every case (they are exact: nothing is noise). Instructions
  leave the last unjudged when that growth is under 10% of W(4n) (the size-dependent work is then
  too small beside the module's constant cost for the counts' run-to-run variation, about 1%, not
  to swamp it; the two doubling ratios are still judged; the gate reports how many, `--unjudged`
  lists them). Every case is linear or pinned.
- A work pin holds the case's three counts. Its super-linear term, the second difference
  W(4n) − 3·W(2n) + 2·W(n) (for c + a·n + b·n², 6·b·n²: the constant and the linear work cancel),
  may not exceed the pinned one by more than 5% (a second quadratic in a pinned shape fails, though
  the ratio stays near 4), nor fall under 90% of it (record the pin again, so its slack cannot
  hide a later regression); a pin on a linear case fails (remove it).
- An instruction pin holds the ratio, which the case may not exceed by more than 5%; a pin on a
  case now at most 2.05 fails (remove it); between 2.05 and 2.2 it stays and the verdict says so
  ("linear within the noise band, pin kept"), so a ratio near the threshold cannot flip the gate.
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
- Every shape is a module every compile accepts, and the check workload runs, at 1, n, 2n and 4n
  (`tests/shapes.rs`).

## Tests

`tests/gate.rs` (the work gate), `tests/pins.rs` (the pins' validation and the verdicts),
`tests/shapes.rs` (every shape compiles at every measured size), `tests/crash_parity.rs` (every
rule on, a render-fact probe rule included, survives every depth no rule survives, on 2 MB and
8 MB threads, through the project store and the compile, where `check()` and `transform({
checks })` must report the same; a child with the rules on that never reached the probe fails;
one shape per construct per pull request, about 3 s on 14 cores, every nesting shape with
`SOLID_CRASH_PARITY=full`): release only, `cargo test -p solid_scaling --release`. The instruction gate: `cargo run -p solid_scaling
--release -- instructions` (Linux, valgrind).
