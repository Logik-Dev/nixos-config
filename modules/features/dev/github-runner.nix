{ inputs, ... }: {
  flake.modules.nixos.github-runner =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.homelab.githubRunner;

      # Le runner de déploiement tourne sous un compte dédié, distinct des
      # services applicatifs logikdev : lui seul a NOPASSWD (voir
      # security/hardening.nix). Le PATH ne dépend donc pas du profil home de
      # logikdev : le wrapper setuid de sudo, les paquets système
      # (git, homelab-deploy, homelab-tools, nix, bash, coreutils…) suffisent.
      deployUser = "github-deploy";
      servicePath = "/run/wrappers/bin:/run/current-system/sw/bin";

      # Un workdir par runner, dans un StateDirectory systemd pour exister avant
      # le BindPaths / WorkingDirectory du service (un tmpfiles n'est pas
      # ordonné avant son démarrage lors d'un switch).
      workDirFor = name: "/var/lib/github-runner-work/${name}";
      stateDirFor = name: "/var/lib/github-runner/${name}";
      logDirFor = name: "/var/log/github-runner/${name}";
    in
    {
      options.homelab.githubRunner = {
        enable = lib.mkEnableOption "les runners GitHub Actions self-hosted sur hyper";

        name = lib.mkOption {
          description = "Nom du runner de déploiement (et clé de services.github-runners).";
          type = lib.types.str;
          default = "hyper";
        };

        prName = lib.mkOption {
          description = "Nom du runner dédié aux jobs de PR (check/review/fix/merge).";
          type = lib.types.str;
          default = "hyper-pr";
        };

        url = lib.mkOption {
          description = "URL du dépôt GitHub auquel enregistrer les runners.";
          type = lib.types.str;
          default = "https://github.com/Logik-Dev/nixos-config";
        };

        workDir = lib.mkOption {
          description = ''
            Répertoire de travail dédié du runner de déploiement (checkout des
            jobs). Placé dans un StateDirectory systemd pour exister avant le
            BindPaths / WorkingDirectory du service (un tmpfiles n'est pas
            ordonné avant le démarrage du service lors d'un switch).
          '';
          type = lib.types.str;
          default = workDirFor config.homelab.githubRunner.name;
        };

        labels = lib.mkOption {
          description = "Labels exacts du runner de déploiement (noDefaultLabels = true).";
          type = lib.types.listOf lib.types.str;
          default = [
            "self-hosted"
            "linux"
            "x64"
            "hyper"
          ];
        };

        prLabels = lib.mkOption {
          description = "Labels exacts du runner de PR, sandboxé (noDefaultLabels = true).";
          type = lib.types.listOf lib.types.str;
          default = [
            "self-hosted"
            "linux"
            "x64"
            "hyper-pr"
          ];
        };

        auditName = lib.mkOption {
          description = "Nom du runner dédié aux jobs d'audit (publish audit/architecture-audit).";
          type = lib.types.str;
          default = "hyper-audit";
        };

        relayName = lib.mkOption {
          description = "Nom du runner dédié au relais Kaneo (kaneo-relay).";
          type = lib.types.str;
          default = "hyper-relay";
        };

        auditLabels = lib.mkOption {
          description = "Labels exacts du runner d'audit, sandboxé (noDefaultLabels = true).";
          type = lib.types.listOf lib.types.str;
          default = [
            "self-hosted"
            "linux"
            "x64"
            "hyper-audit"
          ];
        };

        relayLabels = lib.mkOption {
          description = "Labels exacts du runner relais Kaneo, sandboxé (noDefaultLabels = true).";
          type = lib.types.listOf lib.types.str;
          default = [
            "self-hosted"
            "linux"
            "x64"
            "hyper-relay"
          ];
        };
      };

      config = lib.mkIf cfg.enable {
        # Python 3 (stdlib) pour le publieur d'audit, git pour actions/checkout
        # et homelab-deploy root-owned pour le job deploy (sans dépendre du
        # profil home de logikdev).
        environment.systemPackages = [
          pkgs.python3
          pkgs.git
          inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-deploy
        ];

        # Compte système dédié au runner de déploiement : séparé de logikdev
        # (services réseau/agents), c'est le seul compte autorisé à sudo sans
        # mot de passe pour déployer main via le workflow deploy.
        users.groups.${deployUser} = { };
        users.users.${deployUser} = {
          isSystemUser = true;
          group = deployUser;
          home = "/var/lib/github-deploy";
          createHome = true;
          description = "GitHub Actions deploy runner (privileged deployment account)";
        };

        # User système dédié aux jobs de PR : pas de sudo, pas d'accès au home
        # de logikdev ni au PAT admin. Le passwd home est accessible à OpenCode
        # pour sa config (/etc/github-pr) ; l'auth (opencode-auth) est importée
        # dans sa base SQLite au démarrage du runner.
        users.groups.github-pr = { };
        users.users.github-pr = {
          isSystemUser = true;
          group = "github-pr";
          home = "/var/lib/github-pr";
          createHome = true;
        };

        # Comptes système dédiés aux runners d'audit et du relais Kaneo :
        # aucun sudo, pas d'accès au home de logikdev ni aux secrets
        # d'administration. Seul github-deploy garde NOPASSWD (voir
        # security/hardening.nix). Homes 0700 via tmpfiles (createHome ne
        # garantit pas le mode).
        users.groups.github-audit = { };
        users.users.github-audit = {
          isSystemUser = true;
          group = "github-audit";
          home = "/var/lib/github-audit";
          createHome = true;
        };

        users.groups.github-relay = { };
        users.users.github-relay = {
          isSystemUser = true;
          group = "github-relay";
          home = "/var/lib/github-relay";
          createHome = true;
        };

        age.secrets."opencode-auth" = {
          owner = "github-pr";
          mode = "0400";
        };

        environment.etc."github-pr/opencode/opencode.json".text = builtins.toJSON (
          import ./_opencode-settings.nix
        );

        systemd.tmpfiles.rules = [
          # Le home du compte de déploiement (createHome ne garantit pas le
          # mode 0700) ; l'ownership des StateDirectory/LogsDirectory du
          # runner est migré par le service de migration après la fin du job
          # de déploiement en cours, pas par tmpfiles pendant l'activation
          # (sinon le runner encore sous logikdev perd l'accès à son workdir).
          "d /var/lib/github-deploy 0700 github-deploy github-deploy -"
          # Homes 0700 des comptes des runners d'audit et du relais Kaneo
          # (createHome ne garantit pas le mode 0700).
          "d /var/lib/github-audit 0700 github-audit github-audit -"
          "d /var/lib/github-relay 0700 github-relay github-relay -"
          # `.local` doit être déclaré avant ses sous-répertoires : sinon
          # systemd-tmpfiles le crée en root (puis refuse la transition
          # d'ownership vers github-pr).
          "d /var/lib/github-pr/.local 0700 github-pr github-pr -"
          "d /var/lib/github-pr/.local/share 0700 github-pr github-pr -"
          "d /var/lib/github-pr/.local/share/opencode 0700 github-pr github-pr -"
          "d /var/lib/github-pr/.local/state 0700 github-pr github-pr -"
          "d /var/lib/github-pr/.cache 0700 github-pr github-pr -"
          # OpenCode V2 lit ses credentials dans SQLite et ignore l'ancien
          # auth.json (format export V2 = tableau JSON, pas objet V1) : on
          # retire l'ancien lien pour ne pas laisser un avertissement au
          # démarrage.
          "r /var/lib/github-pr/.local/share/opencode/auth.json - - - -"
        ];

        # Runner de déploiement : `deploy.yml` seulement, sous le compte dédié
        # github-deploy (code de main déjà mergé et relu).
        services.github-runners.${cfg.name} = {
          enable = true;
          inherit (cfg) url name workDir;
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = deployUser;
          group = deployUser;
          noDefaultLabels = true;
          extraLabels = cfg.labels;
          replace = true;

          extraEnvironment = {
            HOME = "/var/lib/github-deploy";
            USER = deployUser;
            LOGNAME = deployUser;
            PATH = servicePath;
          };

          # Le runner de deploy exécute `homelab-deploy` sur main : il doit
          # lancer sudo (setuid), nix et les outils système. On retire donc le
          # durcissement systemd par défaut du module (qui est un DynamicUser
          # en bac à sable) sans ajouter de sandbox : le périmètre est le
          # compte github-deploy, distinct de logikdev.
          serviceOverrides = {
            ProtectHome = lib.mkForce false;
            ProtectSystem = lib.mkForce false;
            PrivateUsers = lib.mkForce false;
            PrivateMounts = lib.mkForce false;
            NoNewPrivileges = lib.mkForce false;
            RestrictSUIDSGID = lib.mkForce false;
            RestrictNamespaces = lib.mkForce false;
            ProtectControlGroups = lib.mkForce false;
            ProtectKernelTunables = lib.mkForce false;
            ProtectKernelModules = lib.mkForce false;
            ProtectKernelLogs = lib.mkForce false;
            ProtectHostname = lib.mkForce false;
            ProtectClock = lib.mkForce false;
            RemoveIPC = lib.mkForce false;
            PrivateDevices = lib.mkForce false;
            CapabilityBoundingSet = lib.mkForce [ ];
            AmbientCapabilities = lib.mkForce [ ];
            DeviceAllow = lib.mkForce [ ];
            SystemCallFilter = lib.mkForce [ ];
            UMask = lib.mkForce "0022";
          };
        };

        # Runner PR : check/review/fix/merge uniquement, sous github-pr, avec le
        # durcissement par défaut du module (ProtectSystem strict, ProtectHome,
        # NoNewPrivileges, PrivateUsers, RestrictNamespaces…) et sans sudo ni
        # accès aux secrets d'administration.
        services.github-runners.${cfg.prName} = {
          enable = true;
          inherit (cfg) url;
          name = cfg.prName;
          workDir = workDirFor cfg.prName;
          # Le module nixpkgs lit tokenFile dans un ExecStartPre root (préfixe +)
          # et copie le jeton dans le StateDirectory pour le service : github-pr
          # ne lit jamais le PAT admin.
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = "github-pr";
          group = "github-pr";
          noDefaultLabels = true;
          extraLabels = cfg.prLabels;
          replace = true;
          extraPackages = with pkgs; [
            gh
            nix
            opencode
            jq
            gawk
            gnugrep
            gnused
            findutils
            python3
            gitleaks
            zizmor
            osv-scanner
          ];
          extraEnvironment = {
            HOME = "/var/lib/github-pr";
            USER = "github-pr";
            LOGNAME = "github-pr";
            XDG_CONFIG_HOME = "/etc/github-pr";
            OPENCODE_DISABLE_AUTOUPDATE = "true";
          };
          serviceOverrides = { };
        };

        # Runner audit : jobs publish d'audit.yml et d'architecture-audit.yml,
        # sous github-audit, avec le sandbox par défaut du module (ProtectSystem
        # strict, ProtectHome, NoNewPrivileges, PrivateUsers…). Pas de sudo ni
        # d'accès aux secrets d'administration ; le home du compte est ouvert en
        # écriture via ReadWritePaths (ProtectSystem=strict rend /var en lecture
        # seule hors StateDirectory).
        services.github-runners.${cfg.auditName} = {
          enable = true;
          inherit (cfg) url;
          name = cfg.auditName;
          workDir = workDirFor cfg.auditName;
          # Le module nixpkgs lit tokenFile dans un ExecStartPre root (préfixe +)
          # et copie le jeton dans le StateDirectory pour le service : github-audit
          # ne lit jamais le PAT admin.
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = "github-audit";
          group = "github-audit";
          noDefaultLabels = true;
          extraLabels = cfg.auditLabels;
          replace = true;
          extraPackages = [
            pkgs.gh
            pkgs.python3
          ];
          extraEnvironment = {
            HOME = "/var/lib/github-audit";
            USER = "github-audit";
            LOGNAME = "github-audit";
          };
          serviceOverrides = {
            ReadWritePaths = [ "/var/lib/github-audit" ];
          };
        };

        # Runner relais Kaneo : job direct de kaneo-relay.yml, sous github-relay,
        # sandboxé par défaut, sans sudo ni accès aux secrets d'administration.
        # Ouverts en écriture : le home du compte et /var/lib/kaneo-relay (données
        # du relais partagées avec kaneo-relay-poll.service, sous github-relay).
        services.github-runners.${cfg.relayName} = {
          enable = true;
          inherit (cfg) url;
          name = cfg.relayName;
          workDir = workDirFor cfg.relayName;
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = "github-relay";
          group = "github-relay";
          noDefaultLabels = true;
          extraLabels = cfg.relayLabels;
          replace = true;
          extraEnvironment = {
            HOME = "/var/lib/github-relay";
            USER = "github-relay";
            LOGNAME = "github-relay";
          };
          serviceOverrides = {
            ReadWritePaths = [
              "/var/lib/github-relay"
              "/var/lib/kaneo-relay"
            ];
          };
        };

        # Migration ponctuelle du runner deploy de logikdev vers github-deploy.
        # L'activation qui change le compte (et retire le NOPASSWD de
        # logikdev) est déclenchée par le job que ce runner exécute encore
        # sous l'ancien compte : `restartIfChanged = false` le laisse tourner
        # pour ne pas tuer l'activation en cours. Le timer (démarré après le
        # switch) et le path unit (dès qu'une liste de timers en attente
        # apparaît) lancent le service, qui attend la fin du job
        # (Runner.Worker disparu), migre les répertoires, réarme les timers et
        # redémarre le service sous github-deploy. En cas d'échec, le timer
        # retente toutes les 5 minutes ; au succès le service arrête le timer.
        systemd.services."github-runner-${cfg.name}-migrate" = {
          description = "Migre le runner ${cfg.name} vers le compte ${deployUser}";
          path = [
            pkgs.coreutils
            pkgs.procps
            config.systemd.package
          ];
          serviceConfig = {
            Type = "oneshot";
            # Le job deploy peut durer 75 min (timeout workflow) ; attendre sa
            # fin sans être tué avant.
            TimeoutStartSec = 5400;
          };
          script = ''
            set -uo pipefail

            runner="github-runner-${cfg.name}.service"
            migrate_timer="github-runner-${cfg.name}-migrate.timer"
            desired="${deployUser}"
            state_dir="${stateDirFor cfg.name}"
            work_dir="${cfg.workDir}"
            log_dir="${logDirFor cfg.name}"
            # Fichier root-owned créé par le job de transition avant le switch
            # (jamais dans un répertoire inscriptible par logikdev).
            pending="/run/ci-deploy-stopped-timers"
            failed=0

            # Si le runner tourne encore sous l'ancien compte, attendre que
            # son Worker ait terminé le job en cours avant de le stopper.
            while :; do
              pid="$(systemctl show -p MainPID --value "$runner" 2>/dev/null || echo 0)"
              [ -n "$pid" ] || pid=0
              [ "$pid" -gt 0 ] 2>/dev/null || break
              current_user="$(stat -c %U "/proc/$pid" 2>/dev/null || true)"
              [ -n "$current_user" ] || break
              [ "$current_user" = "$desired" ] && break
              if pgrep -u "$current_user" -f 'Runner.Worker' >/dev/null 2>&1; then
                sleep 5
                continue
              fi
              break
            done

            # Ne pas migrer les répertoires tant que l'unité chargée ne
            # demande pas encore le nouveau compte (activation pas encore
            # appliquée ou ayant échoué avant le switch).
            configured_user="$(systemctl show -p User --value "$runner" 2>/dev/null || true)"
            if [ "$configured_user" != "$desired" ]; then
              echo "Unité $runner encore configurée pour $configured_user, migration différée."
              exit 0
            fi

            pid="$(systemctl show -p MainPID --value "$runner" 2>/dev/null || echo 0)"
            [ -n "$pid" ] || pid=0
            if [ "$pid" -gt 0 ] 2>/dev/null; then
              current_user="$(stat -c %U "/proc/$pid" 2>/dev/null || true)"
              if [ -n "$current_user" ] && [ "$current_user" != "$desired" ]; then
                echo "Migration du runner $runner : $current_user -> $desired"
                if ! systemctl stop "$runner"; then
                  echo "Échec de l'arrêt de $runner" >&2
                  failed=1
                fi
              fi
            fi

            # Rejouer le chown récursif à chaque tentative, même si la racine
            # appartient déjà au nouveau compte : un chown précédent a pu la
            # modifier avant d'échouer sur un enfant. Seule la réussite de tous
            # les chown autorise l'arrêt du timer de retry plus bas.
            for dir in "$state_dir" "$work_dir" "$log_dir"; do
              if [ -e "$dir" ]; then
                if ! chown -R "$desired:$desired" "$dir"; then
                  echo "Échec du chown récursif de $dir" >&2
                  failed=1
                fi
              fi
            done

            # Réarmer les timers de sauvegarde/drill laissés arrêtés par le
            # job de transition (le script ci-deploy ne peut plus utiliser
            # sudo une fois le NOPASSWD de logikdev retiré). Fichier root-owned
            # dans /run et noms de timers validés.
            if [ -e "$pending" ] || [ -L "$pending" ]; then
              if [ -L "$pending" ] || [ ! -f "$pending" ] \
                || [ "$(stat -c %u "$pending" 2>/dev/null || echo -1)" != "0" ]; then
                echo "Fichier de timers invalide : $pending" >&2
                failed=1
              else
                timers_failed=0
                while IFS= read -r pending_timer; do
                  [ -n "$pending_timer" ] || continue
                  if ! [[ "$pending_timer" =~ ^(restic-backups|pgbackrest)-[A-Za-z0-9_.@-]+\.timer$ ]] \
                    && [ "$pending_timer" != "restic-verify.timer" ] \
                    && [ "$pending_timer" != "postgres-restore-drill.timer" ]; then
                    echo "Timer ignoré (nom inattendu) : $pending_timer" >&2
                    timers_failed=1
                    continue
                  fi
                  if ! systemctl start "$pending_timer"; then
                    echo "Échec du réarmement du timer $pending_timer" >&2
                    timers_failed=1
                  fi
                done < "$pending"
                if [ "$timers_failed" -eq 0 ]; then
                  if ! rm -f "$pending"; then
                    echo "Échec de suppression de $pending" >&2
                    failed=1
                  fi
                else
                  failed=1
                fi
              fi
            fi

            # Toujours demander le démarrage (start est un no-op si le service
            # est déjà actif), puis vérifier le compte du processus réel. Une
            # unité chargée pour github-deploy peut encore exécuter l'ancien
            # processus logikdev ; dans ce cas le timer de retry doit survivre.
            if ! systemctl start "$runner"; then
              echo "Échec du démarrage de $runner" >&2
              failed=1
            fi
            pid="$(systemctl show -p MainPID --value "$runner" 2>/dev/null || echo 0)"
            [ -n "$pid" ] || pid=0
            runner_process_user=""
            if [ "$pid" -gt 0 ] 2>/dev/null; then
              runner_process_user="$(stat -c %U "/proc/$pid" 2>/dev/null || true)"
            fi
            if [ "$runner_process_user" != "$desired" ]; then
              echo "Runner $runner non confirmé sous $desired (PID $pid, utilisateur ''${runner_process_user:-inconnu})." >&2
              failed=1
            fi

            # Arrêter le retry uniquement après la réussite de tous les chown,
            # le réarmement des timers et la confirmation du processus sous le
            # nouveau compte. Le path unit suffit ensuite pour une future liste.
            if [ "$failed" -eq 0 ]; then
              systemctl stop "$migrate_timer" >/dev/null 2>&1 || true
            fi
            exit "$failed"
          '';
        };

        systemd.paths."github-runner-${cfg.name}-migrate" = {
          description = "Déclenche la migration runner quand une liste de timers apparaît";
          wantedBy = [ "paths.target" ];
          pathConfig = {
            PathExists = "/run/ci-deploy-stopped-timers";
            PathChanged = "/run/ci-deploy-stopped-timers";
          };
        };

        systemd.timers."github-runner-${cfg.name}-migrate" = {
          description = "Migration différée du runner ${cfg.name} vers ${deployUser}";
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnActiveSec = "30s";
            # Retente tant que la migration n'a pas abouti (le service
            # arrête le timer au succès).
            OnUnitInactiveSec = "5min";
            AccuracySec = "5s";
          };
        };

        systemd.services."github-runner-${cfg.name}" = {
          # Le job deploy est exécuté par ce service : un switch qui le
          # redémarrerait tuerait le job en cours (même idiome que
          # opencode-remote). Les changements de configuration du runner
          # prennent effet au prochain restart explicite, au reboot, ou via
          # le service de migration ci-dessus lors du changement de compte.
          restartIfChanged = false;
          stopIfChanged = false;

          # Le `path` du module nixpkgs écraserait notre PATH explicite ; on le
          # neutralise pour que l'environnement du service soit exactement
          # extraEnvironment.PATH.
          path = lib.mkForce [ ];

          # StateDirectory crée le workDir avant le démarrage (et donc avant
          # BindPaths/WorkingDirectory), contrairement à un tmpfiles. Le module
          # nixpkgs en déclare déjà un pour l'état du runner ; on ajoute le
          # workDir dans la même liste. Le module transmet explicitement
          # `%S/github-runner/<name>` à ses scripts et prévoit plusieurs
          # entrées (commentaire de `writeScript` dans le module nixpkgs).
          serviceConfig.StateDirectory = lib.mkForce [
            "github-runner/${cfg.name}"
            "github-runner-work/${cfg.name}"
          ];
        };

        systemd.services."github-runner-${cfg.prName}" = {
          restartIfChanged = false;
          stopIfChanged = false;

          # OpenCode V2 stocke ses credentials dans SQLite ; le symlink
          # auth.json n'est plus importé (format export V2 non reconnu). Au
          # démarrage, on déconnecte les credentials présentes puis on
          # réimporte le secret agenix (une rotation remplace donc l'ancien
          # auth), sous l'utilisateur github-pr et avec son HOME/XDG_CONFIG_HOME.
          preStart = ''
            opencode=${lib.getExe pkgs.opencode}
            jq=${lib.getExe pkgs.jq}
            for integration in opencode-go opencode; do
              creds="$("$opencode" --standalone auth list --format json 2>/dev/null \
                | "$jq" -r --arg i "$integration" '.[] | select(.id == $i) | .connections[]? | select(.type == "credential") | .id')"
              while IFS= read -r cred; do
                [ -n "$cred" ] || continue
                "$opencode" --standalone auth logout "$integration" "$cred" >/dev/null 2>&1 || true
              done <<< "$creds"
            done
            "$opencode" --standalone auth import ${config.age.secrets."opencode-auth".path}
          '';

          serviceConfig = {
            StateDirectory = lib.mkForce [
              "github-runner/${cfg.prName}"
              "github-runner-work/${cfg.prName}"
            ];
            # ProtectsSystem=strict rend /var en lecture seule hors
            # StateDirectory : OpenCode/gh/nix ont besoin d'écrire leur base,
            # leur state et leur cache sous le HOME dédié.
            ReadWritePaths = lib.mkForce [ "/var/lib/github-pr" ];
          };
        };

        # Les runners d'audit et du relais gardent le sandbox par défaut du
        # module : on ne désactive rien (pas de lib.mkForce false comme pour le
        # runner de déploiement). ReadWritePaths est posé via serviceOverrides
        # du runner, StateDirectory ici (même contrainte workdir que deploy et
        # github-pr). restartIfChanged/stopIfChanged=false : un switch ne tue
        # pas un job en cours.
        systemd.services."github-runner-${cfg.auditName}" = {
          restartIfChanged = false;
          stopIfChanged = false;
          serviceConfig.StateDirectory = lib.mkForce [
            "github-runner/${cfg.auditName}"
            "github-runner-work/${cfg.auditName}"
          ];
        };

        systemd.services."github-runner-${cfg.relayName}" = {
          restartIfChanged = false;
          stopIfChanged = false;
          serviceConfig.StateDirectory = lib.mkForce [
            "github-runner/${cfg.relayName}"
            "github-runner-work/${cfg.relayName}"
          ];
        };
      };
    };
}
