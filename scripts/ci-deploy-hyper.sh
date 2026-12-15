#!/usr/bin/env bash
# Déploie hyper depuis le job CI `deploy`, en protégeant les sauvegardes.
# - arrête les timers de backup/drills actifs et les réarme en sortie (trap) ;
# - attend que les unités de backup/drills en cours soient au repos ;
# - échoue sans déployer si la borne CI_DEPLOY_TIMEOUT_SECONDS est dépassée ;
# - fail-closed si systemctl list-units échoue, et signale un échec de
#   réarmement des timers ;
# - lance `homelab-deploy --skip-sync` (PATH fourni par le workflow).
set -euo pipefail

timeout="${CI_DEPLOY_TIMEOUT_SECONDS:-1800}"
poll="${CI_DEPLOY_POLL_SECONDS:-30}"
stopped=()

restart_timers() {
  local rc=$?
  trap - EXIT
  set +e
  local t failures=0
  if [ "${#stopped[@]}" -gt 0 ]; then
    for t in "${stopped[@]}"; do
      if ! sudo systemctl start "$t"; then
        echo "Échec du réarmement du timer $t" >&2
        failures=1
      fi
    done
  fi
  if [ "$failures" -ne 0 ] && [ "$rc" -eq 0 ]; then
    rc=1
  fi
  exit "$rc"
}
trap restart_timers EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if ! timers_raw="$(
  sudo systemctl list-units --type=timer --state=active --full --plain --no-legend --no-pager \
    'restic-backups-*.timer' 'pgbackrest-*.timer' \
    'restic-verify.timer' 'postgres-restore-drill.timer' 2>/dev/null
)"; then
  echo "Échec de systemctl list-units (timers) : garde-fou impossible, déploiement annulé." >&2
  exit 1
fi
timers="$(printf '%s\n' "$timers_raw" | awk '{print $1}' | grep -v '^$' || true)"
if [ -n "$timers" ]; then
  while IFS= read -r timer; do
    [ -n "$timer" ] || continue
    sudo systemctl stop "$timer"
    stopped+=("$timer")
  done <<< "$timers"
fi

deadline=$((SECONDS + timeout))
while :; do
  if ! active_raw="$(
    sudo systemctl list-units --type=service --state=running,activating \
      --full --plain --no-legend --no-pager \
      'restic-backups-*.service' 'pgbackrest-*.service' \
      'restic-verify.service' 'postgres-restore-drill.service' 2>/dev/null
  )"; then
    echo "Échec de systemctl list-units (services de sauvegarde) : garde-fou impossible, déploiement annulé." >&2
    exit 1
  fi
  active="$(printf '%s\n' "$active_raw" | awk '{print $1}' | grep -v '^notify-failure' | grep -v '^$' || true)"
  if [ -z "$active" ]; then
    echo "Aucun job de sauvegarde ou drill actif."
    break
  fi
  if [ "$SECONDS" -ge "$deadline" ]; then
    echo "Sauvegarde ou drill encore actif après ${timeout}s : $active" >&2
    exit 1
  fi
  echo "Sauvegarde/drill en cours ($active) — attente ${poll}s…"
  sleep "$poll"
done

homelab-deploy --skip-sync
