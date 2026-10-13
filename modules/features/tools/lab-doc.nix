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
      # Polices « Encre & Lumière » : sous-ensembles latins variables (woff2)
      # épinglés par hash, servis en relatif par le CSS (compatible file://).
      inter = pkgs.fetchurl {
        url = "https://cdn.jsdelivr.net/npm/@fontsource-variable/inter@5.3.0/files/inter-latin-wght-normal.woff2";
        hash = "sha256-MQDndehhbNJhG+7PojpCY9cDdYZ4m0PwNSNqLm+9TGI=";
      };
      jetbrainsMono = pkgs.fetchurl {
        url = "https://cdn.jsdelivr.net/npm/@fontsource-variable/jetbrains-mono@5.3.0/files/jetbrains-mono-latin-wght-normal.woff2";
        hash = "sha256-GL5FJyS/3CNsB0ypSiSaf0GoZ1LH0EqyWM6e1WUfan4=";
      };
      assets = pkgs.runCommand "lab-doc-assets" { } ''
        mkdir -p $out
        cp ${htmx} $out/htmx.min.js
        cp ${mermaid} $out/mermaid.min.js
        cp ${inter} $out/inter-variable.woff2
        cp ${jetbrainsMono} $out/jetbrains-mono-variable.woff2
        cat > $out/fonts.LICENSE.txt <<'EOF'
        Inter — SIL Open Font License 1.1 — https://github.com/rsms/inter
        JetBrains Mono — SIL Open Font License 1.1 — https://github.com/JetBrains/JetBrainsMono
        EOF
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
        # Sans `--workspace`, seuls les tests de `lab-doc` partent : ceux de
        # `lab-core` (faits, diff, recherche) ne tournaient nulle part
        # (homelab-tools est stubbé ici, testé par sa propre dérivation).
        cargoTestFlags = [ "--workspace" ];
        postPatch = ws.stubMembers [
          "homelab-tools"
          "lab-restore"
        ];
        nativeBuildInputs = [ pkgs.makeWrapper ];
        # Le serveur lit les assets au runtime (pas d'embed) : le wrapper fixe
        # LAB_DOC_ASSETS pour `nix run .#lab-doc` comme pour le service.
        postInstall = ''
          wrapProgram $out/bin/lab-doc --set LAB_DOC_ASSETS ${assets}
        '';
      };

      # Référence des options maison (item 20) : nixosOptionsDoc sur les
      # namespaces du repo. Construite **hors clôture d'hyper** (elle dépend de
      # son éval d'options) : elle vit dans le bundle statique, pas dans le
      # service live — sinon récursion d'éval.
      packages.lab-options =
        let
          doc = pkgs.nixosOptionsDoc {
            options = lib.filterAttrs (
              name: _:
              builtins.elem name [
                "traefik"
                "musique"
                "gmail-cleanup"
                "backups"
                "notify"
                "vpn"
                "lab"
              ]
            ) inputs.self.nixosConfigurations.hyper.options;
          };
        in
        pkgs.runCommand "lab-options" { } ''
          mkdir -p $out
          cp ${doc.optionsCommonMark} $out/options.md
        '';

      # Bundle hors ligne (§5.2) : docs + faits en pur eval (jamais le
      # toplevel), constructible depuis m4 comme depuis hyper.
      packages.lab-doc-static =
        pkgs.runCommand "lab-doc-static"
          {
            nativeBuildInputs = [ self'.packages.lab-doc ];
          }
          ''
            LAB_DOC_OPTIONS_MD=${self'.packages.lab-options}/options.md \
              lab-doc render --out $out \
              --docs-dir ${docsSource} \
              --facts ${hyperFacts}
          '';

      # Bundle d'urgence hors ligne (item 28) : tous les chemins sont dans le
      # store, le travail du timer est le tar + le push vers le storageBox —
      # hors hyper et hors m4 (cf. §5.2 du plan).
      packages.lab-doc-bundle = pkgs.writeShellApplication {
        name = "lab-doc-bundle";
        runtimeInputs = with pkgs; [
          coreutils
          openssh
          gnutar
          gzip
        ];
        text = ''
          set -euo pipefail
          staging="$(mktemp -d)"
          trap 'rm -rf "$staging"' EXIT

          mkdir -p "$staging/lab-doc" "$staging/mdbook" "$staging/markdown"
          # Rendu au runtime (pas de `lab-doc-static` embarqué : il dépend du
          # config d'hyper, qui référence ce script → récursion d'éval). Le
          # binaire est déjà dans la clôture, les docs viennent de Syncthing et
          # les faits de /etc : le bundle est frais à chaque run.
          ${self'.packages.lab-doc}/bin/lab-doc render --out "$staging/lab-doc" \
            --docs-dir /home/logikdev/Homelab/Nixos/docs \
            --facts /etc/homelab/facts.json
          cp -r ${self'.packages.docs}/. "$staging/mdbook/"
          cp -r ${docsSource}/docs/. "$staging/markdown/"
          cp /etc/homelab/facts.json "$staging/facts.json"

          cat > "$staging/README.txt" <<'EOF'
          Bundle d'urgence hors ligne du homelab — construit sur hyper, poussé
          hors hyper/m4 (storageBox). Contenu :
            lab-doc/   site dérivé complet (ouvrir index.html) : docs + faits
            mdbook/    rendu mdBook de docs/ (ouvrir index.html)
            markdown/  sources brutes (glow markdown/restore-drill.md)
            facts.json état figé d'hyper au moment du build
          Restauration : docs/restore-drill.md ; sauvegardes : docs/backups.md.
          EOF
          date -u '+construit le %Y-%m-%dT%H:%M:%SZ' >> "$staging/README.txt"

          tar -C "$staging" -czf "$staging/lab-doc-bundle.tar.gz" \
            lab-doc mdbook markdown facts.json README.txt
          sha256sum "$staging/lab-doc-bundle.tar.gz" | cut -d ' ' -f1 \
            > "$staging/lab-doc-bundle.sha256"

          scp -q "$staging/lab-doc-bundle.tar.gz" storagebox:/home/restic/lab-doc-bundle.tar.gz
          scp -q "$staging/lab-doc-bundle.sha256" storagebox:/home/restic/lab-doc-bundle.sha256
          echo "bundle poussé : $(wc -c < "$staging/lab-doc-bundle.tar.gz") octets"
        '';
      };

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
          # `LAB_DOC_NTFY` : notification des actions (phase 6) ; le spool doit
          # être inscriptible sous ProtectSystem=strict (sinon MESSAGE PERDU).
          Environment = [
            "LAB_DOC_SYSTEMCTL=${pkgs.systemd}/bin/systemctl"
            "LAB_DOC_PROMETHEUS_URL=http://127.0.0.1:9090"
            "LAB_DOC_GIT=${pkgs.git}/bin/git"
            "LAB_DOC_NTFY=${
              inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools
            }/bin/homelab-tools"
          ];
          ReadWritePaths = [ "-/var/lib/ntfy-spool" ];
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

      # Phase 6 : allowlist du pouvoir exposé (cf. lab-actions.nix). Chaque
      # unité est vérifiée par docs-coverage (existence, pas de
      # `RefuseManualStart`) et la règle polkit sera générée depuis cette même
      # liste — UI et autorisation ne peuvent pas diverger.
      lab.actions = {
        musique-prepare = {
          unit = "musique-prepare.service";
          confirm = false;
          description = "Découpe les téléchargements terminés (slskd, torrents classique) et les met en file d'import.";
        };
        restic-traefik = {
          unit = "restic-backups-traefik.service";
          confirm = true;
          description = "Sauvegarde immédiate de la config Traefik (acme.json) vers l'usb puis le storageBox.";
        };
        gmail-cleanup = {
          unit = "gmail-cleanup.service";
          confirm = true;
          description = "Nettoyage Gmail (scan IMAP, classification Ollama, quarantaine) — refuse de muter sans éval acceptée.";
        };
      };

      # Bundle d'urgence hors ligne (item 28) : tourne en root car la clé SSH      # du storageBox (`hetzner-storagebox`, 0400 root) n'est lisible que là ;
      # le script ne fait que tar + scp (chemins store), aucun état.
      systemd.services.lab-doc-bundle = {
        description = "lab-doc — bundle d'urgence hors ligne vers le storageBox";
        wants = [ "network-online.target" ];
        after = [ "network-online.target" ];
        serviceConfig = {
          Type = "oneshot";
          ExecStart = "${
            inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.lab-doc-bundle
          }/bin/lab-doc-bundle";
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = "read-only";
          NoNewPrivileges = true;
        };
      };

      systemd.timers.lab-doc-bundle = {
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = "04:30";
          Persistent = true;
          RandomizedDelaySec = "10m";
        };
      };

      notify.services = [
        "lab-doc"
        "lab-doc-bundle"
      ];
    };
}
