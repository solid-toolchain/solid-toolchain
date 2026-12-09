#!/usr/bin/env python3
"""tier.py's own check, run by ci.yml's `changes` job before the tier: representative changes
and the jobs each must (and must not) reach, on the repository as it is. A gate that stops
being reached by the files it guards fails every run here, not silently.

    python3 .github/scripts/test_tier.py
"""

import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent

# The keys a pull request must never set: every gate, the types workspace, the feature variants,
# the corpus-scale shard.
GATES = ("rust_corpus", "variants", "types", "harness", "equiv", "scaling", "corpus", "js",
         "windows")
NO_GATES = {key: "false" for key in GATES}

# (event, changed files, {key: expected value}); unlisted keys are not checked. Every
# pull_request case is also checked against NO_GATES (main, below).
CASES = [
    # A leaf crate's code: its own tests, clippy.
    ("pull_request", ["crates/solid_lsp/src/syntax.rs"],
     {"tier": "light", "filter": "package(=solid_lsp)", "rust": "true", "lint": "true"}),
    # Core code: the tests of every package linking it, still no gate.
    ("pull_request", ["crates/solid_semantic/src/lib.rs"],
     {"tier": "light", "rust": "true", "lint": "true"}),
    ("pull_request", ["crates/solid_project/src/lib.rs"], {"tier": "light", "rust": "true"}),
    ("pull_request", ["crates/solid_tsrx/src/lib.rs"], {"tier": "light", "rust": "true"}),
    # The JavaScript side alone: no js job on a pull request; no clippy.
    ("pull_request", ["packages/vite-plugin/src/index.ts"], {"tier": "light", "lint": "false"}),
    # What builds, a file nothing places, no file list: clippy and every package's debug tests.
    ("pull_request", ["Cargo.lock"],
     {"tier": "light", "filter": "all()", "rust": "true", "lint": "true"}),
    ("pull_request", ["crates/solid_kernel/Cargo.toml"], {"tier": "light", "filter": "all()"}),
    ("pull_request", [".github/workflows/ci.yml"], {"tier": "light", "filter": "all()"}),
    ("pull_request", ["pnpm-lock.yaml"], {"tier": "light", "filter": "all()"}),
    ("pull_request", ["packages/compiler/corpus/sources.json"], {"filter": "all()"}),
    ("pull_request", ["scripts/worktree.sh"], {"tier": "light", "filter": "all()"}),
    ("pull_request (no file list)", [], {"tier": "light", "filter": "all()", "code": "true"}),
    # The gates' own inputs: on a pull request, only the Rust tests that read them.
    ("pull_request", ["crates/solid_diff/snapshot.tsv"], {"tier": "light"}),
    ("pull_request", ["crates/solid_scaling/pins/counters.tsv"], {"tier": "light"}),
    ("pull_request", ["tools/types/solid_types_tsrs/tests/ledger.rs"], {"lint": "true"}),
    # Documentation: only what reads it, in any event.
    ("pull_request", ["docs/nothing-reads-this.md"], {"code": "false"}),
    ("merge_group", ["docs/nothing-reads-this.md"], {"tier": "docs", "code": "false"}),
    ("pull_request", ["docs/rules/listing/x.md"], {"code": "true", "rust": "true"}),
    ("merge_group", ["docs/rules/listing/x.md"], {"tier": "docs", "rust": "true"}),
    # Every other event: the full tier, every gate.
    ("merge_group", ["crates/solid_lsp/src/syntax.rs"],
     {"tier": "full", "filter": "all()", **{key: "true" for key in GATES}}),
    ("merge_group", ["Cargo.lock"], {"tier": "full", "equiv": "true", "scaling": "true"}),
    ("merge_group", ["scripts/worktree.sh"], {"tier": "full"}),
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
        if event.startswith("pull_request"):
            want = {**NO_GATES, **want}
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
