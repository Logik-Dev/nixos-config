_: {
  flake.modules.nixos.ddns =
    {
      config,
      ...
    }:
    {
      services.cloudflare-dyndns = {
        enable = true;
        apiTokenFile = config.age.secrets."cloudflare-token".path;
        domains = [ config.constants.domain ];
      };

      # `After=network.target` ne garantit pas que le WAN/DNS répondent déjà :
      # au boot du 2026-11-02 le client échouait à +2 s (« all IP services
      # unreachable ») puis restait en failed. On attend network-online et on
      # réessaie, au lieu de dépendre d'un restart manuel.
      systemd.services.cloudflare-dyndns = {
        wants = [ "network-online.target" ];
        after = [ "network-online.target" ];
        serviceConfig = {
          Restart = "on-failure";
          RestartSec = "30s";
        };
      };

      notify.services = [ "cloudflare-dyndns" ];
    };
}
