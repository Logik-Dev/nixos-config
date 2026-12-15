#!/usr/bin/env bash
# Garde-fou avant commit/push d'un autofix CI.
# Lit les changements (working tree + index + non suivis) par rapport à HEAD.
# Sorties : 0 = changements autorisés (chemins sur stdout) ;
#           2 = aucun changement ;
#           3 = chemin interdit (stderr) : .github/, secrets/, scripts/ci-*,
#               bootstrap, configuration du runner/des agents, des secrets ou
#               des privilèges (hosts, sécurité, flake).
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
mapfile -d '' -t paths < <(sort -z -u "$paths_file")

if [ "${#paths[@]}" -eq 0 ]; then
  exit 2
fi

forbidden=()
for path in "${paths[@]}"; do
  case "$path" in
    .github/* | secrets/* | scripts/ci-* | scripts/github-bootstrap.sh | \
      flake.nix | \
      modules/features/dev/github-runner.nix | \
      modules/features/dev/_opencode-settings.nix | \
      modules/features/dev/opencode-remote.nix | \
      modules/features/dev/opencode.nix | \
      modules/features/dev/github-token.nix | \
      modules/features/dev/github.nix | \
      modules/features/security/* | \
      modules/hosts/*/configuration.nix | \
      modules/hosts/*/home.nix)
      forbidden+=("$path")
      ;;
  esac
done

if [ "${#forbidden[@]}" -gt 0 ]; then
  printf '%s\n' "${forbidden[@]}" >&2
  exit 3
fi

printf '%s\n' "${paths[@]}"
