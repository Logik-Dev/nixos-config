# Usine à tickets — exécution parallèle et autonome depuis semis

Date : 2026-12-14 · Statut : approuvée (pipeline CI livrée en PR #2, factory à implémenter)

## Intention

Un ticket semis bien découpé est déjà un brief autonome : contexte, critère
d'acceptation, dépendances. On veut l'exécuter sans qu'un humain tienne une
session ouverte — plusieurs tickets indépendants travaillent en parallèle dans
leurs propres worktrees git, puis une file d'intégration unique assemble un
lot sur une branche, le pousse comme pull request et laisse la CI GitHub
vérifier le lot. La PR est relue par l'agent CI (verdict structuré) et mergée
par l'humain sur GitHub, ou automatiquement par la CI quand elle porte le label
`automerge`, que `check` est vert et que le verdict reviewer est `OK` ; le job
`deploy` de `push main` active ensuite hyper. La factory
n'appelle jamais `nh` ni `homelab-deploy` en local : le workflow CI est
l'unique chemin d'activation.

Deux gains recherchés : **plus vite** (les temps d'exploration se recouvrent) et
**plus autonome** (lancement, intégration et ouverture de PR ne demandent plus
d'arbitrage au fil de l'eau). Ce n'est pas « un agent par étape de réflexion » :
la maturation, la spec et le découpage restent des conversations humaines,
parce qu'un worker en arrière-plan ne peut pas poser de question.

Le précédent `multi-agent-plan` (supprimé au commit `9c41763`) mesure le piège :
4 agents enchaînés pour un petit ticket de référence = 856 539 tokens, 828 s,
3,45 $, dont 99,2 % de coût modèle — et le plan seul pesait 78 %. Une chaîne
d'étapes de réflexion coûte plus cher qu'elle ne fait gagner. Le parallélisme
sur des tickets déjà écrits, lui, ne repaye pas l'exploration.

## Objectifs

- Exécuter un lot de 2–3 tickets indépendants sans session interactive.
- Garantir qu'aucun ticket n'écrase le travail d'un autre : fichiers disjoints,
  un worktree git `.worktrees/<T-id>` et une branche dédiée par ticket.
- Intégrer en série dans une branche de lot : `nix flake check` local → push
  de la branche → `gh pr create`, puis attendre le status check `check` de la
  CI ; jamais d'activation locale.
- Laisser l'humain merger la PR sur GitHub (squash, `main` protégée), ou
  laisser la CI la merger quand elle porte le label `automerge`, que `check` est
  vert et que le verdict reviewer est `OK` ; le `push main` déclenche `deploy`
  (`homelab-deploy --skip-sync` sur hyper) qui active et notifie.
- Clore le cycle semis (`link` + `status fait`, `release` quand plus rien n'est
  ouvert) — par la CLI, jamais à la main — une fois la PR mergée et le deploy
  vert.
- Laisser une trace mesurable par ticket (durée, tokens si disponibles,
  verdict) pour que le gain se vérifie au lieu de s'affirmer.

## Non-objectifs (v1)

- Pas de timer systemd : le lot se lance par `factory run` (manuel ou depuis
  une session). Un timer viendra après deux lots propres.
- Pas d'agents pour la capture, la maturation, la spec ni le découpage.
- Pas de résolution de conflit par un modèle : un conflit d'intégration laisse
  le worktree intact et rend la main.
- Pas de merge automatique hors label `automerge` : la CI ne merge que sur une
  PR portant ce label posé par l'humain, avec `check` vert et verdict reviewer
  `OK` (la boucle autofix est elle aussi limitée par ce label). La factory
  s'arrête au plus près après le check vert de la PR (ou après merge + deploy
  vert en phase 2 pour la clôture).
- Pas de bump de `semis-cli` : la convention `## Fichiers` est de la prose, pas
  un champ du schéma.
- Pas de rattrapage des 18 tickets déjà `fait` : la convention vaut pour les
  tickets créés à partir de maintenant. Un ticket sans `## Fichiers` est
  simplement inéligible (motif affiché).

## Anti-objectifs

- Un second orchestrateur qui rejoue `multi-agent-plan`.
- Trois workers qui écrivent dans le même clone.
- Une activation locale (`nh`, `homelab-deploy`, `nixos-rebuild`) par la
  factory : deux chemins d'activation concurrents avec la CI.
- Un déploiement dont on ne sait pas quel ticket l'a cassé : une PR = un lot
  intégré, vérifié et mergé en un squash.
- `--auto` qui rend le worker capable de déployer, de pousser, de merger, de
  muter un statut semis ou de supprimer.
- Un rapport de worker pris pour un verdict.

## Contraintes

- Chaque hôte a son clone git ; `repo-sync.timer` (10 min) avance `main` en
  `--ff-only` seulement si le clone est sur `main` avec un arbre propre. Les
  worktrees vivent sous `.worktrees/` (gitignoré) : le clone principal reste
  sur `main` propre et peut avancer sans toucher aux lots en cours.
- `opencode run` n'a pas d'option de répertoire : la session prend le cwd → le
  driver `cd` dans le worktree. `--worktree` crée un worktree git à sa façon :
  on ne l'utilise pas, le driver gère lui-même `.worktrees/<T-id>` et sa
  branche pour maîtriser le nettoyage.
- Un nouveau fichier doit être `git add`-é avant `nix flake check` (l'arbre du
  flake est git).
- `main` est protégée (PR obligatoire, status check `check` requis, linéaire,
  squash-only) : la factory ne pousse jamais `main`, seulement sa branche de
  lot (`ci/<lot>` ou `factory/<lot>`) et ouvre une PR.
- Le squash & merge GitHub crée un commit neuf : après merge, le clone
  principal fait `git fetch` + `git merge --ff-only origin/main` et la branche
  de lot est supprimée.
- hyper : 8 cœurs / 62 Go ; trois `nix flake check` simultanés se disputent les
  cœurs (~2× de débit, pas 3×).
- `semis` est le seul mutateur des statuts : le driver passe par la CLI depuis
  le hub, qui doit être propre.
- `--auto` auto-approuve tout ce qui n'est pas explicitement refusé : la
  sécurité vient de la liste de refus du worker, pas de la confiance au modèle.

## Approches examinées

| Approche | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|
| **A. Driver headless** (retenue) | un lot de N tickets tourne sans session ; intégration, PR et verdict déterministes | un outil à maintenir (~300 lignes de nu, pas 1 800 de Python) |
| B. Fan-out depuis une session primaire | zéro code, humain sur la PR | exige une session vive ; un sous-agent ne peut pas poser de question → mêmes ambiguïtés, non traçables |
| C. Sérialisé, overhead coupé | le plus sûr, aucun conflit possible | pas de gain réel (~1,2×) |

**A retenue** : elle seule donne l'autonomie demandée. B reste le mode de
validation de la phase 1 (`--dry-run`) et le repli quand un ticket est trop
ambigu pour un worker.

**Chemin d'activation unique** : la factory ne déploie jamais. Elle s'arrête
après avoir poussé la branche, ouvert la PR et vérifié que `check` est vert.
L'humain relit et merge sur GitHub, ou la CI merge si le label `automerge` est
posé avec verdict reviewer `OK` et `check` vert ; `push main` déclenche le job
`deploy` de `.github/workflows/deploy.yml` (garde-fou sauvegardes +
`homelab-deploy --skip-sync` + notification ntfy). Le découpage du lot (une PR = les tickets intégrés) garde
un bisect net : si le deploy casse, on sait quel lot revert.

**Partage des rôles** : le modèle décide **quoi** écrire ; le script décide
**quand** intégrer, **si** la sortie est acceptable et **quel lot** pousser. Aucun
LLM ne pousse de branche, n'ouvre de PR, ne lance `homelab-deploy` ni ne pose
un statut semis.

## Le design

### Composants

1. **`factory`** — script Nushell (`modules/features/tools/lib/factory.nu`,
   packagé par `writeNuBin` comme `musique-import`), installé sur **hyper
   seulement**. Sous-commandes : `run [--max N] [--dry-run]`, `status`,
   `abort`. Pas d'option `--deploy` : la seule activation est le job CI
   `deploy` de `push main`. Un `factory run` nu intégre, vérifie, pousse la
   branche de lot et ouvre la PR, puis affiche l'URL de la PR et s'arrête
   (phase 1) ou attend merge + deploy pour clore semis (phase 2).
2. **Agent `worker`** — `mode = "all"`, modèle économique, `--standalone`
   (serveur privé : ne partage pas le serveur de l'app iPhone).
3. **Convention `## Fichiers`** — section obligatoire du ticket (chemins
   relatifs, un par ligne) ; la skill `semis` l'exige au découpage.
4. **Journaux** — `.factory/<horodatage>-<T-id>/{prompt.md,report.md,meta.json,worker.log}`
   dans le clone principal, gitignoré. Le worker écrit `report.md` **dans son
   worktree**, que le driver récolte avant `git worktree remove` : pas de
   dépendance à une permission d'écriture hors session.

### Permissions du worker (refus explicites — `--auto` ne les franchit pas)

`homelab-deploy`, `nh`, `nixos-rebuild`, `darwin-rebuild`, `sudo`, `semis`
(tout : le statut appartient au driver), `gh` (la branche/PR appartient au
driver), `systemctl`, `systemd-run`, `podman`, `docker`, `git push`,
`git remote`, `git worktree`, `rm -rf`, `chmod -R`, `chown -R`,
`nix-collect-garbage`, `mkfs*`, `wipefs*`, `parted*`, `sfdisk*`, `sgdisk*`,
`dd *of=/dev/*`, `zpool destroy*`, `zfs destroy*`, `poweroff`, `reboot`.

Autorisé : lire, chercher, éditer le worktree, `nix fmt`, `nix flake check`,
`nix eval`, `git status|diff|add|commit|log`, `journalctl` (lecture).

### Flux d'un lot

1. **Préflight.** Verrou `.factory/lock` posé (s'il existe déjà : refus) ; hub
   propre ; clone principal propre et sur `main` (sinon refus : une session
   humaine écrit) ; `git fetch --prune origin` ; `semis check` ;
   `systemctl --failed` relevé comme **ligne de base**.
2. **Sélection.** Tickets `todo` dont : `depends` tous `fait`, `## Fichiers`
   présent, aucun fichier commun avec un ticket déjà retenu, `projet` =
   `nixos-config`. Ordre : dépendances puis ancienneté, plafonné à `--max`.
3. **Dispatch.** Par ticket : `git worktree add .worktrees/<T-id> -b factory/<lot>-<T-id> main`,
   puis `opencode run --standalone --agent worker --auto --archived --format json
   --title <T-id> "<brief>"` en arrière-plan, `--max` en vol.
4. **Brief.** Ticket + spec + `domains/<app>.md` + AGENTS.md ; n'éditer que les
   fichiers de `## Fichiers` (tout autre fichier indispensable → arrêt et
   signalement), `nix flake check` vert, un commit git unique
   `type(scope): … (<T-id>)`, `report.md` dans le worktree, aucun push, aucun
   déploiement.
5. **Verdict mesuré.** Pour chaque worktree, le driver vérifie lui-même :
   (a) le diff du commit ne touche **que** des chemins de `## Fichiers` (ajouts,
   suppressions et changements de mode compris) ; (b) un seul commit, dont la
   description contient `(<T-id>)` ; (c) `nix flake check` vert, relancé par le
   driver après `git add`. Verdicts : `ok`, `hors-périmètre` (diff hors
   `## Fichiers`), `bloqué` (le worker s'est arrêté, avec sa raison), `sale`
   (dépôt non propre, plusieurs commits). Le rapport du modèle éclaire, il ne
   décide pas.
6. **Intégration et PR.** Créer la branche de lot `factory/<lot>` depuis
   `main` (ou `origin/main` après fetch) dans un worktree d'intégration dédié
   `.worktrees/<lot>`. Pour chaque ticket `ok` : cherry-pick du commit du
   ticket, `nix flake check` vert. Un conflit arrête la file : les commits
   déjà intégrés restent sur la branche, les autres tickets restent `todo`.
   Une fois le lot vert : `git push -u origin factory/<lot>`, puis
   `gh pr create --base main --head factory/<lot>` (corps = liste des tickets,
   liens semis, résultat du check local). Attendre le status check `check` de
   la CI (`gh pr checks <PR> --watch`, borne de 30 min) ; s'il est rouge, la
   PR reste ouverte pour l'humain et le lot est marqué `bloqué`.
7. **Porte humaine et déploiement.** L'humain relit la PR sur GitHub et la
   merge en squash (jamais la factory), ou la CI la merge en squash si le label
   `automerge` est posé et le verdict reviewer est `OK`. `push main` (ou un
   `workflow_dispatch deploy.yml` après un merge CI) déclenche le job `deploy`
   de `.github/workflows/deploy.yml` : garde-fou sauvegardes/drills, puis
   `homelab-deploy --skip-sync` sur le runner self-hosted de hyper, puis ntfy
   succès/échec. La factory n'appelle jamais `nh`/`homelab-deploy` et ne
   fournit aucun chemin d'activation concurrent.
8. **Santé et clôture.** En phase 2, une fois la PR mergée (`gh pr view
   --json mergedAt,mergeCommit`) et le dernier run `deploy` vert sur `main`, le
   driver met à jour le clone principal (`git fetch` + `git merge --ff-only
   origin/main`), lie et clôt les tickets semis (`semis link`, `semis status
   fait`, `release` si plus rien n'est ouvert), supprime les worktrees et les
   branches locales/remotes (`git worktree remove`, `git branch -D`,
   `git push origin --delete`). En phase 1 il s'arrête après la PR et le check
   vert (la clôture semis reste manuelle).
9. **Rapport.** ntfy `semis` : faits, bloqués, URL de la PR, durée ;
   `meta.json` par ticket ; verrou retiré (y compris sur sortie en erreur).

### Verrous et fenêtres

- **`repo-sync`** : le clone principal reste sur `main` propre ; un lot vit
  dans des worktrees. Le verrou `.factory/lock` empêche deux lots concurrents
  d'intégrer en même temps ; `repo-sync.nix` peut continuer à avancer `main` en
  `--ff-only` (la branche de lot est rebasée/créée depuis le `main` courant au
  moment de l'intégration) mais saute son avance si `.factory/lock` existe,
  pour ne pas déplacer la base pendant l'intégration.
- **Sauvegardes** : la fenêtre est protégée par le job `deploy` de la CI, pas
  par la factory (qui n'active rien) : avant `homelab-deploy`, il attend que
  les unités `restic-backups-*`, `pgbackrest-*`, `restic-verify` et
  `postgres-restore-drill` soient au repos (borne de 30 min, échec propre
  au-delà).

### Échec et blocage

- Pas de relance automatique d'un worker (pas de boucle de coût) ; le worktree
  est conservé, le ticket reste `todo` avec une note dans `.factory/`.
- Un conflit d'intégration ou un status check `check` rouge arrête la file :
  la PR reste ouverte pour l'humain, les tickets ne sont pas clôturés.
- Un deploy CI rouge après merge : la PR n'est plus modifiable, l'humain
  revert le commit squash (nouvelle PR de revert) ou rollback la génération
  NixOS ; la clôture semis attend le retour au vert.

## Questions ouvertes (à trancher avant le plan)

1. **Les deux tickets pilotes.** Les 18 tickets du hub sont `fait` et aucun ne
   porte `## Fichiers` : la phase 1 n'a pas d'entrée. Faut-il que tu écrives le
   découpage de deux tickets (porte humaine), et sur quel chantier ?

## Ce qui reste au builder

- L'incantation git exacte de l'intégration (création de la branche de lot,
  cherry-pick des commits de ticket, rebase sur `origin/main`, nettoyage des
  worktrees) — à figer par le test de la phase 1.
- La forme de permissions acceptée par OpenCode 2.5.1 : la config actuelle
  utilise `permission.bash`, les docs V2 parlent de `permissions` par agent.
  Vérifier qu'un refus volontaire (`homelab-deploy`, `semis`, `git push`)
  tient sous `--auto`.
- L'ajout de `.factory/` au `.gitignore` et le format exact de `meta.json`.
- Le plafond `--max` initial (proposition : 2).

## Livraison

1. **Phase 1 — dry-run puis PR.** `factory run --dry-run --max 1` sélectionne et
   briefe sans exécuter ; puis un lot réel de **deux** tickets sans merge : le
   driver pousse la branche, ouvre la PR, attend `check` vert et s'arrête en
   affichant l'URL. L'humain merge ensuite sur GitHub (ou la CI merge avec le
   label `automerge` et un verdict `OK`) et le job `deploy` active hyper. Critère : zéro conflit, zéro intervention non prévue.
2. **Phase 2 — clôture autonome.** Après merge + deploy vert, clôture semis
   automatique, ntfy, nettoyage des worktrees/branches.
3. **Phase 3 — timer** (`factory.timer.enable`, toutes les 30 min) — seulement
   si les deux premiers lots sont propres.
