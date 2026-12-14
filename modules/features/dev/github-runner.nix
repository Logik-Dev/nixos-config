_: {
  flake.modules.nixos.github-runner =
    { config, lib, ... }:
    let
      cfg = config.homelab.githubRunner;

      # PATH explicite exigé par les jobs : le wrapper setuid de sudo
      # (nécessaire à `homelab-deploy`/`nh`, le sudo de /run/current-system/sw/bin
      # n'est pas setuid), le profil home de logikdev (nh, opencode, gh, git)
      # et les outils système (bash, coreutils, tar, gzip, nix, homelab-tools).
      servicePath = "/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin";
    in
    {
      options.homelab.githubRunner = {
        enable = lib.mkEnableOption "le runner GitHub Actions self-hosted sur hyper";

        name = lib.mkOption {
          description = "Nom du runner (et clé de services.github-runners).";
          type = lib.types.str;
          default = "hyper";
        };

        url = lib.mkOption {
          description = "URL du dépôt GitHub auquel enregistrer le runner.";
          type = lib.types.str;
          default = "https://github.com/Logik-Dev/nixos-config";
        };

        workDir = lib.mkOption {
          description = ''
            Répertoire de travail dédié du runner (checkout des jobs). Placé
            dans un StateDirectory systemd pour exister avant le BindPaths /
            WorkingDirectory du service (un tmpfiles n'est pas ordonné avant
            le démarrage du service lors d'un switch).
          '';
          type = lib.types.str;
          default = "/var/lib/github-runner-work/hyper";
        };

        labels = lib.mkOption {
          description = "Labels exacts du runner (noDefaultLabels = true).";
          type = lib.types.listOf lib.types.str;
          default = [
            "self-hosted"
            "linux"
            "x64"
            "hyper"
          ];
        };
      };

      config = lib.mkIf cfg.enable {
        services.github-runners.${cfg.name} = {
          enable = true;
          inherit (cfg) url name workDir;
          tokenFile = config.age.secrets."github-homelab-token".path;
          user = "logikdev";
          group = "users";
          noDefaultLabels = true;
          extraLabels = cfg.labels;
          replace = true;

          # HOME doit rester le home de logikdev : le job review réutilise son
          # authentification OpenCode (~/.local/share/opencode/auth.json) et
          # `gh`/`opencode` vivent dans son profil. Le module nixpkgs pose
          # HOME = workDir par défaut.
          extraEnvironment = {
            HOME = "/home/logikdev";
            USER = "logikdev";
            LOGNAME = "logikdev";
            PATH = servicePath;
          };

          # Le runner exécute les jobs check/review/deploy : il doit lire le home
          # de logikdev, lancer sudo (setuid), nix et système. On retire donc le
          # durcissement systemd par défaut du module (qui est un DynamicUser en
          # bac à sable) sans ajouter de sandbox : le périmètre est le compte
          # logikdev, comme pour opencode-remote.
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
          # workDir dans la même liste.
          serviceConfig.StateDirectory = lib.mkForce [
            "github-runner/${cfg.name}"
            "github-runner-work/${cfg.name}"
          ];
        };
      };
    };
}
