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
      # l'agent doit pouvoir lancer sudo, homelab-deploy et nixos-rebuild, qui
      # écrivent hors du home. Le périmètre de sécurité est donc le compte
      # logikdev + les approbations de l'app, pas le bac à sable systemd.
      servicePath = "/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin:/run/wrappers/bin";

      startScript = pkgs.writeShellScript "opencode-remote-start" ''
        set -eu
        export OPENCODE_SERVER_PASSWORD="$(<"$CREDENTIALS_DIRECTORY/server-password")"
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
            ];

            LoadCredential = "server-password:${cfg.passwordFile}";
            ExecStart = startScript;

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
