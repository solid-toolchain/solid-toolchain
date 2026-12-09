#!/usr/bin/env python3
"""The tests a feature variant of the workspace build can change: a nextest filterset.

    feature-variant-tests.py "<variant args>" ["<other variant args>" ...]

A package's test binaries link the package, its normal and build dependencies (transitively)
and its own dev-dependencies (with theirs). Where every workspace crate in that closure resolves
the same features in the variant as in the default build (`--workspace`, which the default
shards of ci.yml's `rust` job test), the variant compiles those test binaries from the same
code with the same cfgs: they pass or fail as they do there, and running them again catches
nothing. So the variant runs a package's tests only where its closure holds a crate whose
features differ: `package(=a) | package(=b) | ...`, or `none()`.

Each further argument is another variant the job's tests already ran in (the rust job's
no-default-features build, for the one with TSRX): a package is kept only if its closure also
differs from each of those.

The features are cargo's own resolution (`cargo tree -e features`, the same unification
`cargo test` of those arguments builds); the closure is the package graph with every optional
dependency counted (a superset: more packages kept, never fewer). The feature `default` (a
marker: every crate's code tests named features) is not compared, unless some workspace source
reads it (`feature = "default"`, `CARGO_FEATURE_DEFAULT`): then it is.

Fails closed: a `cargo tree` line it cannot parse, or a workspace member missing from the
default build's tree, exits non-zero; a crate outside the workspace whose features differ (its
code differs under every workspace crate that links it) prints `all()`.
"""

import json
import os
import pathlib
import re
import shlex
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]


def cargo(*args: str) -> str:
    return subprocess.run(
        ["cargo", *args], cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout


def workspace() -> tuple[set[str], dict[str, set[str]]]:
    """The workspace's package names, and each one's test closure (workspace crates only)."""
    meta = json.loads(cargo("metadata", "--locked", "--format-version", "1", "--no-deps"))
    members = {package["name"]: package for package in meta["packages"]}
    names = set(members)
    normal = {
        name: {
            dep["name"]
            for dep in package["dependencies"]
            if dep["name"] in names and dep["kind"] in (None, "build")
        }
        for name, package in members.items()
    }
    dev = {
        name: {
            dep["name"]
            for dep in package["dependencies"]
            if dep["name"] in names and dep["kind"] == "dev"
        }
        for name, package in members.items()
    }

    def reach(start: set[str]) -> set[str]:
        seen, todo = set(), list(start)
        while todo:
            name = todo.pop()
            if name not in seen:
                seen.add(name)
                todo.extend(normal[name])
        return seen

    return names, {name: reach({name} | dev[name]) for name in names}


def reads_default() -> bool:
    pattern = re.compile(r'feature\s*=\s*"default"|CARGO_FEATURE_DEFAULT')
    for path in ROOT.glob("**/*.rs"):
        if "target" in path.parts or "node_modules" in path.parts:
            continue
        if path.is_relative_to(ROOT / "tools"):
            continue
        if pattern.search(path.read_text(errors="replace")):
            print(f"{path.relative_to(ROOT)} reads the default feature", file=sys.stderr)
            return True
    return False


def features(args: list[str], names: set[str], keep_default: bool) -> dict[str, frozenset]:
    """Each crate's resolved features under `cargo test <args>` (absent: not built): workspace
    crates by name, the others by `name version`."""
    out = cargo(
        "tree", "--locked", *args, "-e", "normal,build,dev", "--prefix", "none",
        "-f", "{p}|{f}",
    )
    found: dict[str, set[str]] = {}
    for line in out.splitlines():
        line = line.removesuffix(" (*)")
        if not line:  # between the roots
            continue
        package, bar, feats = line.partition("|")
        words = package.split(" ")
        if not bar or len(words) < 2 or not words[1].startswith("v"):
            sys.exit(f"feature-variant-tests: cannot parse the cargo tree line {line!r}")
        name = words[0] if words[0] in names else " ".join(words[:2])
        found.setdefault(name, set()).add(
            ",".join(
                sorted(f for f in feats.split(",") if f and (keep_default or f != "default"))
            )
        )
    return {name: frozenset(sets) for name, sets in found.items()}


def differing(a: dict[str, frozenset], b: dict[str, frozenset], names: set[str]) -> set[str]:
    return {name for name in names if a.get(name) != b.get(name)}


def main() -> None:
    variant, *others = [shlex.split(arg) for arg in sys.argv[1:]]
    names, closure = workspace()
    keep_default = reads_default()
    base = features(["--workspace"], names, keep_default)
    if missing := names - set(base):
        sys.exit(f"feature-variant-tests: not in the default build's tree: {', '.join(sorted(missing))}")
    mine = features(variant, names, keep_default)
    excluded = {variant[i + 1] for i, arg in enumerate(variant) if arg == "--exclude"}
    against = []
    for label, other in [("the default build", base)] + [
        (f"`{shlex.join(args)}`", features(args, names, keep_default)) for args in others
    ]:
        foreign = {name for name in set(other) | set(mine) if name not in names}
        if changed := differing(mine, other, foreign):
            print(f"features outside the workspace differ from {label}: "
                  f"{', '.join(sorted(changed))}; every test", file=sys.stderr)
            print("all()")
            return
        against.append(differing(mine, other, names))
    for i, crates in enumerate(against):
        label = "the default build" if i == 0 else f"`{shlex.join(others[i - 1])}`"
        print(f"features that differ from {label}: {', '.join(sorted(crates)) or 'none'}",
              file=sys.stderr)
    kept = sorted(
        name
        for name in names - excluded
        if name in mine and all(closure[name] & crates for crates in against)
    )
    # The packages the changes reach (ci.yml's cheap tier): `all()` or `package(=a) | ...`.
    affected = os.environ.get("AFFECTED", "all()").strip() or "all()"
    if affected != "all()":
        reached = set(re.findall(r"package\(=([^)]+)\)", affected))
        kept = [name for name in kept if name in reached]
        print(f"reached by the changes: {', '.join(sorted(reached)) or 'none'}", file=sys.stderr)
    print(f"packages whose tests can change: {', '.join(kept) or 'none'}", file=sys.stderr)
    print(" | ".join(f"package(={name})" for name in kept) or "none()")


if __name__ == "__main__":
    main()
