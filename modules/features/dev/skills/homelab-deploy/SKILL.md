---
name: Déploiement homelab
description: Use when deploying m4, hyper or sonicmaster (nh, darwin-rebuild, nixos-rebuild) or when a switch/rollback is involved - preflight, deploy, post-checks
---

# Déploiement homelab

## Préflight (obligatoire)

1. **Nouveaux fichiers** : tout `.nix`/`.nu`/`.md` nouveau doit être `git add`-é
   (le flake lit le tree git, import-tree et les checks ignorent les non-trackés).
2. **Formatage** : `nix fmt`. Après création d'un `.nu`, relancer
   `nix fmt -- --no-cache` : nufmt n'atteint son point fixe qu'à la 2ᵉ passe et
   le cache de treefmt peut la sauter.
3. **Check** : `nix flake check` (ajouter `--all-systems --no-build` pour tout
   évaluer).
4. **Cible saine** : `systemctl --failed` sur l'hôte. Un `--failed` vide ne
   prouve rien (cf. skill `systemd-forensics`) : regarder aussi
   `systemctl is-system-running`.
5. **Fenêtre backups** : restic démarre à 02:05 + jusqu'à 5 h de jitter,
   pgBackRest archive en continu. Un switch dans cette fenêtre annule les jobs de
   démarrage des services applicatifs (`Job for <svc> canceled`) → backups en
   échec. Vérifier les timers avant.
6. **Drill en cours** : `restic-verify` (jusqu'à 6 h) bloque l'activation.
   `sudo systemctl stop restic-verify` avant si le switch traîne.

## Déployer

| Hôte | Depuis | Commande |
|---|---|---|
| hyper | m4 | `homelab-deploy hyper` (fait `nix flake check`, puis `nh` en `-e passwordless`) |
| m4 | m4 | `sudo darwin-rebuild switch --flake .#m4` |
| sonicmaster | sonicmaster | `homelab-deploy` (local) |

Ne pas appeler `nixos-rebuild` directement : `homelab-deploy` porte le
préflight et la protection contre un build distant déjà en cours.

## Post-checks

```bash
systemctl --failed
systemctl is-system-running
journalctl -b | grep -i 'ordering cycle'          # doit être vide
ip netns exec vpn ss -tlnp | grep wg0              # qBittorrent sur le tunnel
sudo systemctl start restic-backups-<source>.service  # si annulé par le switch
```

- `systemctl --failed` vide **et** `is-system-running` à `degraded` : chercher un
  cycle d'ordonnancement supprimé (le cas `wireguard-wg0`).
- Un service qui lie une interface au tunnel (qBittorrent) doit redémarrer avec
  `wireguard-wg0` (`partOf` + `wantedBy`) : sinon le port forwardé est fermé et
  le ratio tombe à 0 sans unité en échec.
- Notifier les échecs via `homelab-tools ntfy publish` (jamais un `echo`).

## Rollback

- NixOS : `sudo nixos-rebuild switch --rollback` ou la génération précédente.
- macOS : `sudo darwin-rebuild --rollback`.
- Un rollback ne défait **pas** les migrations de données (DB, répertoires) :
  vérifier la compatibilité avant.
