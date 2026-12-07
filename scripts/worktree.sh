#!/usr/bin/env bash
# A ready worktree for an agent or a reviewer, sharing what a fresh checkout would rebuild.
#
#   scripts/worktree.sh new <dir> <branch> [<base>]   # from inside the repo; base: origin/main
#   scripts/worktree.sh remove <dir>
#   source <dir>/.worktree.env                          # before cargo
#
# `new` adds the worktree, links the main checkout's corpus cache (fetching it there first when
# missing), installs the JS dependencies offline, and writes `.worktree.env`: a target directory
# inside the worktree, sccache as the compiler wrapper when installed (shared across worktrees,
# so a new one does not rebuild every dependency), incremental off (sccache cannot cache it),
# and the machine's job limits. `remove` deletes the worktree and its target directory only.
set -euo pipefail

cmd=${1:-}; dir=${2:-}
# The main checkout: from the worktree being removed, else from the current directory.
from=.; if [ "$cmd" = remove ] && [ -d "${dir:-}" ]; then from=$dir; fi
main=$(git -C "$from" rev-parse --path-format=absolute --git-common-dir)
main=${main%/.git}

case "$cmd" in
new)
  branch=${3:?usage: worktree.sh new <dir> <branch> [<base>]}
  base=${4:-origin/main}
  git -C "$main" fetch -q origin
  if git -C "$main" show-ref -q --verify "refs/heads/$branch"; then
    git -C "$main" worktree add -q "$dir" "$branch"
  else
    git -C "$main" worktree add -q -b "$branch" "$dir" "$base"
  fi
  dir=$(cd "$dir" && pwd)
  cache=packages/compiler/corpus/.cache
  if [ ! -d "$main/$cache" ]; then (cd "$main" && node packages/compiler/scripts/corpus.mjs fetch); fi
  [ -e "$dir/$cache" ] || ln -s "$main/$cache" "$dir/$cache"
  # pnpm may only be reachable through corepack (no shim on PATH).
  if command -v pnpm >/dev/null 2>&1; then pnpm_cmd=(pnpm); else pnpm_cmd=(corepack pnpm); fi
  (cd "$dir" && "${pnpm_cmd[@]}" install --offline --frozen-lockfile --silent) || echo "${pnpm_cmd[*]} install --offline failed; run it online in $dir" >&2
  jobs=${SC_JOBS:-3}
  {
    echo "export CARGO_TARGET_DIR='$dir/target'"
    echo "export CARGO_BUILD_JOBS=$jobs NEXTEST_TEST_THREADS=$jobs RAYON_NUM_THREADS=$jobs"
    if command -v sccache >/dev/null; then
      echo "export RUSTC_WRAPPER=sccache CARGO_INCREMENTAL=0"
    fi
  } > "$dir/.worktree.env"
  echo "$dir ready: source $dir/.worktree.env"
  ;;
remove)
  : "${dir:?usage: worktree.sh remove <dir>}"
  dir=$(cd "$dir" && pwd)
  rm -rf "$dir/target"
  git -C "$main" worktree remove --force "$dir"
  ;;
*)
  sed -n '2,13p' "$0"; exit 2 ;;
esac
