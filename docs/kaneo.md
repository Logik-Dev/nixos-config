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

## Accès MCP (agents) {#kaneo-mcp}

Kaneo expose deux serveurs MCP : l'endpoint HTTP intégré `/api/mcp` (OAuth
2.1, la clé API n'y est **pas** acceptée) et le paquet npm officiel
`@kaneo/mcp` en stdio (clé API en Bearer). Les agents utilisent le second,
épinglé `0.1.14` et packagé par Nix (`packages.kaneo-mcp`, lockfile dans
`modules/features/dev/kaneo-mcp/`).

- **Clé API** : créée dans l'UI (Settings → Account → Developer, nom
  `opencode-ops`), stockée dans le secret agenix `kaneo-api-key` (hyper + m4,
  owner `logikdev` 0400). C'est une clé de compte (mêmes droits que
  `logikdev` dans Kaneo) ; la révoquer dans l'UI en cas de fuite.
- **OpenCode** : le serveur MCP `kaneo` est déclaré par le module
  home-manager `kaneo-mcp` (`modules/features/dev/kaneo-mcp.nix`) sur hyper et
  m4 — `type = "local"`, commande `${pkgs.kaneo-mcp}/bin/kaneo-mcp serve`,
  `KANEO_API_URL=https://kaneo.hyper.logikdev.fr` et
  `KANEO_API_KEY={env:KANEO_API_KEY}`. Le nom du serveur donne les actions de
  permission `kaneo_<outil>` : les suppressions (`kaneo_delete_task`,
  `kaneo_delete_task_comment`, `kaneo_delete_label`,
  `kaneo_delete_task_relation`) demandent confirmation (`ask`), le reste suit
  la politique par défaut. Les profils en lecture seule (`editor`, `reviewer`,
  `fixer`, `synth`, `explore`, `scout`) refusent toutes les actions `kaneo_*`
  (`deny`, non contournable par `--auto`) ; seul `ops`/`build` peut modifier le
  board.
- **Environnement** : `kaneo-mcp` exporte `KANEO_API_KEY` dans les shells fish
  et Nushell depuis `/run/agenix/kaneo-api-key` ; `opencode-remote` la reçoit
  par `LoadCredential` (variable injectée dans le processus serveur).
- **Redémarrage après déploiement** : `opencode-remote` ne redémarre pas sur
  un switch (`restartIfChanged = false`) ; pour que le serveur distant prenne
  la variable, faire `sudo systemctl restart opencode-remote` hors session
  active. Sur m4, le rebuild darwin applique la config et le shell exporte la
  clé à la prochaine session.
- **Vérification** : `opencode mcp list` (ou `/mcps` dans le TUI) doit montrer
  `kaneo` connecté ; un agent peut alors lister les projets/tâches
  (`list_projects`, `list_tasks`) et les modifier.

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
