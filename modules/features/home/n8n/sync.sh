#!/usr/bin/env bash
# Synchronisation déclarative des workflows n8n + capture à la demande.
#
# Exécuté par `systemd.services.n8n.preStart`, donc DANS le sandbox du service
# (DynamicUser + StateDirectory, monté en idmapped mount) : c'est la seule
# façon d'accéder à la base et au dossier utilisateur — `sudo -u n8n` depuis
# l'hôte échoue (EACCES), cf. ~/Homelab/corpus/archive/n8n-workflows-plan.md §2.
#
# Contrat d'environnement (posé par le wrapper du module ; surchargé par
# checks.n8n-workflows pour tester le contrat) :
#   N8N_BIN            binaire n8n
#   N8N_PSQL_BIN       client psql
#   N8N_WORKFLOWS_DIR  dossier des workflows versionnés (store, lecture seule)
#   N8N_PUBLISHED_IDS  IDs à publier, séparés par des espaces (peut être vide)
#   N8N_USER_FOLDER    dossier utilisateur n8n (défaut : /var/lib/n8n)
#   N8N_DB_NAME        base Postgres (défaut : n8n)

set -eu

n8n="${N8N_BIN:?N8N_BIN requis}"
psql="${N8N_PSQL_BIN:?N8N_PSQL_BIN requis}"
workflows_dir="${N8N_WORKFLOWS_DIR:?N8N_WORKFLOWS_DIR requis}"
published_ids="${N8N_PUBLISHED_IDS:-}"
user_folder="${N8N_USER_FOLDER:-/var/lib/n8n}"
db_name="${N8N_DB_NAME:-n8n}"

log() { echo "[n8n-workflows-sync] $*"; }

# Sonde « instance initialisée » : un owner doit exister pour que l'import
# puisse rattacher les workflows. Table absente (base vierge, juste migrée) ou
# psql en échec → on saute : un preStart qui échoue bloquerait n8n, donc le
# wizard de setup. Attention : la colonne de rôle est `roleSlug` (RBAC), pas
# `role` — une requête sur `role` échoue, et avaler l'erreur (2>/dev/null)
# rendait l'import muet (vécu jusqu'au 2026-10-10 : la sonde n'avait jamais
# réussi, aucun workflow importé). L'erreur psql part donc dans le log.
if ! owners="$("$psql" -X -q -A -t -d "$db_name" \
  -c "SELECT count(*) FROM \"user\" WHERE \"roleSlug\" = 'global:owner';" 2>&1)"; then
  log "sonde owner en échec — import ignoré ($owners)"
  exit 0
fi
if [ -z "$owners" ] || [ "$owners" = "0" ]; then
  log "pas d'owner — import ignoré (instance non initialisée)"
  exit 0
fi

# Capture à la demande (UI → repo), AVANT l'import : c'est l'état vivant de
# l'UI qui est capturé, juste avant d'être réécrit par l'état du repo.
if [ -e "$user_folder/.export-request" ]; then
  out="$user_folder/workflows-export"
  rm -rf "$out"
  mkdir -p "$out"
  "$n8n" export:workflow --backup --output="$out"
  chmod -R a+rX "$out"
  rm -f "$user_folder/.export-request"
  log "capture effectuée dans $out"
fi

# Import puis publication. Toute erreur ici est fatale (fail-closed) : n8n ne
# démarre pas et notify-failure@n8n alerte.
"$n8n" import:workflow --separate --input="$workflows_dir"

for id in $published_ids; do
  "$n8n" publish:workflow --id="$id"
done

log "import terminé${published_ids:+ — publiés : $published_ids}"
