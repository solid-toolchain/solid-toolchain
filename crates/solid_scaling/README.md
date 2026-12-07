# solid_scaling

## Purpose

The scaling gate (FACTS2 Z): every shape of a catalog under every workload at n, 2n and 4n,
its cost measured exactly (never timed), linear or pinned. It is the gate against super-linear
cost for every PR (CI jobs `scaling` and `scaling-cover`), and its nesting shapes are the
stack-safety check.

## Layer

Harness (dev-only). Nothing depends on it. Its meters exist only in its own builds: the counter
meter's build (`coverage/cargo`: `-Cinstrument-coverage --cfg solid_scaling` on every crate, in
`target/scaling-coverage`) and `solid_kernel`'s `count-work` feature. No shipped build has
either.

## Depends on / Used by

- **Depends on:** `solid_compile`, `solid_project`, `solid_kernel` (`count-work`),
  `xxhash-rust` (the corpus sample's content hashes).
- **Used by:** CI (`.github/workflows/ci.yml`, every pull request that touches code; a docs-
  or Markdown-only one skips both): the `scaling` job and the `scaling-cover` job (below);
  `.github/workflows/scaling-instructions.yml` (the whole catalog by instructions, manual and
  weekly; weekly it also runs crash parity on every nesting shape) and
  `.github/workflows/scaling-report.yml` (the report, manual).

## Gate contract

What the gate promises on every pull request that touches code, and what it does not.

**Promised (per PR):** CI fails when

- any catalog case's quadratic part (`Q`, by counters or by allocations) rises past its
  baseline tolerance (`baseline/`: `max(2% of the baseline Q, 128)`; below), a pinned case's
  curvature grows past its pin, or an unpinned case becomes super-linear by the curvature bound;
- any catalog case's output (a compile's code in bytes, the check's diagnostics: the **output**
  meter, below) becomes super-linear by its curvature bound (`max(1%, 96·n)`), or grows past
  its pin (`pins/output.tsv`, empty);
- a catalog nesting shape (one per construct, its context rotated by the head commit's hash,
  and `nesting/elements@element`; `tests/crash_parity.rs`) crashes with every rule on at a depth
  the same host survives with no rule, on 2 MB and 8 MB threads, in the plain release build;
  or when an entry point a user runs (`solid-check --no-types`, the binding's `compile` and
  `check`) aborts on such a shape at 2k, 4k, 8k or 16k levels, in a child process (#54);
- the Valgrind cover (generated, never committed: about 185 shapes, 1295 cases) finds a new super-linear case, or a
  pinned case past its pin, by instruction counts;
- the corpus gate's total (64 real files compiled and checked under the 7 workloads; "The
  corpus gate", below) rises more than 1% over the same sample's total on the pull request's
  base, or one workload's sum more than 2% over its own, measured in the same job, by counters
  (`scaling` job) or by instructions (`scaling-cover` job), or a file of the sample is missing
  or changed.

**Not promised:**

- code paths the catalog does not exercise: a loop only some construct in some context reaches,
  where no shape writes that construct in that context;
- quadratics below the tolerance at catalog sizes (n = 64 items, 256 levels, 8,192 characters):
  a move of `Q` of at most 128 units, or within 2% of a case's recorded `Q`;
- a crash in a nesting shape the pull request's rotation did not pick: each pull request runs
  one context per construct (41 of the 193 nesting shapes), every shape is picked across pull requests,
  and the weekly run (`scaling-instructions.yml`, `SOLID_CRASH_PARITY=full`) runs them all;
- a constant-factor slowdown under 1% of the corpus sample's total and under 2% of each
  workload's sum in one pull request (slowdowns that add up over many pull requests: each is
  judged against its own base), one confined to a few files of the sample (a file's own move is
  reported, never judged), or one in code the sample does not reach (a mode or an option the
  workloads do not set, a construct no sampled file writes);
- loops inside the standard library (`slice::contains`, `str::find`, memcpy) outside the cover:
  the counters do not see them, and the cover holds 192 of 809 shapes. The weekly full
  instruction run (`scaling-instructions.yml`) is the backstop.

## The per-PR gate

Three meters of the work, and one of what it produces. The counters, the allocations and the
output are exact (the same count in every run) and run in one build and one run; the
instructions are the backstop for what the first two cannot see.

| Meter | What it counts | Sees | Does not see |
|---|---|---|---|
| **counters** (`pins/counters.tsv`) | LLVM's coverage counters over every crate of the graph, ours and the dependencies (oxc included), summed in-process, plus `solid_kernel::work`'s hand-charged units | every loop iteration, call and closure of compiled code we build, instrumented by hand or not; oxc's lexer per byte, so the `size/*` shapes' per-character cost | the standard library (prebuilt, no counters): a closure-free scan (`slice::contains`, `str::find`), a raw copy (memcpy, memmove) |
| **allocations** (`pins/allocations.tsv`) | allocations and reallocations of the global allocator (a counting allocator, that build only) | a copy that allocates per item (a list of strings cloned per item) | a copy that is one allocation, whatever its length; arena growth (not the bytes: oxc's arena doubles its chunks, which makes bytes a step function) |
| **output** (`pins/output.tsv`) | what each measured run produces (`Workload::run`): the bytes of a compile's code (or error), the number of the check's diagnostics; the same on every platform and build | output quadratic in the input whatever the work behind it: one `std` fill per line wrote the indentation of #143 (16k nested classes printed 1 GB, 32k nested `<Show>`s 7.5 GB), which no other exact meter saw | the work (a quadratic that prints nothing); a curvature under `96·n` (below) |
| **instructions** (`pins/instructions.tsv`, the cover per PR) | callgrind's instruction counts, the plain release build, its measuring processes on a bump allocator (`src/bump.rs`, "The instruction meter's allocator" below) | everything that executes but the allocator: our code and the dependencies, the standard library's loops, every copy | the shapes outside the cover, until the weekly run; the allocator's own work (the allocation meter counts the calls) |

- **`scaling` job** (`ubuntu-24.04-arm`, two parts, each with the build):
  `coverage/cargo test -p solid_scaling --release`, `--test gate --test mutants` in one part and
  every other target (and the corpus gate) in the other. The gate (`tests/gate.rs`) measures the
  whole catalog twice, sharded over different process counts, and fails on any count that
  differs (determinism, on the runner), on any case that is neither linear nor within its
  pin, and on any case whose curvature moved past its baseline (below). The log has one summary
  line per meter (`counters: 4438 cases, 4368 linear, 70 pinned, 0 NEW super-linear, …;
  baseline: 4438 same, 0 within tolerance, 0 ROSE past it, 0 fell past it, 0 missing`). On failure the job writes the report to its summary and uploads
  every case's line (`scaling-counters-<part>` artifact): CI's counts are the source of truth for
  the pins. The same job runs the mutants, the pins' and the cover's validity and the catalog's
  validity.
- **`scaling-cover` job** (`ubuntu-24.04-arm`, Valgrind 3.28.0, below; two parts: crash parity
  with the corpus gate, and the cover): crash parity on one
  nesting shape per construct (the context rotated by `SOLID_CRASH_PARITY_SEED`, the head
  commit's hash; the log lists the shapes, and the same seed reproduces the run) in the plain
  release build without `count-work` (`cargo test -p
  solid_scaling --release --no-default-features --test crash_parity`: the shipped build's stack
  limits, each host searched in processes of its own), then `solid-scaling instructions --cover`
  on the cover, about 2.5 minutes of measuring on 4 vCPU (3.2 under glibc's malloc before #101), against `pins/instructions.tsv`; the
  report in the job's summary.

### The mutants

`tests/mutants.rs` plants each super-linear regression of PR #47's reviews
(`solid_kernel::work::mutant`, compiled only with `--cfg solid_scaling`, switched on by
`SOLID_SCALING_MUTANT`) and requires the gate's verdict:

| Mutant | What it plants | Caught per PR by |
|---|---|---|
| `rule-scan` | a rule scanning the module's text per JSX element (`bytes().filter(..)`) | counters (61 cases) |
| `emitter-nested-loop` | the DOM emitter looping over every sibling per child | counters (all 30 cases that reach it rise past their baseline; 15 are NEW by the curvature bound) |
| `reference-copy` | a fact cloning a growing list of names per reference | allocations and counters |
| `pinned-growth` | a second, counted quadratic in shapes pinned for one (the nested callbacks, pinned for oxc's semantic analysis) | the pins' curvature |
| `universal-input-scan` | the universal emitter scanning the earlier siblings at each `<input>` in an `<li>`: one case (`universal siblings/inputs@for`), Q +12,288, under its curvature bound and outside the cover | the baseline (counters) |
| `unbounded-indentation` | the printer indenting every tree whatever its depth (`solid_kernel::MAX_INDENTED_DEPTH` off), as before #143: output quadratic in the nesting, written by `std` fills | **output only** (the 24 compiles of `nesting/classes@`; Q = 1,572,864 against a bound of 42,149) |
| `reference-contains` | `slice::contains` over a growing list of distinct names per reference, the one searched for last | **instructions only** (the cover: 48 of the 175 `references/` cases) |
| `reference-raw-copy` | a growing text, a 256-byte line per reference, cloned per reference (memcpy) | **instructions only** (the cover: 36 of the 175 `references/` cases) |
| `corpus-slowdown` (`tests/corpus.rs`) | 8 units per node of the taken-names scan: linear everywhere, a constant factor on ordinary code | the corpus gate's total (+1.22% on main at c2244a70) |
| `corpus-ssr-slowdown` (`tests/corpus.rs`) | 72 units per node of the SSR emitter's roots (`take_sources`): linear everywhere, a constant factor in the SSR workloads alone | the corpus gate's SSR workloads (+2.86% and +2.83% at 34ddaab7, the total +0.81%: under its own limit) |

`reference-contains` and `reference-raw-copy` pass the exact gate by design; the test asserts
it, so this table stays true. Their cover counts are measured by hand (`SOLID_SCALING_MUTANT=<name>
crates/solid_scaling/coverage/cargo run -p solid_scaling --release -- instructions --cover
--filter references/`, under Valgrind): the counter meter's build, whose coverage counters add
to the instructions but not to these verdicts, and whose allocator is glibc's (47 and 35 cases
there; the table's counts are the bump allocator's, measured with it switched on in that build
for #101). Until #101 neither was caught: the first matched
the first entry of a list that repeated one name, the second copied a few bytes per reference,
and both stayed under 2.2 (on glibc's malloc as on the bump allocator).
Closing them per PR on the whole catalog needs the standard library instrumented
(`-Zbuild-std`), a follow-up (its exactness on Linux and 269 extra cases are untriaged).

### The cover

Generated wherever it is used, never committed (`src/cover.rs`: `instructions --cover`, `work
--cover` and `list --cover` compute it; `solid-scaling cover` prints it): a function of the
catalog and `pins/instructions.tsv`, so two pull requests that add shapes never conflict on it,
and no pull request has a cover file to regenerate. `tests/cover.rs` checks what it holds. A
greedy set cover over the catalog in which every construct (204) and every pair of a pattern
and a context (91) appears at least once. At each step the shape covering the most of what is
still uncovered wins; among equals the one with the most instruction pins, then catalog order.
223 of 910 shapes, under the 7 workloads: 1561 cases. It holds 16 of the 78 pinned cases and
all 16 pinned (workload, construct) families: a cost that needs one construct in one
context outside it is seen per PR by the counters if it runs in code we build, and by the
weekly whole-catalog run otherwise (the counts above as of this writing; `solid-scaling cover`'s
header gives today's).

### The instruction meter's allocator

The processes that measure instructions (`instructions-run`, `corpus-run`, and `run` for a
profiler) switch the global allocator to a bump allocator before their first run
(`src/bump.rs`): an allocation is a pointer bump, a free does nothing, and a reallocation grows
in place when it is the last allocation, else copies. Under glibc's malloc, a case's count held
allocator work that does not grow with n but moves by thousands of instructions with the heap
state the work before it left (`malloc_consolidate` and `unlink_chunk` folding free chunks,
`_int_malloc` searching the bins), and it moved ratios across 2.2 on unrelated pull requests:
`check siblings/mapped-filter-chain@const` read 2.118, 2.184, 2.209, 2.330 and 2.025 (a third
of its W(n) was the allocator), `check siblings/solid-reexports@nocheck` 2.218 on one base and
1.943 on the next (`malloc_consolidate` + `unlink_chunk`: 209k of its 215k excess), each a pin
added and dropped again (#101). With the bump allocator they read 1.998 and 2.027. The three
`siblings/booleans@custom-element` pins (a "dip at 2n" that moved between machines, #45) were
the allocator's too: 1.98 now. No pin is the allocator's. The other way: six
`nesting/stale-nested-closures` cases under the SSR workloads (debt #82, its `@top` cases already
pinned) read 2.54 to 2.56 once glibc's constant work no longer dilutes their growth, and are
pinned with it. Measuring is faster too: the cover takes about 25% less time.

What it keeps: every instruction of our code and the dependencies, the standard library's loops
(`slice::contains`, `str::find`), and every byte copied (memcpy in a clone, a reallocation that
moves): `reference-contains` and `reference-raw-copy` fail the cover as before. What it drops:
the allocator's own work, whose growth is the allocation meter's (the number of calls). Only the
plain build has it: the counter meter's build keeps its counting allocator on the system's,
unchanged (a branch of ours per allocation would add to every case's coverage counters), and
the parent processes and the tests never switch it on. Memory is never reused: a case's child allocates what its seven runs allocate,
and the corpus child what three runs of every sampled file do, in 64 MiB chunks. The corpus
gate measures its base with the base's own binary, so both sides run the same allocator once
the base has it (the pull request that switched, #101, measured a glibc base: its corpus total
fell).

### Pins

- **Exact meters (counters, allocations, output): the curvature decides.** Q = W(4n) − 3·W(2n) +
  2·W(n) (for a + b·n + c·n², 6·c·n²: the constant and the linear work cancel). A case is
  super-linear when Q > max(1% of W(4n), 3·n) (n: the shape's items, levels or characters;
  96·n for the output, `OUTPUT_PER_ITEM`: names gaining a digit, printed many times per item,
  reach 45.6·n, and code nested below the printer's indentation bound 84·n, both linear at
  larger sizes; one byte per pair is 192·n), whatever its ratios; the ratios are printed, not
  judged. The output has no baseline (`Meter::baselined`): its curvature is exact and small
  beside the bound for every linear case. So a linear change (a slope, a
  speed-up) never moves a verdict, and a quadratic small beside the linear work does not hide
  under a ratio of 2.2.
  - 1% (`CURVATURE_SHARE`, compared exactly in integers: 100·Q ≤ W(4n)): the catalog's unpinned
    counter cases run continuously up to 0.82% of W(4n) (name digits growing at 100 items,
    per-byte work, a few small scans), then nothing until 1.16%, where the known quadratic families start. At n = 64 one more pass over the
    earlier siblings at each sibling, one unit per pair (Q = 12,288), exceeds it wherever W(4n)
    is under 1.23M.
  - 3·n (`CURVATURE_PER_ITEM`): where W(4n) is small (allocations). A per-item cost that starts
    at a threshold (a name gains a digit at item 100: one allocation more per item from there)
    has Q ≈ 1.1·n per site, the catalog's largest two sites (2.1·n); a copy per pair has Q ≈
    3·n² = 192·n; an n·log n (a list growing per nesting level) shows from two reallocations per
    level (`dom-lower-show nesting/show-callbacks`, 3.9·n, pinned).
- An exact pin holds the case's three counts. Its curvature is judged first: more than 2% above
  the pin's, a second super-linear cost in a pinned shape (fails, though the ratio stays near
  4); within 2%, pinned, whatever linear work changed; more than 2% below, linear now (the pin
  goes) or a smaller quadratic (record it again, so the slack cannot hide a later regression).
  A pin whose curvature is within the per-item floor (3·n) pins nothing and goes: the judge's
  and the recorder's one rule (`Limit::pins_something`), not the share of W(4n), so a pin
  re-recorded after linear work grew beside its quadratic stays a pin. `--record` writes what
  the gate's verdicts say, keeping the counts of a pin held within its slack; accepting a
  higher curvature is that explicit re-record, and what it writes the judge then holds
  (`tests/pins.rs`, `verdict → record → parse → verdict`).

### The baseline

The curvature bound says whether a case is super-linear at all; the baseline says whether this
pull request made any case's quadratic part larger. `baseline/<pattern>/<construct>.tsv` holds
every case's Q and W(4n) by both exact meters: one file per construct
(`baseline/siblings/inputs.tsv` holds every `siblings/inputs@…` shape), one line per shape, the
seven workloads in order. The split keeps pull requests apart: one that adds a construct adds a
file, one that re-records a construct touches that file only, so two pull requests on
different constructs never conflict on the baseline. Loading reads every file; a file for a
construct the catalog no longer has, a line for a removed shape, or a line in another
construct's file is an error. A
case fails when its Q moves from the baseline's by more than `max(2% of |Q|, 128)`
(`baseline::tolerance`), in either direction (a fall must be recorded, so a stale baseline
cannot hide a later regression up to the old Q), whatever its W(4n). So a quadratic small
beside the case's linear work fails: the `universal-input-scan` mutant adds Q = 12,288 under a
bound of 43,941.

- The floor, 128, from measured noise: four benign edits on the whole catalog (linear work per
  child in the DOM emitter, `Vec` presizing removed in three places, a hash set growing with the
  module, sets presized) moved Q in up to 327 cases, by at most 5 counter units and 1
  allocation; none failed. A new per-item step (a name gaining a digit at item 100) is Q ≈ 72.
  A real quadratic moves far more: reverting round 3's `classify::push` fix is +24,581 in 8
  cases.
- `--record` records the baseline with the pins, writing an entry only when it must: a case
  past its tolerance, a new case, or a case whose Q moved by more than half its tolerance
  (`baseline::refreshes`; that drift is refreshed, so small benign moves cannot add up across
  pull requests into one spurious failure: an entry reaches its tolerance only when one pull
  request moves it by more than half of it, and that pull request's record refreshes it). An
  entry whose Q moved less, or whose W(4n) alone moved (linear work), keeps its bytes, and only
  the files whose text changed are written (a removed construct's file is deleted): a rule pull
  request's record leaves the constructs it did not change alone. It prints what moved past the
  tolerance and the drift it refreshed (`baseline recorded: k entries past their tolerance (r
  rose, f fell), m new; drift refreshed past half the tolerance: d entries (|ΔQ| s in all, at
  most x); w more moved less (…) and keep their numbers`, then the largest moves by case, then
  the files written). Recorded on arm64 Linux, as the pins; macOS's Q differs from Linux's in a
  few counter cases by at most 48, within half the floor, so the gate passes on both and a
  record on either leaves the other's entries as they are.
- `--record --filter <text>` records the matching cases only: the others keep their pins and
  their baseline entries untouched. A new shape is written to the baseline once all seven of
  its workloads are measured (a filter on its name does that); otherwise the run says it was not
  written (`tests/baseline.rs`, `tests/pins.rs`).
- **Instructions: the ratios decide.** A case is linear when W(2n) ≤ 2.2·W(n), W(4n) ≤ 2.2·W(2n)
  and W(4n) − W(2n) ≤ 2.2·(W(2n) − W(n)), the last judged when the growth is at least 10% of
  W(4n). Callgrind's counts vary about 1% from run to run and shift with every unrelated change
  of the code around a case: an absolute curvature pin would churn on every pull request, and
  1% of W(4n) sits inside the noise of Q (which amplifies each count's error up to 6×). A ratio
  is scale-free. Its price is what the exact meters avoid: a quadratic small beside the linear
  work passes under 2.2, and a large linear change can cross it. Ratios print with three
  decimals (2.204, not 2.20).
- An instruction pin holds the ratio, which the case may not exceed by more than 5%; a pin on a
  case at most 2.05 fails (remove it); between 2.05 and 2.2 it stays, and the verdict says so
  ("linear within the noise band, pin kept").
- Every pin has a cause. A new super-linear case is a bug to fix, not a pin to add.
- Recording: the exact pins in arm64 Linux, as CI's runner (an `ubuntu:24.04` container on an
  Apple-silicon Mac): `crates/solid_scaling/coverage/cargo run -p solid_scaling --release --
  work --record` rewrites both pins files, the reasons kept, and the baseline files that must
  change; review the diff. `--record` refuses to
  run on any other platform unless `--off-ci-platform` is passed. macOS counts differ from
  Linux's by a small constant per case (27 units in most), which Q cancels: the Linux pins pass
  on macOS too, but CI is the reference. A toolchain bump moves the counters: re-record in the
  bump PR, with no other change in it. Instruction pins: `gh workflow run
  scaling-instructions.yml -f mode=record`, or the container, as below.
- Pins near a threshold (an instruction ratio within a few hundredths of 2.2, or of its pin's
  5% slack; a dip at 2n that moves between machines) are recorded on the CI runner itself, not the local container, which does not
  reproduce the runner's dips: `gh workflow run scaling-report.yml --ref <branch> -f
  engine=instructions -f record=true [-f filter=<text>]` (or `-f engine=work`), then copy the
  lines from the `scaling-record-<engine>` artifact. Never lower such a pin below the runner's
  value.

## The corpus gate

What the catalog cannot see: a constant-factor slowdown on ordinary code (a pass twice as
costly per node, a cache that stopped hitting) leaves every shape linear. `src/corpus.rs`
compiles and checks a fixed sample of real files under the 7 workloads and sums the work:

- **The sample** (`corpus/sample.tsv`): 64 `.tsx` files of the pinned real-world corpus
  (`packages/compiler/corpus/sources.json`: MIT-licensed Solid codebases, each pinned to a
  commit), eight per source, by source, path, size and xxh3 hash. The files are never committed
  (the corpus's rule for third-party code): CI fetches the pinned sources (`node
  packages/compiler/scripts/corpus.mjs fetch`, cached by `sources.json`), and the hash proves
  each file is the one both sides count. `solid-scaling corpus-pick` writes the sample: in
  each source, the files of at least 200 bytes by size, the middle one of each of eight equal
  bands, so it spans leaf components to large pages without one huge file dominating. A
  generator over pinned files rather than committed copies: the license question never comes
  up, the sample stays real code as the sources move (bump `sources.json`, re-pick), and
  the fetch is the one three other CI jobs already cache.
- **The meters:** the counters (`solid-scaling corpus`, the counter meter's build; each file
  run once unmeasured, then counted: 0.3 s, deterministic) in the `scaling` job, and
  instructions (`solid-scaling corpus --instructions`: one callgrind process per workload, each
  file the fewer of two runs: about 14 s) in the `scaling-cover` job.
- **The comparison:** `scripts/corpus-gate.sh <meter> [<base>] [<report.md>]` measures the
  sample on the base commit (by default the checkout's first parent: in a pull request's job,
  whose checkout is the merge commit, the base branch's head, so the change measured is exactly
  the pull request's), writing it with `corpus --tsv`, then on the checkout, judged with
  `corpus --against`: the same job, the same runner, the same Valgrind, so even the instruction
  counts (about 3% apart between the runner and an arm64 container) compare. Nothing is
  committed, so nothing drifts as pull requests merge, and no two pull requests touch the same
  file. It checks the base out in place and back (a second worktree into the same target
  directory would not do: cargo takes crates of the same name at the same relative path for
  fresh), so cargo rebuilds only the crates the change touches, on each side, with the cached
  dependencies: about 40 s of build and the meter's run (0.3 s; 14 s) per job, off the critical
  path (the instructions meter, at one codegen unit: about 3 min in all where the cache holds
  only 16-unit builds, below). When the base cannot be measured (it does not build, has no `corpus --tsv`, or its
  sample is not in the fetched corpus), the gate warns in the job's summary and passes. Locally,
  on a clean tree: `crates/solid_scaling/scripts/corpus-gate.sh counters "$(git merge-base HEAD
  origin/main)"`; or by hand, `corpus --tsv base.tsv` on one commit and `corpus --against
  base.tsv` on another.
- **The verdict:** each meter's total, and each workload's sum, over the file-workload pairs
  both sides measured; it fails when the head's total rises more than 1% over the base's
  (`RISE_PERCENT`), or one workload's sum more than 2% over its own (`WORKLOAD_RISE_PERCENT`). A
  slowdown in one workload is a small share of seven: a planted SSR slowdown, +2.8% in both SSR
  workloads, moved the total +0.82% and passed while only the total was judged (#51). Both limits
  stand above the instruction counts' noise on the runner ("The noise", below). A sum that falls
  past its limit is reported ("fell past the threshold") and passes: the base is measured with
  each pull request, so the next one is judged against the lower count and nothing is left to
  re-record, but a large fall can also be work a change skips by mistake, so the report asks the
  pull request to name it. A pair only one side measured (a re-picked sample, a new workload) is
  listed and not compared. A file of the sample that is missing or changed fails (exit 2:
  `SOLID_SCALING_REQUIRE_CORPUS` in the `scaling` job's tests, and the head's run). The report
  (`--report`, in the job's summary) gives each workload's change and verdict and the 20 largest
  moves by file. A file's move is never judged: a file's own noise
  is small (at most 1.25% below), but a change that means to do more work on some construct
  moves the few files that write it by far more than any limit the gate could hold.
- **The self-test:** `tests/corpus.rs`, in the `scaling` job: today's code measured, then judged
  against that measurement (the counters are exact: +0.000%), with `corpus-slowdown`
  planted (+1.22% on main at c2244a70: fails; its share falls as the checker grows, so raise its units per node when it nears 1%),
  and with `corpus-ssr-slowdown` planted (the SSR workloads +2.86% and +2.83% at 34ddaab7: fail;
  the total +0.81%, which the test requires under 1%: lower its units if the SSR workloads' share
  of the total grows, raise them if their own rise nears 2%).
- **By hand on the runner:** `gh workflow run scaling-report.yml --ref <branch> -f
  engine=corpus` runs both meters against the branch's merge base with main.
- **The noise:** `gh workflow run scaling-report.yml --ref <branch> -f engine=corpus-noise [-f
  commits=16]` measures the sample by both meters on each of the branch's last first-parent
  commits, each with its own binary (`scripts/corpus-noise.sh`), and `solid-scaling
  corpus-noise` reports each consecutive pair's change by workload and meter (the measurements
  are the `corpus-noise` artifact). The counters are exact: where a workload's counters did not
  move, its instructions' change is noise. Measured on `ubuntu-24.04-arm` for #51, over the 15
  pairs from d7ebcb2b to 34ddaab7 and this change: 9 of the 15 pairs moved no workload's
  instructions at all (an unchanged compiler path compiles to the same instructions); the three
  that touched `solid_semantic`, which every workload runs, moved every workload together, by
  -0.25%, +0.30% and -0.66% (the largest single workload: universal -0.671%; check -0.453%),
  the total by -0.62% at most. Per file, where the counters stood still: 6,159 moves, 99th
  percentile 0.79%, largest 1.25%, none past 2%. So 2% per workload is three times the
  largest workload move seen, and 1% for the total stays above the total's. The moves are
  common-mode (one layout shift in shared code moves every workload alike), so a per-workload
  limit no tighter than the total's would not lose margin to seven workloads each moving on its
  own. Measure again (and the limits with it) when a run shows a workload move past 1% that the
  counters do not explain.
- **One codegen unit:** the instructions meter builds both sides with
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1` (`corpus-gate.sh`, `corpus-noise.sh`). Measured again
  on 2026-12-06, over main's 15 pairs to 34cfe398 at the default 16 units: the largest workload
  move with the counters still was +0.63% (F3, a646313b). Then fact F4 (#272), a module in
  `solid_semantic` that nothing called yet, moved every workload by +1.17% to +1.25% (the total
  +1.21%: fails) with the counters at +0.000%: adding a module repartitions the crate's units,
  and what is inlined where. The same change with one unit on both sides: -0.001% (the
  scaling-report corpus run 47632432667). The cover and the counters build as before.

## The report

`scaling-report.yml` (manual, `gh workflow run scaling-report.yml --ref <branch> [-f
engine=instructions]`, on `ubuntu-24.04-arm`) measures every case with one engine, `work` (the
exact meters, counters and allocations, in the counter meter's build: about a minute) or
`instructions` (callgrind on the whole catalog, several minutes), and writes to the job's
summary:

- the totals: linear, pinned, NEW super-linear (not pinned: fails), pins to drop (the case is
  linear), pins grown past (fails), and for the exact meters pins to record again (the
  curvature fell by more than 2%), for instructions the pinned cases in the noise band;
- a table by cause (a pin's reason, or "NEW: not pinned"): its cases, worst ratio and modes,
  failing causes first;
- every super-linear case: mode, shape, counts at n, 2n and 4n, ratios, verdict;

and uploads every case's line as the `scaling-report-<engine>` artifact (TSV: meter, workload,
shape, the three counts, the three ratios, the curvature, verdict, pin, cause). The job does not
fail on the gate's verdict; the summary says it. Locally: `crates/solid_scaling/coverage/cargo
run -p solid_scaling --release -- work --report report.md --tsv work.tsv`.

## The whole catalog by instructions

Weekly on main (`scaling-instructions.yml`'s schedule, Mondays), and manually: on a perf or
facts pull request, and before merging a change to `pins/instructions.tsv`.

- in CI, on `ubuntu-24.04-arm`: `gh workflow run scaling-instructions.yml --ref <branch>`
  (verify), or with `-f mode=record` (prints the pin lines of every super-linear case and
  uploads them as the `instructions-record` artifact);
- locally, in arm64 Linux (an `ubuntu:24.04` container on an Apple-silicon Mac, with Valgrind
  3.28.0 and the pinned toolchain, below): `cargo run -p solid_scaling --release --
  instructions` (verify) or `… -- instructions --record`; `--cover` for the per-PR cover only.

### Valgrind

The instruction pins are **Valgrind 3.28.0**'s counts (callgrind's counts change between
versions), built from the release tarball by `scripts/valgrind.sh <prefix>`: the exact version,
the tarball's SHA-256 pinned (checked against the release's PGP signature, Mark J. Wielaard's key
`28FF4B30A88D5523A7E2CBA20376A15C6FFC11CD`, when it was pinned). CI (`scaling-cover`,
`scaling-instructions.yml`, `scaling-report.yml`, all on `ubuntu-24.04-arm`) builds it once and
caches the prefix with `actions/cache`, keyed by version, runner OS and arch and the script; no
apt Valgrind. `solid-scaling instructions` refuses any other version on the `PATH`. To
reproduce CI's counts on an Apple-silicon Mac:

```sh
docker run --rm -it -v "$PWD":/src -w /src ubuntu:24.04 bash
apt-get update && apt-get install -y build-essential curl bzip2 ca-certificates pkg-config git
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
. ~/.cargo/env && rustup toolchain install   # rust-toolchain.toml's
crates/solid_scaling/scripts/valgrind.sh /opt/valgrind && export PATH=/opt/valgrind/bin:$PATH
CARGO_TARGET_DIR=/tmp/target cargo run -p solid_scaling --release -- instructions --record
```

A Valgrind upgrade changes every instruction pin: bump the script's version and checksum and
`VALGRIND` in `src/main.rs` and re-record the whole catalog (`--record`), in a pull request of
its own.

## Key types and entry points

- `shapes`: the catalog. A shape is a construct (what grows: n siblings, n-deep nesting, n
  references to one thing, one item of size n) in a context (where it is written: the top
  level, a function, a component, an effect, an attribute, a `class`, a child, a `Show`
  callback, a memo, a handler, an element, a `For`, a fragment, a native element's, a
  component's, a spread element's, an SVG element's, an input's or a custom element's
  attributes, a module TypeScript does not check, a module-level `"use server"` file, a module graph: the checked module and the
  files its imports lead through, each after a `shapes::FILE` line, which the check workload
  loads as one project so the cross-module export queries walk them), named
  `pattern/construct@context` (unique): 809 shapes. Sizes: 64 items (siblings,
  references), 256 levels (nesting: past the facts' depth gate at every size, which bounds what
  they do below it and would otherwise make the growth jump), 8,192 characters (size).
- `workloads::Workload`: `dom`, `dom-hydratable`, `dom-lower-show`, `ssr`, `ssr-hydratable`,
  `universal` (`transform`, the refresh pass on) and `check` (`solid_project::Project` with every
  rule: what `solid-check` does for one file, the module summary and the cross-module rules
  included; its `render` section says the project compiles for the DOM and has no server
  render, resolved for the browser, so the rules whose premise is the output mode,
  `no-react-specific-props` and `style-prop`, or the build that runs the module,
  `no-single-arg-create-effect`, run past it).
- `Case`, `Growth` (the three counts and their meter, the ratios, the curvature), `Meter`
  (`counters`, `allocations`, `output`, `instructions`; `per_item`, `baselined`), `Pins`
  (`pins/counters.tsv`, `pins/allocations.tsv`, `pins/output.tsv`:
  workload, shape, W(n), W(2n), W(4n), why; `pins/instructions.tsv`: workload, shape, ratio,
  why; validated: a workload or a shape that does not exist, a case pinned twice, a ratio that
  is not a finite number are errors that fail the gate), `Verdict` (the one judgement of a
  case: the gate's failures, the progress lines, the summary and the report all print it),
  `Judgement` (the verdicts, the failures, the summary line), `report` (the Markdown report,
  the TSV), `cover` (the per-PR instruction cover), `meter` (the coverage counters' sum, the
  counting allocator), `CURVATURE_SHARE` (1%) and `CURVATURE_PER_ITEM` (3), `MAX_RATIO` (2.2).
- `valgrind`: the client requests (callgrind's zero and dump).
- `bump`: the instruction meter's allocator, switched on by the measuring processes.
- Binary `solid-scaling`: `work` (the exact meters; the counter meter's build only: the cases
  sharded over `--jobs` processes of one thread, the counters being the process's; `--twice`
  measures again over one process fewer and fails on any difference), `instructions` (runs
  itself under valgrind's callgrind, one process per case, each size twice, the fewer counting;
  it logs one line per case as it ends, `[done/total] case  W(n) / W(2n) / W(4n) | ratios
  verdict`, the verdict the gate gives, the elapsed time and what is left every 5%, and
  valgrind's own output with any failure of a case's measure: a nonzero exit, a dump missing or
  malformed), `cover` (prints the generated cover), `list`, `run <workload> <shape> <size>` (one case
  once, for a profiler: under `valgrind --tool=callgrind` at n and 4n, the functions whose self
  cost grows about 16× are the cause); `--filter`, `--cover` (the cover's shapes only),
  `--verbose`, `--record` (exact meters: rewrites their pins files, the reasons kept;
  instructions: prints the pin lines), `--report <md>`, `--tsv <file>`, `--unjudged`
  (instructions), `--dumps <dir>` (instructions: the run's dumps go in a new directory of its
  own inside it). Every run prints one summary line per meter. `SOLID_SCALING_SCALE=<k>`
  multiplies every size (to look at a case further out; the gate and the pins are at 1).

## Invariants

- Every case is linear or pinned, by each meter (the rules: "Pins" above).
- Deterministic: the exact meters count the same in every run (checked on every PR: the gate
  measures twice); each case's sizes run once, unmeasured, before they are measured, so what
  runs once per process is no case's cost, and a process measures one case at a time. The
  instruction counts are made exact by removing
  every input that varies between runs: each case runs in a valgrind process of its own (under
  glibc's malloc a case's count depended on the heap the work before it left, by up to about
  10% after other cases; the process still starts from nothing), on the bump allocator ("The
  instruction meter's allocator": no allocator step depends on the heap's history), on the
  process's main thread (callgrind counts every thread, and a second
  one adds what the host's scheduling decides), with every random seed fixed (the binary defines
  `getrandom`/`getentropy`: std's hash tables probe by their seed); each size runs twice after a
  warm-up, the fewer counting (a run pays about 1% for the state the run before left). Two
  runs, at any `--jobs`, give identical counts. The instruction pins are arm64's, Valgrind
  3.28.0's: the CI jobs run on `ubuntu-24.04-arm`; record/verify locally in arm64 Linux with the
  same Valgrind ("Valgrind", above). x86-64's counts differ by up to about 7%.
- Every shape is a module every compile accepts, and the check workload runs, at 1, n, 2n and 4n
  (`tests/shapes.rs`).

## Tests

The counter meter's build: `crates/solid_scaling/coverage/cargo test -p solid_scaling --release`
(CI's `scaling` job). `tests/gate.rs` (the gate, measured twice), `tests/mutants.rs` (the
mutants), `tests/pins.rs` (the pins' validation, the verdicts, the recorder's round trip),
`tests/baseline.rs` (the committed baseline holds every case, one canonical file per construct;
stale and misplaced files and lines are errors; its tolerance and record, which leaves
unchanged files untouched, `--filter`'s new shape and new construct), `tests/corpus.rs` (the sample is well formed, the judge's
thresholds over the base, the total's and each workload's, and the falls it reports; the noise report; the corpus gate holds against itself and catches `corpus-slowdown` by its total and `corpus-ssr-slowdown` by its SSR workloads), `tests/cover.rs` (the
generated cover covers what it says; no cover file is committed), `tests/shapes.rs` (every shape
compiles, and the check workload runs, at every measured size), `tests/crash_parity.rs` (every
rule on, a render-fact probe rule included, survives every depth no rule survives, on 2 MB and
8 MB threads, through the project store and the compile, where `check()` and `transform({
checks })` must report the same; a child with the rules on that never reached the probe fails;
a shape that fails at 16 levels fails; `no_entry_point_aborts`: the CLI and the binding, each
in a child process on 2 MB and 8 MB threads, finish at 2k, 4k, 8k and 16k levels; one shape per
construct per pull request, rotated by
`SOLID_CRASH_PARITY_SEED`, every nesting shape with `SOLID_CRASH_PARITY=full`, weekly on the
plain release build; `the_rotation_covers_every_shape_at_the_same_cost`). In a plain build
(`cargo test -p solid_scaling --release`) the gate and the mutants are ignored. The instruction
gate: `cargo run -p solid_scaling --release -- instructions [--cover]` (Linux, valgrind).

## Follow-ups

- A code-coverage report of the catalog run (which loops of ours no shape reaches), to find the
  unexercised paths the gate cannot see.
- Fuzzed shapes: constructs combined in contexts the catalog does not write by hand.
- A static lint for a scan of a collection inside a loop over it (the shape of most of the
  quadratics found so far).

- The standard library instrumented (`-Zbuild-std`): the counters would see `contains` and
  `str` searches on the whole catalog (memcpy still not); needs its exactness on Linux and the
  269 cases it adds triaged.
- A byte meter that works: the arena's `used_bytes()` reported where each `Allocator` drops.
- The depth gate silences the render facts, the constants and the call graph for a whole file
  once any part of it is deeper than the bound (the spec allows it): a gate per function or
  subtree, or chains counted along their spine, would keep the rest of the file checked.
