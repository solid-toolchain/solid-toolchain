#!/usr/bin/env python3
"""Which jobs and tests a CI run needs (ci.yml's `changes` job).

    tier.py <event> <changed-files-file>      # prints `key=value` lines for $GITHUB_OUTPUT

Two tiers:

- full: every job, every test (`filter=all()`). A merge group (the merge queue: every merge
  passes it, and it is the only full gate), unless it is documentation alone (below); a push to
  main (which only builds the caches: `tested`); a manual run.
- light: every pull request, always. Never a gate: no solid-diff + fuzz, no solid-equiv, no
  scaling gate, no corpus ledger, no js or Windows job, no types workspace, no build without
  default features, no corpus-scale test shard. Only clippy + rustfmt + the lockfile checks
  (`lint`) and the debug tests (the `rest` row: every test target but the corpus-scale ones) of
  the packages the changed files reach (below). A change to how things build (BUILD: a
  Cargo.toml, Cargo.lock, the toolchain, .cargo/, .config/, .github/, the JavaScript toolchain,
  the corpus definition), a file this script cannot place, or a file list git could not give:
  `lint` and the `rest` row on every package (`filter=all()`): clippy compiles every target with
  the new manifests, the debug tests run what every package's own tests say; the gates wait for
  the queue.

A changed file reaches:
- its package (the workspace crate whose directory holds it: crates/<x>, packages/compiler),
  whose tests run;
- if it is that package's code (src/, build.rs), every package whose test binaries link it: the
  package's normal and build dependencies, transitively, and its own dev-dependencies with
  theirs (optional dependencies counted, so a superset);
- every package with a Rust source that names the file or a directory above it (a path
  literal: `"../../solid_diff/probes"`, `"conformance/solid"`, `#[path = "../../solid_check/
  tests/support/scaling.rs"]`): the tests that read it as data or include it.
Documentation alone (docs/, *.md outside test inputs), in any event, runs only the tests whose
sources name it (in a merge group, the jobs that read it too: the types workspace's, the js
job's); none: `code=false`.

The light tier can miss a test that reads a file by a path it builds at run time from pieces
no literal spells; the merge queue's full run catches it before the merge (not for a
documentation-only group: a doc read by such a path is missed by both).
"""

import fnmatch
import os
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]

# How things build: on a pull request, `lint` and the `rest` row on every package.
BUILD = [
    "Cargo.toml", "*/Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain",
    ".cargo/*", ".config/*", ".github/*",
    "package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", ".nvmrc",
    # The corpus definition: solid_project, solid_fuzz and solid_compile read the fetched corpus
    # through paths no literal names (`.cache`, `package_dir().join("corpus")`).
    "packages/compiler/corpus/sources.json", "packages/compiler/corpus/lib.js",
    "packages/compiler/scripts/corpus.mjs",
]

# The jobs only the full tier runs (a pull request never does). For a documentation-only merge
# group: a job runs when one of these packages is reached (its tests could change).
JOBS = {
    # solid-diff (tests, the snapshot runs) and the fuzz gate with the fix check.
    "harness": {"solid_diff", "solid_fuzz"},
    # The runtime-equivalence harness.
    "equiv": {"solid_equiv"},
    # Both scaling gates (counters and allocations; instructions, crash parity, the corpus gates).
    "scaling": {"solid_scaling"},
    # The corpus ledger: the napi binding's release build on the corpus.
    "corpus": {"solidjs-compiler"},
    # vitest on the binding, the Vite plugin, the .tsrx mapper e2e (Linux).
    "js": {"solidjs-compiler", "solid_tsrx_mapper", "solid_tsrx_mapper_shim"},
    # The .tsrx mapper e2e on Windows.
    "windows": {"solid_tsrx_mapper", "solid_tsrx_mapper_shim"},
}
# Non-Rust paths outside every package, and the jobs they reach (in the light tier: only
# `lint`; an empty set places the file without a job).
PATH_JOBS = {
    "packages/vite-plugin/*": {"js"},
    "packages/tsrx-mapper/*": {"js", "windows"},
    "tools/types/*": {"types", "lint"},
    # The VS Code extension: no CI job runs it (only the Rust tests that read its files).
    "packages/vscode-solid/*": set(),
}
# What a pull request may run: the light tier's keys.
LIGHT = {"rust", "lint"}
# The types workspace, as a reader of files.
TYPES = "<tools/types>"
# The JavaScript sources the `js` job runs (the binding's vitest suites, the corpus scripts,
# the Vite plugin, the .tsrx mapper's e2e), as a reader of files.
JS = "<packages js>"
JS_PACKAGES = ["packages/compiler", "packages/vite-plugin", "packages/tsrx-mapper"]
JS_SUFFIXES = {".js", ".mjs", ".cjs", ".ts", ".mts", ".cts", ".tsx", ".jsx"}
# The `rust` job's first default shard (full tier only): these test targets.
CORPUS_TARGETS = {"observe", "checks", "cache", "control", "short", "analysis"}


# Documentation: reaches only the tests whose sources name it (never its package's whole suite,
# never a job by its path). Test inputs that end in .md are not documentation.
DOCS = ["docs/*", "*.md"]
NOT_DOCS = ["conformance/*", "*/__tests__/*", "*/fixtures/*", "*/examples/*"]


def is_doc(path: str) -> bool:
    return matches(path, DOCS) and not matches(path, NOT_DOCS)


def matches(path: str, patterns) -> bool:
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def load(manifest: pathlib.Path) -> dict:
    with open(manifest, "rb") as file:
        return tomllib.load(file)


def workspace():
    """Packages: name -> (dir, {kind: deps}, has features, test target names)."""
    root = load(ROOT / "Cargo.toml")
    members = []
    for pattern in root["workspace"]["members"]:
        members.extend(sorted(ROOT.glob(pattern)))
    excluded = {ROOT / path for path in root["workspace"].get("exclude", [])}
    shared = root["workspace"].get("dependencies", {})
    packages = {}
    for path in members:
        if path in excluded or not (path / "Cargo.toml").is_file():
            continue
        manifest = load(path / "Cargo.toml")
        name = manifest["package"]["name"]
        tables = [manifest]
        tables.extend(manifest.get("target", {}).values())
        deps = {"normal": set(), "build": set(), "dev": set()}
        for table in tables:
            for kind, key in (("normal", "dependencies"), ("build", "build-dependencies"),
                              ("dev", "dev-dependencies")):
                for dep, spec in table.get(key, {}).items():
                    spec = spec if isinstance(spec, dict) else {"version": spec}
                    if spec.get("workspace"):
                        spec = shared.get(dep, {})
                        spec = spec if isinstance(spec, dict) else {}
                    package = spec.get("package", dep)
                    if "path" in spec:
                        deps[kind].add(package)
        tests = {test["name"] for test in manifest.get("test", [])}
        tests |= {file.stem for file in (path / "tests").glob("*.rs")}
        packages[name] = {
            "dir": path.relative_to(ROOT).as_posix(),
            "deps": deps,
            "features": bool(manifest.get("features")),
            "tests": tests,
        }
    return packages


def closures(packages):
    """Each package's test closure: what its test binaries link."""
    def reach(start):
        seen, todo = set(), list(start)
        while todo:
            name = todo.pop()
            if name in seen or name not in packages:
                continue
            seen.add(name)
            todo.extend(packages[name]["deps"]["normal"] | packages[name]["deps"]["build"])
        return seen

    return {name: reach({name} | p["deps"]["dev"]) for name, p in packages.items()}


def owner(path: str, packages) -> str | None:
    best = None
    for name, package in packages.items():
        prefix = package["dir"] + "/"
        if path.startswith(prefix) and (best is None or len(prefix) > len(packages[best]["dir"]) + 1):
            best = name
    return best


CHAR = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'\n])'")
RAW = re.compile(r'(?<![A-Za-z0-9_])b?r(#*)"')


def literals(text: str) -> str:
    """The string literals of a Rust source (comments dropped), one per line."""
    out, i, n = [], 0, len(text)
    while i < n:
        if text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif (raw := RAW.match(text, i)):
            close = '"' + raw.group(1)
            end = text.find(close, raw.end())
            end = n if end < 0 else end
            out.append(text[raw.end():end])
            i = end + len(close)
        elif text[i] == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            out.append(text[i + 1:j])
            i = j + 1
        elif text[i] == "'":
            char = CHAR.match(text, i)
            i = char.end() if char else i + 1
        else:
            i += 1
    return "\n".join(out)


def sources(packages):
    """Every package's Rust string literals (src, tests, benches, build.rs), and the types
    workspace's (its sources and manifests: it compiles test files from crates/)."""
    found = {}
    for name, package in packages.items():
        texts = []
        for file in (ROOT / package["dir"]).rglob("*.rs"):
            if "target" in file.parts or "node_modules" in file.parts:
                continue
            texts.append(literals(file.read_text(errors="replace")))
        found[name] = paths("\n".join(texts))
    types = []
    for file in (ROOT / "tools/types").rglob("*"):
        if "target" in file.parts or not file.is_file():
            continue
        if file.suffix == ".rs":
            types.append(literals(file.read_text(errors="replace")))
        elif file.name == "Cargo.toml":
            # The files it compiles (a target's `path = "…/tests/cli.rs"`); its dependencies'
            # paths are code, linked (below).
            types.extend(f'"{m}"' for m in re.findall(r'path\s*=\s*"([^"]+\.rs)"',
                                                    file.read_text(errors="replace")))
    found[TYPES] = paths("\n".join(types))
    js = []
    for file in (f for d in JS_PACKAGES for f in (ROOT / d).rglob("*")):
        if file.suffix not in JS_SUFFIXES or not file.is_file():
            continue
        if {"node_modules", "target", "dist", ".cache"} & set(file.parts):
            continue
        js.append(file.read_text(errors="replace"))
    found[JS] = paths("\n".join(js))
    return found


PATH_RUN = re.compile(r"[A-Za-z0-9_.@+-]+(?:/[A-Za-z0-9_.@+-]*)*")
BROAD = {"crates", "packages", "tools", ".", "..", ""}


def paths(text: str) -> set[str]:
    """The paths the literals spell, normalized: no leading `./`, `../` or `/`, no trailing
    `/`. A bare top-level directory that in-memory test projects spell too (`crates/`,
    `packages/`) is left out."""
    found = set()
    for run in PATH_RUN.findall(text):
        if "/" not in run:
            continue
        while run.startswith(("./", "../", "/")):
            run = run.split("/", 1)[1] if "/" in run else ""
        run = run.rstrip("/")
        if run not in BROAD:
            found.add(run)
    return found


def named(spelled: set[str], path: str) -> bool:
    """Whether a package that spells `spelled` names `path`: the file itself or a directory
    above it, from the repository root or from crates/ (`../../solid_diff/probes`)."""
    forms = [path]
    if path.startswith("crates/"):
        forms.append(path[len("crates/"):])
    for form in forms:
        parts = form.split("/")
        for end in range(len(parts), 0, -1):
            if "/".join(parts[:end]) in spelled:
                return True
    return False


class Context:
    """The repository's packages, closures and spelled paths, computed once."""

    def __init__(self):
        self.packages = workspace()
        self.closure = closures(self.packages)
        self.texts = sources(self.packages)
        packages, closure = self.packages, self.closure
        self.corpus_owners = {n for n, p in packages.items() if p["tests"] & CORPUS_TARGETS}
        featured = {n for n, p in packages.items() if p["features"]}
        self.variant_candidates = {n for n, c in closure.items() if c & featured}
        # The types workspace: its path dependencies into this workspace (its code), and the
        # packages whose test files it compiles (`path = "../../../crates/solid_lsp/tests/…"`:
        # its suites, which read what those tests read).
        self.suites = {owner(m.group(1), packages)
                       for m in [re.fullmatch(r"(crates/[^/]+/tests/.+)", spelled)
                                 for spelled in self.texts[TYPES]]
                       if m} - {None}
        deps = set()
        for manifest in (ROOT / "tools/types").glob("**/Cargo.toml"):
            if "target" in manifest.parts:
                continue
            data = load(manifest)
            for table in (data, data.get("workspace", {})):
                for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    for dep, spec in table.get(key, {}).items():
                        if isinstance(spec, dict) and "path" in spec:
                            name = spec.get("package", dep)
                            if name in packages:
                                deps.add(name)
        self.types_code = deps.union(*(closure[name] for name in deps))


def full(reason: str, log: list[str]) -> dict[str, str]:
    log.append(f"tier: full ({reason})")
    out = {"tier": "full", "filter": "all()", "rust": "true", "rust_corpus": "true",
           "variants": "true", "lint": "true", "types": "true"}
    out.update({job: "true" for job in JOBS})
    out["code"] = "true"
    return out


def light_all(reason: str, log: list[str]) -> dict[str, str]:
    log.append(f"tier: light, every package ({reason}); jobs lint, rust")
    out = {"tier": "light", "filter": "all()", "rust": "true", "rust_corpus": "false",
           "variants": "false", "lint": "true", "types": "false"}
    out.update({job: "false" for job in JOBS})
    out["code"] = "true"
    return out


def decide(event: str, changed: list[str], ctx, log: list[str]) -> dict[str, str]:
    """The outputs for `changed` under `event`; `ctx` is a Context or a function making one
    (not needed for the full tier, nor for a pull request's build change)."""
    pull = event.startswith("pull_request")
    docs_only = bool(changed) and all(is_doc(path) for path in changed)
    if not pull and not docs_only:
        return full(f"event {event}", log)
    if pull and not changed:
        return light_all("no file list", log)
    builds = [path for path in changed if matches(path, BUILD)]
    if pull and builds:
        return light_all("changes how things build: " + ", ".join(builds[:5]), log)
    if callable(ctx):
        ctx = ctx()
    packages, closure, texts = ctx.packages, ctx.closure, ctx.texts

    reached: set[str] = set()
    linked: set[str] = set()  # the packages whose code changed, and every one linking them
    readers_all: set[str] = set()
    jobs: set[str] = set()
    rust_changed = False
    for path in changed:
        why = []
        doc = is_doc(path)
        home = None if doc else owner(path, packages)
        if home:
            reached.add(home)
            why.append(f"package {home}")
            if path.endswith(".rs"):
                rust_changed = True
            rel = path[len(packages[home]["dir"]) + 1:]
            if rel.startswith("src/") or rel == "build.rs":
                dependents = {name for name, c in closure.items() if home in c}
                reached |= dependents
                linked |= dependents | {home}
                why.append("linked by " + ", ".join(sorted(dependents - {home})))
        readers = {name for name, text in texts.items() if named(text, path)}
        if TYPES in readers:
            jobs |= {"types", "lint"}
            readers.discard(TYPES)
            why.append("named by tools/types")
        if JS in readers:
            jobs.add("js")
            readers.discard(JS)
            why.append("named by the js job's JavaScript")
        if readers:
            reached |= readers
            readers_all |= readers
            if home:
                readers_all.add(home)
            why.append("named by " + ", ".join(sorted(readers)))
        for pattern, names in ({} if doc else PATH_JOBS).items():
            if fnmatch.fnmatchcase(path, pattern):
                jobs |= names
                why.append("jobs " + (", ".join(sorted(names)) or "none"))
        if doc and not why:
            why.append("documentation no test reads")
        if not why:
            # Only a pull request gets here with a file nothing places (a merge group's
            # documentation is placed by definition).
            return light_all(f"{path} is in no package and no Rust source names it", log)
        log.append(f"{path}: {'; '.join(why)}")

    for job, roots in JOBS.items():
        if reached & roots:
            jobs.add(job)
    tested = sorted(reached)
    types = "types" in jobs or bool(linked & ctx.types_code) or bool(readers_all & ctx.suites)
    out = {
        "tier": "light" if pull else "docs",
        "filter": " | ".join(f"package(={name})" for name in tested) or "none()",
        "rust": str(bool(tested)).lower(),
        "rust_corpus": str(bool(reached & ctx.corpus_owners)).lower(),
        "variants": str(bool(reached & ctx.variant_candidates)).lower(),
        "lint": str(rust_changed or "lint" in jobs).lower(),
        "types": str(types).lower(),
    }
    for job in JOBS:
        out[job] = str(job in jobs).lower()
    if pull:
        # The light tier: never a gate (they wait for the merge queue).
        out.update({key: "false" for key in out if key not in LIGHT | {"tier", "filter"}})
    out["code"] = str(any(v == "true" for k, v in out.items()
                          if k not in {"tier", "filter"})).lower()
    log.append(f"tier: {out['tier']}; tests of {', '.join(tested) or 'no package'}; jobs "
               + ", ".join(sorted(k for k, v in out.items() if v == "true" and k != "code")))
    return out


def main() -> None:
    event, listing = sys.argv[1], sys.argv[2]
    changed = [line for line in pathlib.Path(listing).read_text().splitlines() if line]
    log: list[str] = []
    out = decide(event, changed, Context, log)
    for line in log:
        print(line, file=sys.stderr)
    for key, value in out.items():
        print(f"{key}={value}")


if __name__ == "__main__":
    main()
