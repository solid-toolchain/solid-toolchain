#!/usr/bin/env python3
"""tier.py's own check, run by ci.yml's `changes` job before the tier: representative changes
and the jobs each must (and must not) reach, on the repository as it is. A gate that stops
being reached by the files it guards fails every run here, not silently.

    python3 .github/scripts/test_tier.py
"""

import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent

# (event, changed files, {key: expected value}); unlisted keys are not checked.
CASES = [
    # A leaf crate's code: its own tests (and the variants: its features), nothing else.
    ("pull_request", ["crates/solid_lsp/src/syntax.rs"],
     {"tier": "cheap", "filter": "package(=solid_lsp)", "rust": "true", "rust_corpus": "false",
      "harness": "false", "equiv": "false", "scaling": "false", "corpus": "false", "js": "false",
      "types": "true"}),
    # Core code: every gate it can move.
    ("pull_request", ["crates/solid_semantic/src/lib.rs"],
     {"tier": "cheap", "rust_corpus": "true", "harness": "true", "equiv": "true",
      "scaling": "true", "corpus": "true", "js": "true", "types": "true", "windows": "false"}),
    ("pull_request", ["crates/solid_tsrx/src/lib.rs"],
     {"harness": "true", "equiv": "true", "js": "true", "windows": "true"}),
    # The JavaScript side alone: the js job, and the Rust tests that read its files.
    ("pull_request", ["packages/vite-plugin/src/index.ts"],
     {"tier": "cheap", "js": "true", "harness": "false", "equiv": "false", "scaling": "false",
      "corpus": "false", "lint": "false", "rust_corpus": "false"}),
    # What builds: the full tier.
    ("pull_request", ["Cargo.lock"], {"tier": "full", "filter": "all()"}),
    ("pull_request", ["crates/solid_kernel/Cargo.toml"], {"tier": "full"}),
    ("pull_request", [".github/workflows/ci.yml"], {"tier": "full"}),
    ("pull_request", ["pnpm-lock.yaml"], {"tier": "full"}),
    ("pull_request", ["packages/compiler/corpus/sources.json"], {"tier": "full"}),
    ("pull_request", ["packages/compiler/corpus/lib.js"], {"tier": "full"}),
    ("pull_request", ["packages/compiler/scripts/corpus.mjs"], {"tier": "full"}),
    # A file nothing places: the full tier.
    ("pull_request", ["scripts/worktree.sh"], {"tier": "full"}),
    # The gates' own inputs.
    ("pull_request", ["crates/solid_diff/snapshot.tsv"], {"harness": "true"}),
    ("pull_request", ["crates/solid_diff/probes/tsrx-comments.tsrx"],
     {"harness": "true", "equiv": "true", "rust_corpus": "true"}),
    ("pull_request", ["crates/solid_equiv/official-expected.tsv"], {"equiv": "true"}),
    ("pull_request", ["crates/solid_scaling/pins/counters.tsv"], {"scaling": "true"}),
    ("pull_request", ["packages/compiler/corpus/verdicts.tsv"], {"corpus": "true"}),
    ("pull_request", ["packages/tsrx-mapper/test/fixtures/x/expected.txt"],
     {"js": "true", "windows": "true"}),
    ("pull_request", ["tools/types/solid_types_tsrs/tests/ledger.rs"],
     {"types": "true", "harness": "false"}),
    # Documentation: only what reads it, in any event.
    ("pull_request", ["docs/nothing-reads-this.md"], {"tier": "docs", "code": "false"}),
    ("merge_group", ["docs/nothing-reads-this.md"], {"code": "false"}),
    ("pull_request", ["docs/rules/listing/x.md"], {"code": "true", "rust": "true"}),
    # Every other event: the full tier.
    ("merge_group", ["crates/solid_lsp/src/syntax.rs"], {"tier": "full", "equiv": "true"}),
    ("push", ["crates/solid_lsp/src/syntax.rs"], {"tier": "full"}),
    ("workflow_dispatch", [], {"tier": "full"}),
]


def main() -> int:
    sys.path.insert(0, str(HERE))
    import tier

    ctx = tier.Context()
    failures = []
    for event, files, want in CASES:
        log: list[str] = []
        got = tier.decide(event, files, ctx, log)
        for key, value in want.items():
            if got.get(key) != value:
                failures.append(f"{event} {files}: {key}={got.get(key)!r}, want {value!r}\n  "
                                + "\n  ".join(log))
    for failure in failures:
        print(failure, file=sys.stderr)
    print(f"tier.py: {len(CASES)} cases, {len(failures)} failures", file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
