_: {
  flake.modules.nixos.kaneo =
    {
      config,
      ...
    }:
    let
      # Release pinned: the image runs DB migrations on startup, so upgrades
      # must be deliberate (see docs/kaneo.md).
      image = "ghcr.io/usekaneo/kaneo:2.53.0";
      url = "https://kaneo.${config.networking.hostName}.${config.constants.domain}";
    in
    {
      # The container runs as uid 1001, gid 0: both secrets are readable by
      # group root (0440). The DB password is owned by postgres so the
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
        ];
        environment = {
          KANEO_CLIENT_URL = url;
          POSTGRES_DB = "kaneo";
          POSTGRES_USER = "kaneo";
          POSTGRES_HOST = "127.0.0.1";
          POSTGRES_PORT = "5432";
          POSTGRES_PASSWORD_FILE = "/run/secrets/kaneo-db-password";
          AUTH_SECRET_FILE = "/run/secrets/kaneo-auth-secret";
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
        # forward), so the route is not publicly exposed (docs/security.md).
        enableAuthelia = false;
        category = "Automatisation";
        title = "Kaneo";
        doc = {
          path = "kaneo.md";
          anchor = "kaneo";
        };
        health.unit = "podman-kaneo.service";
      };

      notify.services = [
        "podman-kaneo"
        "kaneo-db-password"
      ];
    };
}
