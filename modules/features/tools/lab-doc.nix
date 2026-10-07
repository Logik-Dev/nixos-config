{ inputs, lib, ... }:
let
  ws = import ./_workspace.nix { inherit lib; };
in
{
  perSystem =
    {
      pkgs,
      self',
      ...
    }:
    let
      # htmx vendoré par `fetchurl` dans la dérivation, jamais servi par un CDN
      # (cf. lab-doc-plan §2.8). Version épinglée + hash vérifié.
      htmx = pkgs.fetchurl {
        url = "https://cdn.jsdelivr.net/npm/htmx.org@2.0.11/dist/htmx.min.js";
        hash = "sha256-1v3HXyBOa976mbab8ebUrGm4o2T3eSn0XBNHa0AA9xc=";
      };
      # mermaid pour le graphe d'architecture généré (item 21) : vendoré comme
      # htmx, jamais de CDN au runtime.
      mermaid = pkgs.fetchurl {
        url = "https://cdn.jsdelivr.net/npm/mermaid@12.1.0/dist/mermaid.min.js";
        hash = "sha256-ZISvwyhyo6oWysmna6GBah7UzIcKZZPMLhd1d1D1GLI=";
      };
      assets = pkgs.runCommand "lab-doc-assets" { } ''
        mkdir -p $out
        cp ${htmx} $out/htmx.min.js
        cp ${mermaid} $out/mermaid.min.js
      '';

      docsSource = lib.fileset.toSource {
        root = ../../..;
        fileset = ../../../docs;
      };

      # Les faits d'hyper pour le bundle statique : pur eval de l'attribut
      # `environment.etc` (jamais le toplevel), cf. §5.1 du plan.
      hyperFacts =
        pkgs.writeText "lab-doc-facts-hyper.json"
          inputs.self.nixosConfigurations.hyper.config.environment.etc."homelab/facts.json".text;
    in
    {
      packages.lab-doc = pkgs.rustPlatform.buildRustPackage {
        pname = "lab-doc";
        version = "0.1.0";
        src = ws.mkSrc [
          "lab-core"
          "lab-doc"
        ];
        cargoLock.lockFile = ./Cargo.lock;
        buildAndTestSubdir = "lab-doc";
        postPatch = ws.stubMembers [ "homelab-tools" ];
        nativeBuildInputs = [ pkgs.makeWrapper ];
        # Le serveur lit les assets au runtime (pas d'embed) : le wrapper fixe
        # LAB_DOC_ASSETS pour `nix run .#lab-doc` comme pour le service.
        postInstall = ''
          wrapProgram $out/bin/lab-doc --set LAB_DOC_ASSETS ${assets}
        '';
      };

      # Bundle hors ligne (§5.2) : docs + faits en pur eval (jamais le
      # toplevel), constructible depuis m4 comme depuis hyper.
      packages.lab-doc-static =
        pkgs.runCommand "lab-doc-static"
          {
            nativeBuildInputs = [ self'.packages.lab-doc ];
          }
          ''
            lab-doc render --out $out \
              --docs-dir ${docsSource} \
              --facts ${hyperFacts}
          '';

      # Même leçon que `checks.homelab-tools` : sans alias, les `cargo test`
      # du serveur ne partiraient qu'au déploiement.
      checks.lab-doc = self'.packages.lab-doc;
    };

  flake.modules.nixos.lab-doc =
    { pkgs, ... }:
    {
      systemd.services.lab-doc = {
        description = "lab-doc — documentation dérivée du flake";
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
        serviceConfig = {
          User = "logikdev";
          WorkingDirectory = "/home/logikdev/Homelab/Nixos";
          # Docs lus par chemin (Syncthing → pas de rebuild), faits produits par
          # lab-facts. Strictement lecture seule : aucun StateDirectory.
          ExecStart =
            "${inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.lab-doc}/bin/lab-doc "
            + "serve --port 3010 --docs-dir /home/logikdev/Homelab/Nixos/docs --facts /etc/homelab/facts.json";
          # État vivant : systemctl par chemin absolu (le PATH de l'unité ne
          # contient pas /run/current-system/sw/bin) et Prometheus local.
          Environment = [
            "LAB_DOC_SYSTEMCTL=${pkgs.systemd}/bin/systemctl"
            "LAB_DOC_PROMETHEUS_URL=http://127.0.0.1:9090"
            "LAB_DOC_GIT=${pkgs.git}/bin/git"
          ];
          Restart = "always";
          RestartSec = 5;
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = "read-only";
          NoNewPrivileges = true;
        };
      };

      traefik.services.lab = {
        port = 3010;
        enableAuthelia = true;
        category = "Supervision";
        icon = "mdi:book-open-page-variant";
        doc = {
          path = "lab-doc-plan.md";
          anchor = "lab-doc";
        };
        health = {
          unit = "lab-doc.service";
        };
      };

      notify.services = [ "lab-doc" ];
    };
}
