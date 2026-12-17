_: {
  flake.modules.nixos.github-runner =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.homelab.githubRunner;

      # PATH explicite exigé par les jobs deploy : le wrapper setuid de sudo
      # (nécessaire à `homelab-deploy`/`nh`, le sudo de /run/current-system/sw/bin
      # n'est pas setuid), le profil home de logikdev (nh, opencode, gh, git)
      # et les outils système (bash, coreutils, tar, gzip, nix, homelab-tools).
      servicePath = "/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin";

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
        # Python 3 (stdlib) pour le publieur d'audit, exécuté par le runner
        # hyper sous logikdev (PATH = /run/current-system/sw/bin).
        environment.systemPackages = [ pkgs.python3 ];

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

        # Runner de déploiement : `deploy.yml` seulement, sous logikdev avec
        # sudo/home/agenix (code de main déjà mergé et relu).
        services.github-runners.${cfg.name} = {
          enable = true;
          inherit (cfg) url name workDir;
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = "logikdev";
          group = "users";
          noDefaultLabels = true;
          extraLabels = cfg.labels;
          replace = true;

          # HOME doit rester le home de logikdev : le job deploy appelle `nh`/
          # `homelab-deploy` et le profil de logikdev fournit `gh`, `nix`, etc.
          extraEnvironment = {
            HOME = "/home/logikdev";
            USER = "logikdev";
            LOGNAME = "logikdev";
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
