#!/usr/bin/env bash
# The recall map (scripts/recall-map/README.md): seed, check, score.
#   scripts/recall-map/run.sh <out dir> [--per-rule N] [--seed S]
# Needs the fetched corpus (packages/compiler/corpus/.cache) and `source .worktree.env` or a
# target dir. Writes <out>/report.tsv (the checks), <out>/cli.json (the project pass) and
# <out>/score.md / score.tsv.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)
out=$(mkdir -p "$1" && cd "$1" && pwd); shift
corpus=${RECALL_MAP_CORPUS:-$root/packages/compiler/corpus/.cache}
node "$here/seed.mjs" "$corpus" "$out" "$@"
(cd "$root" && RECALL_MAP_INPUTS="$out/seeds:$out/seeds-nc" RECALL_MAP_REPORT="$out/report.tsv" \
  cargo nextest run --release -p solid_diff --test recall_map --no-capture >"$out/test.log" 2>&1) \
  || { tail -30 "$out/test.log"; exit 1; }
# The project pass: solid-check over the seeds as one project: a git repository, a tsconfig,
# Solid 2.0.4 installed (linked from this checkout), every rule on, the server directive set
# (a project whose server-function pass runs).
proj="$out/project"; rm -rf "$proj"; mkdir -p "$proj/node_modules/@solidjs"
cp -R "$out/seeds" "$proj/seeds"; cp -R "$out/seeds-nc" "$proj/seeds-nc"
ln -s "$(cd "$root/packages/compiler/node_modules/solid-js" && pwd -P)" "$proj/node_modules/solid-js"
for p in web signals; do ln -s "$(cd "$root/packages/compiler/node_modules/@solidjs/$p" && pwd -P)" "$proj/node_modules/@solidjs/$p"; done
cat > "$proj/package.json" <<'JSON'
{ "name": "recall-map-seeds", "private": true, "type": "module",
  "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" } }
JSON
cat > "$proj/tsconfig.json" <<'JSON'
{ "compilerOptions": { "target": "ESNext", "module": "ESNext", "moduleResolution": "bundler",
  "jsx": "preserve", "jsxImportSource": "@solidjs/web", "strict": true, "noEmit": true,
  "skipLibCheck": true, "allowJs": true }, "include": ["seeds", "seeds-nc"] }
JSON
(cd "$proj" && git init -q && git add -A >/dev/null 2>&1 || true)
cat > "$out/solid-check.json" <<'JSON'
{ "extends": "solid/v2-strict", "serverDirective": "use server",
  "rules": { "solid/no-module-scope-reactive-primitive": "warn", "solid/no-restated-default-options": "warn",
             "solid/prefer-structured-class": "warn", "solid/no-unused-signal": "warn" } }
JSON
bin=${RECALL_MAP_SOLID_CHECK:-${CARGO_TARGET_DIR:-$root/target}/release/solid-check}
(cd "$proj" && "$bin" . --format json --no-cache --config "$out/solid-check.json" >"$out/cli.json" 2>"$out/cli.err") || true
# TypeScript over the typed seeds (not ours: tells "tsc reports it" from a miss).
tsc=$(ls -d "$root"/node_modules/.pnpm/typescript@6*/node_modules/typescript/bin/tsc | head -1)
(cd "$proj" && node "$tsc" -p tsconfig.json --pretty false >"$out/tsc.txt" 2>&1) || true
python3 "$here/score.py" "$out"
