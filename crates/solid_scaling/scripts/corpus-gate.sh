#!/usr/bin/env bash
# The corpus gate of one change (crates/solid_scaling/README.md, "The corpus gate"): the sample
# measured on the base commit, then on the checkout, by one meter, in this job, on this machine.
# It fails when the checkout's total rises more than 1% over the base's, or one workload's sum
# more than 2% over its own (src/corpus.rs).
#
#   crates/solid_scaling/scripts/corpus-gate.sh counters|instructions [<base>] [<report.md>]
#
# <base>: a commit; by default the checkout's first parent, which in CI is the pull request's
# base (a pull request's checkout is its merge commit with the base branch; a push's, the commit
# after the previous one). Locally, on a clean tree: `corpus-gate.sh counters "$(git merge-base
# HEAD origin/main)"`.
#
# The base is measured in this checkout (it checks the base out, then the head again), so both
# builds share the target directory and its dependencies, and cargo rebuilds only the crates the
# change touches, on each side. Not a second worktree into the same target directory: cargo
# would take the base's crates (same names, same relative paths) for the head's, fresh. When
# the base cannot be measured (it does not build, it has no `corpus --tsv`, its sample is not in
# the fetched corpus), the gate says so and passes: the base is not the change under test.
set -euo pipefail

# The whole script is read before it runs: checking out the base replaces this file.
main() {
  local meter=${1:?counters or instructions}
  local root
  root=$(git rev-parse --show-toplevel)
  cd "$root"
  local base=${2:-$(git cat-file -p HEAD | sed -n 's/^parent //p' | head -n 1)}
  local report=${3:-}
  local cargo flags=()
  case "$meter" in
    counters) cargo=crates/solid_scaling/coverage/cargo ;;
    instructions)
      cargo=cargo
      flags=(--instructions)
      # One codegen unit on both sides: with the default 16, a module added to a shared crate
      # repartitions its units, which changes what is inlined where and moves every workload's
      # instructions together with no work changed (README, "The noise").
      export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
      ;;
    *)
      echo "corpus-gate.sh: counters or instructions, not $meter" >&2
      return 2
      ;;
  esac
  # Both sides read the same fetched corpus (ignored by git: the checkouts leave it).
  export SOLID_SCALING_CORPUS="${SOLID_SCALING_CORPUS:-$root/packages/compiler/corpus/.cache}"

  if [ -z "$base" ]; then
    note "corpus gate ($meter): the checkout has no parent to compare with; not judged."
    return 0
  fi
  if ! git diff --quiet HEAD --; then
    echo "corpus-gate.sh checks the base out: commit or stash the changes first" >&2
    return 2
  fi
  local sha
  if ! sha=$(git rev-parse --verify --quiet "$base^{commit}"); then
    git fetch --quiet --no-tags --depth=1 origin "$base"
    sha=$(git rev-parse --verify "FETCH_HEAD^{commit}")
  fi
  local head branch
  head=$(git rev-parse HEAD)
  branch=$(git symbolic-ref --quiet --short HEAD || true)
  mkdir -p target
  local measured="$root/target/corpus-base-$meter.tsv"
  rm -f "$measured"

  echo "corpus gate ($meter): measuring the base, ${sha:0:12}" >&2
  git checkout --quiet --detach "$sha"
  local status=0
  "$cargo" run -p solid_scaling --release --quiet -- corpus ${flags[@]+"${flags[@]}"} \
    --tsv "$measured" || status=$?
  if [ -n "$branch" ]; then
    git checkout --quiet "$branch"
  else
    git checkout --quiet --detach "$head"
  fi
  if [ "$status" != 0 ] || [ ! -s "$measured" ]; then
    note "corpus gate ($meter): the base (${sha:0:12}) could not be measured (exit $status; see the log); not judged."
    return 0
  fi

  echo "corpus gate ($meter): measuring the head, ${head:0:12}" >&2
  local args=(corpus ${flags[@]+"${flags[@]}"} --against "$measured")
  if [ -n "$report" ]; then args+=(--report "$report"); fi
  "$cargo" run -p solid_scaling --release --quiet -- "${args[@]}"
}

note() {
  echo "$1" >&2
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "::warning::$1"
    printf '%s\n\n' "$1" >> "$GITHUB_STEP_SUMMARY"
  fi
}

main "$@"
exit $?
