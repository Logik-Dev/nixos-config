#!/usr/bin/env bash
# Transforme le JSON `gh pr view --json ...` en sorties GITHUB_OUTPUT.
# Usage : bash scripts/ci-pr-meta.sh <pr.json>
# Fail-closed : un champ manquant (isCrossRepository/isDraft) rend la PR non
# interne / non éligible plutôt que de supposer false.
set -euo pipefail

file="${1:?usage: ci-pr-meta.sh <pr.json>}"

valid="$(jq -r 'if .state == "OPEN" then "true" else "false" end' "$file")"
internal="$(jq -r 'if (has("isCrossRepository") and .isCrossRepository == false) then "true" else "false" end' "$file")"
head_sha="$(jq -r '.headRefOid // ""' "$file")"
head_ref="$(jq -r '.headRefName // ""' "$file")"
has_automerge="$(jq -r 'any(.labels[]?; .name == "automerge")' "$file")"
not_draft="$(jq -r 'if (has("isDraft") and .isDraft == false) then "true" else "false" end' "$file")"

eligible=false
if [ "$valid" = "true" ] && [ "$internal" = "true" ] && [ "$has_automerge" = "true" ] && [ "$not_draft" = "true" ]; then
  eligible=true
fi

autofix_count="$(jq -r '[.commits[]? | select((.messageHeadline // "") | startswith("fix(ci): autofix"))] | length' "$file")"

printf 'valid=%s\n' "$valid"
printf 'internal=%s\n' "$internal"
printf 'head_sha=%s\n' "$head_sha"
printf 'head_ref=%s\n' "$head_ref"
printf 'eligible=%s\n' "$eligible"
printf 'autofix_count=%s\n' "$autofix_count"
