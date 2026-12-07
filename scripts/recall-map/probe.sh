#!/usr/bin/env bash
# Check every file under <dir> in the recall map's passes (dom, client, ssr) and print the
# rules' reports: `scripts/recall-map/probe.sh <dir> [rule-substring]` (bisecting a silent seed).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)
dir=$(cd "$1" && pwd); rep=$(mktemp)
(cd "$root" && RECALL_MAP_INPUTS="$dir" RECALL_MAP_REPORT="$rep" cargo nextest run --release -p solid_diff --test recall_map >/dev/null 2>&1)
cut -f1-3,6 "$rep" | grep -- "${2:-}" | sort || true
