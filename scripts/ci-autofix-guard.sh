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

mapfile -d '' -t paths < <(
  {
    # --no-renames : un renommage fait apparaître l'ancien ET le nouveau
    # chemin, pour qu'un fichier interdit renommé vers un chemin autorisé
    # soit toujours intercepté.
    #
    # -z et core.quotepath=false : ne jamais laisser git quoter un chemin
    # (accents, espaces, guillemets) sous peine de contourner le filtre.
    git -c core.quotepath=false diff -z --name-only --no-renames HEAD
    git -c core.quotepath=false ls-files -z --others --exclude-standard
  } | sort -z -u
)

if [ "${#paths[@]}" -eq 0 ]; then
  exit 2
fi

forbidden=()
for path in "${paths[@]}"; do
  case "$path" in
    .github/* | secrets/* | scripts/ci-* | scripts/github-bootstrap.sh | \
      modules/features/dev/github-runner.nix | \
      modules/features/dev/_opencode-settings.nix | \
      modules/features/security/secrets.nix)
      forbidden+=("$path")
      ;;
  esac
done

if [ "${#forbidden[@]}" -gt 0 ]; then
  printf '%s\n' "${forbidden[@]}" >&2
  exit 3
fi

printf '%s\n' "${paths[@]}"
