# Pipeline GitHub Actions — PR, revue par agent, déploiement sur main {#ci-github-actions}

Le dépôt est déployé par une pipeline GitHub Actions : une feature part d'un
worktree git, devient une pull request, passe `check` sur un runner self-hosted
de hyper, reçoit une revue par un agent OpenCode avec un **verdict structuré**
(`OK` / `FIX`), est éventuellement corrigée automatiquement par un agent
`fixer` (boucle bornée), puis est mergée en squash sur `main` (par l'humain, ou
par la CI quand la PR porte le label `automerge` et que `check` est vert avec un
verdict `OK`). Le `push main` (ou un `workflow_dispatch` explicite) déclenche le
workflow `deploy` qui active hyper avec `homelab-deploy --skip-sync` et notifie
sur ntfy.

Le job `deploy` est **l'unique chemin d'activation normal**. `main` reste
protégée : PR obligatoire, status check `check` requis, historique linéaire,
squash-only, push direct interdit (admins inclus).

```text
worktree .worktrees/<slug> (branche feat/<slug>)
  └─ commit, nix fmt, nix flake check, git push, gh pr create
       ▼
PR GitHub (runner hyper-pr, sandboxé sous l'utilisateur github-pr)
  ├─ meta   : résout la PR (état, head, draft, fork, label automerge, nb autofix)
  ├─ check  : nix flake check (status requis par la protection de main)
  ├─ review : checkout du head + opencode run --agent reviewer
  │           → commentaire PR + verdict OK/FIX/UNKNOWN
  ├─ fix    : si check rouge ou verdict FIX, label automerge, PR interne non draft
  │           → agent fixer (max 3 tours), commit fix(ci): autofix (tour N),
  │             push branche + workflow_dispatch ci.yml (relance la boucle)
  └─ merge  : si check vert + verdict OK + label automerge
              → gh pr merge --squash --delete-branch
              → workflow_dispatch deploy.yml sur main
       ▼
push main / workflow_dispatch ── deploy (runner hyper, logikdev)
  └─ timers backups arrêtés, unités en cours attendues (borne 30 min),
     homelab-deploy --skip-sync, timers réarmés (trap)
  └─ ntfy succès/échec (topic homelab-alerts)
```

## Runners self-hosted sur hyper

Le module `modules/features/dev/github-runner.nix` déclare deux runners
(activés par `homelab.githubRunner.enable` dans
`modules/hosts/hyper/configuration.nix`) :

| Réglage | `hyper` (deploy) | `hyper-pr` (PR) |
|---|---|---|
| Unité | `github-runner-hyper.service` | `github-runner-hyper-pr.service` |
| Rôle | `deploy.yml` seulement | `ci.yml` : `meta`, `check`, `review`, `fix`, `merge` |
| Utilisateur / groupe | `logikdev` / `users` | `github-pr` / `github-pr` (user système dédié) |
| Workdir | `/var/lib/github-runner-work/hyper` | `/var/lib/github-runner-work/hyper-pr` |
| Labels exacts | `self-hosted`, `linux`, `x64`, `hyper` | `self-hosted`, `linux`, `x64`, `hyper-pr` |
| Token d'enregistrement | `tokenFile = /run/agenix/github-homelab-token` (lu par l'`ExecStartPre` root) | idem |
| `HOME` | `/home/logikdev` | `/var/lib/github-pr` |
| Durcissement systemd | retiré (sudo, `nh`/`homelab-deploy`, home de logikdev) | defaults du module conservés (ProtectSystem strict, ProtectHome, NoNewPrivileges, PrivateUsers, RestrictNamespaces…) |

Le runner `hyper` exécute le déploiement sous `logikdev` et appelle `sudo`
(wrapper setuid de `/run/wrappers/bin`), `nh`, `opencode`, `gh` et `nix`. Le
périmètre de sécurité est le compte `logikdev`, et il n'exécute que le code de
`main` (jamais une PR).

Le runner `hyper-pr` tourne sous l'utilisateur système `github-pr` : pas de
`sudo`, pas d'accès au home de `logikdev`, pas de lecture du PAT admin. Il
dispose de `nix`, `gh`, `opencode`, `jq`, `gawk`, grep/sed/findutils via
`extraPackages` et de `git`, `bash`, `tar/gzip`, `coreutils` via le `path` du
module. Sa configuration OpenCode est
générée depuis `modules/features/dev/_opencode-settings.nix` dans
`/etc/github-pr/opencode/opencode.json` (`XDG_CONFIG_HOME=/etc/github-pr`). Son
auth fournisseur vient du secret agenix `opencode-auth` (owner `github-pr`,
`0400`) importé dans sa base SQLite OpenCode V2 au démarrage du runner
(`preStart` : déconnexion des credentials OpenCode existantes puis
`opencode --standalone auth import` ; l'ancien lien `auth.json` est retiré car
V2 ne lit plus que la base). Le code de PR tourne
sous le même user et peut donc lire cet auth de modèle (limité au fournisseur
IA, sans pouvoir GitHub) : c'est le résidu de risque assumé du runner PR.

Les deux unités ont `restartIfChanged = false` / `stopIfChanged = false` : un
switch déclenché par le job `deploy` ne tue pas un job en cours. Un changement
de configuration (token, labels, `workDir`) prend effet au prochain restart
explicite ou au reboot.

```sh
# Exploitation (sur hyper)
systemctl status github-runner-hyper github-runner-hyper-pr
journalctl -u github-runner-hyper -n 100 --no-pager
journalctl -u github-runner-hyper-pr -n 100 --no-pager
sudo systemctl restart github-runner-hyper
sudo systemctl restart github-runner-hyper-pr

# Côté GitHub : Settings → Actions → Runners (les deux runners doivent être Idle)
```

## Secrets et tokens

Trois secrets agenix, jamais dans le store ni dans les secrets Actions :

| Secret | Hôtes | Permissions GitHub | Consommateurs |
|---|---|---|---|
| `github-homelab-token` | hyper seulement | fine-grained `Logik-Dev/nixos-config` : `Administration: read/write`, `Issues: read/write`, `Pull requests: read/write`, `Contents: read` | owner `root` 0400 ; `tokenFile` des deux runners (enregistrement via `ExecStartPre` root), wizard/bootstrap |
| `github-agent-token` | hyper + m4 | fine-grained `Logik-Dev/nixos-config` : `Pull requests: read/write`, `Contents: read` (**pas** `Administration`) | `GH_TOKEN` des shells (module `github-token`, hyper/m4 seulement) et d'`opencode-remote` via `LoadCredential` |
| `opencode-auth` | hyper seulement | auth OpenCode (`opencode auth export`), pas un jeton GitHub | `github-pr` (auth du reviewer/fixer/développeur OpenCode) |
| `github-audit-token` | hyper seulement | fine-grained `Logik-Dev/nixos-config` : `Issues: read/write`, `Metadata: read` | owner `logikdev` 0400 ; publieur du workflow `audit.yml` |

Le PAT admin est réservé à l'enregistrement des runners et au wizard ; il n'est
plus exposé aux shells ni à `opencode-remote`. `sonicmaster` n'a pas de
`GH_TOKEN` (le module `github-token` n'est importé que par hyper et m4).

Création/rotation : relancer le wizard depuis le devshell du dépôt (il crée les
`.age` en `.new` puis remplace atomiquement, `git add` avant `agenix rekey -a`,
et réarme les secrets en cas d'échec) :

```sh
bash scripts/github-bootstrap.sh
```

Le wizard demande les deux PAT fine-grained (mémorisés dans `.env`, ignoré de
git et en `0600`), exporte l'auth OpenCode vers
`secrets/hosts/hyper/opencode-auth.age` (sans l'afficher), réécrit les secrets,
réapplique la protection de `main` et crée le label `automerge`. Les PAT sont
écrits sans newline final (l'export `opencode-auth` conserve sa sortie telle
quelle). Pour une rotation manuelle :

```sh
# admin-token.txt contient github-homelab-token ; agent-token.txt contient github-agent-token
agenix edit -i /chemin/vers/admin-token.txt -f secrets/hosts/hyper/github-homelab-token.age
agenix edit -i /chemin/vers/agent-token.txt -f secrets/hosts/hyper/github-agent-token.age
agenix edit -i /chemin/vers/agent-token.txt -f secrets/hosts/m4/github-agent-token.age
git add secrets/hosts
agenix rekey -a
git add -A secrets/rekeyed
```

Puis déployer hyper et m4, redémarrer les runners après rotation du PAT admin,
et révoquer l'ancien token sur GitHub. En cas de rotation de l'auth OpenCode :

```sh
tmp=$(mktemp)
chmod 600 "$tmp"
opencode auth export > "$tmp"
agenix edit -i "$tmp" -f secrets/hosts/hyper/opencode-auth.age
rm -f "$tmp"
git add secrets/hosts
agenix rekey -a
git add -A secrets/rekeyed
```

Redéployer hyper, puis redémarrer `github-runner-hyper-pr` (le `preStart`
déconnecte les credentials existantes puis réimporte le secret dans sa base
SQLite : la rotation remplace bien l'ancien auth).

## Les workflows

### `ci.yml` — boucle de PR (`pull_request`, `workflow_dispatch`)

Déclencheurs : `pull_request` (`opened`, `synchronize`, `reopened`, `labeled`,
`unlabeled`, `converted_to_draft`, `ready_for_review`) et `workflow_dispatch`
avec l'entrée `pr` (numéro de PR)
pour relancer la boucle après un commit autofix. Concurrence par PR :
`group: ci-pr-<numéro>`, `cancel-in-progress: true` (un nouveau commit annule la
boucle précédente de la même PR). Permissions par défaut : `contents: read`,
`pull-requests: read`, jamais de PAT dans les secrets Actions, jamais
`pull_request_target`. Tous les jobs tournent sur
`[self-hosted, linux, x64, hyper-pr]` et déclarent un `timeout-minutes`.

- **`meta`** (5 min) : saute les PR de fork (`head.repo.full_name ==
  github.repository` pour `pull_request`), fait un checkout de confiance de
  `main` pour exécuter `scripts/ci-pr-meta.sh` (fallback sur le checkout de PR
  uniquement tant que `main` ne contient pas encore le helper), puis résout la
  PR avec `gh pr view` : `valid` (état `OPEN`), `internal` (API
  `isCrossRepository == false`), `head_sha`, `head_ref`, `eligible` (PR interne
  non draft avec label `automerge`) et `autofix_count` (commits
  `fix(ci): autofix`).
- **`check`** (30 min, status requis par `main`) : checkout du head de la PR,
  `nix flake check` ; le log est conservé en artefact `check-log`.
- **`review`** (40 min ; `opencode` borné à 30 min par `timeout`) : copie le
  helper de verdict depuis un checkout de `main` (fallback bootstrap), checkout
  du head, `gh pr diff --exclude` de `docs/*`, `docs/*/*`, `.agents/*/*`,
  `secrets/*/*/*`, `AGENTS.md` et `.github/pull_request_template.md` vers
  `pr.diff` (les globs `*` de `gh` matchent un segment de chemin ; diff filtré
  pour réduire le contexte ; si vide, `review.md` pose `VERDICT: OK` sans
  appeler le modèle). Le `reviewer` (variante `high`, `steps = 16`) tourne avec
  `OPENCODE_DISABLE_PROJECT_CONFIG=1` : il ne charge ni l'`AGENTS.md` de 65 Ko
  ni un éventuel `opencode.json`/`.opencode` de la PR ; seule la config de
  confiance `$XDG_CONFIG_HOME/opencode/opencode.json` s'applique. Puis
  `timeout --kill-after=30s 30m opencode run --standalone --agent reviewer
  --archived --auto --file pr.diff "<prompt>" > review.md`, verdict via la
  copie de confiance et commentaire PR (ignoré si `review.md` n'existe pas,
  par exemple après l'échec d'une étape antérieure). Le prompt limite la revue
  aux bugs et régressions introduits par le diff (logique,
  référence/configuration cassée, build/éval) et aux **régressions de sécurité
  concrètes introduites par le diff** (exposition réseau/route sans contrôle
  d'accès, secret en clair/argument, permissions ou umask trop larges, code de
  PR privilégié, écriture/effacement dangereux, injection shell), étayées par
  une conséquence ou un scénario concret ; les lectures restent limitées au
  diff et à leurs dépendances directes (pas de recherche globale, ni `docs/`,
  `.agents/`, `secrets/`, `AGENTS.md`). L'architecture, l'audit général de
  sécurité (CVE, durcissement préexistant), les choix de conception, la dérive
  doc/spec/plan, le style et les problèmes préexistants sont hors périmètre et
  ne donnent pas `FIX`. Un comportement de dépendance externe au dépôt non
  vérifiable dans le diff ou le checkout ne doit pas être présenté comme
  certain ni classé bloquant ou important (garde anti-faux-positif). Il impose un verdict en dernière ligne
  unique : `VERDICT: OK` si aucun constat bloquant ou important (les mineurs
  seuls donnent `OK`), sinon `VERDICT: FIX`. Si `opencode run` échoue (auth, modèle,
  timeout à 30 min), l'étape capture
  l'erreur (code 124 pour le timeout) et rédige un `review.md` d'avertissement
  avec le journal tronqué, le verdict devient `UNKNOWN`, le commentaire est
  posté puis le job échoue : ni correction ni merge automatique. Verdict absent ou ambigu → `UNKNOWN` :
  commentaire d'avertissement, ni correction ni merge automatique. Le job n'est
  pas un status requis par `main` mais conditionne `fix` et `merge`.
- **`fix`** (35 min, permissions `contents: write`, `pull-requests: write`,
  `actions: write`) : déclenché seulement si `internal` + `eligible` et (`check`
  en échec ou verdict `FIX`). Plafond de **3 tours** (`autofix_count >= 3` →
  commentaire « intervention humaine requise », aucun push). Copie les helpers
  (`ci-autofix-guard.sh`, `ci-pr-meta.sh`) depuis `main` avant de checkout la PR
  (fallback bootstrap), télécharge les artefacts et écrit ses logs dans
  `$RUNNER_TEMP` (jamais dans le workspace), empreinte `.git/config`, `.git/HEAD`,
  `.git/info/exclude` et `.git/hooks` avant de lancer l'agent `fixer` (sans
  `GH_TOKEN` dans son environnement, avec `OPENCODE_DISABLE_PROJECT_CONFIG=1`
  pour ignorer `AGENTS.md` et tout `opencode.json`/`.opencode` de la PR, et
  sans permission shell : il ne peut qu'éditer le workspace, donc ni exécuter
  du code de la PR ni atteindre les
  helpers/empreintes de `$RUNNER_TEMP`), puis applique le garde-fou de
  confiance :
  - métadonnées `.git` modifiées par le fixer → commentaire et arrêt sans push ;
  - diff vide → commentaire « aucune correction proposée », arrêt ;
  - diff touchant `.github/**`, `secrets/**`, `scripts/ci-*`,
    `scripts/github-bootstrap.sh`, `flake.nix`, `modules/hosts/*/configuration.nix`,
    `modules/hosts/*/home.nix`, `modules/features/security/**` ou
    `modules/features/dev/{github-runner,_opencode-settings,opencode-remote,opencode,github-token,github}.nix`
    (renommages compris, anciens et nouveaux chemins vérifiés, chemins lus en
    NUL sans quotage git) → commentaire avec les chemins interdits, arrêt sans
    push ;
  - re-vérification `eligible` + `head_sha == head relu` via `gh pr view`
    (annule si label retiré, draft, fermée, fork ou nouveau commit) ;
  - sinon commit `fix(ci): autofix (tour N)`, push sur la branche PR avec le
    `GITHUB_TOKEN` du job (`core.hooksPath=/dev/null`, `--no-verify`), puis
    `gh workflow run ci.yml --ref <branche> -f pr=<numéro>` (un push fait avec
    `GITHUB_TOKEN` ne déclenche pas `pull_request`, d'où le dispatch explicite).
- **`merge`** (10 min, permissions `contents: write`, `pull-requests: write`,
  `actions: write`) : déclenché si `internal` + `eligible`, `check` `success` et
  verdict `OK`. Re-vérifie `state/isDraft/isCrossRepository/labels/headRefOid`
  via `gh pr view` (annule sans merger si label retiré, draft, fermée, fork ou
  head différent de celui relu), puis `gh pr merge --squash --delete-branch
  --match-head-commit "$EXPECTED_HEAD"`,
  vérification de l'état `MERGED`, puis `gh workflow run deploy.yml --ref main`
  (un merge fait avec `GITHUB_TOKEN` ne déclenche pas `push main` ; un merge
  humain sur GitHub déclenche lui le `push main` normal, sans double deploy).

Le label **`automerge`** est la porte d'entrée humaine : il active la boucle de
correction et l'auto-merge. Le retirer, passer la PR en draft ou merger soi-même
reste possible à tout moment.

### `deploy.yml` — déploiement de `main` (`push main`, `workflow_dispatch`)

Concurrence dédiée `deploy-main`, `cancel-in-progress: false` : un deploy en
attente n'est jamais évincé par une PR. Job `deploy` (75 min) sur
`[self-hosted, linux, x64, hyper]`, `contents: read`, `NH_OS_FLAKE`/`NH_FLAKE` =
`$GITHUB_WORKSPACE`, PATH explicite logikdev.

1. **Garde-fou sauvegardes/drills** (`scripts/ci-deploy-hyper.sh`) : liste les
   timers actifs `restic-backups-*.timer`, `pgbackrest-*.timer`,
   `restic-verify.timer`, `postgres-restore-drill.timer`, les arrête, pose des
   traps `EXIT`, `INT` et `TERM` qui les réarment (succès, échec, timeout ou
   annulation), puis attend que les
   unités `restic-backups-*.service`, `pgbackrest-*.service`,
   `restic-verify.service` et `postgres-restore-drill.service` ne soient plus
   `running`/`activating` (borne `CI_DEPLOY_TIMEOUT_SECONDS`, défaut 1800 s,
   `CI_DEPLOY_POLL_SECONDS`, défaut 30 s). Au-delà : échec propre sans lancer
   le deploy. Un switch pendant un backup annule les jobs de démarrage des
   services applicatifs (cf. [`backups.md`](backups.md)).
2. **Activation** : `homelab-deploy --skip-sync` (lance `nix flake check` puis
   `nh os switch` local sur hyper).
3. **Notification ntfy** (`if: always()`) sur le topic `homelab-alerts`, avec
   un lien vers le run (`homelab-tools ntfy publish`).

## Réglages GitHub (geste humain)

Le dépôt doit être réglé une fois pour toutes côté GitHub ; le script
`scripts/github-bootstrap.sh` (wizard) guide la création des PAT, l'écriture
des secrets agenix et l'application de la protection de `main` par l'API. Les
étapes manuelles équivalentes :

1. **PAT admin `github-homelab-token`** (`Settings → Developer settings →
   Personal access tokens → Fine-grained tokens`) : resource owner `Logik-Dev`,
   dépôt `Logik-Dev/nixos-config`, `Administration: Read and write`,
   `Issues: Read and write`, `Pull requests: Read and write`, `Contents: Read`.
2. **PAT agent `github-agent-token`** : même dépôt, `Pull requests: Read and
   write`, `Contents: Read`, **pas** `Administration`.
3. **Protection de `main`** (`Settings → Branches`) : pull request obligatoire
   (0 approbation requise), status check requis `check` (strict), historique
   linéaire, squash-only (merge commit et rebase désactivés), push direct /
   force-push / suppression interdits (`enforce_admins` activé).
4. **Label `automerge`** : créé par le wizard (ou à la main via
   `gh label create automerge`), puis posé manuellement sur les PR qu'on
   autorise à la boucle et au merge automatique.
5. **Template de PR** : `.github/pull_request_template.md` (résumé, doc/
   `SUMMARY.md`, lien semis, checklist, label `automerge`).
6. **Merge** : l'humain peut toujours merger en squash sur GitHub ; sinon la CI
   merge si label `automerge` + `check` vert + verdict reviewer `OK`.

Vérification :

```sh
# Le push direct sur main doit être refusé (branch protection)
git push origin main   # -> refusé

# Protection lisible via l'API (remplacer <PAT> par github-homelab-token)
curl -fsS -H "Authorization: Bearer <PAT>" \
  https://api.github.com/repos/Logik-Dev/nixos-config/branches/main/protection
```

## Agents OpenCode : worktree, `gh` et pipeline PR

- Les réglages OpenCode V2 sont partagés dans
  `modules/features/dev/_opencode-settings.nix` (home-manager de logikdev et
  config du runner `github-pr`). Les permissions sont **par agent** : `git
  commit*`, `git push*` et `gh pr create*` sont en `ask` globalement et
  autorisés pour le seul agent `ops` (hyper). `gh pr merge*`, `sudo`, `nh`,
  `nixos-rebuild`, `homelab-deploy`, `systemctl`, `rm`, `git reset --hard*`,
  `git clean*` restent en `ask`, et les commandes disque destructrices en
  `deny`.
- `reviewer` est en lecture seule (`shell`, `edit`, `webfetch`, `websearch`,
  `subagent`, `question`, `external_directory` refusés), en variante `high`
  avec `steps = 16` (plafond d'itérations de la revue CI) ; `fixer` (nouveau)
  peut seulement éditer dans le workspace (`shell`, `external_directory`,
  `webfetch`, `websearch`, `subagent`, `question` refusés) : il n'exécute
  aucune commande, et le job `check` suivant vérifie `nix fmt` et
  `nix flake check`. Les chemins `.github/**`,
  `secrets/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `flake.nix`,
  `modules/hosts/*/configuration.nix`, `modules/hosts/*/home.nix`,
  `modules/features/security/**` et `modules/features/dev/{github-runner,_opencode-settings,opencode-remote,opencode,github-token,github}.nix`
  sont interdits par le prompt et le garde-fou.
- `gh` est installé partout via `dev`, mais `GH_TOKEN` vient de
  `github-agent-token` sur hyper et m4 uniquement (module `github-token`,
  posé explicitement par `programs.fish.shellInit` pour fish et par
  `programs.nushell.extraConfig` pour Nushell, que le terminal lance hors
  fish). Le git reste sur les clés SSH existantes : deploy key
  `github-deploy-key` de hyper et clé de compte de m4.
- L'agent `ops` de hyper porte le flux git/PR : clone principal sur `main`
  propre, worktree `.worktrees/<slug>` sur `feat/<slug>`, commit, push de la
  branche, `gh pr create`. Il ne pose pas le label `automerge` lui-même et ne
  merge pas manuellement : le label est un geste humain, puis la CI applique la
  boucle et le merge conditionnel. Après merge : `git pull --ff-only`,
  suppression du worktree et de la branche. Le `reviewer` local reste pour les
  plans.
- Le titre de PR porte le message final : le squash GitHub crée un commit neuf
  et le message du commit local ne survit pas. Le plan de travail / spec est
  mis à jour dans la même PR.

## Usine à tickets

L'usine à tickets (`factory`, non encore implémentée) ne lance plus
`homelab-deploy`/`nh` en local. Elle exécute les tickets dans des worktrees
git, assemble un lot sur une branche, la pousse, ouvre une PR, attend `check`
vert, puis s'arrête : la PR est mergée sur GitHub par l'humain ou
automatiquement par la CI si elle porte le label `automerge` et que le verdict
du reviewer est `OK` ; le job `deploy` active ensuite hyper. Le design aligné
est `.agents/specs/2026-12-14-usine-a-tickets-design.md`.

## Runbook : rollback

### Annuler une feature : revert d'un commit

Une feature mergée = un commit squash sur `main`. Sur `main` protégée, le
revert passe par une PR (comme une feature) :

```sh
# Dans un worktree de revert (ou via le bouton « Revert » de GitHub, qui crée une PR)
git fetch origin main
git worktree add .worktrees/revert-feature -b revert/<slug> origin/main
cd .worktrees/revert-feature
git revert <sha-du-commit-squash>
git push -u origin revert/<slug>
gh pr create --base main --head revert/<slug> \
  --title "revert: annuler <feature>" --body "Revert de <sha>."
```

Le job `check` tourne sur la PR de revert ; le merge (humain ou label
`automerge` + verdict `OK`) redéploie hyper sans la feature. Un conflit
(feature suivante qui utilisait le même code) se résout dans le worktree ou en
revert manuel commit par commit.

### Rollback de génération NixOS (urgence, avant tout revert)

Si le déploiement a cassé hyper et qu'il faut restaurer le service tout de
suite, avant de réparer `main` :

```sh
# Sur hyper
sudo nixos-rebuild switch --rollback      # génération précédente immédiatement
sudo nixos-rebuild list-generations       # identifier une génération plus ancienne
# ou, si l'activation échoue : nixos-rebuild boot --rollback puis reboot
```

Un rollback de génération ne modifie **ni `main` ni git** : il faut ensuite
ouvrir une PR de revert (ci-dessus) pour que le prochain `deploy` ne
réintroduise pas la régression. Il ne défait pas non plus les migrations de
données (bases, répertoires) : vérifier la compatibilité avant.

En dépannage uniquement (CI indisponible), l'activation manuelle reste possible
depuis un checkout :

```sh
# Depuis m4 (hyper est bâti à distance)
homelab-deploy hyper

# En local sur hyper (NE PAS oublier le wrapper setuid)
NH_OS_FLAKE=$PWD NH_FLAKE=$PWD PATH=/run/wrappers/bin:$PATH \
  homelab-deploy --skip-sync
```

## Vérification de bout en bout

Pour valider la pipeline (ticket T-0026) :

1. déployer hyper et m4 ; vérifier dans GitHub que les runners `hyper` et
   `hyper-pr` sont online avec leurs labels exacts ;
2. ouvrir une PR d'essai (modif doc mineure, branche interne) sans label
   `automerge` : `check` et `review` tournent sur `hyper-pr`, le commentaire
   contient un verdict, aucun `fix`/`merge` ne tourne et la PR reste ouverte ;
3. pousser un commit qui casse `nix flake check` : `check` rouge et merge
   bloqué par la protection (sans label) ;
4. ajouter le label `automerge` sur une PR verte : `review` `VERDICT: OK` →
   `merge` squash, suppression de branche, `deploy.yml` dispatche, hyper est
   activé et la notification ntfy de succès arrive ; si la revue rend `FIX`,
   vérifier le commit `fix(ci): autofix (tour 1)` et le nouveau tour ;
5. ouvrir une PR de revert du commit squash, la merger : hyper est redéployé et
   la feature disparaît.

## Dépannage

| Symptôme | Cause probable / action |
|---|---|
| Runner absent de GitHub | `systemctl status github-runner-hyper github-runner-hyper-pr`, token invalide/expiré, `journalctl -u github-runner-hyper-pr` ; après rotation du PAT admin, redémarrer les unités (elles ne sont pas redémarrées par un switch). |
| Job `check` ne trouve pas `nix`/`git`/`gh` | Vérifier le `path` du module (bash, git, tar/gzip, coreutils) et `extraPackages` du runner `hyper-pr` (`nix`, `gh`, `opencode`, `jq`, `gawk`, grep/sed/findutils) ; `git` vient du `path`, `nix` et `gh` d'`extraPackages`. |
| Job `review` en échec ou sans commentaire | Regarder le log du job ; vérifier `/etc/github-pr/opencode/opencode.json`, que `/run/agenix/opencode-auth` est lisible par `github-pr` (`sudo -u github-pr test -r`), que la base SQLite contient bien les credentials (`sudo -u github-pr env HOME=/var/lib/github-pr XDG_CONFIG_HOME=/etc/github-pr opencode auth list`) et que `/var/lib/github-pr` est inscriptible (`ReadWritePaths`). Un `preStart` en échec empêche le runner de démarrer : lire `journalctl -u github-runner-hyper-pr`. Un crash de `opencode` poste un commentaire `UNKNOWN` puis fait échouer le job. |
| `review` rend `UNKNOWN` | Le modèle n'a pas terminé par une ligne unique `VERDICT: OK`/`VERDICT: FIX` : relire le commentaire, relancer la PR ou corriger le prompt ; ni fix ni merge automatique. Un diff vide après filtrage rend `OK` sans appel modèle. |
| `review` conclut trop vite ou rate un bug | Le diff est filtré (`docs/`, `.agents/`, `secrets/`, `AGENTS.md`, template PR exclus) et les lectures sont limitées au diff et à ses dépendances directes ; `reviewer` est plafonné à `steps = 16` et 30 min. Ajuster le prompt ou les exclusions si un fichier utile a disparu du diff. |
| `fix` ne pousse rien | Voir le commentaire PR : plafond de 3 tours, diff vide, chemin interdit (`.github/**`, `secrets/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `flake.nix`, `modules/hosts/*/{configuration,home}.nix`, `modules/features/security/**`, `modules/features/dev/{github-runner,_opencode-settings,opencode-remote,opencode,github-token,github}.nix`) ou PR devenue non éligible (label retiré/draft/head modifié) ; corriger à la main. |
| `merge` n'a pas déclenché le deploy | Vérifier le job `merge` (dispatch `deploy.yml` sur `main`), et que le label `automerge` était présent ainsi que `check` vert + verdict `OK`. |
| `deploy` en échec avant activation | Garde-fou backups/drills actif depuis plus de 30 min, ou `homelab-deploy`/`nix flake check` en échec : lire le log du run et le ntfy d'échec ; les timers sont réarmés par le trap du script. |
| `push main` refusé | Attendu : `main` est protégée. Passer par une branche + PR. |
| Le workspace de job contient des restes | Les workdirs `/var/lib/github-runner-work/{hyper,hyper-pr}` (StateDirectory) sont vidés par le script `unconfigure` du module au (re)démarrage du service ; `actions/checkout` remet le checkout à plat à chaque job. |
