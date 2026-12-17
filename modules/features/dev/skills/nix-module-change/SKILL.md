---
name: Modifier un module Nix
description: Use when adding or changing a .nix module, an option, a host import, or a flake output in this dendritic repo
---

# Modifier un module Nix

## Structure

- **Dendritic + import-tree** : déposer un `.nix` suffit, il est découvert. Le
  module écrit dans `flake.modules.<classe>.<nom>` (`nixos`, `darwin`,
  `homeManager`, `generic`), soit directement la config, soit un `.imports`.
- Les fichiers préfixés `_` sont **ignorés** par import-tree : c'est la
  convention pour un helper importé relativement (`_servarr.nix`,
  `_workspace.nix`).
- Un nouveau fichier doit être **`git add`-é** avant tout `nix eval`,
  `nix flake check` ou déploiement. Non-tracké = invisible (import-tree compris).
- Ordre des args canonique : `{ config, lib, pkgs, ... }`.
- Un module qui compose d'autres modules suit le pattern de `dev/default.nix` :
  `flake.modules.homeManager.<nom>.imports = with inputs.self.modules.homeManager; [ … ];`

## Pièges

- **Une option de liste alimentée par plusieurs modules doit avoir un défaut
  vide.** Un `default` n'est pas une définition : les contributions le
  remplacent. Vécu sur `vpn.airvpn.netns.services` (deux services disparaissaient
  du netns).
- Corollaire : `options.<…>.isDefined` est vrai dès qu'il existe un défaut ;
  pour détecter une personnalisation, comparer la valeur au défaut.
- `lib.mkDefault` ne protège pas contre une **définition simple** ailleurs : deux
  définitions égales fusionnent, une différente casse l'éval (vu sur
  `checkReversePath`).
- Un service `notify.services` inconnu était silencieux : depuis FAC-5 l'éval
  vérifie que l'unité existe (`description`/`script`/`serviceConfig`).

## Secrets

- Déposer `secrets/hosts/<hôte>/<nom>.age` suffit (auto-découverte par
  `security/secrets.nix` → `age.secrets."<nom>"`).
- `agenix rekey` depuis m4 (identité Yubikey + fallback logiciel). Le secret
  déchiffré vit à `/run/agenix/<nom>` (jamais `/run/agenix.d`).
- Pour un fichier privé appartenant à l'utilisateur :
  `age.secrets."<nom>" = { owner = "logikdev"; mode = "0400"; };`
- Après un GC, `<hôte>-eval` peut casser sur `secrets/rekeyed/<hôte>` : c'est
  épinglé par `system.extraDependencies` (`security/agenix.nix`). En urgence :
  `nix-store --add secrets/rekeyed/<hôte>`.
- Un `.age` non-tracké est invisible : `git add` avant `agenix rekey`.

## Vérifier

```bash
nix fmt
nix flake check                     # treefmt + checks d'éval de l'hôte courant
nix flake check --all-systems --no-build   # évaluer tous les hôtes
```

`nix flake check` inclut `treefmt-check`, `config-coverage`, `nu-check`,
`checks.homelab-tools` : une erreur de formatage ou d'invariant de config est bloquante.
