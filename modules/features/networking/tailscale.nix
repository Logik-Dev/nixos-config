{

  flake.modules.darwin.tailscale = {
    # Must be set to configure DNS
    networking.knownNetworkServices = [
      "Thunderbolt Bridge"
      "Wi-Fi"
    ];
    services.tailscale = {
      enable = true;
      overrideLocalDns = true;
    };
  };

  flake.modules.nixos.tailscale =
    { config, ... }:
    {
      services.tailscale = {
        enable = true;
        authKeyFile = config.age.secrets.tailscale.path;
      };

      # `authKeyFile` fait générer cette unité par nixpkgs : elle attend que
      # tailscaled passe en `Running` (Type=notify). Au boot, la connexion
      # peut dépasser le TimeoutStartSec par défaut (90 s) → unité en échec
      # à chaque reboot (« start operation timed out », State = NoState).
      # On l'ordonne après la connectivité, on lui laisse 5 min et on le
      # relance au lieu de le laisser en échec.
      systemd.services.tailscaled-autoconnect = {
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        unitConfig = {
          StartLimitIntervalSec = 600;
          StartLimitBurst = 5;
        };
        serviceConfig = {
          TimeoutStartSec = 300;
          Restart = "on-failure";
          RestartSec = 15;
        };
      };
    };

}
