# Kaneo — gestion de projet (hyper)

Kaneo (MIT) est le tableau de bord de gestion de projet auto-hébergé sur hyper :
board, liste, backlog, calendrier, Gantt, puis synchronisation GitHub et accès
MCP pour les agents (étapes suivantes). Il remplace à terme le hub semis.

## Vue d'ensemble {#kaneo}

- **URL** : `https://kaneo.hyper.logikdev.fr` (route Traefik `kaneo`, backend
  `localhost:5173`).
- **Conteneur** : `ghcr.io/usekaneo/kaneo:2.53.0` épinglé, `podman-kaneo.service`
  (`--network=host`, uid 1001). L'image embarque web + API : nginx sur `5173`,
  API sur `127.0.0.1:1337`. Aucun port n'est ouvert dans le pare-feu.
- **Sans Authelia** : Kaneo porte sa propre authentification ; les clients
  natifs et l'OAuth du MCP ne supportent pas un forward-auth (exception
  documentée dans [security.md](security.md)).
- **Pas d'exposition WAN** : les ports du routeur sont fermés ; la route n'est
  joignable que depuis le LAN ou le tailnet (la redirection/le tunnel pour les
  webhooks GitHub sera traité avec l'intégration GitHub).
- **Inscriptions fermées** : `DISABLE_REGISTRATION=true`,
  `DISABLE_GUEST_ACCESS=true`. Le **premier compte non-invité** peut terminer
  l'initialisation ; ensuite plus aucune inscription publique. Créer le compte
  admin juste après le premier déploiement.
- **Base** : PostgreSQL d'hyper, base et rôle `kaneo` (`ensureDBOwnership`).
  `kaneo-db-password.service` (oneshot, `postgres`) pose le mot de passe du rôle
  depuis le secret agenix `kaneo-db-password` à chaque boot. `AUTH_SECRET` vient
  de `kaneo-auth-secret` (`AUTH_SECRET_FILE`). Les deux fichiers sont montés en
  lecture seule sous `/run/secrets/`.
- **Aucun état hors base** : `/var/lib/kaneo` n'est qu'un cache d'exécution
  (assets web, conf nginx) recopié au démarrage dans le conteneur. Les pièces
  jointes S3 ne sont pas configurées.
- **Sauvegardes** : la base `kaneo` est couverte par pgBackRest (PITR) et par le
  `pg_dumpall` quotidien ; pas de source restic dédiée.

## Exploitation

```bash
systemctl status podman-kaneo kaneo-db-password
curl -fsS http://127.0.0.1:5173/api/health
journalctl -u podman-kaneo -n 100
```

- **Bootstrap** : ouvrir `https://kaneo.hyper.logikdev.fr`, créer le premier
  compte (admin), puis vérifier que l'inscription est bien fermée.
- **Upgrade** : changer le tag de l'image dans
  `modules/features/dev/kaneo.nix`, lire les release notes (les migrations de
  base s'appliquent au démarrage), déployer. En cas de migration incompatible,
  restaurer la base (pgBackRest ou `pg_dumpall`) avant de revenir au tag
  précédent.
- **Rotation des secrets** : `agenix edit` + `agenix rekey -a`, redéployer hyper
  (les secrets sont relus au démarrage ; `AUTH_SECRET` change déconnecte les
  sessions).
