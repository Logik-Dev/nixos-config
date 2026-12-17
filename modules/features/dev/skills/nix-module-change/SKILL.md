---
name: Change a Nix module
description: Use when adding or changing a .nix module, an option, a host import, or a flake output in this dendritic repo
---

# Change a Nix module

## Structure

- **Dendritic + import-tree**: dropping a `.nix` file is enough, it is discovered.
  The module writes to `flake.modules.<class>.<name>` (`nixos`, `darwin`,
  `homeManager`, `generic`), either directly the config, or an `.imports`.
- Files prefixed with `_` are **ignored** by import-tree: that is the
  convention for a helper imported relatively (`_servarr.nix`,
  `_workspace.nix`).
- A new file must be **`git add`ed** before any `nix eval`,
  `nix flake check` or deployment. Untracked = invisible (import-tree included).
- Canonical args order: `{ config, lib, pkgs, ... }`.
- A module that composes other modules follows the `dev/default.nix` pattern:
  `flake.modules.homeManager.<name>.imports = with inputs.self.modules.homeManager; [ … ];`

## Pitfalls

- **A list option fed by several modules must have an empty default.**
  A `default` is not a definition: contributions replace it. Lived through on
  `vpn.airvpn.netns.services` (two services disappeared from the netns).
- Corollary: `options.<…>.isDefined` is true as soon as a default exists;
  to detect customization, compare the value to the default.
- `lib.mkDefault` does not protect against a **plain definition** elsewhere:
  two equal definitions merge, a different one breaks evaluation (seen on
  `checkReversePath`).
- An unknown `notify.services` service was silent: since FAC-5, evaluation
  checks that the unit exists (`description`/`script`/`serviceConfig`).

## Secrets

- Dropping `secrets/hosts/<host>/<name>.age` is enough (auto-discovery by
  `security/secrets.nix` → `age.secrets."<name>"`).
- `agenix rekey` from m4 (Yubikey identity + software fallback). The decrypted
  secret lives at `/run/agenix/<name>` (never `/run/agenix.d`).
- For a private file owned by the user:
  `age.secrets."<name>" = { owner = "logikdev"; mode = "0400"; };`
- After a GC, `<host>-eval` may break on `secrets/rekeyed/<host>`: it is
  pinned by `system.extraDependencies` (`security/agenix.nix`). In an emergency:
  `nix-store --add secrets/rekeyed/<host>`.
- An untracked `.age` is invisible: `git add` before `agenix rekey`.

## Verify

```bash
nix fmt
nix flake check                     # treefmt + eval checks for the current host
nix flake check --all-systems --no-build   # evaluate all hosts
```

`nix flake check` includes `treefmt-check`, `config-coverage`, `nu-check`,
`checks.homelab-tools`: a formatting or config-invariant error is blocking.
