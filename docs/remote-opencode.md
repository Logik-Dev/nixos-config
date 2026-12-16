# OpenCode distant (iPhone) {#opencode-distant}

Le serveur OpenCode **2.5.1** de hyper est pilotable depuis l'app iPhone
officielle OpenCode (V2). L'agent tourne sur hyper, dans le dépôt Nixos ; le
téléphone ne fait que piloter la session.

## Architecture

```text
iPhone (Tailscale)
  └─ https://hyper.bream-toad.ts.net     (Tailscale Serve, HTTPS tailnet)
       └─ 127.0.0.1:4096                 (opencode serve, user logikdev)
            └─ /home/logikdev/Homelab/Nixos
```

- `opencode-remote.service` : serveur systemd sous `logikdev`, écoute
  uniquement sur loopback. Le mot de passe HTTP Basic vient du secret agenix
  `opencode-server-password`, injecté par `LoadCredential`. `GH_TOKEN` et
  `KANEO_API_KEY` (MCP Kaneo) sont aussi injectés par `LoadCredential`
  (`github-agent-token`, `kaneo-api-key`).
- `tailscale-serve-opencode.service` : publie le loopback sur le tailnet
  (`tailscale serve --bg --https=443`). Rien n'est exposé au LAN ni à Internet.
- L'app se connecte en **manuel** : URL `https://hyper.bream-toad.ts.net`,
  utilisateur `opencode`, mot de passe du secret.
- Les sessions et le `opencode.db` restent dans
  `~/.local/share/opencode/` sur hyper. Le TUI local peut s'y attacher avec
  `opencode --server http://127.0.0.1:4096` (même mot de passe).

## Redéploiement sans couper la session

L'agent tourne dans le cgroup de `opencode-remote` : redémarrer ce service
tue la session en cours (et la commande `homelab-deploy` elle-même). L'unité
pose donc `restartIfChanged = false` et `stopIfChanged = false` (même idiome
que `systemd-logind`) : **un `nixos-rebuild switch` ne la redémarre jamais**,
même quand le binaire opencode, le `PATH` ou `ExecStartPre` changent.

Conséquence : une mise à jour du serveur ne s'applique qu'au prochain
redémarrage explicite (`sudo systemctl restart opencode-remote`) ou au reboot.
L'état est persisté dans `opencode.db` : après reconnexion de l'app la
conversation reprend, seul le tour interrompu est perdu — redémarrer hors
d'une session.

Le `PATH` de l'unité met `/run/wrappers/bin` en tête (sinon `sudo` résout le
binaire non-setuid de `sw/bin` et échoue). `ExecStartPre` exécute
`opencode --version` : un artefact mal patchelfé échoue avant l'état actif,
donc `StartLimitBurst` s'applique vraiment (le 12/12, un crash-loop a fait 56
redémarrages en 5 min sans être coupé).

## Mise en route

1. Installer l'app OpenCode (App Store / Play Store).
2. Vérifier que l'iPhone est dans le tailnet et que l'ACL autorise
   `iPhone → hyper:443` (voir [tailscale-acl.md](tailscale-acl.md)).
3. Récupérer le mot de passe :
   `agenix view secrets/hosts/hyper/opencode-server-password.age`
   (depuis le devshell m4).
4. Dans l'app : *Add connection* → URL `https://hyper.bream-toad.ts.net`,
   user `opencode`, mot de passe ci-dessus. Tester la connexion.
5. Ouvrir une session ; l'agent par défaut de hyper est `ops` et le répertoire
   par défaut est `/home/logikdev/Homelab/Nixos`.

## Agent `ops` et approbations

`ops` est un agent primaire (`default_agent` de hyper) :
maintenance du dépôt, planification avant action, `nix flake check`, flux
git/PR en worktree (`.worktrees/<slug>` sur `feat/<slug>`, commit, push,
`gh pr create`). Il ne pose pas le label `automerge` et ne merge pas
manuellement : la CI `review`/`merge` merge en squash si `check` est vert, le
verdict reviewer est `OK` et le label est posé par l'humain ; le job `deploy`
active ensuite hyper. `ops` n'appelle pas `nh`/`homelab-deploy` pour activer une
feature. Détails : `docs/ci-github-actions.md`.

Les réglages V2 sont partagés dans `modules/features/dev/_opencode-settings.nix`
(`permissions` globales et `agents.<nom>.permissions` par agent), y compris
pour le runner CI `github-pr` :

- **ask** global : `sudo`, `nh`, `nixos-rebuild`, `darwin-rebuild`,
  `homelab-deploy`, `systemctl start/stop/restart/…`, `podman`/`docker`, `rm`,
  `git commit*`, `git push*`, `gh pr create*`, `gh pr merge*`, reset/clean,
  garbage collection, `reboot`/`shutdown`.
- **allow** pour le seul agent `ops` : `git commit*`, `git push*`,
  `gh pr create*` (flux worktree → push → PR). `gh pr merge*` reste en `ask` ;
  `reviewer` est en lecture seule et `fixer` peut seulement éditer le workspace
  (`shell` refusé ; le job `check` suivant vérifie `nix fmt` et `nix flake check`).
- **deny** : `mkfs*`, `wipefs*`, `parted*`, `fdisk*`, `sgdisk*`,
  `zpool destroy*`, `zfs destroy*`, `dd … of=/dev/*`, `cryptsetup*`.

Le service **n'est pas sandboxé** : l'agent doit pouvoir appeler `sudo` et
`nixos-rebuild`, qui écrivent hors du home. Le périmètre est le compte
`logikdev` + l'authentification de l'app. Ne jamais exposer ce port ailleurs
que sur le tailnet.

## Exploitation

```sh
systemctl status opencode-remote
systemctl status tailscale-serve-opencode
journalctl -u opencode-remote -n 100 --no-pager
tailscale serve status
```

- Le serveur écoute `127.0.0.1:4096` ; `tailscale serve status` doit afficher
  `https://hyper.bream-toad.ts.net` → `http://127.0.0.1:4096`.
- Depuis m4 (tailnet) : `curl -u opencode:<motdepasse> \
  https://hyper.bream-toad.ts.net/api/info` ; un `401` sans mot de passe est
  normal (le serveur répond, l'auth est active).
- Une erreur du service déclenche la notification ntfy via `notify.services`.
- Rotation du mot de passe : ré-écrire le secret, `agenix rekey`, redéployer,
  puis mettre à jour l'app. Le mot de passe est aussi dans
  `/run/agenix/opencode-server-password` sur hyper (root).
- Arrêt d'urgence : `sudo systemctl stop opencode-remote` et retirer l'iPhone
  du tailnet dans la console Tailscale ; révoquer/régénérer l'auth OpenCode Go
  si nécessaire.

## Authentification OpenCode Go

OpenCode V2 stocke les credentials dans sa base SQLite
(`~/.local/share/opencode/opencode.db` sur hyper, hors Nix) ; l'ancien
`auth.json` n'est plus lu que comme source de migration V1 :

```sh
# m4 en v2
opencode auth export | ssh hyper 'opencode auth import'
# vérifier
ssh hyper 'opencode auth list'
```

Le runner CI `github-pr` importe le même format depuis le secret agenix
`opencode-auth` au démarrage (voir [`ci-github-actions.md`](ci-github-actions.md)).
Après un `opencode auth logout` ou une rotation de clé, refaire l'import.

## Migration m4 v1 → v2 (session en cours)

La base m4 est volumineuse ; la migration est à sens unique :

1. Sauvegarder `~/.local/share/opencode/opencode.db*` et `auth.json`.
2. Tester la migration sur une copie :
   `XDG_DATA_HOME=/tmp/opencode-v2-test`, avec `opencode.db` et `auth.json`
   dans `opencode/`, puis `opencode session list` et `opencode -s <id>`.
3. Cutover : quitter le TUI v1, `sudo darwin-rebuild switch --flake .#m4`,
   relancer `opencode -s ses_…`. En cas d'échec : restaurer la sauvegarde et
   `sudo darwin-rebuild --rollback`.
4. Export/import d'une session vers hyper si besoin :
   `opencode session export <id> > /tmp/session.json` (m4 v2), puis
   `opencode session import --server http://127.0.0.1:4096 \
    --directory /home/logikdev/Homelab/Nixos /tmp/session.json` (hyper).

## Dépannage

- **401 / app « unauthorized »** : mot de passe ou secret différent ; vérifier
  `agenix view` et `LoadCredential`.
- **`Could not start dynamically linked executable`** : l'artefact Linux
  prébuilt n'a pas été patché ; `autoPatchelfHook` + `stdenv.cc.cc.lib` sont
  requis dans `modules/features/dev/opencode.nix`.
- **Service en boucle** : `StartLimitIntervalSec`/`StartLimitBurst` doivent
  être dans `[Unit]` (le module les pose dans `unitConfig`), pas `[Service]`.
- **L'app ne joint rien** : Tailscale coupé sur l'iPhone, ACL/tag manquant,
  HTTPS non activé dans la console Tailscale, ou `tailscale serve status` vide.
- **`auth list` vide** : réimporter l'auth V2 (`opencode auth export | opencode auth import` depuis un poste authentifié).
