#!/usr/bin/env bash
# Garde-fou avant commit/push d'un autofix CI.
# Lit les changements (working tree + index + non suivis) par rapport à HEAD.
# Sorties : 0 = changements autorisés (chemins sur stdout) ;
#           2 = aucun changement ;
#           3 = chemin interdit sous .github/workflows/, secrets/ ou scripts/ci-* (stderr).
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
cd "$root"

paths="$(
  {
    git diff --name-only HEAD
    git ls-files --others --exclude-standard
  } | sort -u
)"

if [ -z "$paths" ]; then
  exit 2
fi

forbidden="$(printf '%s\n' "$paths" | grep -E '^(\.github/workflows/|secrets/|scripts/ci-)' || true)"
if [ -n "$forbidden" ]; then
  printf '%s\n' "$forbidden" >&2
  exit 3
fi

printf '%s\n' "$paths"
