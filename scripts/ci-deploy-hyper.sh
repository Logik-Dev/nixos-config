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

# Distinguer le premier switch d'une activation déjà appliquée d'après le
# compte du job ET l'unité chargée. L'existence de github-deploy ne prouve pas
# que le processus du runner a déjà été remplacé : après un switch partiel, un
# retry peut encore arriver sous logikdev, dont le NOPASSWD a été retiré.
runner_unit="github-runner-hyper.service"
current_user="$(id -un)"
runner_user="$(systemctl show -p User --value "$runner_unit" 2>/dev/null || true)"
if [ -z "$runner_user" ]; then
  echo "Impossible de déterminer l'utilisateur chargé de $runner_unit ; aucun timer arrêté, déploiement annulé." >&2
  exit 1
fi

if [ "$current_user" != "github-deploy" ] && [ "$runner_user" = "github-deploy" ]; then
  echo "Activation partielle détectée : job sous $current_user, unité $runner_unit chargée pour github-deploy." >&2
  echo "Aucun sudo ni arrêt de timer tenté. Le timer/path github-runner-hyper-migrate reprendra la migration après la fin de ce job." >&2
  echo "Ne pas relancer ce job depuis l'ancien runner. Si nécessaire, depuis une session root : systemctl start github-runner-hyper-migrate.service ; systemctl status github-runner-hyper-migrate.timer" >&2
  exit 1
fi

if [ "$current_user" != "$runner_user" ]; then
  echo "État incohérent : job sous $current_user mais $runner_unit chargé pour $runner_user ; aucun timer arrêté." >&2
  exit 1
fi

is_transition=0
case "$current_user" in
  github-deploy)
    ;;
  logikdev)
    is_transition=1
    ;;
  *)
    echo "Compte de deploy inattendu : $current_user ; aucun timer arrêté." >&2
    exit 1
    ;;
esac

# Toutes les opérations de garde et les deux chemins de déploiement supposent
# du sudo non interactif. Échouer avant le premier arrêt si ce n'est plus le
# cas, plutôt que de laisser des timers arrêtés ou une migration à moitié faite.
if ! sudo -n true; then
  echo "sudo non interactif indisponible pour $current_user ; aucun timer arrêté, déploiement annulé." >&2
  echo "Rétablir l'accès d'administration ou terminer la migration depuis une session root avant de relancer le job." >&2
  exit 1
fi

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
  # `$toplevel` est un chemin de store, accepté comme installable par
  # `nix build` ; `--profile` pointe /nix/var/nix/profiles/system vers ce
  # toplevel déjà réalisé sans reconstruire (`--no-link` évite seulement le
  # lien `result` dans le cwd). Même idiome que `nh` pour le profil système.
  sudo "$nix_bin" build --no-link --profile /nix/var/nix/profiles/system "$toplevel"
  sudo "$toplevel/bin/switch-to-configuration" switch
}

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
