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
# Liste root-owned hors d'un répertoire inscriptible par logikdev (remplie
# avant le switch, lue par le service de migration si logikdev perd sudo).
pending_timers="/run/ci-deploy-stopped-timers"

restart_timers() {
  local rc=$?
  trap - EXIT
  set +e
  local t failures=0
  if [ "${#stopped[@]}" -gt 0 ]; then
    # Pendant le déploiement de transition, l'activation a déjà basculé
    # l'unité du runner vers github-deploy et retiré le NOPASSWD de
    # logikdev, alors que ce job tourne encore sous logikdev. On confie le
    # réarmement au service de migration, qui attend la fin du job.
    local runner_user
    local current_user
    runner_user="$(systemctl show -p User --value github-runner-hyper.service 2>/dev/null || true)"
    current_user="$(id -un)"
    if [ -n "$runner_user" ] && [ "$runner_user" != "$current_user" ] && [ -f "$pending_timers" ]; then
      echo "Migration du runner ($current_user -> $runner_user) : réarmement des timers délégué au service de migration."
      exit "$rc"
    fi
    for t in "${stopped[@]}"; do
      if ! sudo systemctl start "$t"; then
        echo "Échec du réarmement du timer $t" >&2
        failures=1
      fi
    done
    sudo rm -f "$pending_timers" 2>/dev/null || true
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
  active="$(printf '%s\n' "$active_raw" | awk '{print $1}' | grep -v '^$' || true)"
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

# Déploiement de transition vers le compte github-deploy : le runner tourne
# encore sous logikdev. `nh os switch` enchaîne plusieurs sudo APRÈS
# l'activation (profil, bootloader), alors que l'activation retire le NOPASSWD
# de logikdev. On garde donc les sudo avant/autour du switch : build non
# privilégié, puis profil et activation root lancés avant que sudoers ne change.
deploy_transition() {
  local flake="${NH_OS_FLAKE:-$PWD}"
  local host toplevel nix_bin
  host="$(hostname -s)"
  nix_bin="$(command -v nix)"
  nix flake check "$flake"
  toplevel="$(nix build --no-link --print-out-paths -L \
    "$flake#nixosConfigurations.${host}.config.system.build.toplevel")"
  if [ ! -x "$toplevel/bin/switch-to-configuration" ]; then
    echo "Toplevel sans switch-to-configuration : $toplevel" >&2
    return 1
  fi
  sudo "$nix_bin" build --no-link --profile /nix/var/nix/profiles/system "$toplevel"
  sudo "$toplevel/bin/switch-to-configuration" switch
}

is_transition=0
if ! id github-deploy >/dev/null 2>&1; then
  is_transition=1
fi

# Écrire la liste dès que le job tourne sous un autre compte que github-deploy,
# pas seulement au premier déploiement : si la migration doit être rejouée ou
# si le service a déjà tiré, le fichier root-owned permet au service de migration
# de réarmer les timers.
if [ "$(id -un)" != "github-deploy" ] && [ "${#stopped[@]}" -gt 0 ]; then
  if ! printf '%s\n' "${stopped[@]}" | sudo tee "$pending_timers" >/dev/null; then
    echo "Échec de l'écriture de la liste des timers (transition)." >&2
    exit 1
  fi
fi

if [ "$is_transition" -eq 0 ]; then
  homelab-deploy --skip-sync
else
  deploy_transition
fi
