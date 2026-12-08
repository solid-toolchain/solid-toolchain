#!/usr/bin/env bash
# The delta gate (crates/solid_diff/README.md, "The delta gate"): every diagnostic and every
# suggestion that changes between a base and a head, over the pinned corpus, the in-repo inputs
# and the rules' test sources, the fuzz fix reproductions and the composition matrix. It reports;
# it fails (exit 1) when it cannot measure a side, and (exit 3) on one kind of change only: a corpus
# report the verdict ledger forbids (--no-verdicts, below).
#
#   crates/solid_diff/scripts/delta-gate.sh [--base <rev>] [--head <rev>]
#       [--only corpus|fixtures|matrix|projects|typed]... [--rule <id>]... [--dir <dir>]
#       [--target-dir <dir>] [--corpus <dir>] [--store <dir>] [--debug] [--fresh]
#       [--no-client-host] [--no-client-host-corpus] [--no-hydration] [--no-hydration-corpus]
#       [--no-verdicts] [--typed-projects <dir>]
#
# --base   default: `git merge-base HEAD origin/main`.
# --head   default: HEAD (a commit: commit, or make a WIP commit, first).
# --only   one set, or several (repeat the flag or a comma list); default all five:
#          corpus    the fetched corpus (`node packages/compiler/scripts/corpus.mjs fetch`);
#          fixtures  the in-repo inputs (Babel fixtures, probes, pass fixtures, conformance/),
#                    every string literal of both sides' `crates/solid_check/tests` (as TSX, as
#                    TSX under `// @ts-nocheck`, as JSX; a `format!` template over its file's
#                    string constants also expanded) and both sides' `crates/solid_fuzz/fixes`;
#          matrix    the composition matrix (delta-gate.mjs: 5 leaves x 4 siblings, both operand
#                    orders, in JSX under 6 operators, in a memo, as an early return, as a
#                    snapshot, after a folded return with a hoisted setter, beside a dead branch);
#          projects  the fixture projects (`crates/solid_diff/projects`, the head's: both sides
#                    check the same ones), each installed from the repository's pnpm store and
#                    checked whole by `solid-check` (tests/projects.rs): the `project` pass, the
#                    one where a project host reads the Vite config, the workspace and
#                    `solid-check.json` (M4's attested defaults, `hydratable`, M13, ...).
#          typed     the fetched corpus under the typed project host (the `typed-project`
#                    pass): each side builds the types workspace's `solid-check` (tools/types,
#                    `solid_typed`: tsrs in process) and checks every corpus checkout as a
#                    project of its own (delta-gate.mjs `typed-projects` and `typed`: copied
#                    without `.git` and `node_modules`, Solid 2.0.4 linked from this checkout's
#                    `packages/compiler/node_modules`, every shipped rule on). Its reports are
#                    corpus reports: the type-gated ones (no-innerhtml's TS2322 gate, prefer-for's
#                    granted receivers) appear in no other pass. The verdict ledger reads them.
#                    Needs the corpus and `pnpm install`; a side without tools/types turns it off.
# --rule   only rows of this rule (repeat, or a comma list).
# --dir    the gate's own directory (default `target/delta-gate` of this checkout): its worktree
#          (`worktree/`, checked out at each side in turn), its inputs, reports and tables.
#          Reused across runs: a side's report is kept per commit and inputs, so a second run on
#          the same base builds and runs the head only.
# --target-dir  the worktree's cargo target directory (default `<dir>/target`). Give it one no
#          other checkout builds into: cargo reads two checkouts of the same crates in one target
#          directory as one, and keeps the other's stale artifacts.
# --corpus the fetched corpus (default `$SOLID_SCALING_CORPUS`, else this checkout's
#          `packages/compiler/corpus/.cache`, else the main worktree's).
# --typed-projects  where the typed pass's projects are made, once, and kept across runs
#          (default `$RUNNER_TEMP`, else the system's temporary directory, `/delta-gate-typed`):
#          outside any repository, so each project's own `.git` is its root.
# --store  the pnpm store the projects are installed from (default `$SOLID_DIFF_PROJECTS_STORE`,
#          else this checkout's `node_modules/.pnpm`, else the main worktree's; `pnpm install
#          --frozen-lockfile` at the root makes it): without one the projects are left out.
# --debug  a debug build (faster to build, slower to run); default release.
# --fresh  build and run both sides even where an earlier run's report exists (and run each
#          side apart when base and head are the same commit: a check of the gate itself).
# --no-client-host  leave out the client-host pass. By default each side also checks every set
#          asked under a client-build project host that answers its resolver's question
#          (checks.rs's `client_host_diagnostics`), so a rule that reports only in such a host
#          (`solid/no-store-mutation-outside-setter`, ...) has rows.
# --no-client-host-corpus  the client-host pass leaves the corpus out (the fixtures and the
#          matrix only): for a corpus large enough that checking it twice costs.
# --no-hydration  leave out the hydration passes (#364). By default each side also checks every
#          set asked with hydration unknown (`hydration-unknown`: a host that knows the compile
#          but not whether it hydrates) and with `hydratable: true` (`hydratable`), checks.rs's
#          `hydration_diagnostics`: the `compile` pass's is `hydratable: false`, so a report or a
#          withholding that depends on hydration has rows only there.
# --no-hydration-corpus  the hydration passes leave the corpus out (the fixtures and the matrix
#          only).
# --no-verdicts  do not read the corpus verdict ledger (#391). By default, when the corpus is
#          checked, the head's `packages/compiler/corpus/verdicts.tsv` (else this checkout's)
#          reads every corpus report lost or gained: the last section, `### Corpus verdicts`,
#          counts them per rule and pass by verdict (FALSE, TRUE, TRUE-P, UNSURE, unaudited),
#          and the gate exits 3 when a pass gains a report at a site the ledger marks FALSE, or
#          a report the ledger has no verdict for in a rule that has FALSE rows. A lost report,
#          a fix and every other row never fail it.
#
# The output: every changed row, labelled by its pass (`compile`, `client-host`, `project`), then a summary
# with one line per rule, set and pass (both sides' reports and fixes, and how many were lost,
# gained or changed), also in `<dir>/delta-<base>-<head>.summary.{md,tsv,json}`. Then, under the
# heading `### Hydration passes`, the same table and summary of the hydration passes alone, also
# in `<dir>/delta-<base>-<head>.hydration.{md,tsv}` and `.hydration.summary.{md,tsv,json}`: the
# first part is what it is without them.
#
# Each side runs `crates/solid_diff/tests/checks.rs`'s `rules_over_every_input` with
# `SOLID_DIFF_CHECKS_REPORT` (every diagnostic, its span, message and suggestions' edits) and
# `SOLID_DIFF_CHECKS_INPUTS` (the materialized inputs). A side whose checks.rs predates the
# report's format (no client-host report) gets this checkout's checks.rs for the run; one that
# has it but predates the hydration passes keeps its own, and the run leaves those passes out,
# with a warning (its first section is what `--no-hydration` prints). The projects: `tests/projects.rs`'s
# `projects_over_fixtures` with `SOLID_DIFF_PROJECTS_REPORT`, `SOLID_DIFF_PROJECTS` (the head's
# projects) and `SOLID_DIFF_PROJECTS_STORE`; a side without it gets this checkout's projects.rs
# (and its two dev-dependencies). Cargo honours CARGO_BUILD_JOBS
# (and the test RAYON_NUM_THREADS) as usual; one side builds at a time.
set -euo pipefail

main() {
  local here root
  here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
  root=$(git -C "$here" rev-parse --show-toplevel)
  local base="" head="HEAD" dir="$root/target/delta-gate" target="" corpus="" store="" profile=--release
  local sets="" rules=() fresh=0 client=1 client_corpus=1 hydration=1 hydration_corpus=1 verdicts=1
  local typed_projects=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
  typed_projects="${typed_projects%/}/delta-gate-typed"
  while [ $# -gt 0 ]; do
    case "$1" in
      --base) base=$2; shift 2 ;;
      --head) head=$2; shift 2 ;;
      --only) sets="${sets:+$sets,}$2"; shift 2 ;;
      --rule) IFS=, read -r -a more <<< "$2"; rules+=("${more[@]}"); shift 2 ;;
      --dir) dir=$2; shift 2 ;;
      --target-dir) target=$2; shift 2 ;;
      --corpus) corpus=$2; shift 2 ;;
      --store) store=$2; shift 2 ;;
      --debug) profile=""; shift ;;
      --fresh) fresh=1; shift ;;
      --no-client-host) client=0; shift ;;
      --no-client-host-corpus) client_corpus=0; shift ;;
      --no-hydration) hydration=0; shift ;;
      --no-hydration-corpus) hydration_corpus=0; shift ;;
      --no-verdicts) verdicts=0; shift ;;
      --typed-projects) typed_projects=$2; shift 2 ;;
      -h|--help) sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d;s/^# \{0,1\}//'; return 0 ;;
      *) echo "delta-gate.sh: unknown argument $1 (--help)" >&2; return 2 ;;
    esac
  done
  sets=${sets:-corpus,fixtures,matrix,projects,typed}
  local set
  for set in ${sets//,/ }; do
    case "$set" in
      corpus|fixtures|matrix|projects|typed) ;;
      *) echo "delta-gate.sh: --only corpus, fixtures, matrix, projects or typed, not $set" >&2; return 2 ;;
    esac
  done
  has() { [[ ",$sets," == *",$1,"* ]]; }
  # The checks test's sets (the projects and the typed pass run apart) and the client-host
  # pass's: every set asked, the corpus unless left out.
  local check_sets="" client_sets="" hydration_sets=""
  for set in ${sets//,/ }; do
    if [ "$set" != projects ] && [ "$set" != typed ]; then check_sets="${check_sets:+$check_sets,}$set"; fi
  done
  if [ "$client" = 1 ]; then
    for set in ${check_sets//,/ }; do
      if [ "$set" != corpus ] || [ "$client_corpus" = 1 ]; then client_sets="${client_sets:+$client_sets,}$set"; fi
    done
    [ -n "$client_sets" ] || client=0
  fi
  if [ "$hydration" = 1 ]; then
    for set in ${check_sets//,/ }; do
      if [ "$set" != corpus ] || [ "$hydration_corpus" = 1 ]; then hydration_sets="${hydration_sets:+$hydration_sets,}$set"; fi
    done
    [ -n "$hydration_sets" ] || hydration=0
  fi

  cd "$root"
  [ -n "$base" ] || base=$(git merge-base HEAD origin/main)
  local base_sha head_sha
  base_sha=$(resolve "$base")
  head_sha=$(resolve "$head")
  mkdir -p "$dir"
  dir=$(cd "$dir" && pwd)
  target=${target:-$dir/target}
  local worktree="$dir/worktree"

  if has corpus || has typed; then
    if [ -z "$corpus" ]; then
      corpus=${SOLID_SCALING_CORPUS:-$root/packages/compiler/corpus/.cache}
      if [ ! -d "$corpus" ]; then
        local main_tree
        main_tree=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
        corpus="$main_tree/packages/compiler/corpus/.cache"
      fi
    fi
    if [ ! -d "$corpus" ]; then
      echo "delta gate: no fetched corpus ($corpus; \`node packages/compiler/scripts/corpus.mjs fetch\`): the corpus is left out" >&2
      corpus=""
    else
      corpus=$(cd "$corpus" && pwd)
    fi
  fi

  # The typed pass: the corpus, and Solid 2.0.4's packages to link into its projects.
  local typed=0 solid_modules="$root/packages/compiler/node_modules"
  if has typed; then
    typed=1
    if [ -z "$corpus" ]; then
      echo "delta gate: no fetched corpus: the typed pass is left out" >&2
      typed=0
    elif [ ! -e "$solid_modules/solid-js/package.json" ]; then
      echo "delta gate: no $solid_modules/solid-js (\`pnpm install --frozen-lockfile\`): the typed pass is left out" >&2
      typed=0
    fi
    if [ "$typed" = 0 ]; then
      sets=$(echo ",$sets," | sed 's/,typed,/,/; s/^,//; s/,$//')
    fi
  fi

  if has projects; then
    if [ -z "$store" ]; then
      store=${SOLID_DIFF_PROJECTS_STORE:-$root/node_modules/.pnpm}
      if [ ! -d "$store" ]; then
        local main_tree
        main_tree=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
        store="$main_tree/node_modules/.pnpm"
      fi
    fi
    if [ ! -d "$store" ]; then
      echo "delta gate: no pnpm store ($store; \`pnpm install --frozen-lockfile\`): the projects are left out" >&2
      sets=$(echo ",$sets," | sed 's/,projects,/,/; s/^,//; s/,$//')
    else
      store=$(cd "$store" && pwd)
    fi
  fi
  if [ -z "$sets" ]; then
    echo "delta gate: nothing left to compare" >&2
    return 1
  fi

  # A side whose checks.rs writes the client-host report but predates the hydration passes'
  # (#364) keeps its own checks.rs, so its `compile` pass, and the first section, are what
  # `--no-hydration` measures; the hydration passes are off for the run. (One that predates the
  # client-host report too runs this checkout's, below: it has no reporter of that format.)
  local side sha own
  if [ "$hydration" = 1 ]; then
    for side in base head; do
      if [ "$side" = base ]; then sha=$base_sha; else sha=$head_sha; fi
      own=$(git show "$sha:crates/solid_diff/tests/checks.rs" 2>/dev/null) || own=""
      if [[ "$own" == *SOLID_DIFF_CHECKS_CLIENT_REPORT* && "$own" != *SOLID_DIFF_CHECKS_HYDRATABLE_REPORT* ]]; then
        echo "delta gate: warning: the $side's checks.rs (${sha:0:12}) predates the hydration passes: they are off for this run (as with --no-hydration), and the $side runs its own checks.rs" >&2
        hydration=0
        hydration_sets=""
      fi
    done
  fi

  # The typed pass builds each side's tools/types: a side without it has no typed build.
  local typed_manifest=tools/types/solid_typed/Cargo.toml
  if [ "$typed" = 1 ]; then
    # A head that drops the types workspace the base has would turn the pass off unseen.
    if git cat-file -e "$base_sha:$typed_manifest" 2>/dev/null && ! git cat-file -e "$head_sha:$typed_manifest" 2>/dev/null; then
      echo "delta gate: the base has $typed_manifest and the head (${head_sha:0:12}) does not: the typed pass cannot compare them (--only without typed to skip it)" >&2
      return 1
    fi
    for side in base head; do
      if [ "$side" = base ]; then sha=$base_sha; else sha=$head_sha; fi
      if ! git cat-file -e "$sha:$typed_manifest" 2>/dev/null; then
        echo "delta gate: warning: the $side (${sha:0:12}) has no $typed_manifest: the typed pass is off for this run" >&2
        typed=0
      fi
    done
    if [ "$typed" = 0 ]; then
      sets=$(echo ",$sets," | sed 's/,typed,/,/; s/^,//; s/,$//')
      if [ -z "$sets" ]; then
        echo "delta gate: nothing left to compare" >&2
        return 1
      fi
    fi
  fi

  echo "delta gate: base ${base_sha:0:12}, head ${head_sha:0:12}, sets $sets, client-host pass ${client_sets:-off}, hydration passes ${hydration_sets:-off}, typed pass $([ "$typed" = 1 ] && echo on || echo off), in $dir" >&2

  # The worktree: created once, then checked out at each side in turn.
  if [ ! -e "$worktree/.git" ]; then
    git worktree add --quiet --detach "$worktree" "$base_sha"
  fi
  # The corpus, seen at the path the in-repo discovery reads (ignored by git: no checkout
  # touches it).
  rm -f "$worktree/packages/compiler/corpus/.cache"
  if has corpus && [ -n "$corpus" ]; then
    ln -s "$corpus" "$worktree/packages/compiler/corpus/.cache"
  fi

  # The inputs, once, from both sides: the head's files win where both have one.
  local inputs="$dir/inputs" sources="$dir/sources"
  rm -rf "$sources"
  mkdir -p "$sources/base" "$sources/head"
  git archive "$base_sha" crates/solid_check/tests crates/solid_fuzz/fixes | tar -x -C "$sources/base"
  git archive "$head_sha" crates/solid_check/tests crates/solid_fuzz/fixes | tar -x -C "$sources/head"
  # The projects, the head's (this checkout's where the head has none): both sides check them.
  local projects=""
  if has projects; then
    projects="$sources/projects"
    if git cat-file -e "$head_sha:crates/solid_diff/projects/fixtures.json" 2>/dev/null; then
      mkdir -p "$projects"
      git archive "$head_sha" crates/solid_diff/projects | tar -x -C "$projects" --strip-components 3
    else
      cp -R "$root/crates/solid_diff/projects" "$projects"
    fi
  fi
  node "$here/delta-gate.mjs" inputs "$inputs" "$sets" \
    --rule-tests "$sources/head/crates/solid_check/tests" \
    --rule-tests "$sources/base/crates/solid_check/tests" \
    --fixes "$sources/head/crates/solid_fuzz/fixes" \
    --fixes "$sources/base/crates/solid_fuzz/fixes"
  local extra=()
  has fixtures && extra+=("$inputs/rule-tests" "$inputs/fuzz-fixes")
  has matrix && extra+=("$inputs/matrix")
  local discovered=1 checks=1
  if ! has corpus && ! has fixtures; then discovered=0; fi
  [ -n "$check_sets" ] || checks=0
  # The typed pass's projects, once for both sides (and kept across runs), and the head's
  # sources.json (its `include` prefixes: which files' reports the pass keeps).
  local typed_target="${target%/}-types" typed_sources="$dir/typed-sources.json"
  if [ "$typed" = 1 ]; then
    node "$here/delta-gate.mjs" typed-projects "$corpus" "$typed_projects" --node-modules "$solid_modules"
    typed_projects=$(cd "$typed_projects" && pwd)
    git show "$head_sha:packages/compiler/corpus/sources.json" > "$typed_sources"
  fi

  # What a report depends on besides its commit: the inputs, the reporter, the corpus's
  # checkouts, the profile.
  local reporter="$root/crates/solid_diff/tests/checks.rs"
  local fingerprint
  fingerprint=$( {
    echo "$sets $profile $discovered client:$client:$client_sets hydration:$hydration:$hydration_sets typed:$typed"
    if [ "$typed" = 1 ]; then
      shasum < "$here/delta-gate.mjs"
      shasum < "$typed_sources"
      # The Solid packages linked into the projects (a reinstall that moves them).
      for pkg in solid-js @solidjs/web @solidjs/signals; do
        (cd "$solid_modules/$pkg" && pwd -P && shasum < package.json)
      done
    fi
    (cd "$inputs" && find . -type f | LC_ALL=C sort | xargs shasum)
    shasum < "$reporter"
    if [ -n "$projects" ]; then
      shasum < "$root/crates/solid_diff/tests/projects.rs"
      (cd "$projects" && find . -type f | LC_ALL=C sort | xargs shasum)
      ls "$store"
    fi
    if { has corpus || [ "$typed" = 1 ]; } && [ -n "$corpus" ]; then (cd "$corpus" && ls -d ./*/.corpus-complete 2>/dev/null); fi
  } | shasum | cut -c1-16)
  mkdir -p "$dir/reports"

  local report client_report project_report unknown_report hydratable_report typed_report
  local base_report="" head_report="" base_client="" head_client="" base_project="" head_project=""
  local base_typed="" head_typed=""
  local base_unknown="" head_unknown="" base_hydratable="" head_hydratable=""
  for side in base head; do
    if [ "$side" = base ]; then sha=$base_sha; else sha=$head_sha; fi
    report="$dir/reports/$sha-$fingerprint.txt"
    if [ "$fresh" = 1 ]; then report="$dir/reports/$sha-$fingerprint.$side.txt"; fi
    client_report="${report%.txt}.client.txt"
    project_report="${report%.txt}.project.txt"
    unknown_report="${report%.txt}.hydration-unknown.txt"
    hydratable_report="${report%.txt}.hydratable.txt"
    typed_report="${report%.txt}.typed.txt"
    if [ "$side" = base ]; then
      base_report=$report; base_client=$client_report; base_project=$project_report
      base_unknown=$unknown_report; base_hydratable=$hydratable_report; base_typed=$typed_report
    else
      head_report=$report; head_client=$client_report; head_project=$project_report
      head_unknown=$unknown_report; head_hydratable=$hydratable_report; head_typed=$typed_report
    fi
    if [ "$fresh" = 0 ] && { [ "$checks" = 0 ] || [ -e "$report" ]; } \
      && { [ "$client" = 0 ] || [ -e "$client_report" ]; } \
      && { [ "$hydration" = 0 ] || { [ -e "$unknown_report" ] && [ -e "$hydratable_report" ]; }; } \
      && { [ -z "$projects" ] || [ -e "$project_report" ]; } \
      && { [ "$typed" = 0 ] || [ -e "$typed_report" ]; }; then
      echo "delta gate: $side (${sha:0:12}): the report of an earlier run" >&2
      continue
    fi
    echo "delta gate: $side (${sha:0:12}): building and checking (log: $dir/$side.log)" >&2
    git -C "$worktree" checkout --quiet --force --detach "$sha"
    # A projects.rs an earlier, interrupted run copied in.
    git -C "$worktree" clean --quiet --force -- crates/solid_diff/tests
    : > "$dir/$side.log"
    local status=0
    if [ -n "$projects" ]; then
      local runner="$worktree/crates/solid_diff/tests/projects.rs"
      if [ ! -e "$runner" ]; then
        echo "delta gate: $side has no tests/projects.rs: this checkout's is run (with its dev-dependencies)" >&2
        cp "$root/crates/solid_diff/tests/projects.rs" "$runner"
        local manifest="$worktree/crates/solid_diff/Cargo.toml"
        grep -q '^solid_check_cli' "$manifest" \
          || sed -i.bak 's/^\[dev-dependencies\]$/[dev-dependencies]\nsolid_check_cli.workspace = true/' "$manifest"
        grep -q '^serde_json' "$manifest" \
          || sed -i.bak 's/^\[dev-dependencies\]$/[dev-dependencies]\nserde_json.workspace = true/' "$manifest"
        rm -f "$manifest.bak"
      fi
      local started=$SECONDS
      (
        cd "$worktree"
        export CARGO_TARGET_DIR="$target"
        export SOLID_DIFF_PROJECTS_REPORT="$project_report.partial"
        export SOLID_DIFF_PROJECTS="$projects" SOLID_DIFF_PROJECTS_STORE="$store"
        rm -f "$project_report.partial"
        cargo test -p solid_diff $profile --test projects -- --exact projects_over_fixtures --include-ignored
      ) >> "$dir/$side.log" 2>&1 || status=$?
      # The checks test runs on the same manifest (the dev-dependencies added above kept): one
      # build of the side, and the same feature unification as a side that has them.
      if [ "$checks" = 0 ]; then
        git -C "$worktree" checkout --quiet --force --detach "$sha"
        git -C "$worktree" clean --quiet --force -- crates/solid_diff/tests
      fi
      if [ ! -e "$project_report.partial" ]; then
        echo "delta gate: the $side (${sha:0:12}) wrote no project report (exit $status): see $dir/$side.log" >&2
        tail -n 20 "$dir/$side.log" >&2
        return 1
      fi
      mv "$project_report.partial" "$project_report"
      echo "delta gate: $side (${sha:0:12}): the projects in $((SECONDS - started)) s" >&2
    fi
    if [ "$typed" = 1 ]; then
      # The side's own types workspace (its Cargo.lock), in a target directory of its own: the
      # two workspaces resolve the shared crates' dependencies apart.
      git -C "$worktree" checkout --quiet --force --detach "$sha"
      local started=$SECONDS bin
      if [ -n "$profile" ]; then bin="$typed_target/release/solid-check"; else bin="$typed_target/debug/solid-check"; fi
      status=0
      (
        cd "$worktree"
        export CARGO_TARGET_DIR="$typed_target"
        cargo build --locked $profile --manifest-path tools/types/Cargo.toml -p solid_typed --bin solid-check
      ) >> "$dir/$side.log" 2>&1 || status=$?
      if [ "$status" != 0 ] || [ ! -x "$bin" ]; then
        echo "delta gate: the $side (${sha:0:12}) did not build the typed solid-check (exit $status): see $dir/$side.log" >&2
        tail -n 20 "$dir/$side.log" >&2
        return 1
      fi
      local built=$((SECONDS - started))
      rm -f "$typed_report.partial"
      node "$here/delta-gate.mjs" typed "$bin" "$typed_projects" "$typed_report.partial" --sources "$typed_sources" \
        >> "$dir/$side.log" 2>&1 || status=$?
      if [ "$status" != 0 ] || [ ! -e "$typed_report.partial" ]; then
        echo "delta gate: the $side (${sha:0:12}) wrote no typed report (exit $status): see $dir/$side.log" >&2
        tail -n 20 "$dir/$side.log" >&2
        return 1
      fi
      mv "$typed_report.partial" "$typed_report"
      echo "delta gate: $side (${sha:0:12}): the typed pass built in $built s, checked the corpus in $((SECONDS - started - built)) s" >&2
    fi
    [ "$checks" = 1 ] || continue
    local checks_rs="$worktree/crates/solid_diff/tests/checks.rs"
    if ! grep -q SOLID_DIFF_CHECKS_CLIENT_REPORT "$checks_rs"; then
      echo "delta gate: $side's checks.rs predates the report's format (the client-host pass, \`(unchecked)\`): this checkout's is run" >&2
      cp "$reporter" "$checks_rs"
    fi
    status=0
    (
      cd "$worktree"
      export CARGO_TARGET_DIR="$target"
      export SOLID_DIFF_CHECKS_REPORT="$report.partial"
      if [ ${#extra[@]} -gt 0 ]; then
        SOLID_DIFF_CHECKS_INPUTS=$(IFS=:; echo "${extra[*]}")
        export SOLID_DIFF_CHECKS_INPUTS
      fi
      if [ "$discovered" = 0 ]; then export SOLID_DIFF_CHECKS_ONLY_INPUTS=1; fi
      if [ "$client" = 1 ]; then
        export SOLID_DIFF_CHECKS_CLIENT_REPORT="$client_report.partial"
        if [ "$client_corpus" = 1 ]; then export SOLID_DIFF_CHECKS_CLIENT_CORPUS=1; fi
      fi
      if [ "$hydration" = 1 ]; then
        export SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT="$unknown_report.partial"
        export SOLID_DIFF_CHECKS_HYDRATABLE_REPORT="$hydratable_report.partial"
        if [ "$hydration_corpus" = 1 ]; then export SOLID_DIFF_CHECKS_HYDRATION_CORPUS=1; fi
      fi
      rm -f "$report.partial" "$client_report.partial" "$unknown_report.partial" "$hydratable_report.partial"
      # The test's own verdict (the golden, the fixes) is not the gate's: a report is enough.
      cargo test -p solid_diff $profile --test checks -- --exact rules_over_every_input
    ) >> "$dir/$side.log" 2>&1 || status=$?
    git -C "$worktree" checkout --quiet --force --detach "$sha"
    git -C "$worktree" clean --quiet --force -- crates/solid_diff/tests
    if [ ! -e "$report.partial" ] || { [ "$client" = 1 ] && [ ! -e "$client_report.partial" ]; } \
      || { [ "$hydration" = 1 ] && { [ ! -e "$unknown_report.partial" ] || [ ! -e "$hydratable_report.partial" ]; }; }; then
      echo "delta gate: the $side (${sha:0:12}) wrote no report (exit $status): see $dir/$side.log" >&2
      if [ "$hydration" = 1 ]; then
        echo "delta gate: where only the hydration passes fail on the $side, --no-hydration leaves them out (the first section is the same without them)" >&2
      fi
      tail -n 20 "$dir/$side.log" >&2
      return 1
    fi
    if [ "$status" != 0 ]; then
      echo "delta gate: note: the $side's checks test failed (exit $status) after writing its report: see $dir/$side.log" >&2
    fi
    mv "$report.partial" "$report"
    if [ "$client" = 1 ]; then mv "$client_report.partial" "$client_report"; fi
    if [ "$hydration" = 1 ]; then
      mv "$unknown_report.partial" "$unknown_report"
      mv "$hydratable_report.partial" "$hydratable_report"
    fi
  done

  local filters=()
  local rule
  for rule in ${rules[@]+"${rules[@]}"}; do filters+=(--rule "$rule"); done
  local out="$dir/delta-${base_sha:0:12}-${head_sha:0:12}"
  local passes=()
  if [ "$client" = 1 ]; then
    passes+=(--client-base "$base_client" --client-head "$head_client" --client-sets "$client_sets")
  fi
  if [ -n "$projects" ]; then
    passes+=(--project-base "$base_project" --project-head "$head_project")
  fi
  if [ "$typed" = 1 ]; then
    passes+=(--typed-base "$base_typed" --typed-head "$head_typed")
  fi
  if [ "$hydration" = 1 ] && [ "$checks" = 1 ]; then
    passes+=(--hydration-unknown-base "$base_unknown" --hydration-unknown-head "$head_unknown"
      --hydratable-base "$base_hydratable" --hydratable-head "$head_hydratable"
      --hydration-sets "$hydration_sets")
  fi
  if [ "$checks" = 0 ]; then base_report=-; head_report=-; fi
  # The corpus verdict ledger (#391): the head's, else this checkout's.
  if [ "$verdicts" = 1 ] && [ -n "$corpus" ] && { { has corpus && [ "$checks" = 1 ]; } || [ "$typed" = 1 ]; }; then
    local ledger="$dir/verdicts.tsv" ledger_path=packages/compiler/corpus/verdicts.tsv
    if git cat-file -e "$head_sha:$ledger_path" 2>/dev/null; then
      git show "$head_sha:$ledger_path" > "$ledger"
    elif [ -e "$root/$ledger_path" ]; then
      echo "delta gate: the head has no $ledger_path: this checkout's is read" >&2
      cp "$root/$ledger_path" "$ledger"
    else
      ledger=""
    fi
    if [ -n "$ledger" ]; then passes+=(--verdicts "$ledger" --corpus "$corpus"); fi
    # The base's ledger, to name the rows the head's removes or changes.
    if [ -n "$ledger" ] && git cat-file -e "$base_sha:$ledger_path" 2>/dev/null; then
      git show "$base_sha:$ledger_path" > "$dir/verdicts.base.tsv"
      passes+=(--base-verdicts "$dir/verdicts.base.tsv")
    fi
  fi
  # 3: a gain the ledger forbids (the table is written); any other failure stops here.
  local verdict_status=0
  node "$here/delta-gate.mjs" diff \
    "$base_report" "$head_report" "$out" \
    --sets "$sets" ${filters[@]+"${filters[@]}"} ${passes[@]+"${passes[@]}"} || verdict_status=$?
  if [ "$verdict_status" != 0 ] && [ "$verdict_status" != 3 ]; then
    echo "delta gate: delta-gate.mjs diff failed (exit $verdict_status)" >&2
    return "$verdict_status"
  fi
  echo "delta gate: the table: $out.md (every row untruncated: $out.tsv); per rule: $out.summary.md (for a PR body), $out.summary.tsv, $out.summary.json" >&2
  if [ "$hydration" = 1 ] && [ "$checks" = 1 ]; then
    echo "delta gate: the hydration passes: $out.hydration.md ($out.hydration.tsv); per rule: $out.hydration.summary.md" >&2
  fi
  if [ -e "$out.verdicts.md" ]; then
    echo "delta gate: the corpus verdicts: $out.verdicts.md ($out.verdicts.tsv)" >&2
  fi
  if [ "$verdict_status" != 0 ]; then
    echo "delta gate: FAILED: the head gains a corpus report the verdict ledger forbids, or the typed pass fails its own check (\`### Corpus verdicts\` above)" >&2
  fi
  return "$verdict_status"
}

resolve() {
  local sha
  if ! sha=$(git rev-parse --verify --quiet "$1^{commit}"); then
    git fetch --quiet --no-tags origin "$1"
    sha=$(git rev-parse --verify "FETCH_HEAD^{commit}")
  fi
  echo "$sha"
}

main "$@"
