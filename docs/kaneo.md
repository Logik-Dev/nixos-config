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

## Intégration GitHub {#kaneo-github}

Kaneo est relié à `Logik-Dev/nixos-config` via une **GitHub App**
`kaneo-homelab-logikdev` (App ID `6256104`, installation `193819527`) et une
**OAuth App** (`Ov23liduR4HooZC8v9hZ`, callback
`https://kaneo.hyper.logikdev.fr/api/auth/callback/github`) pour la liaison du
compte GitHub exigée au moment de connecter un dépôt.

- **Webhooks sans exposition entrante** : les ports du routeur sont fermés,
  donc la GitHub App a son webhook **désactivé** (`Active` décoché). Le
  relais passe par deux workflows :
  - `.github/workflows/kaneo-relay.yml` (fichier de `main`, runner `hyper`) :
    il se déclenche sur `issues`, `issue_comment` et `workflow_run` — jamais
    sur `pull_request` ni `push`, dont le fichier workflow viendrait de la
    branche et exécuterait du code arbitraire sur le runner non sandboxé. Sur
    `issues`/`issue_comment` (payload authentique fourni par GitHub), il appelle
    `kaneo-relay` en mode `direct`. Sur `workflow_run`, il appelle
    `kaneo-relay workflow-run <id>` : le script interroge l'API GitHub avec le
    `GITHUB_TOKEN` et **reconstruit** l'événement `pull_request`/`push` depuis
    le run (chemin `.github/workflows/kaneo-relay-emit.yml` attendu, dépôt
    vérifié, PR/commit relus via l'API, forks écartés) — aucune donnée de la
    branche n'est signée.
  - `.github/workflows/kaneo-relay-emit.yml` (runner sandboxé `hyper-pr`) :
    simple déclencheur sur `pull_request` (opened/closed) et `push` (hors
    `main`). Il ne transmet aucune donnée ; il ne sert qu'à produire un
    `workflow_run` exploitable par le relais de confiance.
  Dans les deux cas `kaneo-relay` (`modules/features/dev/kaneo-relay.sh`,
  installé par `kaneo.nix`) injecte `installation.id` (absent du payload
  Actions), calcule le HMAC-SHA256 sans jamais passer le secret en argument
  (Python lit le fichier), envoie le jeton GitHub via la config `curl` sur
  stdin (jamais en argv), signe en `X-Hub-Signature-256` et poste sur
  `http://127.0.0.1:5173/api/github-integration/webhook`, les POST locaux
  sérialisés par un verrou `flock`. Le relais est propre à ce dépôt (dupliquer
  les workflows pour un autre) ; un événement arrivé pendant un déploiement est
  ignoré tant que le binaire n'est pas installé. Pas de groupe de concurrence
  (un seul run en attente est conservé par GitHub) et pas de garantie
  d'ordre/exhaustivité des événements.
- **Secrets agenix (hyper seulement)** : `kaneo-github-private-key` (PEM,
  `root:root 0440`), `kaneo-github-webhook-secret` (`logikdev:root 0440` —
  le conteneur `gid 0` et le runner `logikdev` le lisent),
  `kaneo-github-oauth-client-secret` (`root:root 0440`), montés dans le
  conteneur sous `/run/secrets/` et consommés via `GITHUB_PRIVATE_KEY_FILE`,
  `GITHUB_WEBHOOK_SECRET_FILE`, `GITHUB_OAUTH_CLIENT_SECRET_FILE`.
- **Activation dans l'UI** : Settings → Projects → projet → Integrations →
  GitHub → *Connect* ; lier le compte GitHub, saisir
  `Logik-Dev/nixos-config`, connecter. Les transitions push/PR → colonnes se
  règlent dans Workflow → Automations (le pattern de branche par défaut de
  Kaneo est `{slug}-{number}` ; une PR peut aussi référencer la tâche par sa
  clé `PROJ-42` ou l'issue par `Closes #N`). Import des issues ouvertes via le
  même panneau.
- **Diagnostic** : `journalctl -u podman-kaneo -g 'GitHub Webhook'` ; côté
  Actions, l'historique du workflow `Kaneo relay` montre le code HTTP du POST
  local ; le POST attend `{"status":"success"}`.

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
