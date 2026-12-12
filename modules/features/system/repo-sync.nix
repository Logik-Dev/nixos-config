{
  flake.modules.nixos.repo-sync =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.homelab.repoSync;

      syncScript = pkgs.writeShellScript "repo-sync" ''
        # Collecteur : `set +e` obligatoire, sinon le premier échec (fetch réseau,
        # rebase) laisse les anciennes valeurs en place et une panne est rapportée
        # comme saine.
        set +e

        prom=/var/lib/node-exporter-textfile
        mkdir -p "$prom"

        now=$(date +%s)
        fetch_ok=0
        behind=0
        skipped=0
        rebased=0

        if [ -d .jj ]; then
          # stderr reste visible : un échec de fetch (réseau, clé, ssh absent)
          # doit atterrir dans le journal, pas être avalé.
          jj git fetch --quiet >/dev/null
          [ $? -eq 0 ] && fetch_ok=1

          # `@-..main@origin` : ne dépend pas du bookmark local `main` (qui
          # suit origin quand il est tracké, donc `main..main@origin` serait
          # toujours vide). On mesure l'écart entre le parent de la working
          # copy et origin.
          behind=$(jj log -r '@-..main@origin' --no-graph \
            -T 'commit_id.short() ++ "\n"' 2>/dev/null | grep -c .)

          empty=$(jj log -r @ --no-graph -T 'empty' 2>/dev/null | tr -d '[:space:]')

          if [ "$fetch_ok" -eq 1 ] && [ "$behind" -gt 0 ]; then
            if [ "$empty" = "true" ]; then
              jj rebase -d main@origin >/dev/null 2>&1
              if [ $? -eq 0 ]; then
                rebased=1
                behind=0
              fi
            else
              # Une session (agent ou humaine) écrit dans la working copy : ne pas
              # rebaser. On expose l'état, `homelab-deploy`/`jj-sync` s'en chargera
              # au prochain point d'action.
              skipped=1
            fi
          fi
        fi

        tmp="$prom/repo-sync.prom.tmp"
        cat > "$tmp" <<EOF
        # HELP nixos_config_fetch_ok Dernier fetch jj réussi (1) ou non (0).
        # TYPE nixos_config_fetch_ok gauge
        # HELP nixos_config_behind_commits Commits de main@origin absents de main local.
        # TYPE nixos_config_behind_commits gauge
        # HELP nixos_config_sync_skipped Rebase automatique sauté (working copy non vide).
        # TYPE nixos_config_sync_skipped gauge
        # HELP nixos_config_sync_rebased Un rebase automatique a eu lieu lors de ce run.
        # TYPE nixos_config_sync_rebased gauge
        # HELP nixos_config_sync_timestamp Horodatage du dernier run.
        # TYPE nixos_config_sync_timestamp gauge
        nixos_config_fetch_ok $fetch_ok
        nixos_config_behind_commits $behind
        nixos_config_sync_skipped $skipped
        nixos_config_sync_rebased $rebased
        nixos_config_sync_timestamp $now
        EOF
        mv "$tmp" "$prom/repo-sync.prom"
      '';
    in
    {
      options.homelab.repoSync = {
        enable = lib.mkEnableOption "le fetch/rebase automatique du clone du dépôt Nixos";

        repo = lib.mkOption {
          type = lib.types.str;
          default = "/home/logikdev/Homelab/Nixos";
          description = "Chemin du clone (même sur tous les hôtes).";
        };

        interval = lib.mkOption {
          type = lib.types.str;
          default = "10min";
          description = "Période du timer (le fetch tourne en lecture, le rebase seulement si la working copy est vide).";
        };
      };

      config = lib.mkIf cfg.enable {
        systemd.services.repo-sync = {
          description = "Fetch jj + rebase conditionnel du clone Nixos";
          path = [
            pkgs.jujutsu
            pkgs.git
            # `git fetch` délègue à `ssh` : le `path` d'une unité REMPLACE le
            # PATH ambiant, donc sans openssh le fetch échoue en silence.
            pkgs.openssh
            pkgs.coreutils
            pkgs.findutils
            pkgs.gnugrep
          ];
          environment.HOME = "/home/logikdev";
          serviceConfig = {
            Type = "oneshot";
            User = "logikdev";
            Group = "users";
            WorkingDirectory = cfg.repo;
            ExecStart = syncScript;
            # Le timer ne doit pas concurrencer un déploiement ou un rebase manuel.
            Nice = 10;
            IOSchedulingClass = "idle";
          };
        };

        systemd.timers.repo-sync = {
          description = "Timer de synchronisation du clone Nixos";
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnBootSec = "5min";
            OnUnitActiveSec = cfg.interval;
            RandomizedDelaySec = "30s";
            Persistent = false;
          };
        };
      };
    };
}
