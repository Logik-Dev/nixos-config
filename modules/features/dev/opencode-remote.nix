_: {
  flake.modules.nixos.opencode-remote =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.opencode.remote;

      # Le service tourne sous logikdev, sans sandbox de type ProtectSystem :
      # il écrit hors du home (repo, caches). sudo n'est plus accordé sans
      # facteur interactif, sauf l'action exacte restart opencode-remote.service
      # (NOPASSWD ciblé) ; les déploiements passent par la CI. Le périmètre de
      # sécurité reste le compte logikdev + les approbations de l'app.
      # `/run/wrappers/bin` en tête : le service héberge l'agent, qui lance
      # `sudo` (homelab-deploy, systemctl). Le `sudo` de
      # `/run/current-system/sw/bin` est un lien vers le binaire non-setuid de
      # sudo 1.9 et échoue (« doit être la propriété du uid 0 ») ; seul le
      # wrapper setuid de /run/wrappers fonctionne, et l'ordre du PATH décide
      # lequel est résolu.
      servicePath = "/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin";

      startScript = pkgs.writeShellScript "opencode-remote-start" ''
        set -eu
        export OPENCODE_SERVER_PASSWORD="$(<"$CREDENTIALS_DIRECTORY/server-password")"
        export GH_TOKEN="$(<"$CREDENTIALS_DIRECTORY/github-token")"
        export KANEO_API_KEY="$(<"$CREDENTIALS_DIRECTORY/kaneo-api-key")"
        exec ${lib.getExe pkgs.opencode} serve --hostname 127.0.0.1 --port ${toString cfg.port}
      '';
    in
    {
      options.opencode.remote = {
        enable = lib.mkEnableOption "le serveur OpenCode distant (app iPhone via Tailscale Serve)";

        port = lib.mkOption {
          description = "Port loopback du serveur OpenCode.";
          type = lib.types.port;
          default = 4096;
        };

        workspace = lib.mkOption {
          description = "Répertoire de travail par défaut des sessions.";
          type = lib.types.str;
          default = "/home/logikdev/Homelab/Nixos";
        };

        passwordFile = lib.mkOption {
          description = ''
            Fichier contenant le mot de passe HTTP Basic du serveur. Le service le
            lit via `LoadCredential`, jamais depuis le store Nix.
          '';
          type = lib.types.str;
          default = "/run/agenix/opencode-server-password";
        };

        githubTokenFile = lib.mkOption {
          description = ''
            Fichier contenant le PAT fine-grained d'exécution `github-agent-token`
            (création de PR et commentaires, sans Administration). Lu via
            `LoadCredential` et exposé à l'agent sous `GH_TOKEN`, jamais depuis le
            store Nix.
          '';
          type = lib.types.str;
          default = "/run/agenix/github-agent-token";
        };

        kaneoApiKeyFile = lib.mkOption {
          description = ''
            Fichier contenant la clé API Kaneo de l'agent (`kaneo-api-key`). Lu
            via `LoadCredential` et exposé sous `KANEO_API_KEY` pour le serveur
            MCP Kaneo, jamais depuis le store Nix.
          '';
          type = lib.types.str;
          default = "/run/agenix/kaneo-api-key";
        };
      };

      config = lib.mkIf cfg.enable {
        # Tailscale Serve écoute sur l'IP du tailnet, pas sur le LAN. Le port 443
        # est déjà ouvert par Traefik sur hyper, mais on le déclare ici pour que
        # le module reste correct si Traefik disparaît.
        networking.firewall.allowedTCPPorts = [ 443 ];

        systemd.services.opencode-remote = {
          description = "OpenCode distant (app iPhone)";
          after = [ "network-online.target" ];
          wants = [ "network-online.target" ];
          wantedBy = [ "multi-user.target" ];

          # Le serveur héberge les sessions de l'agent — et l'agent est un
          # enfant du service, donc de son cgroup. Un switch qui le
          # redémarrerait tuerait la session en cours, y compris la commande
          # de déploiement en train de tourner. Même idiome que
          # systemd-logind : ni stop ni restart sur changement de
          # configuration. Le nouveau binaire et la nouvelle unit prennent
          # effet au prochain redémarrage explicite
          # (`sudo systemctl restart opencode-remote.service`, suffixe requis
          # par la règle sudo NOPASSWD exacte) ou au reboot.
          restartIfChanged = false;
          stopIfChanged = false;

          unitConfig = {
            AssertPathExists = cfg.workspace;
            # StartLimit* vit dans [Unit], pas [Service] : y mettre dans
            # serviceConfig produit « Unknown key » et laisse le défaut 10 s.
            StartLimitIntervalSec = 300;
            StartLimitBurst = 10;
          };

          serviceConfig = {
            Type = "simple";
            User = "logikdev";
            Group = "users";
            WorkingDirectory = cfg.workspace;

            Environment = [
              "HOME=/home/logikdev"
              "USER=logikdev"
              "LOGNAME=logikdev"
              "PATH=${servicePath}"
              "OPENCODE_DISABLE_AUTOUPDATE=true"
              # `homelab-deploy`/`nh` lisent NH_OS_FLAKE ; le service n'hérite
              # pas des variables de session home-manager, donc `nh os switch`
              # échouait en « no flake found ». Le workspace EST le flake.
              "NH_OS_FLAKE=${cfg.workspace}"
            ];

            LoadCredential = [
              "server-password:${cfg.passwordFile}"
              "github-token:${cfg.githubTokenFile}"
              "kaneo-api-key:${cfg.kaneoApiKeyFile}"
            ];
            ExecStart = startScript;

            # Préflight : l'artefact opencode est lié dynamiquement. S'il n'a
            # pas été patchelfé, `--version` échoue *avant* que le serveur
            # n'atteigne l'état actif, donc le rate-limiter compte l'échec.
            # Sans ça, un crash-loop en Type=simple repasse actif à chaque
            # tentative, remet StartLimit à zéro et n'est jamais coupé (vécu
            # le 12/12 : 56 redémarrages en 5 min malgré StartLimitBurst=10).
            ExecStartPre = "${lib.getExe pkgs.opencode} --version";

            # Pas de ProtectSystem/NoNewPrivileges : sudo et nixos-rebuild sont
            # des enfants de ce service et doivent pouvoir écrire /etc et /nix.
            PrivateTmp = true;
            UMask = "0022";

            Restart = "on-failure";
            RestartSec = 5;
            TimeoutStopSec = 30;
            # Un `systemctl restart` (déploiement) envoie SIGTERM ; opencode sort
            # alors en 143. Sans ça, le stop manuel passe pour un échec et
            # déclenche OnFailure/ntfy à chaque switch.
            SuccessExitStatus = [ 143 ];
          };
        };

        systemd.services.tailscale-serve-opencode = {
          description = "Expose OpenCode sur le tailnet via Tailscale Serve";
          after = [
            "tailscaled.service"
            "opencode-remote.service"
          ];
          wants = [
            "tailscaled.service"
            "opencode-remote.service"
          ];
          wantedBy = [ "multi-user.target" ];

          path = [ pkgs.tailscale ];

          unitConfig = {
            StartLimitIntervalSec = 300;
            StartLimitBurst = 5;
          };

          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            Restart = "on-failure";
            RestartSec = 10;
          };

          script = ''
            ${lib.getExe pkgs.tailscale} serve --bg --https=443 http://127.0.0.1:${toString cfg.port}
          '';
        };

        # Le module de notification crée l'unité OnFailure et pose l'alerte ntfy.
        notify.services = [
          "opencode-remote"
          "tailscale-serve-opencode"
        ];
      };
    };
}
