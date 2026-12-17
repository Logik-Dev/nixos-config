# Homelab NixOS

Fully automated NixOS configuration for my homelab, built with `flake-parts` + `import-tree` using a dendritic module pattern.

## Hosts

| Host | Arch | Role |
|---|---|---|
| `hyper` | x86_64-linux | Production server |
| `sonicmaster` | x86_64-linux | Media server (offline) |
| `m4` | aarch64-darwin | Laptop |

## Deploy

Il n'y a pas de flake app par hôte ; on utilise `nh` (ou `darwin-rebuild` pour m4).

```bash
# hyper : depuis m4, build + activation à distance
nh os switch --hostname hyper --target-host logikdev@hyper --build-host logikdev@hyper

# m4 (darwin) : en local
sudo darwin-rebuild switch --flake .#m4

# sonicmaster : en local (sshd désactivé → pas de déploiement distant)
nh os switch --hostname sonicmaster
```

Validation :

```bash
nix flake check                      # treefmt + checks d'éval des hôtes du système courant
nix flake check --all-systems --no-build   # éval de tous les hôtes (sans build)
nix fmt                              # nixfmt + deadnix + statix
```

## Secrets

Managed via [agenix](https://github.com/ryantm/agenix) + [agenix-rekey](https://github.com/oddlama/agenix-rekey) with Yubikey as primary identity.

Encrypted `.age` files in `secrets/hosts/<hostname>/`. To add a new secret:

```bash
# depuis le devshell (nix develop), chiffre et écrit le fichier :
agenix -e secrets/hosts/<hostname>/<name>.age
# puis référence-le : config.age.secrets."<name>".path
nix run .#agenix-rekey               # recalcule secrets/rekeyed/
```

Rekeyed outputs committed to `secrets/rekeyed/` for target hosts.
`cp <plaintext> …/<name>.age` ne chiffre **rien** — ne pas faire ça.

## Modules

Feature modules live under `modules/features/<category>/<name>.nix`, host config under `modules/hosts/<hostname>/`. La plupart des modules **assignent directement** `flake.modules.<classe>.<nom> = { … }` (les autres déclarent `.imports` pour composer) ; auto-découverte par `import-tree`, aucun `default.nix` à maintenir. Détails : [documentation du corpus](https://docs.hyper.logikdev.fr/projects/nixos-config/modules-pattern/).

## Documentation

La documentation du homelab vit dans le dépôt privé `Logik-Dev/corpus` (`~/Homelab/corpus`), rendue par MkDocs Material sur https://docs.hyper.logikdev.fr. Utiliser `corpus context --here` depuis ce dépôt pour obtenir le contexte et les références du projet `nixos-config`.

## VCS

Git — branches par feature, commits atomiques et worktrees pour isoler un travail ; `main` reste linéaire (PR squashées).
