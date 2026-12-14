{ inputs, ... }:
{
  flake.modules.nixos.semis =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.homelab.semis;
      homelabTools = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools;
      semis = inputs.semis.packages.${pkgs.stdenv.hostPlatform.system}.semis;

      digestScript = pkgs.writeShellScript "semis-digest" ''
        # NixOS préfixe le script par `set -e` : un digest vide ou un échec
        # réseau ne doit pas faire échouer l'unité.
        set +e
        out=$(semis digest 2>/dev/null)
        [ -n "$out" ] || exit 0
        printf '%s' "$out" | "${homelabTools}/bin/homelab-tools" ntfy publish \
          --topic "${cfg.topic}" --title "🌱 Semis — revue" --tags seedling --priority low
      '';
    in
    {
      options.homelab.semis = {
        enable = lib.mkEnableOption "le digest hebdomadaire du hub semis";

        home = lib.mkOption {
          type = lib.types.str;
          default = "/home/logikdev/Homelab/semis";
          description = "Chemin du clone du hub semis sur l'hôte.";
        };

        topic = lib.mkOption {
          type = lib.types.str;
          default = "semis";
          description = "Topic ntfy du digest.";
        };
      };

      config = lib.mkIf cfg.enable {
        systemd.services.semis-digest = {
          description = "Digest hebdomadaire du hub semis";
          after = [
            "network-online.target"
            "ntfy-sh.service"
          ];
          wants = [ "network-online.target" ];
          # Le clone peut manquer au premier déploiement : sauter l'unité
          # plutôt que faire échouer l'activation.
          unitConfig.ConditionPathExists = cfg.home;
          path = [
            semis
            pkgs.git
            pkgs.coreutils
          ];
          environment = {
            HOME = "/home/logikdev";
            SEMIS_HOME = cfg.home;
          };
          serviceConfig = {
            Type = "oneshot";
            User = "logikdev";
            Group = "users";
            WorkingDirectory = cfg.home;
            ExecStart = digestScript;
            Nice = 10;
            IOSchedulingClass = "idle";
          };
        };

        systemd.timers.semis-digest = {
          description = "Timer du digest semis (lundi 08:00)";
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnCalendar = "Mon 08:00";
            Persistent = true;
            RandomizedDelaySec = "300s";
          };
        };
      };
    };
}
