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

        age.secrets."opencode-auth" = {
          owner = "github-pr";
          mode = "0400";
        };

        environment.etc."github-pr/opencode/opencode.json".text = builtins.toJSON (
          import ./_opencode-settings.nix
        );

        systemd.tmpfiles.rules = [
          # Migration du runner deploy de logikdev vers github-deploy : chown
          # récursif des StateDirectory/LogsDirectory existants avant le
          # redémarrage manuel du service (restartIfChanged = false).
          "d /var/lib/github-deploy 0700 github-deploy github-deploy -"
          "Z /var/lib/github-runner/hyper 0700 github-deploy github-deploy -"
          "Z /var/lib/github-runner-work/hyper 0700 github-deploy github-deploy -"
          "Z /var/log/github-runner/hyper 0700 github-deploy github-deploy -"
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

          # Le runner de deploy exécute `homelab-deploy` sur main : il doit lire
          # le home de logikdev, lancer sudo (setuid), nix et système. On retire
          # donc le durcissement systemd par défaut du module (qui est un
          # DynamicUser en bac à sable) sans ajouter de sandbox : le périmètre
          # est le compte logikdev, comme pour opencode-remote.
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

        systemd.services."github-runner-${cfg.name}" = {
          # Le job deploy est exécuté par ce service : un switch qui le
          # redémarrerait tuerait le job en cours (même idiome que
          # opencode-remote). Les changements de configuration du runner
          # prennent effet au prochain restart explicite ou au reboot.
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
      };
    };
}
