#!/usr/bin/env bash
# Déploie hyper depuis le job CI `deploy`, en protégeant les sauvegardes.
# - arrête les timers de backup/drills actifs et les réarme en sortie (trap) ;
# - attend que les unités de backup/drills en cours soient au repos ;
# - échoue sans déployer si la borne CI_DEPLOY_TIMEOUT_SECONDS est dépassée ;
# - lance `homelab-deploy --skip-sync` (PATH fourni par le workflow).
set -euo pipefail

timeout="${CI_DEPLOY_TIMEOUT_SECONDS:-1800}"
poll="${CI_DEPLOY_POLL_SECONDS:-30}"
stopped=()

restart_timers() {
  local rc=$?
  trap - EXIT
  set +e
  local t
  if [ "${#stopped[@]}" -gt 0 ]; then
    for t in "${stopped[@]}"; do
      sudo systemctl start "$t" || true
    done
  fi
  exit "$rc"
}
trap restart_timers EXIT

timers="$(
  sudo systemctl list-units --type=timer --state=active --no-legend --no-pager \
    'restic-backups-*.timer' 'pgbackrest-*.timer' \
    'restic-verify.timer' 'postgres-restore-drill.timer' 2>/dev/null \
    | awk '{print $1}' || true
)"
if [ -n "$timers" ]; then
  while IFS= read -r timer; do
    [ -n "$timer" ] || continue
    sudo systemctl stop "$timer"
    stopped+=("$timer")
  done <<< "$timers"
fi

deadline=$((SECONDS + timeout))
while :; do
  active="$(
    sudo systemctl list-units --type=service --state=running,activating \
      --no-legend --no-pager \
      'restic-backups-*.service' 'pgbackrest-*.service' \
      'restic-verify.service' 'postgres-restore-drill.service' 2>/dev/null \
      | awk '{print $1}' | grep -v '^notify-failure' || true
  )"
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
