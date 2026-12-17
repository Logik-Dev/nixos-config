# AGENTS.md

## Contexte et sources

- Dépôt NixOS/nix-darwin du homelab (flake-parts + import-tree, pattern dendritic) : `hyper` (x86_64-linux, prod), `sonicmaster` (x86_64-linux, media), `m4` (aarch64-darwin, laptop).
- Le savoir et la documentation vivent dans `~/Homelab/corpus` (dépôt privé `Logik-Dev/corpus`, site MkDocs `docs.hyper.logikdev.fr`). Avant une tâche : `corpus context --here` (ou MCP `corpus`). Idées/specs/domaines via `corpus` ; tickets via Kaneo (MCP `kaneo`), jamais de fichiers `tickets/`.
- Skills maison dans `modules/features/dev/skills/` + Superpowers 7.1.0 : charger la skill adaptée (`homelab-deploy`, `systemd-forensics`, `nix-module-change`, `git-sync`, `ddd`, etc.). Les plans sont hors de la documentation publiée (`.agents/` ou corpus).

## Commandes

- Évaluer/formater : `nix fmt` puis `nix flake check` (ou `nix flake check --all-systems --no-build`).
- Devshell : `nix develop` ; secrets : `agenix rekey` depuis m4 (identité YubiKey + fallback `~/.config/age/keys.txt`).
- Déployer : `homelab-deploy hyper` (depuis m4), `sudo darwin-rebuild switch --flake .#m4`, `nh os switch --hostname sonicmaster` (local). Sur hyper en local : `NH_FLAKE=$PWD PATH=/run/wrappers/bin:$PATH homelab-deploy --skip-sync`.
- Rollback : `sudo darwin-rebuild --rollback` / `sudo nixos-rebuild switch --rollback` (urgence ; ne corrige pas git).
- Unités : `systemctl status <unité>` ; logs `journalctl -u <unité>`.

## Modules Nix

- Modules sous `modules/features/<cat>/<nom>.nix`, hôtes sous `modules/hosts/<hôte>/`. Auto-découverte par import-tree : un `.nix` nouveau doit être `git add` avant `nix eval`/`nix flake check` ; préfixe `_` = helper ignoré.
- Assigner `flake.modules.<nixos|darwin|homeManager|generic>.<nom>` ; constantes dans `modules/features/system/constants.nix`.
- `traefik.services.<nom>` pour les routes (Traefik + Authelia) ; `notify.services` exige une unité réelle ; `home-manager.useGlobalPkgs = true` sur darwin/sonicmaster ; stateVersion 25.05 (darwin 5).
- Formatage : `nix fmt` avant chaque commit (`checks.treefmt-check` bloque sinon) ; après un `.nu` nouveau relancer `nix fmt -- --no-cache` (nufmt en 2 passes).

## Git, PR et CI

- Une feature = worktree `.worktrees/<slug>` sur `feat/<slug>` depuis `origin/main` ; commits atomiques Conventional Commits ; ne pas committer/pousser sans demande explicite.
- `main` est protégée : PR obligatoire, squash, historique linéaire. Ouvrir la PR (`gh pr create`) puis merge humain ou CI avec label `automerge` ; le job `deploy` active hyper après merge.
- `ci.yml` : `check` (`nix flake check`), `review` (agent `reviewer`), `fix` (max 3, seulement label `automerge`), `merge` (squash si `check` vert + verdict `OK` + `automerge`). Un push/merge via `GITHUB_TOKEN` ne déclenche pas `push`/`pull_request` : `fix`/`merge` relancent via `workflow_dispatch`.
- Après merge : `git fetch origin main && git pull --ff-only`, puis retirer worktree et branche.
- Ne jamais mettre une valeur de secret dans un fichier, un message ou le store ; une référence par nom seulement.

## Secrets

- agenix + agenix-rekey, `storageMode = "local"` ; fichiers chiffrés `secrets/hosts/<hôte>/<nom>.age` (auto-découverts par `modules/features/security/secrets.nix`, rekeyés dans `secrets/rekeyed/<hôte>/`). Ajouter : créer/éditer `...age` via `agenix edit`, `git add`, puis `agenix rekey -a` ; jamais `cp` d'un clair vers `.age`.
- Au runtime : `/run/agenix/<nom>` (pas `/run/agenix.d`). `github-signing-key` sur les deux hôtes ; deploy keys repo-scoped (`github-deploy-key`, `github-corpus-deploy-key`) sur hyper seulement ; m4 utilise sa clé de compte. `github-homelab-token` owner root (runners), `github-agent-token` et `kaneo-api-key` owner `logikdev`.
- Après un GC, si `nix flake check` casse sur `secrets/rekeyed/<hôte>` : `nix-store --add secrets/rekeyed/<hôte>` (ou rekey).
- Ne jamais exposer un secret dans un log, argv ou une commande shell.

## Pièges connus

- Backups restic : fenêtre 02:05 + jitter 5 h ; un switch pendant la fenêtre annule les jobs de démarrage applicatifs → vérifier `systemctl --failed` et relancer les backups échoués. Un drill `restic-verify` (6 h) bloque l'activation.
- `systemctl --failed` vide ne prouve pas un boot sain : vérifier `systemctl is-system-running` et `journalctl -b | grep -i 'ordering cycle'`.
- qBittorrent/tunnel VPN : netns dédié `vpn` (wg0), port forward 47594 (public=local) ; `wg show` n'est pas fiable, vérifier `ip netns exec vpn ss -tlnp | grep wg0`.
- Un service qui lie le tunnel doit redémarrer avec `wireguard-wg0` (`partOf` + `wantedBy`) ; qBittorrent fixé sur `wg0`.
- `/etc/resolv.conf` du netns VPN : bind depuis `/etc/netns/vpn/resolv.conf` (ne pas se fier à `NetworkNamespacePath` seul).
- `nix-direnv` ne surveille que `flake.nix`/`flake.lock`/`devshell.toml` : forcer `.direnv/bin/nix-direnv-reload` si le devshell semble périmé.
- `nix flake check` sur m4 n'évalue que m4 ; utiliser `--all-systems --no-build` pour hyper/sonicmaster. `git add` les nouveaux `.nix`/`.nu`/`.md` : le flake lit l'arbre git.
- Les tests Rust du workspace `modules/features/tools/` tournent via `nix flake check`/`nix build .#checks.<sys>.homelab-tools` (dérivations isolées par stubs `_workspace.nix`).
- Les `AGENTS.md` et docs de détail sont dans `corpus` ; en cas de doute, lire la doc du projet via `corpus context`.
