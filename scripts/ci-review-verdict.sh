#!/usr/bin/env bash
# Extrait le verdict structuré d'un commentaire de revue CI.
# Usage : bash scripts/ci-review-verdict.sh <review.md>
# Sortie : OK | FIX | UNKNOWN (exit 0).
set -euo pipefail

file="${1:?usage: ci-review-verdict.sh <review.md>}"
if [ ! -f "$file" ]; then
  echo UNKNOWN
  exit 0
fi

normalized="$(sed 's/\r$//' "$file")"
last="$(printf '%s\n' "$normalized" | awk 'NF { line = $0 } END { print line }')"
count="$(printf '%s\n' "$normalized" | grep -c '^VERDICT:' || true)"

if [ "$count" -eq 1 ] && { [ "$last" = "VERDICT: OK" ] || [ "$last" = "VERDICT: FIX" ]; }; then
  printf '%s\n' "${last#VERDICT: }"
else
  echo UNKNOWN
fi
