{
  # MkDocs Material — documentation du homelab, servie sur docs.hyper.logikdev.fr.
  # Le corpus est un clone git sur hyper (mis à jour par repo-sync) : le site
  # est construit dans le StateDirectory au démarrage du service, puis servi en
  # statique sur 127.0.0.1:3005 derrière Traefik et Authelia.
  flake.modules.nixos.docs =
    { pkgs, ... }:
    let
      mkdocs = pkgs.python3.withPackages (
        ps: with ps; [
          mkdocs
          mkdocs-material
        ]
      );
      stateDir = "/var/lib/mkdocs-docs";
    in
    {
      systemd.services.mkdocs-docs = {
        description = "MkDocs Material — documentation du homelab";
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
        environment = {
          HOME = stateDir;
        };
        serviceConfig = {
          User = "logikdev";
          WorkingDirectory = "/home/logikdev/Homelab/corpus";
          StateDirectory = "mkdocs-docs";
          ExecStartPre = "${mkdocs}/bin/mkdocs build --strict --site-dir ${stateDir}/site";
          ExecStart = "${mkdocs}/bin/python3 -m http.server 3005 --bind 127.0.0.1 --directory ${stateDir}/site";
          Restart = "always";
          RestartSec = 5;
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = "read-only";
          ReadWritePaths = [ stateDir ];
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
          unit = "mkdocs-docs.service";
        };
      };

      notify.services = [ "mkdocs-docs" ];
    };
}
