#!/usr/bin/env bash
# The delta gate's job summary (.github/workflows/delta-gate.yml), from the gate's stdout:
#
#   crates/solid_diff/scripts/job-summary.sh <delta.md> >> "$GITHUB_STEP_SUMMARY"
#
# The summary's 1 MB limit: the first rows here, every row in the artifact. The hydration
# passes' section (#364) has its own share, so a long first part does not hide it.
set -euo pipefail
file=${1:?usage: job-summary.sh <delta gate stdout>}
heading='^### Hydration passes'
# awk reads the whole file: a `head` that exits early closes the pipe on its writer, whose
# SIGPIPE fails the step under `pipefail` (exit 141), before the artifact's TSVs are copied.
# A blank line before the hydration section, which a cut first section does not end with.
awk -v rows=800 "/$heading/ { exit } NR <= rows" "$file"
awk -v rows=400 "/$heading/ { on = 1; print \"\" } on && seen++ < rows" "$file"
