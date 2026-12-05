#!/usr/bin/env bash
# Whether a commit on main was already tested green (by the merge queue, or as its pull
# request's head): prints `tested=true` or `tested=false`, and the reason on stderr. Never
# fails: any lookup error prints `tested=false`, and the caller runs everything.
#
#   .github/scripts/main-tested.sh <owner/repo> <sha> [<before>]
#
# <before> is main before the push (the push event's `before`; default: <sha>'s first parent).
# Tested means either:
#   - a ci.yml run of the merge queue (`merge_group`) on <sha> itself concluded successfully
#     (the queue tests the commit it then puts on main); or all of:
#   - <sha> is the merge commit of a merged pull request (GitHub's `merge_commit_sha`);
#   - <before> is an ancestor of (or equal to) that pull request's head: the branch was up to
#     date with main, so every pull_request run's merge ref had the head's tree;
#   - the head's tree is <sha>'s tree (the squash added nothing);
#   - a ci.yml run on that head SHA concluded successfully.
# Needs `gh` with a token that reads contents, pull requests and actions.
set -uo pipefail

repo=${1:?usage: main-tested.sh <owner/repo> <sha> [<before>]}
sha=${2:?usage: main-tested.sh <owner/repo> <sha> [<before>]}
before=${3:-}

untested() {
  echo "main-tested: $*" >&2
  echo "tested=false"
  exit 0
}

queued=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$sha&event=merge_group&status=success&per_page=1" \
  --jq '.workflow_runs[0].html_url // empty') || queued=""
if [ -n "$queued" ]; then
  echo "main-tested: the merge queue tested $sha and passed: $queued" >&2
  echo "tested=true"
  exit 0
fi

tree=$(gh api "repos/$repo/git/commits/$sha" --jq .tree.sha) || untested "cannot read $sha"
if [ -z "$before" ] || [ "$before" = 0000000000000000000000000000000000000000 ]; then
  before=$(gh api "repos/$repo/git/commits/$sha" --jq '.parents[0].sha // empty') \
    && [ -n "$before" ] || untested "$sha has no parent"
fi

pr=$(gh api "repos/$repo/commits/$sha/pulls" \
  --jq "[.[] | select(.merged_at != null and .merge_commit_sha == \"$sha\")][0] | select(.) | \"\(.number) \(.head.sha)\"") \
  || untested "cannot list the pull requests of $sha"
[ -n "$pr" ] || untested "$sha is no pull request's merge commit (pushed directly?)"
read -r number head <<<"$pr"

head_tree=$(gh api "repos/$repo/git/commits/$head" --jq .tree.sha) \
  || untested "cannot read #$number's head $head"
[ "$head_tree" = "$tree" ] \
  || untested "#$number's head $head has tree $head_tree, $sha has $tree"

status=$(gh api "repos/$repo/compare/$before...$head" --jq .status) \
  || untested "cannot compare $before with #$number's head $head"
case "$status" in
  ahead | identical) ;;
  *) untested "#$number's head $head is $status of main before the push ($before): not up to date" ;;
esac

run=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$head&status=success&per_page=1" \
  --jq '.workflow_runs[0].html_url // empty') \
  || untested "cannot list the ci.yml runs of $head"
[ -n "$run" ] || untested "no successful ci.yml run on #$number's head $head"

echo "main-tested: #$number's head $head has $sha's tree and passed: $run" >&2
echo "tested=true"
