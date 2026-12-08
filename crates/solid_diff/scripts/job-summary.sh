#!/usr/bin/env bash
# The delta gate's job summary (.github/workflows/delta-gate.yml), from the gate's stdout:
#
#   crates/solid_diff/scripts/job-summary.sh <delta.md> >> "$GITHUB_STEP_SUMMARY"
#
# The summary's 1 MB limit: the first rows here, every row in the artifact. Each section (the
# first, then the hydration passes', #364) has two shares of its own: its rows (the lines before
# its per-rule summary: 800 for the first, 400 for the hydration section), then its per-rule
# summary (the lines from `Per rule (` to the section's end: 300 each), so neither a long first
# section hides the hydration section nor a section's rows hide its summary (#370). A cut share
# says how many lines it left to the artifact. The summary's columns are aligned with spaces: it
# is printed in a code block, where they stay aligned.
set -euo pipefail
file=${1:?usage: job-summary.sh <delta gate stdout>}
# awk reads the whole file: a `head` that exits early closes the pipe on its writer, whose
# SIGPIPE fails the step under `pipefail` (exit 141), before the artifact's TSVs are copied.
awk -v first_rows=800 -v hydration_rows=400 -v summary_rows=300 '
  function out(line) { print line; last = line; printed = 1 }
  # A blank line before a block (a heading, a paragraph after a table): a cut table does not
  # end with one, and a line right after a table row would read as one more row.
  function blank() { if (printed && last != "") out("") }
  function more(count, what) {
    if (count) { blank(); out("… " count " more line(s) of this " what " in the `delta-gate` artifact.") }
  }
  function close_rows() { more(cut_rows, "section"); cut_rows = 0 }
  function close_summary() {
    if (!in_summary) return
    out("```"); in_summary = 0
    more(cut_summary, "summary"); cut_summary = 0
  }
  BEGIN { share = first_rows }
  /^### Hydration passes/ {
    close_rows(); close_summary(); blank(); out($0)
    share = hydration_rows; rows = 0; next
  }
  /^Per rule \(/ && !in_summary {
    close_rows(); blank(); out($0); out(""); out("```text")
    in_summary = 1; summary = 0; next
  }
  # The summary ends where its section does: at a blank line (it has none inside) or the end.
  in_summary && $0 == "" { close_summary(); out(""); next }
  in_summary { if (summary++ < summary_rows) out($0); else cut_summary++; next }
  { if (rows++ < share) out($0); else cut_rows++ }
  END { close_rows(); close_summary() }
' "$file"
