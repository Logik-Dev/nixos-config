{
  inputs,
  lib,
  ...
}:
let
  flake.modules.nixos.hyper.imports =
    (with inputs.self.modules.nixos; [
      adguard
      audio
      common
      cross-seed
      corpus-cli
      disableNetworkManager
      ddns
      docs
      fail2ban
      freeleech-farmer
      github-runner
      gmail-cleanup
      hetznerStoragebox
      mealie
      immich
      music-assistant
      io-scheduler
      kaneo
      kvm-intel
      lab-actions
      lab-doc
      lab-facts
      logikdev
      blackbox
      alertmanager
      glance
      grafana
      notification
      mqtt
      mqtt-clients
      n8n
      neovim-lite
      gpu
      hardening
      homelab-tools
      home-assistant
      node
      cgroup-pressure
      nvidia
      ollama
      opencode-remote
      paperless
      pgbackrest
      postgres
      postgresql
      prometheus
      qbittorrent
      rankoder
      repo-sync
      restic
      restoreDrill
      router-tailscale
      seedbox
      semis
      slskd
      smartd
      syncthing
      tailscale
      traefik
      unifi
      vaultwarden
      vpn-torrent
    ])
    ++ [
      # host-specific tailscale config
      {
        # Only SSH needs a hole here. Postgres (5432) listens on localhost
        # only, and 3333/11434 (dead ollama) had no listener — all removed.
        networking.firewall.allowedTCPPorts = [
          22
        ];
        notify.services = [ "tailscaled" ];
        services.tailscale = {
          useRoutingFeatures = "both";
          # No `--ssh`: Tailscale SSH would bypass sshd (key-only) and fail2ban.
          # Regular sshd over the tailnet is the only admin path.
          extraSetFlags = [ "--advertise-routes=192.168.10.0/24,192.168.21.0/24" ];
        };
      }
      # host-specific SSH authorized keys
      {
        users.users.logikdev.openssh.authorizedKeys.keyFiles = [
          (inputs.self + "/secrets/yubikey.pub")
          (inputs.self + "/secrets/m4.pub")
          (inputs.self + "/secrets/id_ed25519.pub")
        ];
      }
      # Clés git dédiées à hyper : deploy key (push du dépôt) et clé de
      # signature (commits vérifiés). Lues par `git` en logikdev.
      {
        age.secrets."github-deploy-key" = {
          owner = "logikdev";
          mode = "0400";
        };
        age.secrets."github-signing-key" = {
          owner = "logikdev";
          mode = "0400";
        };
        age.secrets."github-semis-deploy-key" = {
          owner = "logikdev";
          mode = "0400";
        };
        age.secrets."github-corpus-deploy-key" = {
          owner = "logikdev";
          mode = "0400";
        };
        # PAT admin fine-grained : réservé à l'enregistrement des runners
        # self-hosted et au wizard de bootstrap (jamais exposé aux shells ni
        # aux agents). Owner root : seuls les ExecStartPre root des runners
        # (préfixe +) le lisent ; logikdev/github-pr ne peuvent pas l'ouvrir.
        age.secrets."github-homelab-token" = {
          owner = "root";
          mode = "0400";
        };
        # PAT d'exécution sans Administration : GH_TOKEN des shells et
        # d'opencode-remote (gh pr create/commentaires, lecture du dépôt).
        age.secrets."github-agent-token" = {
          owner = "logikdev";
          mode = "0400";
        };
        # PAT dédié au publieur d'audit (Issues: read/write seulement), lu par
        # le runner hyper (logikdev) ; le secret est créé hors dépôt et la
        # déclaration n'apparaît qu'une fois le fichier .age présent.
        age.secrets."github-audit-token" =
          lib.mkIf (builtins.pathExists ../../../secrets/hosts/hyper/github-audit-token.age)
            {
              owner = "logikdev";
              mode = "0400";
            };
        # Le clone d'hyper se met à jour tout seul (lab-doc lit docs/ par
        # chemin). Fetch toutes les 10 min ; rebase seulement si la working
        # copy est vide, pour ne pas concurrencer une session opencode.
        homelab.repoSync.enable = true;
        homelab.repoSync.extraRepos = [
          {
            name = "corpus";
            path = "/home/logikdev/Homelab/corpus";
          }
          {
            name = "semis";
            path = "/home/logikdev/Homelab/semis";
          }
          {
            name = "semis_cli";
            path = "/home/logikdev/Homelab/semis-cli";
          }
        ];
        homelab.semis.enable = true;
      }
      # Serveur OpenCode distant pour l'app iPhone. Le mot de passe vient du
      # secret agenix `opencode-server-password` (LoadCredential) ; Tailscale
      # Serve expose le loopback sur https://hyper.bream-toad.ts.net.
      { opencode.remote.enable = true; }

      # Runners GitHub Actions self-hosted sur hyper : hyper (logikdev) exécute
      # deploy (push main) ; hyper-pr (user github-pr sandboxé) exécute
      # check/review/fix/merge des PR.
      { homelab.githubRunner.enable = true; }
      # host-specific musique : import auto de la file (WP5). Un faux positif
      # se corrige via `beet-classique remove -d` (M16).
      { musique.autoImport = true; }
      # gmail-cleanup : timers suspendus le 2026-11-02, le temps de le remplacer
      # par n8n. Les unités et le CLI restent définis (runs manuels et lecture
      # seule m4), mais aucun scan/purge automatique. Réactiver l'option suffit
      # à reprendre — le runbook reste docs/gmail-cleanup-plan.md.
      { gmail-cleanup.timers.enable = false; }
      # AirVPN WireGuard for torrenting
      (
        { config, ... }:
        {
          vpn.airvpn = {
            enable = true;
            address = "10.150.11.114/32";
            publicKey = "PyLCXAQT8KkM4T+dUsOQfn+Ub3pGxfGlxkIApuig+hk=";
            endpoint = "nl3.vpn.airdns.org:1637";
            # Must match the AirVPN forwarded public port (Client Area ->
            # Forwarded ports, with "Local" left equal to the public port).
            # qBittorrent announces this port, so public != local = unreachable.
            forwardedPort = 47594;
            # Second forwarded port, slskd's Soulseek listener (§0.2 du plan
            # musique) — same public = local rule.
            forwardedPortSlskd = 54500;
            privateKeyFile = config.age.secrets."airvpn-private.key".path;
            presharedKeyFile = config.age.secrets."airvpn-psk.key".path;
          };
        }
      )
    ];

  disableNetworkManager = {
    networking.networkmanager.enable = lib.mkForce false;
  };

in
{
  inherit flake;
}
