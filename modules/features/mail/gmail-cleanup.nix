_: {
  # CLI gmail-cleanup : Python 3 stdlib uniquement, état SQLite. Le paquet est
  # partagé par hyper (services/timers, seul mutateur) et m4 (CLI lecture
  # seule). Les phases vivent dans gmail_cleanup.py ; ce module ne fait que
  # l'emballer et lancer les tests unitaires.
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
