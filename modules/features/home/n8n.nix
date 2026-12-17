_: {
  flake.modules.nixos.n8n =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      url = "n8n.${config.networking.hostName}.${config.constants.domain}";

      # Workflows versionnés : un `*.json` par workflow (nom de fichier = id,
      # clé d'idempotence de l'import), exportés par
      # `n8n export:workflow --backup` puis commités. Capture :
      # ~/Homelab/corpus/archive/n8n-workflows-plan.md § 4.
      workflowsDir = ./n8n/workflows;

      # Source de vérité de la publication (n8n 2.x : `publish:workflow --id`,
      # `--all` a été volontairement retiré). Un ID inconnu du dossier fait
      # échouer la publication — donc le démarrage (fail-closed) — et l'alerte
      # part par `notify-failure@n8n`.
      publishedIds = [
        # "IDduWorkflow"
      ];

      syncImpl = pkgs.writeShellScript "n8n-workflows-sync-impl" (builtins.readFile ./n8n/sync.sh);

      # Wrapper : pose les chemins de production (le script partagé ne lit que
      # des variables d'env, ce qui rend `checks.n8n-workflows` possible) puis
      # l'exécute.
      sync = pkgs.writeShellScript "n8n-workflows-sync" ''
        export N8N_BIN=${lib.escapeShellArg (lib.getExe config.services.n8n.package)}
        export N8N_PSQL_BIN=${lib.escapeShellArg "${config.services.postgresql.finalPackage}/bin/psql"}
        export N8N_WORKFLOWS_DIR=${lib.escapeShellArg (toString workflowsDir)}
        export N8N_PUBLISHED_IDS=${lib.escapeShellArg (lib.concatStringsSep " " publishedIds)}
        exec ${syncImpl}
      '';
    in
    {
      services.n8n = {
        enable = true;
        environment = {
          # Écoute locale : seul Traefik y accède (Authelia devant).
          N8N_LISTEN_ADDRESS = "127.0.0.1";
          N8N_PORT = 5678;

          # URL externe : liens de l'éditeur, webhooks et cookies corrects
          # derrière Traefik (terminaison TLS + 1 proxy).
          N8N_HOST = url;
          N8N_PROTOCOL = "https";
          WEBHOOK_URL = "https://${url}/";
          N8N_EDITOR_BASE_URL = "https://${url}/";
          N8N_PROXY_HOPS = 1;

          # Store Postgres : la base `n8n` du cluster, rôle `n8n` en peer par
          # la socket Unix — aucun mot de passe. C'est ce qui fait entrer n8n
          # dans le PITR pgBackRest (stanza unique) et dans le pg_dumpall
          # quotidien (storage/pgbackrest/, storage/postgresql.nix).
          # `postgresdb` et surtout pas `postgres` : le mauvais nom retombe
          # SILENCIEUSEMENT sur SQLite.
          DB_TYPE = "postgresdb";
          DB_POSTGRESDB_HOST = "/run/postgresql";
          DB_POSTGRESDB_DATABASE = "n8n";
          DB_POSTGRESDB_USER = "n8n";

          # Clé de chiffrement des credentials : agenix, exposée via
          # LoadCredential (le module transforme les `*_FILE`). Indissociable
          # de la base pour tout restore — cf. ~/Homelab/corpus/archive/n8n-workflows-plan.md § 6.
          N8N_ENCRYPTION_KEY_FILE = config.age.secrets."n8n-encryption-key".path;

          # La base vit dans les backups Postgres : borner l'historique.
          EXECUTIONS_DATA_PRUNE = "true";
          EXECUTIONS_DATA_MAX_AGE = "336"; # 14 jours

          # Task runners external : token partagé broker ↔ runner (agenix,
          # propagé au runner par le module nixpkgs).
          N8N_RUNNERS_AUTH_TOKEN_FILE = config.age.secrets."n8n-runners-auth-token".path;
        };

        # Code nodes exécutés dans des processus séparés (le mode internal est
        # déprécié depuis n8n 3.0) ; Python désactivé (JS suffit, surface
        # minimale). Garder les Code nodes sans `require` : les modules npm
        # externes ne sont pas dans le runner (et bug amont #30848).
        taskRunners = {
          enable = true;
          runners.python.enable = false;
        };
      };

      # Le sync interroge la base en preStart : ordonner après le cluster.
      # (Le `after = [ "network.target" ]` du module reste ; les listes
      # fusionnent.)
      systemd.services.n8n.after = [ "postgresql.target" ];
      # Une erreur de configuration (ex. clé de chiffrement différente du
      # fichier de config, 2026-10-09) faisait redémarrer n8n 64 fois. Fenêtre
      # longue : au-delà de 5 échecs en 10 min, l'unité s'arrête et l'alerte
      # pointe la vraie cause.
      systemd.services.n8n.unitConfig = {
        StartLimitIntervalSec = "10min";
        StartLimitBurst = 5;
      };

      # Import + publication des workflows versionnés à chaque démarrage, et
      # capture à la demande via `$N8N_USER_FOLDER/.export-request`. C'est ici
      # (et pas via `sudo -u n8n`) que le CLI accède à la base : le service
      # tourne en DynamicUser avec un StateDirectory idmappé, illisible depuis
      # l'hôte (EACCES). Toute erreur d'import bloque le démarrage.
      systemd.services.n8n.preStart = "${sync}";

      traefik.services.n8n = {
        port = 5678;
        enableAuthelia = true;
        category = "Automatisation";
        icon = "di:n8n";
        doc = {
          path = "services.md";
          anchor = "services-exposes";
        };
        health = {
          unit = "n8n.service";
        };
      };

      notify.services = [
        "n8n"
        "n8n-task-runner"
      ];

      # Base Postgres de n8n. Décision (2026-10-02) : le tri/suppression des
      # mails ne passe PAS par n8n — `gmail-cleanup` (modules/features/mail/,
      # ~/Homelab/corpus/docs/projects/nixos-config/gmail-cleanup-plan.md) a remplacé l'étage initialement prévu ici ;
      # la table `mail_meta` qui en restait est morte (à dropper). Depuis le
      # 2026-10-09 elle héberge le store n8n lui-même (DB_TYPE=postgresdb).
      # Connexion en peer via la socket Unix : le service tourne en DynamicUser
      # nommé « n8n », pg_hba a `local all all peer` → aucun mot de passe ni
      # secret. ensureDBOwnership exige que le nom de la base == le nom du rôle.
      services.postgresql = {
        ensureDatabases = [ "n8n" ];
        ensureUsers = [
          {
            name = "n8n";
            ensureDBOwnership = true;
          }
        ];
      };

      # Le répertoire d'état ne porte plus la base (elle est dans Postgres) :
      # il ne reste que la config/logs, plus l'ancien SQLite tant que le
      # nettoyage post-migration n'est pas fait. Rien n'exige de cohérence →
      # `manageService = false` : plus de redémarrage nocturne de n8n.
      backups.sources.n8n = {
        paths = [ "/var/lib/private/n8n" ];
        manageService = false;
      };
    };
}
