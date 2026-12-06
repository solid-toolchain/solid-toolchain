#!/usr/bin/env bash
# The delta gate (crates/solid_diff/README.md, "The delta gate"): every diagnostic and every
# suggestion that changes between a base and a head, over the pinned corpus, the in-repo inputs
# and the rules' test sources, the fuzz fix reproductions and the composition matrix. It reports
# and never fails on a change (exit 0); it fails only when it cannot measure a side.
#
#   crates/solid_diff/scripts/delta-gate.sh [--base <rev>] [--head <rev>]
#       [--only corpus|fixtures|matrix]... [--rule <id>]... [--dir <dir>] [--target-dir <dir>]
#       [--corpus <dir>] [--debug] [--fresh] [--no-client-host] [--no-client-host-corpus]
#
# --base   default: `git merge-base HEAD origin/main`.
# --head   default: HEAD (a commit: commit, or make a WIP commit, first).
# --only   one set, or several (repeat the flag or a comma list); default all three:
#          corpus    the fetched corpus (`node packages/compiler/scripts/corpus.mjs fetch`);
#          fixtures  the in-repo inputs (Babel fixtures, probes, pass fixtures, conformance/),
#                    every string literal of both sides' `crates/solid_check/tests` (as TSX, as
#                    TSX under `// @ts-nocheck`, as JSX; a `format!` template over its file's
#                    string constants also expanded) and both sides' `crates/solid_fuzz/fixes`;
#          matrix    the composition matrix (delta-gate.mjs: 5 leaves x 4 siblings, both operand
#                    orders, in JSX under 6 operators, in a memo, as an early return, as a
#                    snapshot, after a folded return with a hoisted setter, beside a dead branch).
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
# --debug  a debug build (faster to build, slower to run); default release.
# --fresh  build and run both sides even where an earlier run's report exists (and run each
#          side apart when base and head are the same commit: a check of the gate itself).
# --no-client-host  leave out the client-host pass. By default each side also checks every set
#          asked under a client-build project host that answers its resolver's question
#          (checks.rs's `client_host_diagnostics`), so a rule that reports only in such a host
#          (`solid/no-store-mutation-outside-setter`, ...) has rows.
# --no-client-host-corpus  the client-host pass leaves the corpus out (the fixtures and the
#          matrix only): for a corpus large enough that checking it twice costs.
#
# The output: every changed row, labelled by its pass (`compile`, `client-host`), then a summary
# with one line per rule, set and pass (both sides' reports and fixes, and how many were lost,
# gained or changed), also in `<dir>/delta-<base>-<head>.summary.{md,tsv,json}`.
#
# Each side runs `crates/solid_diff/tests/checks.rs`'s `rules_over_every_input` with
# `SOLID_DIFF_CHECKS_REPORT` (every diagnostic, its span, message and suggestions' edits) and
# `SOLID_DIFF_CHECKS_INPUTS` (the materialized inputs). A side whose checks.rs predates the
# report's format gets this checkout's checks.rs for the run. Cargo honours CARGO_BUILD_JOBS
# (and the test RAYON_NUM_THREADS) as usual; one side builds at a time.
set -euo pipefail

main() {
  local here root
  here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
  root=$(git -C "$here" rev-parse --show-toplevel)
  local base="" head="HEAD" dir="$root/target/delta-gate" target="" corpus="" profile=--release
  local sets="" rules=() fresh=0 client=1 client_corpus=1
  while [ $# -gt 0 ]; do
    case "$1" in
      --base) base=$2; shift 2 ;;
      --head) head=$2; shift 2 ;;
      --only) sets="${sets:+$sets,}$2"; shift 2 ;;
      --rule) IFS=, read -r -a more <<< "$2"; rules+=("${more[@]}"); shift 2 ;;
      --dir) dir=$2; shift 2 ;;
      --target-dir) target=$2; shift 2 ;;
      --corpus) corpus=$2; shift 2 ;;
      --debug) profile=""; shift ;;
      --fresh) fresh=1; shift ;;
      --no-client-host) client=0; shift ;;
      --no-client-host-corpus) client_corpus=0; shift ;;
      -h|--help) sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d;s/^# \{0,1\}//'; return 0 ;;
      *) echo "delta-gate.sh: unknown argument $1 (--help)" >&2; return 2 ;;
    esac
  done
  sets=${sets:-corpus,fixtures,matrix}
  local set
  for set in ${sets//,/ }; do
    case "$set" in
      corpus|fixtures|matrix) ;;
      *) echo "delta-gate.sh: --only corpus, fixtures or matrix, not $set" >&2; return 2 ;;
    esac
  done
  has() { [[ ",$sets," == *",$1,"* ]]; }
  # The client-host pass's sets: every set asked, the corpus unless left out.
  local client_sets=""
  if [ "$client" = 1 ]; then
    for set in ${sets//,/ }; do
      if [ "$set" != corpus ] || [ "$client_corpus" = 1 ]; then client_sets="${client_sets:+$client_sets,}$set"; fi
    done
    [ -n "$client_sets" ] || client=0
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

  if has corpus; then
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

  echo "delta gate: base ${base_sha:0:12}, head ${head_sha:0:12}, sets $sets, client-host pass ${client_sets:-off}, in $dir" >&2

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
  node "$here/delta-gate.mjs" inputs "$inputs" "$sets" \
    --rule-tests "$sources/head/crates/solid_check/tests" \
    --rule-tests "$sources/base/crates/solid_check/tests" \
    --fixes "$sources/head/crates/solid_fuzz/fixes" \
    --fixes "$sources/base/crates/solid_fuzz/fixes"
  local extra=()
  has fixtures && extra+=("$inputs/rule-tests" "$inputs/fuzz-fixes")
  has matrix && extra+=("$inputs/matrix")
  local discovered=1
  if ! has corpus && ! has fixtures; then discovered=0; fi

  # What a report depends on besides its commit: the inputs, the reporter, the corpus's
  # checkouts, the profile.
  local reporter="$root/crates/solid_diff/tests/checks.rs"
  local fingerprint
  fingerprint=$( {
    echo "$sets $profile $discovered client:$client:$client_sets"
    (cd "$inputs" && find . -type f | LC_ALL=C sort | xargs shasum)
    shasum < "$reporter"
    if has corpus && [ -n "$corpus" ]; then (cd "$corpus" && ls -d ./*/.corpus-complete 2>/dev/null); fi
  } | shasum | cut -c1-16)
  mkdir -p "$dir/reports"

  local side sha report client_report base_report="" head_report="" base_client="" head_client=""
  for side in base head; do
    if [ "$side" = base ]; then sha=$base_sha; else sha=$head_sha; fi
    report="$dir/reports/$sha-$fingerprint.txt"
    if [ "$fresh" = 1 ]; then report="$dir/reports/$sha-$fingerprint.$side.txt"; fi
    client_report="${report%.txt}.client.txt"
    if [ "$side" = base ]; then base_report=$report; base_client=$client_report
    else head_report=$report; head_client=$client_report; fi
    if [ "$fresh" = 0 ] && [ -e "$report" ] && { [ "$client" = 0 ] || [ -e "$client_report" ]; }; then
      echo "delta gate: $side (${sha:0:12}): the report of an earlier run" >&2
      continue
    fi
    echo "delta gate: $side (${sha:0:12}): building and checking (log: $dir/$side.log)" >&2
    git -C "$worktree" checkout --quiet --force --detach "$sha"
    local checks="$worktree/crates/solid_diff/tests/checks.rs"
    if ! grep -q SOLID_DIFF_CHECKS_CLIENT_REPORT "$checks"; then
      echo "delta gate: $side's checks.rs predates the report's format (the client-host pass, \`(unchecked)\`): this checkout's is run" >&2
      cp "$reporter" "$checks"
    fi
    local status=0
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
      rm -f "$report.partial" "$client_report.partial"
      # The test's own verdict (the golden, the fixes) is not the gate's: a report is enough.
      cargo test -p solid_diff $profile --test checks -- --exact rules_over_every_input
    ) > "$dir/$side.log" 2>&1 || status=$?
    git -C "$worktree" checkout --quiet --force --detach "$sha"
    if [ ! -e "$report.partial" ] || { [ "$client" = 1 ] && [ ! -e "$client_report.partial" ]; }; then
      echo "delta gate: the $side (${sha:0:12}) wrote no report (exit $status): see $dir/$side.log" >&2
      tail -n 20 "$dir/$side.log" >&2
      return 1
    fi
    if [ "$status" != 0 ]; then
      echo "delta gate: note: the $side's checks test failed (exit $status) after writing its report: see $dir/$side.log" >&2
    fi
    mv "$report.partial" "$report"
    if [ "$client" = 1 ]; then mv "$client_report.partial" "$client_report"; fi
  done

  local filters=()
  local rule
  for rule in ${rules[@]+"${rules[@]}"}; do filters+=(--rule "$rule"); done
  local out="$dir/delta-${base_sha:0:12}-${head_sha:0:12}"
  local passes=()
  if [ "$client" = 1 ]; then
    passes+=(--client-base "$base_client" --client-head "$head_client" --client-sets "$client_sets")
  fi
  node "$here/delta-gate.mjs" diff \
    "$base_report" "$head_report" "$out" \
    --sets "$sets" ${filters[@]+"${filters[@]}"} ${passes[@]+"${passes[@]}"}
  echo "delta gate: the table: $out.md (every row untruncated: $out.tsv); per rule: $out.summary.md (for a PR body), $out.summary.tsv, $out.summary.json" >&2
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
