#!/usr/bin/env bash
# Garde-fou avant commit/push d'une correction security-fix (spec S-0008).
# Lit les changements (working tree + index + non suivis) par rapport à HEAD.
# Sorties : 0 = changements autorisés (chemins sur stdout) ;
#           2 = aucun changement ;
#           3 = chemin interdit (stderr) : blocklist exacte de la barrière 2
#               (.github/**, scripts/ci-*, scripts/github-bootstrap.sh,
#               modules/features/dev/_opencode-settings.nix, secrets/**).
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
cd "$root"

paths_file="$(mktemp)"
trap 'rm -f "$paths_file"' EXIT
# --no-renames : un renommage fait apparaître l'ancien ET le nouveau chemin,
# pour qu'un fichier interdit renommé vers un chemin autorisé soit toujours
# intercepté.
#
# -z et core.quotepath=false : ne jamais laisser git quoter un chemin
# (accents, espaces, guillemets) sous peine de contourner le filtre.
# Les commandes git écrivent dans un fichier temporaire pour que set -e
# propage leur code d'erreur (une substitution de processus le masquerait).
git -c core.quotepath=false diff -z --name-only --no-renames HEAD >> "$paths_file"
git -c core.quotepath=false ls-files -z --others --exclude-standard >> "$paths_file"

paths=()
while IFS= read -r -d '' path; do
  duplicate=false
  for existing in "${paths[@]:-}"; do
    if [ "$existing" = "$path" ]; then
      duplicate=true
      break
    fi
  done
  if [ "$duplicate" = false ]; then
    paths+=("$path")
  fi
done < "$paths_file"

if [ "${#paths[@]}" -eq 0 ]; then
  exit 2
fi

forbidden=()
for path in "${paths[@]}"; do
  case "$path" in
    .github | .github/* | secrets | secrets/* | scripts/ci-* | \
      scripts/github-bootstrap.sh | \
      modules/features/dev/_opencode-settings.nix)
      forbidden+=("$path")
      ;;
  esac
done

if [ "${#forbidden[@]}" -gt 0 ]; then
  printf '%s\n' "${forbidden[@]}" >&2
  exit 3
fi

printf '%s\n' "${paths[@]}"
