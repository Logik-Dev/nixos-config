{
  # mdBook — documentation du homelab, servie sur docs.hyper.logikdev.fr.
  # Le dossier docs/ vient de Syncthing (m4 ↔ hyper) : `mdbook serve` rebuild
  # à chaque édition, sans CI ni deploy. Le build va dans /var/lib/mdbook-docs,
  # pas dans le repo (book/ est gitignoré et ne doit pas partir en sync).
  flake.modules.nixos.docs =
    { pkgs, ... }:
    {
      systemd.services.mdbook-docs = {
        description = "mdBook — documentation du homelab";
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
        serviceConfig = {
          User = "logikdev";
          WorkingDirectory = "/home/logikdev/Homelab/Nixos";
          StateDirectory = "mdbook-docs";
          ExecStart =
            "${pkgs.mdbook}/bin/mdbook serve "
            + "--hostname 127.0.0.1 --port 3005 --dest-dir /var/lib/mdbook-docs";
          Restart = "always";
          RestartSec = 5;
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = "read-only";
          ReadWritePaths = [ "/var/lib/mdbook-docs" ];
          NoNewPrivileges = true;
        };
      };

      traefik.services.docs = {
        port = 3005;
        enableAuthelia = true;
        doc = {
          path = "documentation-plan.md";
          anchor = "docs";
        };
        health = {
          unit = "mdbook-docs.service";
        };
      };

      notify.services = [ "mdbook-docs" ];
    };
}
