#!/usr/bin/env bash
# The delta gate's job summary (.github/workflows/delta-gate.yml), from the gate's stdout:
#
#   crates/solid_diff/scripts/job-summary.sh <delta.md> >> "$GITHUB_STEP_SUMMARY"
#
# The summary's 1 MiB limit: the first rows here, every row in the artifact. Each section (the
# first, then the hydration passes', #364) has two shares of its own: its rows (the lines before
# its per-rule summary: 800 for the first, 400 for the hydration section), then its per-rule
# summary (the lines from `Per rule (` to the section's end: 300 each), so neither a long first
# section hides the hydration section nor a section's rows hide its summary (#370). A cut share
# says how many lines it left to the artifact. The summary's columns are aligned with spaces: it
# is printed in a code block, where they stay aligned. The last section, `### Corpus verdicts`
# (#391), has one share: 150 lines. The shares also have byte budgets: 384 KiB for the first
# section's rows, 200 KiB for hydration's, 200 KiB for each summary and 16 KiB for the
# verdicts. That leaves 24 KiB for headings, fences, notices and the workflow's title.
set -euo pipefail
file=${1:?usage: job-summary.sh <delta gate stdout>}
# awk reads the whole file: a `head` that exits early closes the pipe on its writer, whose
# SIGPIPE fails the step under `pipefail` (exit 141), before the artifact's TSVs are copied.
# The C locale makes awk count bytes in every implementation. Keep whole lines for valid UTF-8.
LC_ALL=C awk -v first_rows=800 -v hydration_rows=400 -v summary_rows=300 -v verdict_rows=150 '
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
  BEGIN { share = first_rows; row_budget = 384 * 1024; summary_budget = 200 * 1024 }
  # The corpus verdicts (#391): the last section, small (a line per rule and pass that moved,
  # and the reports the ledger forbids), with a share of its own.
  /^### Corpus verdicts/ {
    close_rows(); close_summary(); blank(); out($0)
    share = verdict_rows; row_budget = 16 * 1024; rows = 0; row_bytes = 0; next
  }
  /^### Hydration passes/ {
    close_rows(); close_summary(); blank(); out($0)
    share = hydration_rows; row_budget = 200 * 1024; rows = 0; row_bytes = 0; next
  }
  /^Per rule \(/ && !in_summary {
    close_rows(); blank(); out($0); out(""); out("```text")
    in_summary = 1; summary = 0; summary_bytes = 0; next
  }
  # The summary ends where its section does: at a blank line (it has none inside) or the end.
  in_summary && $0 == "" { close_summary(); out(""); next }
  { size = length($0) + 1 }
  in_summary {
    if (!cut_summary && summary++ < summary_rows && summary_bytes + size <= summary_budget) {
      out($0); summary_bytes += size
    } else cut_summary++
    next
  }
  {
    if (!cut_rows && rows++ < share && row_bytes + size <= row_budget) {
      out($0); row_bytes += size
    } else cut_rows++
  }
  END { close_rows(); close_summary() }
' "$file"
