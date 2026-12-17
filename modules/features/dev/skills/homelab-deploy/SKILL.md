---
name: Homelab deployment
description: Use when deploying m4, hyper or sonicmaster (nh, darwin-rebuild, nixos-rebuild) or when a switch/rollback is involved - preflight, deploy, post-checks
---

# Homelab deployment

## Preflight (mandatory)

1. **New files**: every new `.nix`/`.nu`/`.md` must be `git add`ed
   (the flake reads the git tree; import-tree and checks ignore untracked files).
2. **Formatting**: `nix fmt`. After creating a `.nu` file, re-run
   `nix fmt -- --no-cache`: nufmt only reaches its fixed point on the 2nd pass
   and the treefmt cache may skip it.
3. **Check**: `nix flake check` (add `--all-systems --no-build` to evaluate
   everything).
4. **Healthy target**: `systemctl --failed` on the host. An empty `--failed`
   proves nothing (see the `systemd-forensics` skill): also look at
   `systemctl is-system-running`.
5. **Backup window**: restic starts at 02:05 + up to 5 h of jitter,
   pgBackRest archives continuously. A switch in this window cancels the
   application service startup jobs (`Job for <svc> canceled`) → failed backups.
   Check the timers beforehand.
6. **Drill in progress**: `restic-verify` (up to 6 h) blocks activation.
   Run `sudo systemctl stop restic-verify` beforehand if the switch drags on.

## Deploy

| Host | From | Command |
|---|---|---|
| hyper | m4 | `homelab-deploy hyper` (runs `nix flake check`, then `nh` in `-e passwordless`) |
| m4 | m4 | `sudo darwin-rebuild switch --flake .#m4` |
| sonicmaster | sonicmaster | `homelab-deploy` (local) |

Do not call `nixos-rebuild` directly: `homelab-deploy` carries the preflight
and the protection against a remote build already in progress.

## Post-checks

```bash
systemctl --failed
systemctl is-system-running
journalctl -b | grep -i 'ordering cycle'          # doit être vide
ip netns exec vpn ss -tlnp | grep wg0              # qBittorrent sur le tunnel
sudo systemctl start restic-backups-<source>.service  # si annulé par le switch
```

- `systemctl --failed` empty **and** `is-system-running` at `degraded`: look for
  a canceled ordering cycle (the `wireguard-wg0` case).
- A service that binds an interface to the tunnel (qBittorrent) must restart
  with `wireguard-wg0` (`partOf` + `wantedBy`): otherwise the forwarded port is
  closed and the ratio drops to 0 with no failed unit.
- Notify failures via `homelab-tools ntfy publish` (never an `echo`).

## Rollback

- NixOS: `sudo nixos-rebuild switch --rollback` or the previous generation.
- macOS: `sudo darwin-rebuild --rollback`.
- A rollback does **not** undo data migrations (DB, directories): check
  compatibility first.
