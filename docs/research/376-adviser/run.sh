#!/usr/bin/env bash
# #376 adviser: the shapes under Solid 2.0.4's real hydration bootstrap (generateHydrationScript
# and the server's own scripts, run by jsdom), with renderToString and renderToStream, production
# and development, compiled by the official @solidjs/babel-plugin. The equivalence runner's
# minimal `_$HY` (an empty `r`) runs no server script: `pending` is where the two differ.
# Usage, from the repository root after `pnpm install`: docs/research/376-adviser/run.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=packages/compiler/.adv-probe-376
rm -rf "$work"; mkdir -p "$work"; cp "$here"/*.mjs "$here"/*.jsx "$work"/; cd "$work"
for c in plain loading keyshift pending errored; do
  node compile.mjs "$c.jsx" "$c"
  for m in string stream; do for cond in "" "--conditions=development"; do
    echo "== $c $m ${cond:-production}"
    if node $cond server-run.mjs "$c.server.mjs" "$m" "$c.$m.html" 2>/dev/null; then
      node --conditions=browser $cond client-run.mjs "$c.client.mjs" "$c.$m.html" 2>&1 | grep -E '^(server-html|before|after)'
    else echo "server render did not finish (a promise that never settles under renderToStream)"; fi
  done; done
done
cd - >/dev/null; rm -rf "$work"
