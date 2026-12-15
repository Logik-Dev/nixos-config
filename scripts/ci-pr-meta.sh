#!/usr/bin/env bash
# Transforme le JSON `gh pr view --json ...` en sorties GITHUB_OUTPUT.
# Usage : bash scripts/ci-pr-meta.sh <pr.json>
set -euo pipefail

file="${1:?usage: ci-pr-meta.sh <pr.json>}"

valid="$(jq -r 'if .state == "OPEN" then "true" else "false" end' "$file")"
head_sha="$(jq -r '.headRefOid // ""' "$file")"
head_ref="$(jq -r '.headRefName // ""' "$file")"
has_automerge="$(jq -r 'any(.labels[]?; .name == "automerge")' "$file")"
is_fork="$(jq -r '.isCrossRepository // false' "$file")"
is_draft="$(jq -r '.isDraft // false' "$file")"

eligible=false
if [ "$valid" = "true" ] && [ "$has_automerge" = "true" ] && [ "$is_fork" = "false" ] && [ "$is_draft" = "false" ]; then
  eligible=true
fi

autofix_count="$(jq -r '[.commits[]? | select((.messageHeadline // "") | startswith("fix(ci): autofix"))] | length' "$file")"

printf 'valid=%s\n' "$valid"
printf 'head_sha=%s\n' "$head_sha"
printf 'head_ref=%s\n' "$head_ref"
printf 'eligible=%s\n' "$eligible"
printf 'autofix_count=%s\n' "$autofix_count"
