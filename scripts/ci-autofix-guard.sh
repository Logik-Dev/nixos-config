#!/usr/bin/env bash
# Garde-fou avant commit/push d'un autofix CI.
# Lit les changements (working tree + index + non suivis) par rapport à HEAD.
# Sorties : 0 = changements autorisés (chemins sur stdout) ;
#           2 = aucun changement ;
#           3 = chemin interdit (stderr) : .github/, secrets/, scripts/ci-*,
#               bootstrap, configuration du runner/des agents ou des secrets.
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
cd "$root"

paths="$(
  {
    # --no-renames : un renommage fait apparaître l'ancien ET le nouveau
    # chemin, pour qu'un fichier interdit renommé vers un chemin autorisé
    # soit toujours intercepté.
    git diff --name-only --no-renames HEAD
    git ls-files --others --exclude-standard
  } | sort -u
)"

if [ -z "$paths" ]; then
  exit 2
fi

forbidden="$(printf '%s\n' "$paths" | grep -E '^(\.github/|secrets/|scripts/ci-|scripts/github-bootstrap\.sh$|modules/features/dev/github-runner\.nix$|modules/features/dev/_opencode-settings\.nix$|modules/features/security/secrets\.nix$)' || true)"
if [ -n "$forbidden" ]; then
  printf '%s\n' "$forbidden" >&2
  exit 3
fi

printf '%s\n' "$paths"
