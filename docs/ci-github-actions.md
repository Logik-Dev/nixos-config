# Pipeline GitHub Actions — PR, revue par agent, déploiement sur main {#ci-github-actions}

Le dépôt est déployé par une pipeline GitHub Actions : une feature part d'un
worktree git, devient une pull request, passe `check` sur le runner
self-hosted de hyper, reçoit un commentaire de revue par un agent OpenCode
(non bloquant), puis est mergée en squash par l'humain. Le `push main` déclenche
le job `deploy` qui active hyper avec `homelab-deploy --skip-sync` et notifie
sur ntfy.

Le job `deploy` est **l'unique chemin d'activation normal** : la seule porte
humaine est le merge de la PR sur GitHub (`gh pr merge` reste en `ask`).

```text
worktree .worktrees/<slug> (branche feat/<slug>)
  └─ commit, nix flake check, git push, gh pr create
       ▼
PR GitHub ── job check  : nix flake check
          └─ job review : opencode run --agent reviewer (commentaire, non bloquant)
       │
       │  revue + squash & merge par l'humain sur GitHub
       ▼
push main ── job deploy : garde-fou backups/drills → homelab-deploy --skip-sync
                         → ntfy succès/échec
```

## Runner self-hosted sur hyper

Le module `modules/features/dev/github-runner.nix` déclare
`services.github-runners.hyper` (activé par `homelab.githubRunner.enable` dans
`modules/hosts/hyper/configuration.nix`) :

| Réglage | Valeur |
|---|---|
| Unité | `github-runner-hyper.service` |
| Utilisateur / groupe | `logikdev` / `users` |
| Workdir dédié | `/var/lib/github-runner-work/hyper` (StateDirectory systemd) |
| Labels exacts | `self-hosted`, `linux`, `x64`, `hyper` |
| Token d'enregistrement | `tokenFile = /run/agenix/github-homelab-token` (PAT fine-grained, jamais dans le store) |
| PATH du service | `/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin` |
| `HOME` du service | `/home/logikdev` (auth OpenCode, profil `gh`/`nh`/`opencode`) |

Le runner exécute les jobs sous `logikdev` et appelle `sudo` (wrapper setuid de
`/run/wrappers/bin`), `nh`, `opencode`, `gh` et `nix`. Le durcissement systemd
par défaut du module nixpkgs est donc retiré (pas de sandbox, comme
`opencode-remote`) : le périmètre de sécurité est le compte `logikdev`. Le
dépôt est privé, mainteneur unique, `main` est protégée et le workflow n'utilise
jamais `pull_request_target` : une PR n'exécute que le code de sa branche via
`nix flake check` sur le runner.

L'unité a `restartIfChanged = false` / `stopIfChanged = false` : un switch
déclenché par le job `deploy` ne tue pas le job en cours. Un changement de la
configuration du runner (token, labels, `workDir`) prend effet au prochain
`sudo systemctl restart github-runner-hyper` ou au reboot.

```sh
# Exploitation (sur hyper)
systemctl status github-runner-hyper
journalctl -u github-runner-hyper -n 100 --no-pager
sudo systemctl restart github-runner-hyper

# Côté GitHub : Settings → Actions → Runners (le runner `hyper` doit être Idle)
```

Le secret `github-homelab-token` est un PAT fine-grained limité au dépôt
`Logik-Dev/nixos-config` :

- `administration: write` — enregistrement du runner self-hosted et réglages de
  protection de `main` ;
- `pull requests: write` — créer/commenter des PR.

Il vit dans `secrets/hosts/hyper/github-homelab-token.age` et
`secrets/hosts/m4/github-homelab-token.age` (owner `logikdev`, mode `0400`),
exposé :

- au runner via `tokenFile` ;
- au service `opencode-remote` via `LoadCredential` (`GH_TOKEN` dans
  l'environnement de l'agent) ;
- aux shells de m4 et hyper via `home.sessionVariables.GH_TOKEN` (lu depuis
  `/run/agenix/github-homelab-token` au démarrage du shell).

Rotation : générer un nouveau PAT sur GitHub (mêmes permissions), puis depuis
le devshell m4 :

```sh
# Le secret doit contenir une seule ligne, sans newline final.
agenix edit -i /chemin/vers/token.txt -f secrets/hosts/hyper/github-homelab-token.age
agenix edit -i /chemin/vers/token.txt -f secrets/hosts/m4/github-homelab-token.age
agenix rekey -a
git add secrets/hosts/hyper/github-homelab-token.age secrets/hosts/m4/github-homelab-token.age secrets/rekeyed
```

Puis déployer hyper et m4, et révoquer l'ancien PAT sur GitHub.

## Le workflow `.github/workflows/ci.yml`

### Déclencheurs et concurrence

- `pull_request` → jobs `check` et `review` ;
- `push` sur `main` → job `deploy` ;
- `workflow_dispatch` → job `deploy` uniquement sur `main`.

`concurrency.group: hyper-ci` avec `cancel-in-progress: false` : une seule
exécution à la fois sur le runner (check/revue et deploy ne se chevauchent pas,
un deploy en cours n'est jamais annulé). Tous les jobs tournent sur
`[self-hosted, linux, x64, hyper]`.

### Job `check` (`pull_request`)

`actions/checkout@v4`, puis `nix flake check` dans le checkout
(`NH_OS_FLAKE` et `NH_FLAKE` = `$GITHUB_WORKSPACE`). C'est le status check
`check` requis par la protection de `main`.

### Job `review` (`pull_request`, non bloquant)

Il dépend de `check` (`needs: check`) : sur le runner unique, la revue (~8 min
pour un gros diff) ne doit pas retarder le status check requis. Il tourne sur
le runner de hyper, sans secret Actions supplémentaire : il réutilise
l'authentification OpenCode de `logikdev` (`~/.local/share/opencode/auth.json`)
et le `GITHUB_TOKEN` du job (`permissions: pull-requests: write`) :

1. `gh pr diff > pr.diff` ;
2. `opencode run --standalone --agent reviewer --archived --auto --file pr.diff "<prompt>" > review.md` ;
3. `gh pr comment --body-file review.md`.

`continue-on-error: true` : la revue éclaire l'humain mais ne bloque pas le
merge au démarrage. Elle vise le diff de la PR ; le `reviewer` local reste pour
les plans.

### Job `deploy` (`push main`, `workflow_dispatch` sur `main`)

1. **Garde-fou sauvegardes/drills** : boucle (borne 30 min) tant qu'une unité
   `restic-backups-*.service`, `pgbackrest-*.service`, `restic-verify.service`
   ou `postgres-restore-drill.service` est `running`/`activating`. Un switch
   pendant un backup annule les jobs de démarrage des services applicatifs
   (cf. [`backups.md`](backups.md)) ; au-delà de la borne, échec propre.
2. **Activation** :

   ```sh
   PATH=/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin \
     homelab-deploy --skip-sync
   ```

   avec `NH_OS_FLAKE` / `NH_FLAKE` = `$GITHUB_WORKSPACE`. `homelab-deploy` lance
   `nix flake check` puis `nh os switch` local sur hyper.
3. **Notification ntfy** (`if: always()`), succès ou échec, sur le topic
   `homelab-alerts` avec un lien vers le run (`homelab-tools ntfy publish`).

## Réglages GitHub (geste humain)

Le dépôt doit être réglé une fois pour toutes côté GitHub. Le script
`scripts/github-bootstrap.sh` (wizard) guide la création du PAT, l'écriture des
secrets agenix et l'application de la protection de `main` par l'API GitHub.
Les étapes manuelles équivalentes :

1. **PAT fine-grained** (`Settings → Developer settings → Personal access
   tokens → Fine-grained tokens → Generate new token`) : resource owner
   `Logik-Dev`, seul dépôt `Logik-Dev/nixos-config`, permissions
   `Administration: Read and write`, `Pull requests: Read and write`,
   `Contents: Read` (et `Actions: Read` si `gh run list` est utilisé). Copier le
   token (une seule ligne), l'écrire dans les deux secrets agenix ci-dessus.
2. **Protection de `main`** (`Settings → Branches → Add branch ruleset` ou
   `Add branch protection rule` pour `main`) :
   - pull request obligatoire avant merge (0 approbation requise : le
     mainteneur merge sa propre PR) ;
   - status check requis : `check` ;
   - linear history ;
   - squash-only (désactiver merge commit et rebase dans les options de merge
     du dépôt) ;
   - push direct interdit (`enforce_admins` activé), force-push et suppression
     de `main` interdits.
3. **Template de PR** : `.github/pull_request_template.md` (résumé, doc/
   `SUMMARY.md`, lien semis, checklist). GitHub le propose automatiquement à
   l'ouverture d'une PR.
4. **Merge** : toujours par l'humain sur GitHub, en **squash & merge**. L'agent
   ne merge pas (`gh pr merge*` en `ask`).

Vérification :

```sh
# Le push direct sur main doit être refusé (branch protection)
git push origin main   # -> refusé (non-fast-forward / protection)

# Protection lisible via l'API (remplacer <PAT> par github-homelab-token)
curl -fsS -H "Authorization: Bearer <PAT>" \
  https://api.github.com/repos/Logik-Dev/nixos-config/branches/main/protection
```

## Agents OpenCode : worktree, `gh` et pipeline PR

- `gh` est installé sur hyper et m4 (module `github`, importé par `dev`) ;
  `GH_TOKEN` vient de `github-homelab-token` (agenix), jamais du store.
- Le git reste sur les clés SSH existantes : deploy key `github-deploy-key` de
  hyper (repo-scoped write) et clé de compte de m4.
- Permissions (`modules/features/dev/opencode.nix`, globales) : `git commit*`,
  `git push*` et `gh pr create*` sont en `allow` ; `gh pr merge*`,
  `git reset --hard*` et `git clean*` restent en `ask`. `sudo`, `nh`,
  `nixos-rebuild`, `homelab-deploy`, `systemctl` restent en `ask`, et les
  commandes disque destructrices en `deny`.
- L'agent `ops` de hyper porte tout le flux git/PR : clone principal sur `main`
  propre, worktree `.worktrees/<slug>` sur `feat/<slug>`, commit, push de la
  branche, `gh pr create`, puis après merge `git pull --ff-only` et suppression
  du worktree et de la branche. Plus d'agent `shipper` ; le `reviewer` local
  reste pour les plans (la revue du diff d'une PR est le job CI `review`).
- Le titre de PR porte le message final : le squash GitHub crée un commit neuf
  et le message du commit local ne survit pas. Le plan de travail / spec est
  mis à jour dans la même PR.

## Usine à tickets

L'usine à tickets (`factory`, non encore implémentée) ne lance plus
`homelab-deploy`/`nh` en local. Elle exécute les tickets dans des worktrees
git, assemble un lot sur une branche, la pousse, ouvre une PR, attend `check`
vert, puis s'arrête : la PR est mergée sur GitHub par l'humain et le job
`deploy` active hyper. Le design aligné est
`.agents/specs/2026-12-14-usine-a-tickets-design.md`.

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

Le job `check` tourne sur la PR de revert ; l'humain la merge en squash ; le
`push main` redéploie hyper sans la feature. Un conflit (feature suivante qui
utilisait le même code) se résout dans le worktree ou en revert manuel commit
par commit.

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

1. ouvrir une PR d'essai (par ex. une correction de doc) : les jobs `check` et
   `review` doivent tourner sur `hyper` et le commentaire de revue apparaître ;
2. pousser un commit qui casse `nix flake check` : `check` rouge, merge bloqué
   par la protection ;
3. revenir à un vert, merger en squash sur GitHub : le job `deploy` s'exécute,
   hyper est activé et la notification ntfy de succès arrive ;
4. ouvrir une PR de revert du commit squash, la merger : hyper est redéployé et
   la feature disparaît.

## Dépannage

| Symptôme | Cause probable / action |
|---|---|
| Runner absent de GitHub | `systemctl status github-runner-hyper`, token invalide/expiré, `journalctl -u github-runner-hyper` ; après rotation du PAT, redémarrer l'unité (elle n'est pas redémarrée par un switch). |
| Job `check` ne trouve pas `nix`/`git` | Vérifier le PATH explicite du service et que le profil home de `logikdev` est déployé (`gh`, `git`, `opencode`). |
| Job `review` sans commentaire | `continue-on-error: true` : la revue est non bloquante ; regarder le log du job et l'auth OpenCode de `logikdev` sur hyper (`opencode auth list`). |
| `deploy` en échec avant activation | Garde-fou backups/drills actif depuis plus de 30 min, ou `homelab-deploy`/`nix flake check` en échec : lire le log du run et le ntfy d'échec. |
| `push main` refusé | Attendu : `main` est protégée. Passer par une branche + PR. |
| Le workspace de job contient des restes | Le workdir `/var/lib/github-runner-work/hyper` est nettoyé au redémarrage du service ; `actions/checkout` remet le checkout à plat à chaque job. |
