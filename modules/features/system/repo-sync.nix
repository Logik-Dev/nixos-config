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

        # Le dépôt et le préfixe des métriques sont paramétrés par l'unité :
        # l'instance principale garde exactement `nixos_config_*` et
        # `/var/lib/node-exporter-textfile/repo-sync.prom` (alertes et
        # dashboards inchangés) ; chaque `extraRepos` écrit son propre fichier
        # avec le préfixe `repo_sync_<nom>`.
        prom_file="''${SYNC_PROM:-/var/lib/node-exporter-textfile/repo-sync.prom}"
        prefix="''${SYNC_PREFIX:-nixos_config}"
        mkdir -p "$(dirname "$prom_file")"

        now=$(date +%s)
        fetch_ok=0
        behind=0
        skipped=0
        rebased=0

        if [ -e .git ]; then
          # stderr reste visible : un échec de fetch (réseau, clé, ssh absent)
          # doit atterrir dans le journal, pas être avalé.
          git fetch --quiet >/dev/null
          [ $? -eq 0 ] && fetch_ok=1

          # Commits d'origin/main absents de la branche locale `main`.
          behind=$(git rev-list --count main..origin/main 2>/dev/null)
          if ! printf '%s' "$behind" | grep -qE '^[0-9]+$'; then behind=0; fi

          if [ "$fetch_ok" -eq 1 ] && [ "$behind" -gt 0 ]; then
            branch=$(git symbolic-ref --quiet --short HEAD 2>/dev/null)
            if [ "$branch" = "main" ] && [ -z "$(git status --porcelain 2>/dev/null)" ]; then
              git merge --ff-only --quiet origin/main >/dev/null 2>&1
              if [ $? -eq 0 ]; then
                rebased=1
                behind=0
              fi
            else
              # Une session (agent ou humaine) écrit ou travaille sur une autre
              # branche : ne pas déplacer le clone. On expose l'état ; le
              # prochain point d'action (git-sync, homelab-deploy) s'en chargera.
              skipped=1
            fi
          fi
        fi

        tmp="$prom_file.tmp"
        cat > "$tmp" <<EOF
        # HELP ''${prefix}_fetch_ok Dernier fetch git réussi (1) ou non (0).
        # TYPE ''${prefix}_fetch_ok gauge
        # HELP ''${prefix}_behind_commits Commits de origin/main absents de main local.
        # TYPE ''${prefix}_behind_commits gauge
        # HELP ''${prefix}_sync_skipped Synchronisation automatique sautée (arbre sale ou autre branche).
        # TYPE ''${prefix}_sync_skipped gauge
        # HELP ''${prefix}_sync_rebased Une avance rapide automatique a eu lieu lors de ce run.
        # TYPE ''${prefix}_sync_rebased gauge
        # HELP ''${prefix}_sync_timestamp Horodatage du dernier run.
        # TYPE ''${prefix}_sync_timestamp gauge
        ''${prefix}_fetch_ok $fetch_ok
        ''${prefix}_behind_commits $behind
        ''${prefix}_sync_skipped $skipped
        ''${prefix}_sync_rebased $rebased
        ''${prefix}_sync_timestamp $now
        EOF
        mv "$tmp" "$prom_file"
      '';

      servicePath = [
        pkgs.git
        # `git fetch` délègue à `ssh` : le `path` d'une unité REMPLACE le
        # PATH ambiant, donc sans openssh le fetch échoue en silence.
        pkgs.openssh
        pkgs.coreutils
        pkgs.findutils
        pkgs.gnugrep
      ];

      mkService =
        {
          description,
          path,
          promFile,
          prefix,
        }:
        {
          inherit description;
          path = servicePath;
          # Un dépôt supplémentaire peut ne pas être cloné au premier
          # déploiement : l'unité doit être sautée, pas échouer (sinon
          # l'activation entière est marquée en échec et la génération n'est
          # pas persistée).
          unitConfig.ConditionPathExists = path;
          environment = {
            HOME = "/home/logikdev";
            SYNC_PROM = promFile;
            SYNC_PREFIX = prefix;
          };
          serviceConfig = {
            Type = "oneshot";
            User = "logikdev";
            Group = "users";
            WorkingDirectory = path;
            ExecStart = syncScript;
            # Le timer ne doit pas concurrencer un déploiement ou un rebase manuel.
            Nice = 10;
            IOSchedulingClass = "idle";
          };
        };

      mkTimer = description: {
        inherit description;
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnBootSec = "5min";
          OnUnitActiveSec = cfg.interval;
          RandomizedDelaySec = "30s";
          Persistent = false;
        };
      };

      extraServices = lib.listToAttrs (
        map (repo: {
          name = "repo-sync-${repo.name}";
          value = mkService {
            description = "Fetch git + avance rapide conditionnelle de ${repo.name}";
            inherit (repo) path;
            promFile = "/var/lib/node-exporter-textfile/repo-sync-${repo.name}.prom";
            prefix = "repo_sync_${repo.name}";
          };
        }) cfg.extraRepos
      );
      extraTimers = lib.listToAttrs (
        map (repo: {
          name = "repo-sync-${repo.name}";
          value = mkTimer "Timer de synchronisation de ${repo.name}";
        }) cfg.extraRepos
      );
    in
    {
      options.homelab.repoSync = {
        enable = lib.mkEnableOption "le fetch/rebase automatique du clone du dépôt Nixos";

        repo = lib.mkOption {
          type = lib.types.str;
          default = "/home/logikdev/Homelab/Nixos";
          description = "Chemin du clone principal (même sur tous les hôtes).";
        };

        interval = lib.mkOption {
          type = lib.types.str;
          default = "10min";
          description = "Période des timers (le fetch tourne en lecture, l'avance rapide seulement sur main avec un arbre propre).";
        };

        extraRepos = lib.mkOption {
          type = lib.types.listOf (
            lib.types.submodule {
              options = {
                name = lib.mkOption {
                  type = lib.types.str;
                  description = "Nom court du dépôt (sert au nom d'unité et au préfixe des métriques).";
                };
                path = lib.mkOption {
                  type = lib.types.str;
                  description = "Chemin du clone à synchroniser.";
                };
              };
            }
          );
          default = [ ];
          description = "Dépôts supplémentaires recevant leur propre fetch/avance rapide (métriques `repo_sync_<nom>_*`).";
        };
      };

      config = lib.mkIf cfg.enable {
        systemd.services = {
          repo-sync = mkService {
            description = "Fetch git + avance rapide conditionnelle du clone Nixos";
            path = cfg.repo;
            promFile = "/var/lib/node-exporter-textfile/repo-sync.prom";
            prefix = "nixos_config";
          };
        }
        // extraServices;

        systemd.timers = {
          repo-sync = mkTimer "Timer de synchronisation du clone Nixos";
        }
        // extraTimers;
      };
    };
}
