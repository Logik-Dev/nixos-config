{ inputs, ... }:
let
  # Chemins de l'hôte hyper, alignés sur le profil `hyper` de
  # gmail_cleanup.py (HOST_PROFILES) : les changer ici sans changer le profil
  # (ou l'inverse) ferait diverger services et CLI.
  stateDir = "/var/lib/gmail-cleanup";
  archiveDir = "/mnt/storage/gmail-archive";
  textfileDir = "/var/lib/node-exporter-textfile";
in
{
  # CLI gmail-cleanup : Python 3 stdlib uniquement, état SQLite. Le paquet est
  # partagé par hyper (services/timers, seul mutateur) et m4 (CLI lecture
  # seule). Les phases vivent dans gmail_cleanup.py ; ce module l'emballe, le
  # lance en systemd sur hyper et émet les métriques textfile.
  #
  # Couche 2 de la whitelist (permanente, versionnée) : les options ci-dessous
  # sont sérialisées dans `/etc/gmail-cleanup/whitelist.json`, lu en runtime par
  # le CLI. Les couches 1 (défauts embarqués) et 3 (`whitelist.d/*.txt`) vivent
  # dans gmail_cleanup.py.
  flake.modules.nixos.gmail-cleanup =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      cfg = config.gmail-cleanup;
      cli = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.gmail-cleanup;
      homelabTools = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools;

      # Enchaîne des phases (`scan classify apply` ou `purge`), capture la
      # sortie de chacune pour le journal, et compte les erreurs : un échec de
      # phase, plus les `[gmail-cleanup] erreur:` que le CLI journalise sans
      # sortir en erreur (vérifications post-action par message). Le compte est
      # écrit dans `$STATE_DIRECTORY/last-errors` pour l'émetteur de métriques
      # (ExecStopPost, root), et le statut de l'unité reflète `errors > 0` pour
      # que `notify.services` câble l'échec.
      runPhases = pkgs.writeShellScript "gmail-cleanup-phases" ''
        export GMAIL_CLEANUP_SECRET="$CREDENTIALS_DIRECTORY/gmail-app-password"

        errors=0
        blocked=0
        blocked_reason=""
        for phase in "$@"; do
          log="$(mktemp)"
          if "${cli}/bin/gmail-cleanup" "$phase" >"$log" 2>&1; then
            :
          else
            rc=$?
            if [ "$rc" -eq 75 ]; then
              # Gate fail-closed : état attendu, pas une panne. On continue
              # (scan/classify ont pu aboutir) et on publie une métrique.
              blocked=1
              blocked_reason="$(grep 'mutation bloquée' "$log" | tail -1 || true)"
            else
              errors=$((errors + 1))
            fi
          fi
          cat "$log"
          n="$(grep -c '\[gmail-cleanup\] erreur:' "$log" 2>/dev/null || true)"
          case "$n" in "" | *[!0-9]*) n=0 ;; esac
          errors=$((errors + n))
          rm -f "$log"
        done

        printf '%s\n' "$errors" > "$STATE_DIRECTORY/last-errors"
        printf '%s\n' "$blocked" > "$STATE_DIRECTORY/last-blocked"
        printf '%s\n' "$blocked_reason" > "$STATE_DIRECTORY/last-blocked-reason"
        [ "$errors" -eq 0 ]
      '';

      # Métriques textfile (collecteur node_exporter) + notification de fin.
      #
      # Exécuté en ExecStopPost préfixé par `+` (pleins privilèges) : le service
      # tourne sous `gmail-cleanup` et ne peut pas écrire dans le répertoire
      # root du collecteur — même idiome que restore-drill/lib.nix. Les
      # compteurs sont relus en base (source de vérité, cumulative) ; le nombre
      # d'erreurs vient de `last-errors`.
      #
      # `notify.services` ne câble que `onFailure` : la fin d'un run réussi est
      # annoncée explicitement ici sur le topic `mail`.
      collect = pkgs.writeShellScript "gmail-cleanup-metrics" ''
        set -o pipefail
        # NixOS préfixe les scripts d'unité par `set -e` ; un collecteur doit
        # aller au bout même si une requête échoue, sinon le .prom garde des
        # valeurs figées (cf. AGENTS.md).
        set +e

        state="''${STATE_DIRECTORY:-${stateDir}}"
        db="$state/state.db"
        file="${textfileDir}/gmail-cleanup.prom"
        tmp="$file.tmp"
        now="$(date +%s)"

        # Erreurs du dernier run ; une unité morte sans fichier (timeout,
        # signal) vaut une erreur.
        errors=0
        if [ -r "$state/last-errors" ]; then
          read -r errors < "$state/last-errors"
        fi
        case "$errors" in "" | *[!0-9]*) errors=0 ;; esac
        if [ "''${SERVICE_RESULT:-success}" != success ] && [ "$errors" -eq 0 ]; then
          errors=1
        fi

        # Gate fail-closed : runPhases écrit 1 dans last-blocked quand
        # apply/purge ont été refusés (éval absente, non tenue ou digest
        # modifié). C'est un état attendu, pas une panne.
        blocked=0
        if [ -r "$state/last-blocked" ]; then
          read -r blocked < "$state/last-blocked"
        fi
        case "$blocked" in 1) ;; *) blocked=0 ;; esac
        # Un run mort avant d'écrire last-blocked garderait la valeur du run
        # précédent : sur un vrai échec, c'est notify-failure qui parle, pas
        # la métrique de gate.
        if [ "''${SERVICE_RESULT:-success}" != success ]; then
          blocked=0
        fi
        blocked_reason=""
        if [ -r "$state/last-blocked-reason" ]; then
          blocked_reason="$(cat "$state/last-blocked-reason" 2>/dev/null)"
        fi

        count() {
          ${pkgs.sqlite}/bin/sqlite3 -readonly "$db" "$1" 2>/dev/null || echo 0
        }

        scanned=0
        quarantined=0
        purged=0
        rescued=0
        if [ -r "$db" ]; then
          scanned="$(count 'SELECT COUNT(*) FROM messages;')"
          quarantined="$(count "SELECT COUNT(*) FROM messages WHERE action = 'quarantine' AND rescued = 0;")"
          purged="$(count 'SELECT COUNT(*) FROM messages WHERE purged_at IS NOT NULL;')"
          rescued="$(count 'SELECT COUNT(*) FROM messages WHERE rescued = 1;')"
        fi

        mkdir -p "${textfileDir}"
        umask 022
        {
          echo "# HELP gmail_cleanup_scanned Messages recensés dans l'état local."
          echo "# TYPE gmail_cleanup_scanned gauge"
          echo "gmail_cleanup_scanned $scanned"

          echo "# HELP gmail_cleanup_protected_by_layer Messages protégés, par couche (labels Gmail, fil envoyé, registre d'expéditeurs, whitelist, PDF)."
          echo "# TYPE gmail_cleanup_protected_by_layer gauge"
          if [ -r "$db" ]; then
            ${pkgs.sqlite}/bin/sqlite3 -readonly "$db" \
              "SELECT COALESCE(protected_by, 'inconnu') || ' ' || COUNT(*) FROM messages WHERE protected = 1 GROUP BY protected_by;" 2>/dev/null \
              | while read -r layer value; do
                  printf 'gmail_cleanup_protected_by_layer{layer="%s"} %s\n' "$layer" "$value"
                done
          fi

          echo "# HELP gmail_cleanup_quarantined Messages actuellement en quarantaine (label posé, pas encore purgés)."
          echo "# TYPE gmail_cleanup_quarantined gauge"
          echo "gmail_cleanup_quarantined $quarantined"

          echo "# HELP gmail_cleanup_purged Messages purgés vers la corbeille Gmail (cumulatif)."
          echo "# TYPE gmail_cleanup_purged gauge"
          echo "gmail_cleanup_purged $purged"

          echo "# HELP gmail_cleanup_rescued Messages rescapés (label de quarantaine retiré) — signal de faux positif (cumulatif)."
          echo "# TYPE gmail_cleanup_rescued gauge"
          echo "gmail_cleanup_rescued $rescued"

          echo "# HELP gmail_cleanup_errors Erreurs du dernier run (échecs de phase + erreurs opérationnelles)."
          echo "# TYPE gmail_cleanup_errors gauge"
          echo "gmail_cleanup_errors $errors"

          echo "# HELP gmail_cleanup_mutation_blocked 1 si apply/purge sont refusés par la gate d'évaluation (état attendu)."
          echo "# TYPE gmail_cleanup_mutation_blocked gauge"
          echo "gmail_cleanup_mutation_blocked $blocked"

          echo "# HELP gmail_cleanup_last_run_timestamp_seconds Horodatage du dernier relevé (interrupteur d'homme mort)."
          echo "# TYPE gmail_cleanup_last_run_timestamp_seconds gauge"
          echo "gmail_cleanup_last_run_timestamp_seconds $now"
        } > "$tmp"
        mv -f "$tmp" "$file"

        if [ "''${SERVICE_RESULT:-success}" = success ]; then
          if [ "$blocked" -eq 1 ]; then
            title="📬 ''${GMAIL_CLEANUP_RUN_NAME:-gmail-cleanup} — mutations bloquées"
            reason="''${blocked_reason:-évaluation absente ou périmée}"
            body="$(printf 'Les mutations sont refusées par la gate d’évaluation.\n%s\n\nmessages suivis : %s\nen quarantaine : %s\npurgés (cumul) : %s\nrescapés (cumul) : %s' \
              "$reason" "$scanned" "$quarantined" "$purged" "$rescued")"
          else
            title="📬 ''${GMAIL_CLEANUP_RUN_NAME:-gmail-cleanup} — fin OK"
            body="$(printf 'messages suivis : %s\nen quarantaine : %s\npurgés (cumul) : %s\nrescapés (cumul) : %s' \
              "$scanned" "$quarantined" "$purged" "$rescued")"
          fi
          printf '%s' "$body" \
            | "${homelabTools}/bin/homelab-tools" ntfy publish \
              --topic mail --title "$title" --tags envelope --priority low || true
        fi
      '';

      # Commun aux deux unités : mêmes droits, même sandbox.
      hardening = {
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        # ExecStopPost (root) écrit le .prom ; StateDirectory est ajouté par
        # systemd, mais /var est en lecture seule sous ProtectSystem=strict.
        # Le spool ntfy doit rester inscriptible : sans cela la notification de
        # fin serait perdue (et non mise en attente) si ntfy est momentanément
        # down. `-` : toléré si notification.nix n'est pas importé.
        ReadWritePaths = [
          stateDir
          textfileDir
          "-/var/lib/ntfy-spool"
        ];
      };
    in
    {
      options.gmail-cleanup = {
        whitelist = {
          domains = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            description = ''
              Domaines protégés. Une entrée protège aussi ses sous-domaines ; les
              jokers `*` sont acceptés (`*.gouv.fr`, `*.ac-*.fr`).
            '';
          };
          senders = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            description = "Adresses expéditrices protégées (correspondance exacte).";
          };
          patterns = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            description = ''
              Motifs (expressions régulières, insensibles à la casse) cherchés
              dans le nom, l'adresse et le sujet.
            '';
          };
        };

        timers.enable = lib.mkOption {
          type = lib.types.bool;
          default = false;
          description = ''
            Activer les timers systemd quotidiens (scan/classify/apply à 03:00,
            purge à 05:00). Désactivés sur hyper depuis le 2026-11-02, le temps
            du remplacement par n8n ; le défaut reste false et les unités/CLI
            restent disponibles pour un run manuel.
          '';
        };
      };

      config = lib.mkIf (config.age.secrets ? "gmail-app-password") {
        environment.etc."gmail-cleanup/whitelist.json".source =
          pkgs.writeText "gmail-cleanup-whitelist.json"
            (
              builtins.toJSON {
                domains = cfg.whitelist.domains;
                senders = cfg.whitelist.senders;
                patterns = cfg.whitelist.patterns;
              }
            );

        # Groupe porteur du StateDirectory (0750 gmail-cleanup:logikdev) :
        # `logikdev` a pour groupe primaire `users`, il faut donc le déclarer
        # et l'y ajouter pour que l'humain lise la DB/eval.csv et écrive
        # whitelist.d sans sudo.
        users.groups.logikdev = { };
        users.groups.gmail-cleanup = { };
        users.users.logikdev.extraGroups = [ "logikdev" ];
        users.users.gmail-cleanup = {
          isSystemUser = true;
          group = "gmail-cleanup";
          description = "gmail-cleanup service account";
        };

        systemd.tmpfiles.rules = [
          # Overlay whitelist runtime, éditable par logikdev (setgid : les
          # fichiers créés restent lisibles par le service).
          "d ${stateDir}/whitelist.d 2770 gmail-cleanup logikdev - -"
          # Filet hors Gmail : l'archive .eml.gz de chaque message purgé, dans
          # une source restic (§ gmail-archive plus bas).
          "d ${archiveDir} 0750 gmail-cleanup logikdev - -"
        ]
        # Timers suspendus : le dernier .prom survivrait à l'arrêt des runs et
        # laisserait `gmail_cleanup_mutation_blocked` (donc l'alerte) allumé
        # indéfiniment. On retire la métrique ; un run manuel la recrée.
        ++ lib.optionals (!cfg.timers.enable) [
          "r ${textfileDir}/gmail-cleanup.prom"
        ];

        systemd.services.gmail-cleanup = {
          description = "Nettoyage Gmail : scan IMAP, classification Ollama et quarantaine";
          after = [
            "network-online.target"
            "ollama.service"
          ];
          wants = [
            "network-online.target"
            "ollama.service"
          ];
          path = with pkgs; [
            coreutils
            gnugrep
            sqlite
          ];
          environment = {
            GMAIL_CLEANUP_RUN_NAME = "gmail-cleanup";
            # Toute la boîte (pas de `older_than`) : le défaut du CLI est 365 j.
            GMAIL_CLEANUP_MIN_AGE_DAYS = "0";
            # Quarantaine d'office des onglets Gmail (sans Ollama) ; les
            # protections (whitelist, fils envoyés, PDF) restent prioritaires.
            GMAIL_CLEANUP_DELETE_CATEGORIES = "promotions,social,updates";
          };
          serviceConfig = hardening // {
            Type = "oneshot";
            User = "gmail-cleanup";
            Group = "logikdev";
            StateDirectory = "gmail-cleanup";
            StateDirectoryMode = "0750";
            # Le mot de passe d'application reste root:0400 dans /run/agenix :
            # systemd l'expose au service via $CREDENTIALS_DIRECTORY.
            LoadCredential = "gmail-app-password:${config.age.secrets."gmail-app-password".path}";
            # Une seule ligne de commande : une liste ferait de `scan`/`classify`/
            # `apply` des ExecStart distincts (203/EXEC, et le script sans args
            # écrirait last-errors=0 sur un run mort).
            ExecStart = "${runPhases} scan classify apply";
            ExecStopPost = [ "+${collect}" ];
            # Scan de la boîte entière + classification Ollama (un appel par
            # expéditeur, deux modèles) : le défaut de 90 s est très en dessous.
            TimeoutStartSec = "6h";
            Nice = 10;
          };
        };

        # Le timer n'existe que si l'option est active : le laisser défini mais
        # non `wantedBy` ne suffit pas, un switch ne stoppe pas un timer déjà
        # armé (vécu à la suspension du 2026-11-02). Le service reste définissable
        # pour un run manuel.
        systemd.timers.gmail-cleanup = lib.mkIf cfg.timers.enable {
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnCalendar = "03:00";
            RandomizedDelaySec = "30min";
            Persistent = true;
          };
        };

        systemd.services.gmail-cleanup-purge = {
          description = "Purge Gmail : quarantaine → corbeille après le délai";
          # La purge vérifie les digests des modèles avant de muter
          # (check_mutation_allowed) : elle a besoin d'Ollama autant que du réseau.
          after = [
            "network-online.target"
            "ollama.service"
          ];
          wants = [
            "network-online.target"
            "ollama.service"
          ];
          unitConfig.RequiresMountsFor = [ "/mnt/storage" ];
          path = with pkgs; [
            coreutils
            gnugrep
            sqlite
          ];
          environment.GMAIL_CLEANUP_RUN_NAME = "gmail-cleanup-purge";
          serviceConfig = hardening // {
            Type = "oneshot";
            User = "gmail-cleanup";
            Group = "logikdev";
            StateDirectory = "gmail-cleanup";
            StateDirectoryMode = "0750";
            LoadCredential = "gmail-app-password:${config.age.secrets."gmail-app-password".path}";
            ExecStart = "${runPhases} purge";
            ExecStopPost = [ "+${collect}" ];
            TimeoutStartSec = "2h";
            Nice = 10;
            # Écrit l'archive .eml.gz avant chaque envoi vers \Trash.
            ReadWritePaths = [
              stateDir
              archiveDir
              textfileDir
              "-/var/lib/ntfy-spool"
            ];
          };
        };

        systemd.timers.gmail-cleanup-purge = lib.mkIf cfg.timers.enable {
          wantedBy = [ "timers.target" ];
          timerConfig = {
            OnCalendar = "05:00";
            RandomizedDelaySec = "30min";
            Persistent = true;
          };
        };

        notify.services = [
          "gmail-cleanup"
          "gmail-cleanup-purge"
        ];

        # Filet hors Gmail : les .eml.gz sont sauvegardés par restic (usb +
        # hetzner). `manageService = false` : rien à arrêter, et l'archive est
        # écrite de façon atomique (tmp + rename), donc un passage restic
        # concurrent ne lit jamais un fichier partiel.
        backups.sources.gmail-archive = {
          paths = [ archiveDir ];
          manageService = false;
        };
      };
    };

  # m4 (lecture seule) : agenix installe les secrets en root:0400 par défaut,
  # or le CLI lit le mot de passe d'application en tant que `logikdev` — sans
  # cet owner, `gmail-cleanup scan` échoue sur « mot de passe illisible ».
  flake.modules.darwin.gmail-cleanup = _: {
    age.secrets."gmail-app-password".owner = "logikdev";
  };

  # m4 : uniquement le CLI (scan/classify/status/sample/eval/whitelist) et son
  # environnement. Rien n'active `apply`/`purge` : le profil Python `m4` porte
  # déjà `can_mutate = false`, donc la lecture seule est structurelle.
  flake.modules.homeManager.gmail-cleanup =
    { config, pkgs, ... }:
    {
      home.packages = [
        inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.gmail-cleanup
      ];

      home.sessionVariables = {
        GMAIL_CLEANUP_ACCOUNT = "logikdevfr@gmail.com";
        GMAIL_CLEANUP_SECRET = "/run/agenix/gmail-app-password";
        GMAIL_CLEANUP_STATE_DIR = "${config.xdg.stateHome}/gmail-cleanup";
        GMAIL_CLEANUP_WHITELIST_DIR = "${config.xdg.configHome}/gmail-cleanup/whitelist.d";
        GMAIL_CLEANUP_OLLAMA_URL = "http://100.76.159.66:11434";
      };
    };

  perSystem =
    { pkgs, ... }:
    {
      packages.gmail-cleanup = pkgs.writeShellApplication {
        name = "gmail-cleanup";
        runtimeInputs = [ pkgs.python3 ];
        # Python doit trouver un bundle CA : ni NixOS ni nix-darwin ne
        # garantissent /etc/ssl/certs pour l'IMAP TLS.
        text = ''
          export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt
          exec python3 ${./gmail_cleanup.py} "$@"
        '';
      };

      # Le fichier Python est importable (underscore) ; on le copie à côté de
      # tests/ pour que `import gmail_cleanup` fonctionne dans le sandbox.
      checks.gmail-cleanup =
        pkgs.runCommand "gmail-cleanup-tests" { nativeBuildInputs = [ pkgs.python3 ]; }
          ''
            cp ${./gmail_cleanup.py} gmail_cleanup.py
            cp -r ${./tests} tests
            python3 -m unittest discover tests
            touch $out
          '';
    };
}
