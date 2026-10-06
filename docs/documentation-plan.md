# Plan — documentation moderne (mdBook + Obsidian + accès 1 clic) {#docs}

> Statut : **plan validé, aucune phase commencée**.
> Date : 2026-10-03.
> Portée : `docs/` (21 fichiers, ~7 200 lignes), m4 (édition/lecture), hyper
> (hébergement). Aucun changement de contenu des docs existantes en Phase 1-5 :
> on ajoute une couche de rendu et d'accès.
> **Décisions actées** : Obsidian (vault = racine du repo) ; mdBook en local
> **et** hébergé sur hyper ; référence des options Nix reportée en Phase 6 ;
> accès 1 clic multiple (commande `docs` + Raycast, agent launchd + PWA Dock,
> favori `docs.hyper.logikdev.fr`).

## 0. Décisions

| Question | Choix |
|---|---|
| Éditeur / lecteur Mac | **Obsidian** (cask homebrew, vault = `/Users/logikdev/Homelab/Nixos`) |
| Moteur de site | **mdBook** (`pkgs.mdbook` 0.5.4, idiomatique Nix, recherche + live-reload intégrés) |
| Hébergement | **Local (m4) + hyper** : `docs.hyper.logikdev.fr` via Traefik + Authelia |
| Options Nix | `nixosOptionsDoc` **reporté** (Phase 6), après validation du reste |
| Accès 1 clic | Commande `docs` + Raycast ; agent launchd + PWA Dock ; favori `docs.hyper.logikdev.fr` |

Alternatives écartées : MkDocs Material (en fin de vie, successeur Zensical),
Starlight/Astro (toolchain Node), Docusaurus (lourd), wikis DB
(BookStack/Outline — cassent git = source de vérité).

## 1. État actuel

- `docs/` = markdown brut, lié depuis `AGENTS.md` et `README.md` ; aucun index.
- `glow` 3.0 déjà installé sur m4 (homebrew) ; VS Code aussi.
- Le repo m4 ↔ hyper est synchronisé par Syncthing dans
  `/home/logikdev/Homelab/Nixos` (`modules/features/storage/syncthing.nix`),
  donc toute édition sur m4 arrive sur hyper sans CI.
- Traefik route par service key : `traefik.services.docs` → `docs.hyper.logikdev.fr`
  (`modules/features/networking/traefik/dynamic.nix`) ; Authelia disponible par
  `enableAuthelia = true`.
- `nixpkgs#mdbook` 0.5.4, `mdbook-mermaid` 0.17.1, `mdbook-admonish` 1.20.0,
  `mdbook-toc` 0.15.4, `obsidian` 1.13.4 sont disponibles.

## 2. Phases

### Phase 1 — mdBook dans le repo

1. **`book.toml`** à la racine (le build dir reste hors du vault Obsidian) :

   ```toml
   [book]
   title = "Homelab — logikdev"
   src = "docs"
   build-dir = "book"
   create-missing = false

   [output.html]
   default-theme = "navy"
   git-repository-url = "https://github.com/Logik-Dev/nixos-config"
   ```

2. **`docs/SUMMARY.md`** — TOC groupée (adoption incrémentale : un fichier hors
   SUMMARY déclenche un warning, mais est quand même rendu) :

   - Accueil : `index.md`
   - Architecture : `modules-pattern.md`, `networking.md`, `security.md`,
     `services.md`, `backups.md`, `monitoring.md`
   - Stacks : `torrent-vpn.md`, `music-library-plan.md`, `music-home.md`,
     `gmail-cleanup-plan.md`
   - Runbooks : `restore-drill.md`, `add-host.md`, `tailscale-acl.md`
   - Plans & historique : `audit-2026-09.md`, `vpn-netns-plan.md`,
     `home-assistant-nix-plan.md`, `lidarr-flac16-plan.md`,
     `multi-agent-plan.md`, `notifications-plan.md`,
     `resource-control-plan.md`, `legacy-haos/README.md`,
     `documentation-plan.md`

3. **`docs/index.md`** — page d'accueil courte : rôle du repo, pointeurs vers
   `AGENTS.md` et les piliers (architecture, stacks, runbooks).
4. **`.gitignore`** : ajouter `book/` et `.obsidian/`.
5. Vérif : `nix run nixpkgs#mdbook -- build` puis
   `nix run nixpkgs#mdbook -- serve --open`.

### Phase 2 — Intégration flake

6. **`modules/flake/docs.nix`** (auto-découvert par import-tree) :

   ```nix
   {
     perSystem =
       { pkgs, ... }:
       {
         packages.docs = pkgs.stdenvNoCC.mkDerivation {
           name = "homelab-docs";
           src = ../..;             # racine : book.toml + docs/
           nativeBuildInputs = [ pkgs.mdbook ];
           buildPhase = "mdbook build --dest-dir $out";
           dontInstall = true;
         };

         apps.docs = {
           type = "app";
           program = "${pkgs.writeShellApplication {
             name = "docs-serve";
             runtimeInputs = [ pkgs.mdbook ];
             text = "exec mdbook serve --open \"$@\"";
           }}/bin/docs-serve";
         };
       };
   }
   ```

7. **Quirk connu** : tout nouveau `.nix` doit être `git add`-é avant le deploy
   (le flake lit l'arbre git).
8. Vérif : `nix build .#docs` (inspecter `result/index.html`), `nix run .#docs`,
   `nix flake check`.

### Phase 3 — Obsidian sur m4

9. `modules/features/system/homebrew.nix` : ajouter le cask `"obsidian"`.
10. Premier lancement : ouvrir `/Users/logikdev/Homelab/Nixos` comme vault (les
    `.nix` ne s'affichent pas par défaut ; `AGENTS.md`, `README.md`, `docs/`
    sont indexés). Réglages portables : *Files & Links* → New link format =
    **Relative path**, Use `[[Wikilinks]]` = **off** (compatibilité
    mdBook/GitHub).
11. `.obsidian/` **gitignoré** et ajouté aux ignores Syncthing
    (`workspace.json` churne en permanence).
12. Documenter le workflow (Phase « Mises à jour de doc » ci-dessous).

### Phase 4 — Accès 1 clic local (m4)

13. **`modules/features/dev/docs.nix`** (`flake.modules.homeManager.docs`) :

    ```nix
    flake.modules.homeManager.docs = { pkgs, ... }: {
      home.packages = [
        (pkgs.writeShellApplication {
          name = "docs";
          runtimeInputs = [ pkgs.mdbook ];
          text = ''
            cd /Users/logikdev/Homelab/Nixos
            exec mdbook serve --open "$@"
          '';
        })
      ];

      launchd.agents.mdbook-docs = {
        enable = true;
        config = {
          ProgramArguments = [
            "${pkgs.mdbook}/bin/mdbook" "serve"
            "--hostname" "127.0.0.1" "--port" "3000"
          ];
          WorkingDirectory = "/Users/logikdev/Homelab/Nixos";
          RunAtLoad = true;
          KeepAlive = true;
        };
      };
    };
    ```

14. Import `docs` dans `modules/hosts/m4/home.nix` (liste `modules`).
15. **Raycast** : Script Command `docs` (étape manuelle, non gérable en Nix) —
    documentée dans `docs/documentation.md`.
16. **PWA Dock** : Safari → `http://localhost:3000` → *Add to Dock* (agent
    launchd déjà lancé au login).
17. Vérif : `sudo darwin-rebuild switch --flake .#m4`, puis `docs` et
    `launchctl print gui/$(id -u)/mdbook-docs`.

### Phase 5 — Site hébergé sur hyper

18. **`modules/features/system/docs-server.nix`** (`flake.modules.nixos.docs`) :

    ```nix
    flake.modules.nixos.docs = { pkgs, ... }: {
      systemd.services.mdbook-docs = {
        description = "mdBook — documentation du homelab";
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
        serviceConfig = {
          User = "logikdev";
          WorkingDirectory = "/home/logikdev/Homelab/Nixos";
          StateDirectory = "mdbook-docs";      # /var/lib/mdbook-docs
          ExecStart = "${pkgs.mdbook}/bin/mdbook serve "
            + "--hostname 127.0.0.1 --port 3005 --dest-dir /var/lib/mdbook-docs";
          Restart = "always";
          RestartSec = 5;
          # durcissement type : PrivateTmp, ProtectSystem=strict,
          # ProtectHome=read-only, ReadWritePaths=/var/lib/mdbook-docs
        };
      };

      traefik.services.docs = {
        port = 3005;
        enableAuthelia = true;
      };

      notify.services = [ "mdbook-docs" ];
    };
    ```

    - Si `mdbook serve` n'accepte pas `--dest-dir` (à vérifier à
      l'implémentation), utiliser `MDBOOK_BUILD__BUILD_DIR=/var/lib/mdbook-docs`
      (override d'environnement supporté par mdBook).
19. Ajouter `docs` à la liste des modules de
    `modules/hosts/hyper/configuration.nix`.
20. Optionnel : catégorie Glance `Documentation` (`category`, `icon`) + mise à
    jour de la liste `categories` et du layout de
    `modules/features/monitoring/glance.nix`, pour un clic depuis la homepage.
21. Vérif : déployer hyper, `curl -sI http://127.0.0.1:3005` sur hyper, puis
    `https://docs.hyper.logikdev.fr` (prompt Authelia) ; éditer un `.md` sur m4
    → rebuild live via Syncthing. Favori Safari.

### Phase 6 — (plus tard) Référence des options Nix

22. `nixosOptionsDoc` filtré sur les namespaces custom du repo (`backups`,
    `notify`, `traefik`, `musique`, `vpn`, `gmail-cleanup`…) → chapitre
    **généré au build** (pas de fichier committé, pas de péremption), injecté
    dans le build mdBook. À cadrer : méthode de filtrage des options (les
    `declarations` pointent vers le source), volume (le full nixpkgs est trop
    gros), intégration dans la dérivation `packages.docs`.
23. Alternative plus lourde : `github:nixbld/nix-options-search` (frontend
    Svelte, filtres par namespace).

## 3. Fichiers créés / modifiés

| Fichier | Action | Phase |
|---|---|---|
| `book.toml` | créer | 1 |
| `docs/SUMMARY.md` | créer | 1 |
| `docs/index.md` | créer | 1 |
| `.gitignore` | `book/` + `.obsidian/` | 1 |
| `modules/flake/docs.nix` | créer (`packages.docs`, `apps.docs`) | 2 |
| `modules/features/system/homebrew.nix` | cask `obsidian` | 3 |
| `modules/features/dev/docs.nix` | créer (commande `docs` + launchd, homeManager) | 4 |
| `modules/hosts/m4/home.nix` | importer `docs` | 4 |
| `modules/features/system/docs-server.nix` | créer (systemd + Traefik, nixos) | 5 |
| `modules/hosts/hyper/configuration.nix` | importer `docs` | 5 |
| `modules/features/monitoring/glance.nix` | catégorie `Documentation` (optionnel) | 5 |
| `AGENTS.md` | commandes + quirks | doc |
| `docs/documentation.md` | créer (méta-doc du dispositif) | doc |
| `docs/documentation-plan.md` | ce fichier | — |

## 4. Mises à jour de doc (transverses)

- `AGENTS.md` : entrées `docs` / `nix run .#docs` / `docs.hyper.logikdev.fr`
  dans Commands ; quirks (vault Obsidian, `book/`, service hyper).
- `docs/documentation.md` : méta-doc — comment écrire (Obsidian, liens
  relatifs), comment prévisualiser (`docs`, `nix run .#docs`), comment c'est
  hébergé, comment ajouter une page au `SUMMARY.md`.

## 5. Risques et pièges

- **`book/` est gitignoré mais Syncthing le propagerait** (build local →
  hyper) : ajouter `book` aux ignores Syncthing ; sur hyper, le build va dans
  `/var/lib/mdbook-docs`, hors repo.
- **Ne pas committer** `.obsidian/` (churn) ni `book/`.
- **Authelia obligatoire** sur la route `docs` : la doc contient IP, MAC,
  chemins et topologie internes.
- **Live-reload mdBook** (websocket) passe par Traefik par défaut ; en cas de
  souci, seul le rechargement auto est perdu, le site statique reste servi.
- **Nouveau `.nix` non suivi par git = invisible à l'éval** (quirk connu) :
  `git add` avant deploy.
- Ports : m4 `3000` (défaut mdBook), hyper `3005`.
- `documentation-plan.md` doit être ajouté au `SUMMARY.md` en Phase 1, sinon
  warning mdBook.

## 6. Journal de progression

| Date | Phase | État |
|---|---|---|
| 2026-10-03 | — | Plan rédigé et enregistré ; aucune phase commencée. |
