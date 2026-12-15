# Boucle de revue CI, correction agentique et auto-merge

Date : 2026-12-14 · Statut : approuvée, implémentée dans la PR #2

## Intention

La CI de PR fait aujourd'hui `check` puis un commentaire de revue non
structuré, et s'arrête là. Les constats du reviewer restent à la charge de
l'humain, et les trois passages sur la PR #2 ont montré qu'un commentaire en
prose libre ne permet ni de piloter une boucle ni de décider d'un merge.

On veut une boucle fermée dans GitHub Actions : `check` → `review` avec un
**verdict machine** → si le verdict demande des corrections, un agent `fixer`
corrige dans un checkout de la PR, commite, pousse sur la branche, et la boucle
repart (`check` → `review`) ; quand le verdict est `OK` et `check` vert, la CI
merge en squash **si la PR porte le label `automerge`**. Un humain peut à tout
moment retirer le label, passer la PR en draft ou merger lui-même.

Cette évolution répond aussi aux constats de sécurité du reviewer : le code de
PR et l'agent de revue ne doivent pas tourner avec le compte `logikdev`
(`sudo`, secrets agenix, PAT d'administration). On sépare donc un runner de PR
sandboxé d'un runner de déploiement privilégié.

## Objectifs

- Un verdict de revue déterministe (`OK` / `FIX`), lisible par le workflow, le
  commentaire et l'humain.
- Une boucle automatique bornée : `fix` uniquement sur PR interne, non draft,
  label `automerge` présent, plafond de 3 commits d'autofix.
- Auto-merge squash uniquement quand `check` est vert et que le verdict est
  `OK`, sur PR portant `automerge` ; le merge déclenche le déploiement de
  `main` et la notification ntfy.
- Isoler les jobs de PR (`check`, `review`, `fix`, `merge`) dans un runner
  dédié sans `sudo`, sans accès au home de `logikdev`, sans accès aux secrets
  d'administration ni aux outils de déploiement.
- Corriger les constats de revue restants : checkout du `review`, timeouts,
  concurrence séparée, `workDir` dérivé du nom, bootstrap atomique et
  `git add` avant rekey, permissions par agent, `GH_TOKEN` hors sonicmaster,
  fenêtre de course du garde-fou backups.

## Non-objectifs (v1)

- Pas de merge automatique hors label `automerge` : le label est la porte
  d'entrée humaine, posée explicitement sur la PR.
- Pas de génération d'un jeton GitHub longue durée pour les Actions : on reste
  sur le `GITHUB_TOKEN` par job (permissions minimales) et `workflow_dispatch`
  comme ré-entrée de boucle.
- Pas de corrections par l'agent au-delà de 3 tours automatiques : au-delà, un
  commentaire demande l'intervention humaine et la boucle s'arrête.
- Pas de refonte de la factory (`usine à tickets`) au-delà de l'alignement de
  sa spec avec l'auto-merge conditionnel.
- Pas de changement du runner de déploiement ni de `homelab-deploy`.

## Anti-objectifs

- Donner à un agent qui lit un diff de PR non fiable l'accès à `sudo`, aux
  secrets agenix ou au PAT d'administration.
- Laisser la boucle tourner indéfiniment ou automatiser un merge sans `check`
  vert ni verdict `OK`.
- Utiliser un PAT dans les secrets Actions ou `pull_request_target`.
- Laisser un job bloquer la file jusqu'au timeout GitHub par défaut (6 h).
- Faire de `gh pr merge = ask` une barrière de sécurité : la vraie barrière est
  l'isolation du runner et la protection de `main`.

## Contraintes

- `GITHUB_TOKEN` est minimal et éphémère, mais un push ou un merge fait avec
  lui ne déclenche pas les événements `push`/`pull_request` (sauf
  `workflow_dispatch`). La boucle doit donc rappeler explicitement `ci.yml` sur
  la branche de PR, et le merge automatique doit rappeler `deploy.yml` sur
  `main`.
- `main` reste protégée : PR obligatoire, status check `check` requis,
  historique linéaire, squash-only, push direct/force-push/suppression
  interdits, admins inclus.
- Un runner GitHub Actions exécute un job à la fois ; deux services runners
  distincts (PR et deploy) permettent néanmoins des jobs simultanés. Le code
  de PR ne doit jamais être exécuté sur le runner privilégié.
- Le dépôt est privé et mono-mainteneur : une PR vient d'une branche interne,
  jamais d'un fork (garde-fou explicite quand même).
- OpenCode V2 supporte les permissions ordonnées globales et par agent
  (`permissions: [{action, resource, effect}]`), avec la **dernière règle qui
  matche** qui l'emporte (règles larges avant exceptions) ; `--auto` n'approuve
  jamais un `deny`.
- Un nouveau fichier doit être `git add`-é avant `nix flake check` (l'arbre du
  flake est git) ; agenix ne découvre que les secrets suivis dans l'arbre git.
- `services.github-runners` utilise `tokenFile` lu par `ExecStartPre` en root
  avant de passer au service : un user dédié peut donc être enregistré avec le
  secret admin sans le lire lui-même.

## Approches examinées

| Approche | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|
| **A. Boucle dans GitHub Actions** (retenue) | visible dans l'onglet Actions, chaque tour = commit + commentaire ; auto-merge et déploiement enchaînés ; isolation par runner | workflow plus riche, runner de PR séparé et auth OpenCode à fournir |
| B. Boucle pilotée depuis hyper (driver/script) | réutilise le clone et `opencode run` local ; runner PR moins sollicité | second orchestrateur à maintenir, boucle peu visible dans GitHub, concurrence avec les sessions `ops` |

**A retenue** : c'est la demande explicite, et elle garde la protection de
`main` comme garde-fou unique du merge. La condition d'isolation du runner PR
est un user système dédié, sandboxé par le module NixOS des runners.

## Le design

### 1. Deux runners, deux rôles

Le module `modules/features/dev/github-runner.nix` déclare deux runners
enregistrés sur le même dépôt avec le même PAT d'enregistrement
(`github-homelab-token`, lu par l'`ExecStartPre` root, jamais exposé au user) :

| Runner | User / labels | Rôle | Durcissement |
|---|---|---|---|
| `hyper` (existant) | `logikdev`, labels `self-hosted,linux,x64,hyper` | `deploy` uniquement (`push main`, `workflow_dispatch` sur `main`) | durcissement retiré (accès `sudo`/nix/home de logikdev), `restartIfChanged=false` |
| `hyper-pr` (nouveau) | user système dédié `github-pr` (groupe `github-pr`, home `/var/lib/github-pr`), labels `self-hosted,linux,x64,hyper-pr` | `check`, `review`, `fix`, `merge` | garde le durcissement du module (ProtectSystem strict, ProtectHome, NoNewPrivileges, PrivateUsers, RestrictNamespaces, etc.) avec les seules exceptions rendues nécessaires par nix/OpenCode |

- Le workdir du runner PR est dans `StateDirectory`
  (`/var/lib/github-runner-work/<name>`) et le défaut de `workDir` est dérivé du
  `name` du runner (plus de `hyper` codé en dur).
- PATH du runner PR : le `path` par défaut du module (`bash`, `coreutils`,
  `git`, `tar`, `gzip`) complété par `extraPackages` (`nix`, `gh`, `opencode`
  2.5.1 du flake/overlay, `jq`, `gawk`, grep/sed/findutils). Pas de
  `/run/wrappers/bin`, pas de `sudo`, `homelab-deploy`, `nh`, `semis`.
- Nix : `github-pr` doit pouvoir utiliser le daemon nix (vérifier
  `nix.settings.allowed-users`/`trusted-users` à l'implémentation) ; le
  checkout et les builds se font via le daemon, sans écriture hors workdir.
- Configuration OpenCode : les réglages partagés de `opencode.nix` sont extraits
  pour générer aussi le JSON lu par `github-pr` (`XDG_CONFIG_HOME` pointant vers
  un fichier `/etc` en lecture seule) ; `default_agent = "ops"` reste une
  surcharge de hyper/logikdev.
- Authentification OpenCode de `github-pr` : nouveau secret agenix
  `opencode-auth` sur hyper (contenu = `opencode auth export`, jamais affiché),
  owner `github-pr` `0400`, importé dans la base SQLite OpenCode V2 de
  `github-pr` au démarrage du runner (`preStart` : déconnexion des credentials
  existantes puis `opencode --standalone auth import`) ; l'ancien lien
  `~/.local/share/opencode/auth.json` est
  retiré par tmpfiles (V2 ne lit plus que SQLite). Le wizard
  `scripts/github-bootstrap.sh` ajoute l'étape de création de ce secret. Le code
  de PR tourne sous le même user et peut donc lire cet auth de modèle (limité
  au fournisseur IA, sans pouvoir GitHub) : c'est le résidu de risque documenté
  de ne pas donner de PAT au runner PR.
- Les deux services ont `restartIfChanged=false` / `stopIfChanged=false` pour
  qu'un switch de déploiement ne tue pas un job en cours.

### 2. Workflows séparés et concurrence

Deux workflows au lieu d'un :

- `.github/workflows/ci.yml` — `pull_request` (`opened`, `synchronize`,
  `reopened`, `labeled`, `unlabeled`, `converted_to_draft`,
  `ready_for_review`) et `workflow_dispatch` avec une entrée `pr` (numéro de
  PR) pour la ré-entrée de boucle. Concurrence par PR :
  `group: ci-pr-<numéro>`, `cancel-in-progress: true` (un nouveau commit annule
  la boucle précédente de la même PR). Permissions par défaut `contents: read`,
  élargies job par job.
- `.github/workflows/deploy.yml` — `push` sur `main` et `workflow_dispatch`.
  Concurrence dédiée `deploy-main`, `cancel-in-progress: false` : un deploy en
  attente n'est jamais évincé par une PR. Tourne sur `[self-hosted, linux, x64,
  hyper]` (runner privilégié), `timeout-minutes: 75` (garde-fou 30 min + build).

`timeout-minutes` explicites : `check` 30, `review` 50 (`opencode` borné à
40 min par `timeout --kill-after=30s 40m` pour laisser poster le commentaire
`UNKNOWN` avant l'échec du job), `fix` 35, `merge` 10, `deploy` 75.

### 3. Verdict de revue structuré

- Le prompt du reviewer impose : constats classés `bloquant` / `important` /
  `mineur`, citations `chemin:ligne`, recommandations actionnables, et en
  **dernière ligne unique** exactement `VERDICT: OK` (aucun constat bloquant ou
  important) ou `VERDICT: FIX` (au moins un bloquant ou important). Les mineurs
  seuls donnent `OK`.
- Le job `review` parse cette dernière ligne :
  - exactement une ligne `VERDICT: (OK|FIX)` → verdict publié en output de job
    et inclus dans le commentaire ;
  - absente ou ambiguë → verdict `UNKNOWN` : pas de fix, pas de merge, commentaire
    explicite pour l'humain.
- Le job `review` fait un `actions/checkout` du head de la PR
  (`persist-credentials: false`) avant la revue : l'agent relit le dépôt au lieu
  du seul `pr.diff` (corrige le constat « pas de checkout »). Le diff et le
  checkout sont à la même révision (`head.sha` / `github.sha`) : avant
  `gh pr diff`, le job relit `headRefOid` et échoue si la tête a changé.
- L'agent `reviewer` reste en lecture seule et reçoit en plus des règles de
  permission `deny` sur `edit`, `shell`, `webfetch`, `websearch` et
  `external_directory` (il ne lit que le workspace de la PR).

### 4. La boucle et ses jobs

Pour une PR interne, non draft :

1. **`check`** (runner PR) : checkout du head, `nix flake check` ; la sortie est
   conservée en artefact `check-log` pour le tour de correction suivant.
2. **`review`** (`needs: check`, si `check` vert) : checkout + `gh pr diff` +
   `opencode run --standalone --agent reviewer --archived --auto --file pr.diff
   ...` → `review.md` ; upload artefact ; commentaire PR ; output `verdict`.
   Si `opencode run` échoue, un commentaire `UNKNOWN` avec le journal tronqué
   est posté puis le job échoue : le job n'est pas un status requis par la
   protection de `main` (seul `check` l'est) et un échec du reviewer bloque
   seulement l'auto-fix et l'auto-merge.
3. **`fix`** (`needs: [check, review]`, `if: always()`, uniquement si label
   `automerge` + PR interne + non draft + (`check` en échec ou verdict `FIX`)) :
   - télécharge `check-log` et/ou `review.md` ;
   - compte les commits d'autofix déjà présents dans la PR (préfixe
     `fix(ci): autofix`) ; si ≥ 3 : commentaire « plafond atteint, intervention
     humaine requise », pas de push, fin de la boucle ;
   - checkout de la branche head (`persist-credentials: false`), lance l'agent
     `fixer` avec les constats/erreurs en pièce jointe ; le prompt lui demande
     de corriger les points bloquants/importants (ou l'échec `nix flake check`),
     de mettre à jour doc/spec si nécessaire et de formater les fichiers, sans
     commande shell (le job `check` suivant vérifie `nix fmt`/`nix flake check`),
     sans commit ni push ;
   - garde-fous déterministes après l'agent : si le diff touche `.github/**`,
     `secrets/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `flake.nix`,
     `modules/hosts/*/configuration.nix`, `modules/hosts/*/home.nix`,
     `modules/features/security/**` ou
     `modules/features/dev/{github-runner,_opencode-settings,opencode-remote,opencode,github-token,github}.nix`
     (renommages compris), ou si le diff est vide → pas de push, commentaire
     explicatif, fin de boucle ;
   - sinon commit `fix(ci): autofix (tour N)` (auteur `github-actions[bot]`),
     push sur la branche PR avec le `GITHUB_TOKEN` du job
     (`contents: write`, pas dans l'environnement de l'agent), puis
     `gh workflow run ci.yml --ref <branche-pr> -f pr=<numéro>` (`actions:
     write`) pour relancer `check` → `review`.
4. **`merge`** (`needs: [check, review]`, `if: always()`, uniquement si `check`
   `success`, verdict `OK`, label `automerge`, PR interne, non draft) :
   - `gh pr merge <pr> --squash --delete-branch` avec le `GITHUB_TOKEN` du job
     (`contents: write`, `pull-requests: write`) ; la protection de `main` reste
     appliquée par GitHub ;
   - après merge effectif, `gh workflow run deploy.yml --ref main` (`actions:
     write`) : le merge fait par `GITHUB_TOKEN` ne déclenche pas `push main` ;
   - l'humain qui merge à la main sur GitHub déclenche lui le `push main`
     normal (pas de double deploy).

L'agent `fixer` (nouveau) : mode `all`, modèle DeepSeek V4.1 Flash (variant
high), `edit` autorisé dans le workspace, `shell` refusé (aucune commande de la
PR exécutée pendant `fix`), `external_directory` et `webfetch`/`websearch`
refusés, `subagent` refusé. Les règles de permission par agent V2 sont utilisées ;
globalement `git commit*`, `git push*`, `gh pr create*` redeviennent `ask` et
sont autorisés pour le seul agent `ops` (corrige l'élargissement à tous les
agents).

### 5. Cloisonnement des permissions et secrets

- SSH reste le transport git des agents ; `gh` utilise un **jeton d'exécution
  distinct** `github-agent-token` (fine-grained : `Pull requests: read/write`,
  `Contents: read` ; **pas** `Administration`). Le PAT admin
  `github-homelab-token` est réservé à l'enregistrement des runners et au
  wizard de bootstrap.
- `GH_TOKEN` des shells et d'`opencode-remote` vient de `github-agent-token`
  sur hyper et m4 uniquement (plus sur sonicmaster). Le runner PR ne reçoit
  aucun des deux PAT.
- Le wizard crée les deux PAT (ou l'humain les crée sur GitHub) et écrit les
  secrets associés ; les secrets `github-agent-token` et `opencode-auth`
  s'ajoutent aux secrets agenix découverts automatiquement.
- Dans les workflows, le `GITHUB_TOKEN` est déclaré au niveau du workflow en
  `contents: read` et élargi au strict nécessaire par job :
  `review` → `pull-requests: write` ; `fix` → `contents: write`,
  `pull-requests: write`, `actions: write` ; `merge` → `contents: write`,
  `pull-requests: write`, `actions: write`. Jamais de PAT dans les secrets
  Actions, jamais `pull_request_target`.
- Les jobs de PR ne s'exécutent que pour
  `github.event.pull_request.head.repo.full_name == github.repository` (ou,
  pour un `workflow_dispatch`, après vérification via l'API que la PR est une
  branche interne).

### 6. Corrections des constats de revue

- `scripts/github-bootstrap.sh` : `git add` des `.age` avant `agenix rekey -a`
  (et ajout des `secrets/rekeyed`), écriture atomique des `.age` (fichier
  temporaire + `mv`), sauvegarde couverte par le trap (y compris
  `secrets/rekeyed`), rollback des deux hôtes en cas d'échec, échec des
  `PATCH`/`PUT` GitHub ajouté à `SKIPPED` (et pas
  seulement un `warn`), étapes pour `github-agent-token` et `opencode-auth`.
- `deploy.yml` : garde-fou sauvegardes/drills renforcé — arrêt des timers
  `restic-backups-*.timer`, `pgbackrest-*.timer`, `restic-verify.timer`,
  `postgres-restore-drill.timer` avant d'attendre les unités en cours, puis
  réarmement des timers dans un `trap` à la sortie (succès ou échec), pour
  supprimer la fenêtre de course entre le contrôle et l'activation.
- Doc/AGENTS/spec usine à tickets/PR template : nouvelle boucle, verdict,
  label `automerge`, runners, nouveaux secrets, consignes `ops` (ne pose pas
  `automerge` lui-même, ne merge pas manuellement).

## Ce qui reste au builder

- Forme exacte de la config systemd du runner `hyper-pr` : quelles exceptions
  au durcissement du module sont réellement nécessaires pour `nix flake check`,
  `gh` et `opencode run` (à valider sur hyper).
- Syntaxe exacte OpenCode V2 dans `programs.opencode.settings` pour les
  permissions par agent (`permissions` ordonnées) et génération du JSON partagé
  pour `github-pr` ; vérifier avec `opencode debug config`.
- Commande exacte de parse du verdict, gestion des artefacts entre jobs, et
  forme du commentaire de revue (verdict lisible).
- Découpage précis des étapes shell du job `fix` (garde-fous `git diff`, auteur
  du commit, message `fix(ci): autofix (tour N)`) et du `workflow_dispatch`
  (nom du fichier, input `pr`, droit `actions: write`).
- Détail du trap de réarmement des timers dans `deploy.yml` (ne pas redémarrer
  un service de backup en cours, seulement les timers).
- Mise à jour des tickets semis et de la spec usine à tickets (nouveau chemin
  d'auto-merge conditionnel).
- Vérification bout en bout (T-0026) après déploiement de hyper : deux runners
  online, PR d'essai avec label `automerge` → check/review/merge/dispatch
  deploy/ntfy ; cas verdict `FIX` → commit autofix puis nouveau tour ; cas
  plafond 3 tours ; cas `check` rouge sans label (merge bloqué) ; PR de revert.
