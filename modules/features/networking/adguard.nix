_: {
  flake.modules.nixos.adguard =
    { config, ... }:
    {

      traefik.services.dns = {
        port = 3000;
        enableAuthelia = true;
        category = "Réseau & Stockage";
        icon = "di:adguard-home";
        title = "AdGuard Home";
        doc = {
          path = "networking.md";
          anchor = "dns";
        };
        health = {
          unit = "adguardhome.service";
        };
      };

      # resolved conflicts with adguard port
      services.resolved.enable = false;

      # Configure nameservers to use AdGuard Home, with 1.1.1.1 as a last-resort
      # fallback: if AdGuard itself is down the host still resolves (plaintext
      # and unfiltered — better than a DNS outage; LAN clients are unaffected).
      # Quad9 plain DNS (9.9.9.9:53) is blocked on this network — verified from
      # hyper and m4 — so it is useless as a fallback.
      # Known limitation: browsers using DoH/Private Relay bypass both anyway.
      networking.nameservers = [
        "127.0.0.1"
        "1.1.1.1"
      ];

      networking.firewall.allowedUDPPorts = [ 53 ];

      networking.firewall.allowedTCPPorts = [ 53 ];

      notify.services = [ "adguardhome" ];

      services.adguardhome = {
        enable = true;
        mutableSettings = true;
        settings = {
          dns = {
            # DNS-over-HTTPS via Cloudflare. Sur ce réseau, le port 53 en
            # clair vers Quad9 est bloqué et le DoT Quad9:853 échoue à la
            # poignée de main (EOF) ; Cloudflare DoH sur 443 est joignable
            # (vérifié depuis hyper et m4). Le bootstrap 1.1.1.1/8.8.8.8
            # résout le hostname de l'endpoint.
            upstream_dns = [
              "https://cloudflare-dns.com/dns-query"
            ];
            bootstrap_dns = [
              "1.1.1.1"
              "8.8.8.8"
            ];
            enable_dnssec = true;
          };

          # The query log defaulted to 90 days, which had grown to 5.4 GB
          # (querylog.json 2.4 G + .json.1 3.0 G) on the system disk — and it
          # was shipped nightly to both restic repos, i.e. 90 days of the
          # household's DNS queries replicated offsite. 7 days is enough to
          # answer "why did X not resolve"; raise to "30d" if more history is
          # wanted (roughly 60 MB/day). Statistics are separate (stats.db) and
          # unaffected. mutableSettings = true still lets nix win: declared
          # values are merged on every start, taking precedence over the UI.
          querylog.interval = "7d";

          filtering.rewrites_enabled = true;
          filtering.rewrites = [
            {
              enabled = true;
              domain = "*.hyper.${config.constants.domain}";
              answer = config.constants.hosts.hyper.lanIp;
            }
          ];
        };
      };

      backups.sources.adguard = {
        # DynamicUser + StateDirectory: /var/lib/AdGuardHome is a symlink to
        # /var/lib/private/AdGuardHome, so backing up the former only saves the
        # link (and the admin password hash lives in that state).
        paths = [ "/var/lib/private/AdGuardHome" ];
        # The query log has no restore value — it is append-only telemetry, it
        # is the single biggest source of nightly backup IO (4.7 GB read, 2.6 GB
        # peak RSS for this one job), and it is privacy-sensitive: excluding it
        # keeps the household's DNS history off the Hetzner Storage Box.
        exclude = [ "/var/lib/private/AdGuardHome/data/querylog.json*" ];
        # AdGuard Home is the host's DNS resolver (nameservers = 127.0.0.1,
        # resolved disabled). The default manageService stops it during the
        # backup, which kills DNS resolution and breaks any backup target that
        # needs a lookup (the Hetzner sftp host). Back it up live instead.
        manageService = false;
      };
    };
}
