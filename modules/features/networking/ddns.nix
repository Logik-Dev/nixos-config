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

      notify.services = [ "cloudflare-dyndns" ];
    };
}
