#!/usr/bin/env bash
# The project passes of the FN audit: each corpus checkout copied (no .git, no node_modules) with
# solid-js / @solidjs/web / @solidjs/signals 2.0.4 linked at its root and `git init`, then
# `solid-check` (untyped: target/release; typed: tools/types' solid_typed build) with
# tools/solid-check.json. Rows: python3 tools/clitsv.py <out>/typed- <out>/project-typed.tsv
#   audit/corpus-fns/tools/project-pass.sh <out dir> <solid-check binary> <prefix>
set -euo pipefail
out=$1; bin=$2; prefix=$3
root=$(git rev-parse --show-toplevel); cache=$root/packages/compiler/corpus/.cache
nm=$(cd "$root/packages/compiler/node_modules" && pwd -P)
for d in "$cache"/*@*/; do
  n=$(basename "$d"); p=$out/proj/$n
  if [ ! -d "$p" ]; then
    mkdir -p "$p"; rsync -a --exclude .git --exclude node_modules "$d" "$p/"
    mkdir -p "$p/node_modules/@solidjs"
    ln -sfn "$(cd "$nm/solid-js" && pwd -P)" "$p/node_modules/solid-js"
    for x in web signals; do ln -sfn "$(cd "$nm/@solidjs/$x" && pwd -P)" "$p/node_modules/@solidjs/$x"; done
    (cd "$p" && git init -q && git add -A >/dev/null 2>&1 || true)
  fi
  (cd "$p" && "$bin" . --format json --no-cache --config "$root/audit/corpus-fns/tools/solid-check.json" > "$out/$prefix$n.json" 2> "$out/$prefix$n.err") || true
done
