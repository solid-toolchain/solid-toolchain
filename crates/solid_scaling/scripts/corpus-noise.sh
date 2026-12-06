#!/usr/bin/env bash
# The corpus gate's noise (crates/solid_scaling/README.md, "The corpus gate"): the sample measured
# by both meters on each of the checkout's last <count> first-parent commits, each with its own
# binary, then each consecutive pair's change by workload and meter (`solid-scaling
# corpus-noise`). The counters are exact: where a workload's counters did not move, its
# instructions' change is the noise its limit must stand above.
#
#   crates/solid_scaling/scripts/corpus-noise.sh [<count>] [<report.md>]
#
# Needs valgrind on the PATH (the instructions; on arm64 Linux, where the limits are CI's) and a
# clean tree (it checks each commit out, then the checkout again). The measurements stay in
# target/corpus-noise/ (`<index>-<commit>.tsv`, both meters' lines). A commit that cannot be
# measured (it does not build, it has no `corpus --tsv`) is left out of the series, so its
# neighbours make one pair.
set -euo pipefail

# The whole script is read before it runs: checking a commit out replaces this file.
main() {
  local count=${1:-16}
  local report=${2:-}
  local root
  root=$(git rev-parse --show-toplevel)
  cd "$root"
  export SOLID_SCALING_CORPUS="${SOLID_SCALING_CORPUS:-$root/packages/compiler/corpus/.cache}"
  if ! git diff --quiet HEAD --; then
    echo "corpus-noise.sh checks commits out: commit or stash the changes first" >&2
    return 2
  fi
  local head branch
  head=$(git rev-parse HEAD)
  branch=$(git symbolic-ref --quiet --short HEAD || true)
  local out="$root/target/corpus-noise"
  rm -rf "$out"
  mkdir -p "$out"
  local commits
  commits=$(git rev-list --first-parent --max-count="$count" --reverse HEAD)
  local index=0 sha
  for sha in $commits; do
    index=$((index + 1))
    local file
    file=$(printf '%s/%02d-%s.tsv' "$out" "$index" "${sha:0:8}")
    echo "corpus noise: measuring $index, $(git log -1 --format='%h %s' "$sha")" >&2
    git checkout --quiet --detach "$sha"
    if crates/solid_scaling/coverage/cargo run -p solid_scaling --release --quiet -- corpus \
      --tsv "$file.counters" &&
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 cargo run -p solid_scaling --release --quiet -- \
        corpus --instructions \
        --tsv "$file.instructions"; then
      cat "$file.counters" "$file.instructions" > "$file"
    else
      echo "corpus noise: ${sha:0:12} could not be measured; left out" >&2
    fi
    rm -f "$file.counters" "$file.instructions"
  done
  if [ -n "$branch" ]; then
    git checkout --quiet "$branch"
  else
    git checkout --quiet --detach "$head"
  fi
  local args=(corpus-noise "$out"/*.tsv)
  if [ -n "$report" ]; then args+=(--report "$report"); fi
  # The instructions build's units, so the report reuses it.
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 cargo run -p solid_scaling --release --quiet -- "${args[@]}"
}

main "$@"
exit $?
