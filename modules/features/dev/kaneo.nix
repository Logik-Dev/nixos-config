_: {
  flake.modules.nixos.kaneo =
    {
      config,
      pkgs,
      ...
    }:
    let
      # Release pinned: the image runs DB migrations on startup, so upgrades
      # must be deliberate (see ~/Homelab/corpus/docs/projects/nixos-config/kaneo.md).
      image = "ghcr.io/usekaneo/kaneo:2.53.0";
      url = "https://kaneo.${config.networking.hostName}.${config.constants.domain}";

      # Identifiants publics des apps GitHub (non secrets) — voir ~/Homelab/corpus/docs/projects/nixos-config/kaneo.md.
      githubAppId = "6256104";
      githubAppName = "kaneo-homelab-logikdev";
      githubOauthClientId = "Ov23liduR4HooZC8v9hZ";

      kaneoRelay = pkgs.writeShellApplication {
        name = "kaneo-relay";
        runtimeInputs = [
          pkgs.curl
          pkgs.jq
          pkgs.python3
          pkgs.util-linux
          pkgs.coreutils
        ];
        text = builtins.readFile ./kaneo-relay.sh;
      };

      # Le PAT d'exécution (sans Administration) est lu par systemd via
      # LoadCredential puis exposé sous GITHUB_TOKEN au script de polling.
      kaneoRelayPoll = pkgs.writeShellScript "kaneo-relay-poll" ''
        set -eu
        export GITHUB_TOKEN="$(<"$CREDENTIALS_DIRECTORY/github-agent-token")"
        exec ${kaneoRelay}/bin/kaneo-relay poll
      '';
    in
    {
      # The container runs as uid 1001, gid 0: secrets are readable by group
      # root (0440). The DB password is owned by postgres so the
      # kaneo-db-password unit can read it without runuser.
      age.secrets = {
        "kaneo-db-password" = {
          owner = "postgres";
          group = "root";
          mode = "0440";
        };
        "kaneo-auth-secret" = {
          owner = "root";
          group = "root";
          mode = "0440";
        };
        # Clé API d'agent (créée dans l'UI Kaneo, lue par les shells et par
        # opencode-remote via LoadCredential).
        "kaneo-api-key" = {
          owner = "logikdev";
          mode = "0400";
        };
        # GitHub App (sync) + OAuth App (liaison du compte) : le conteneur
        # (gid 0) lit le groupe root ; le secret webhook appartient à
        # github-relay pour que le relais Actions (runner hyper-relay) le lise
        # aussi — le conteneur le lit toujours via le groupe root.
        "kaneo-github-private-key" = {
          owner = "root";
          group = "root";
          mode = "0440";
        };
        "kaneo-github-webhook-secret" = {
          owner = "github-relay";
          group = "root";
          mode = "0440";
        };
        "kaneo-github-oauth-client-secret" = {
          owner = "root";
          group = "root";
          mode = "0440";
        };
      };

      # Le relais GitHub Actions (workflow kaneo-relay.yml, événements
      # issues/issue_comment) poste les événements signés sur le webhook
      # local de Kaneo.
      environment.systemPackages = [ kaneoRelay ];

      # Curseur des événements GitHub déjà relayés par `kaneo-relay poll`
      # (timer systemd `kaneo-relay-poll` sous `github-relay`). `d` crée le
      # répertoire s'il manque, `Z` migre récursivement owner/group/mode vers
      # github-relay:root 0750 pour reprendre les fichiers créés sous logikdev
      # (umask 077) sans toucher à leur contenu.
      systemd.tmpfiles.rules = [
        "d /var/lib/kaneo-relay 0750 github-relay root -"
        "Z /var/lib/kaneo-relay 0750 github-relay root -"
      ];

      # Rattrapage PR/push via l'API GitHub. Le `schedule` de GitHub Actions
      # est best-effort (retards de 20–40 min, premier run jamais déclenché
      # après merge) : le polling tourne donc sur un timer systemd local.
      # Le workflow GitHub ne garde que issues/issue_comment (mode direct).
      systemd.services.kaneo-relay-poll = {
        description = "Relais GitHub -> Kaneo : rattrapage PR/push via l'API GitHub";
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        environment = {
          GITHUB_REPOSITORY = "Logik-Dev/nixos-config";
          KANEO_GITHUB_INSTALLATION_ID = "193819527";
        };
        serviceConfig = {
          Type = "oneshot";
          User = "github-relay";
          Group = "github-relay";
          # Le PAT d'exécution `github-agent-token` (sans Administration)
          # reste hors du store ; systemd le lit en root et l'expose via
          # $CREDENTIALS_DIRECTORY au wrapper qui pose GITHUB_TOKEN.
          LoadCredential = "github-agent-token:${config.age.secrets."github-agent-token".path}";
          ExecStart = kaneoRelayPoll;
          # Un lot peut enchaîner plusieurs GET/POST (30 s max chacun) ;
          # le défaut de 90 s couperait un rattrapage après une coupure.
          TimeoutStartSec = "10min";
          # Sandbox : aucun privilège ni capacité, réseau restreint aux familles
          # nécessaires (inet/inet6/unix/netlink), écriture limitée à
          # /var/lib/kaneo-relay — le reste du système en lecture seule.
          NoNewPrivileges = true;
          PrivateUsers = true;
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = true;
          ProtectProc = "invisible";
          ProtectKernelTunables = true;
          ProtectKernelModules = true;
          ProtectControlGroups = true;
          # Chaîne vide (pas liste vide) : rend `CapabilityBoundingSet=` /
          # `AmbientCapabilities=` vides. Une liste vide `[ ]` serait ignorée
          # par le rendu NixOS et laisserait le défaut systemd (bounding set
          # complet) — cf. l'idiome nixpkgs (`CapabilityBoundingSet = ""`).
          CapabilityBoundingSet = "";
          AmbientCapabilities = "";
          RestrictAddressFamilies = [
            "AF_INET"
            "AF_INET6"
            "AF_UNIX"
            "AF_NETLINK"
          ];
          ReadWritePaths = [ "/var/lib/kaneo-relay" ];
        };
      };

      systemd.timers.kaneo-relay-poll = {
        description = "Timer de rattrapage GitHub -> Kaneo (PR/push)";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnBootSec = "1min";
          OnUnitActiveSec = "5min";
          RandomizedDelaySec = "30s";
          Persistent = false;
        };
      };

      # Kaneo stores everything in Postgres. The host cluster already gives
      # PITR (pgBackRest) and the offsite pg_dumpall, so no restic source is
      # needed (there is no host-side state besides the DB).
      services.postgresql = {
        ensureDatabases = [ "kaneo" ];
        ensureUsers = [
          {
            name = "kaneo";
            ensureDBOwnership = true;
          }
        ];
      };

      # ensureUsers creates the role without a password, and the password
      # must stay out of the Nix store. Set it from agenix on every boot.
      systemd.services.kaneo-db-password = {
        description = "Set the Kaneo PostgreSQL role password from agenix";
        # postgresql-setup creates the role/database after postgresql.service
        # is up; wait for it or ALTER ROLE fails on first boot ("role kaneo
        # does not exist").
        after = [ "postgresql-setup.service" ];
        requires = [ "postgresql-setup.service" ];
        wantedBy = [ "multi-user.target" ];
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
          User = "postgres";
          Group = "postgres";
        };
        script = ''
          set -euo pipefail
          pw="$(<"${config.age.secrets."kaneo-db-password".path}")"
          # Hex only (openssl rand -hex 32): safe to splice into SQL, and a
          # malformed secret fails loudly instead of setting a bogus password.
          [[ "$pw" =~ ^[0-9a-f]{64}$ ]]
          ${config.services.postgresql.finalPackage}/bin/psql -d postgres -v ON_ERROR_STOP=1 <<SQL
          ALTER ROLE kaneo WITH LOGIN PASSWORD '$pw';
          SQL
        '';
      };

      virtualisation.oci-containers.containers.kaneo = {
        inherit image;
        autoStart = true;
        # Host network: the bundled image serves the web UI on :5173 with the
        # API on loopback :1337, and talks to the host PostgreSQL on
        # 127.0.0.1:5432. Neither port is opened in the firewall; Traefik
        # reaches :5173 from localhost.
        extraOptions = [ "--network=host" ];
        volumes = [
          "${config.age.secrets."kaneo-db-password".path}:/run/secrets/kaneo-db-password:ro"
          "${config.age.secrets."kaneo-auth-secret".path}:/run/secrets/kaneo-auth-secret:ro"
          "${config.age.secrets."kaneo-github-private-key".path}:/run/secrets/kaneo-github-private-key:ro"
          "${
            config.age.secrets."kaneo-github-webhook-secret".path
          }:/run/secrets/kaneo-github-webhook-secret:ro"
          "${
            config.age.secrets."kaneo-github-oauth-client-secret".path
          }:/run/secrets/kaneo-github-oauth-client-secret:ro"
        ];
        environment = {
          KANEO_CLIENT_URL = url;
          POSTGRES_DB = "kaneo";
          POSTGRES_USER = "kaneo";
          POSTGRES_HOST = "127.0.0.1";
          POSTGRES_PORT = "5432";
          POSTGRES_PASSWORD_FILE = "/run/secrets/kaneo-db-password";
          AUTH_SECRET_FILE = "/run/secrets/kaneo-auth-secret";
          # GitHub App (webhook « Active » désactivé côté GitHub : le relais
          # du workflow de main signe et poste les événements localement) +
          # OAuth App pour la liaison du compte GitHub exigée pour connecter
          # un dépôt.
          GITHUB_APP_ID = githubAppId;
          GITHUB_APP_NAME = githubAppName;
          GITHUB_PRIVATE_KEY_FILE = "/run/secrets/kaneo-github-private-key";
          GITHUB_WEBHOOK_SECRET_FILE = "/run/secrets/kaneo-github-webhook-secret";
          GITHUB_OAUTH_CLIENT_ID = githubOauthClientId;
          GITHUB_OAUTH_CLIENT_SECRET_FILE = "/run/secrets/kaneo-github-oauth-client-secret";
          # Single-admin instance. The first non-guest user can still complete
          # initial setup; later sign-ups and guests are closed.
          DISABLE_REGISTRATION = "true";
          DISABLE_GUEST_ACCESS = "true";
        };
      };

      systemd.services.podman-kaneo = {
        after = [
          "postgresql.service"
          "kaneo-db-password.service"
        ];
        # Fail closed: do not start the container if the role password could
        # not be applied.
        requires = [ "kaneo-db-password.service" ];
        # A broken secret/config should stop retrying and notify instead of
        # crash-looping forever.
        unitConfig = {
          StartLimitIntervalSec = 300;
          StartLimitBurst = 5;
        };
      };

      traefik.services.kaneo = {
        port = 5173;
        # Kaneo has its own auth: native clients and MCP OAuth cannot follow
        # an Authelia forward-auth. Access is LAN/tailnet only (no WAN port
        # forward), so the route is not publicly exposed (~/Homelab/corpus/docs/projects/nixos-config/security.md).
        enableAuthelia = false;
        category = "Automatisation";
        title = "Kaneo";
      };

      notify.services = [
        "podman-kaneo"
        "kaneo-db-password"
        "kaneo-relay-poll"
      ];
    };
}
