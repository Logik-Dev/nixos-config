# AGENTS.md

## Context and sources

- NixOS/nix-darwin homelab repository (flake-parts + import-tree, dendritic pattern): `hyper` (x86_64-linux, prod), `sonicmaster` (x86_64-linux, media), `m4` (aarch64-darwin, laptop).
- Knowledge and documentation live in `~/Homelab/corpus` (private repository `Logik-Dev/corpus`, MkDocs site `docs.hyper.logikdev.fr`). Before a task: `corpus context --here` (or the `corpus` MCP). Ideas/specs/domains via `corpus`; tickets via Kaneo (`kaneo` MCP), never `tickets/` files.
- House skills in `modules/features/dev/skills/` plus Superpowers 7.1.0: load the relevant skill (`homelab-deploy`, `systemd-forensics`, `nix-module-change`, `git-sync`, `ddd`, etc.). Plans live outside the published documentation (`.agents/` or corpus).

## Commands

- Evaluate/format: `nix fmt` then `nix flake check` (or `nix flake check --all-systems --no-build`).
- Devshell: `nix develop`; secrets: `agenix rekey` from m4 (YubiKey identity + fallback `~/.config/age/keys.txt`).
- Deploy: `homelab-deploy hyper` (from m4), `sudo darwin-rebuild switch --flake .#m4`, `nh os switch --hostname sonicmaster` (local). On hyper locally: `NH_FLAKE=$PWD PATH=/run/wrappers/bin:$PATH homelab-deploy --skip-sync`.
- Rollback: `sudo darwin-rebuild --rollback` / `sudo nixos-rebuild switch --rollback` (emergency; does not fix git).
- Units: `systemctl status <unit>`; logs `journalctl -u <unit>`.

## Nix modules

- Modules under `modules/features/<cat>/<nom>.nix`, hosts under `modules/hosts/<host>/`. Auto-discovered by import-tree: a new `.nix` file must be `git add`ed before `nix eval`/`nix flake check`; `_` prefix = ignored helper.
- Assign `flake.modules.<nixos|darwin|homeManager|generic>.<nom>`; constants in `modules/features/system/constants.nix`.
- `traefik.services.<nom>` for routes (Traefik + Authelia); `notify.services` requires a real unit; `home-manager.useGlobalPkgs = true` on darwin/sonicmaster; stateVersion 25.05 (darwin 5).
- Formatting: `nix fmt` before every commit (`checks.treefmt-check` blocks otherwise); after a new `.nu` file re-run `nix fmt -- --no-cache` (nufmt takes 2 passes).

## Git, PR and CI

- A feature = worktree `.worktrees/<slug>` on `feat/<slug>` from `origin/main`; atomic Conventional Commits; do not commit/push without an explicit request.
- `main` is protected: PR required, squash, linear history. Open the PR (`gh pr create`) then merge by human or CI with the `automerge` label; the `deploy` job activates hyper after merge.
- `ci.yml`: `check` (`nix flake check`), `review` (agent `reviewer`), `fix` (max 3, only with the `automerge` label), `merge` (squash if `check` green + verdict `OK` + `automerge`). A push/merge via `GITHUB_TOKEN` does not trigger `push`/`pull_request`: `fix`/`merge` re-run via `workflow_dispatch`.
- After merge: `git fetch origin main && git pull --ff-only`, then remove the worktree and branch.
- Never put a secret value in a file, a message or the store; reference by name only.

## Secrets

- agenix + agenix-rekey, `storageMode = "local"`; encrypted files `secrets/hosts/<host>/<name>.age` (auto-discovered by `modules/features/security/secrets.nix`, rekeyed into `secrets/rekeyed/<host>/`). To add: create/edit `...age` via `agenix edit`, `git add`, then `agenix rekey -a`; never `cp` a plaintext file to `.age`.
- At runtime: `/run/agenix/<name>` (not `/run/agenix.d`). `github-signing-key` on both hosts; repo-scoped deploy keys (`github-deploy-key`, `github-corpus-deploy-key`) on hyper only; m4 uses its account key. `github-homelab-token` owner root (runners), `github-agent-token` and `kaneo-api-key` owner `logikdev`.
- After a GC, if `nix flake check` breaks on `secrets/rekeyed/<host>`: `nix-store --add secrets/rekeyed/<host>` (or rekey).
- Never expose a secret in a log, argv or a shell command.

## Known pitfalls

- restic backups: window 02:05 + 5 h jitter; a switch during the window cancels application startup jobs → check `systemctl --failed` and re-run failed backups. A `restic-verify` drill (6 h) blocks activation.
- An empty `systemctl --failed` does not prove a healthy boot: check `systemctl is-system-running` and `journalctl -b | grep -i 'ordering cycle'`.
- qBittorrent/VPN tunnel: dedicated netns `vpn` (wg0), port forward 47594 (public=local); `wg show` is unreliable, check `ip netns exec vpn ss -tlnp | grep wg0`.
- A service that binds the tunnel must restart with `wireguard-wg0` (`partOf` + `wantedBy`); qBittorrent pinned to `wg0`.
- VPN netns `/etc/resolv.conf`: bind-mounted from `/etc/netns/vpn/resolv.conf` (do not rely on `NetworkNamespacePath` alone).
- `nix-direnv` only watches `flake.nix`/`flake.lock`/`devshell.toml`: force `.direnv/bin/nix-direnv-reload` if the devshell seems stale.
- `nix flake check` on m4 only evaluates m4; use `--all-systems --no-build` for hyper/sonicmaster. `git add` new `.nix`/`.nu`/`.md` files: the flake reads the git tree.
- Rust tests of the `modules/features/tools/` workspace run via `nix flake check`/`nix build .#checks.<sys>.homelab-tools` (isolated derivations via `_workspace.nix` stubs).
- `AGENTS.md` files and detailed docs live in `corpus`; when in doubt, read the project docs via `corpus context`.
