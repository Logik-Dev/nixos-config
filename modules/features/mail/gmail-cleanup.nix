_: {
  # CLI gmail-cleanup : Python 3 stdlib uniquement, état SQLite. Le paquet est
  # partagé par hyper (services/timers, seul mutateur) et m4 (CLI lecture
  # seule). Les phases vivent dans gmail_cleanup.py ; ce module ne fait que
  # l'emballer et lancer les tests unitaires.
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
    {
      options.gmail-cleanup.whitelist = {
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

      config.environment.etc."gmail-cleanup/whitelist.json".source =
        pkgs.writeText "gmail-cleanup-whitelist.json"
          (
            builtins.toJSON {
              domains = config.gmail-cleanup.whitelist.domains;
              senders = config.gmail-cleanup.whitelist.senders;
              patterns = config.gmail-cleanup.whitelist.patterns;
            }
          );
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
