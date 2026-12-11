# Le routeur EdgeOS est hors Nix et n'expose pas de sonde joignable depuis le
# tailnet (les ACL bloquent hyper -> router). On lit donc l'état du pair dans
# `tailscale status --json` côté hyper et on le publie dans le textfile
# collector. `RouterTailscaleOffline` regarde la jauge ; un moniteur arrêté est
# rattrapé par `RouterTailscaleMonitorMissing` (timestamp figé) et par
# `SystemdUnitFailed` via notify.services.
_: {
  flake.modules.nixos.router-tailscale =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      script = pkgs.writers.writeNuBin "router-tailscale-monitor" {
        makeWrapperArgs = [
          "--prefix"
          "PATH"
          ":"
          (lib.makeBinPath [
            config.services.tailscale.package
            pkgs.coreutils
          ])
        ];
      } (builtins.readFile ./lib/router-tailscale.nu);
    in
    {
      systemd.services.router-tailscale-monitor = {
        description = "Export the EdgeOS router Tailscale peer state for Prometheus";
        after = [ "tailscaled.service" ];
        serviceConfig = {
          Type = "oneshot";
          ExecStart = "${script}/bin/router-tailscale-monitor";

          ProtectSystem = "strict";
          ReadWritePaths = [ "/var/lib/node-exporter-textfile" ];
          ProtectHome = true;
          PrivateTmp = true;
          NoNewPrivileges = true;
          # `tailscale status` parle au démon via la socket Unix ; on garde
          # AF_INET/AF_INET6 par prudence si le CLI sonde une adresse locale.
          RestrictAddressFamilies = [
            "AF_UNIX"
            "AF_INET"
            "AF_INET6"
          ];
          RestrictNamespaces = true;
          RestrictRealtime = true;
          MemoryDenyWriteExecute = true;
          LockPersonality = true;
          SystemCallArchitectures = "native";
        };
      };

      systemd.timers.router-tailscale-monitor = {
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = "*:0/5";
          RandomizedDelaySec = "20s";
          Persistent = true;
        };
      };

      notify.services = [ "router-tailscale-monitor" ];
    };
}
