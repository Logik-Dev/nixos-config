# Semis — hub d'idées, specs et tickets pour le workflow agentique

Date : 2026-12-13 · Statut : proposition (à valider)

## Intention

Créer un dépôt privé, versionné et **agent-natif** qui porte le haut du pipeline
de développement : une idée vague y est capturée en une phrase, mûrit par
conversation, devient une spec quand elle est claire, puis se découpe en tickets
traçables jusqu'aux commits. Il devient le hub que la future software factory
orchestrera.

Pourquoi maintenant : le bas du pipeline existe déjà (`multi-agent-plan` a
produit briefs, plans revus, exécutions dans `.agent-plans/`), mais son code a
disparu et tout ce qui précède « tâche validée » vit dans des sessions de chat,
des notes et des `docs/*-plan.md` accumulés. Il manque un espace durable, un
cycle de vie explicite, des liens et un rappel régulier pour que les idées ne
meurent pas en silence.

## Objectifs

- Capturer une idée sans friction, depuis une session desktop ou depuis
  l'iPhone via `opencode-remote`.
- Une fiche par idée, journal daté en ajout seul, statuts explicites.
- L'agent écrit la prose, la CLI tient les invariants (schéma, liens,
  transitions d'état) — le LLM ne décide jamais d'un statut qu'il ne peut pas
  vérifier.
- Promotion idée → spec → tickets avec les portes humaines existantes
  (validation du design, approbation du découpage).
- Traçabilité : idée ↔ spec ↔ ticket ↔ commit, dans les deux sens.
- Digest périodique (ntfy) des idées qui dorment, pour un rythme de revue.
- Survivre à `nixos-config` : le hub est indépendant de l'infra et accueille
  aussi des idées d'applications.
- UI de lecture iPhone en phase 2, en réutilisant de l'existant.

## Non-objectifs (v1)

- Pas de multi-utilisateur ni d'authentification propre : la confidentialité
  est celle du dépôt privé.
- Pas d'UI web (phase 2).
- Pas de CI/CD pour le code applicatif (c'est la factory, plus tard).
- Pas de miroir GitHub Issues (examiné, différé).
- Pas de moteur d'exécution réécrit : les tickets sont du Markdown, l'exécution
  reste aux skills agent et au motif `multi-agent-plan`.
- Pas de base de données, pas de démon.

## Anti-objectifs (échec même si ça marche techniquement)

- Un second inbox qui devient un cimetière : des statuts sans rythme de revue.
- Dupliquer `docs/` ou les plans : deux sources de vérité qui divergent.
- Un outil plus lourd que l'habitude : si capturer coûte plus qu'une phrase,
  le système meurt.
- Une CLI qui fait le travail de réflexion, ou un agent qui écrit des statuts
  invérifiables.

## Contraintes

- Markdown + git/jj ; dépôt privé GitHub `Logik-Dev/semis` ; clones sur m4 et
  hyper sous `~/Homelab/semis`.
- Hyper n'a qu'une deploy key repo-scoped pour `nixos-config` : le hub exige
  une seconde deploy key (write) et un alias SSH dédié.
- `opencode-remote` démarre dans `/home/logikdev/Homelab/Nixos` : une session
  iPhone doit pouvoir cibler le hub (déplacement de session ou répertoire de
  travail).
- `checks.docs-coverage` ne gouverne que `docs/` : le hub est hors périmètre,
  aucun SUMMARY à tenir.
- Les skills OpenCode sont installés déclarativement par `nixos-config`.
- Les outils Rust sont testés (`cargo test`, `cargo clippy`) et vérifiés par
  `nix flake check` ; identifiants en anglais, prose en français.

## Approches examinées

### Forme du produit

| Approche | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|
| **A. Fichiers + CLI, agent-natif** (retenue) | Markdown dans git, CLI Rust à côté de `homelab-tools`, skills OpenCode ; l'agent lit/écrit nativement, zéro DB | Rien à cliquer : la capture passe par une phrase ou une commande |
| B. Web app auto-hébergée | UI mobile immédiate, SQLite, API | Deux sources de vérité possibles, surface de maintenance, sauvegardes |
| C. Étendre `multi-agent-plan` | Le moins cher | Ne crée pas l'espace de maturation durable ; le code n'existe plus |

A est retenue : elle maximise l'automatisation et colle au reste du dépôt. B
reste possible plus tard en lecture par-dessus les mêmes fichiers.

### Emplacement

**Dépôt séparé** (retenu) plutôt que `ideas/` dans `nixos-config` : les idées
survivent à l'infra, le hub peut référencer plusieurs dépôts de projets, et un
commit d'idée ne déclenche ni `nix fmt`, ni `nix flake check`, ni la clôture des
secrets. L'extraction ultérieure d'un dossier interne coûterait une réécriture
d'historique.

### Tickets

**Fichiers Markdown** (retenu) plutôt que GitHub Issues : versionnés, hors
ligne, éditables par l'agent, validés par la CLI. Issues donne gratuitement
l'app mobile et les notifications, mais scinde la source de vérité et dépend du
réseau. Le modèle est déjà prêt pour une projection ultérieure : `T-id` stable,
statut explicite et liste `commits` suffisent à créer/mettre à jour des issues
sans jamais en faire la source de vérité.

### UI iPhone (phase 2)

| Option | Coût | Limite |
|---|---|---|
| App GitHub mobile | nul | UI de dépôt, pas de bibliothèque |
| **lab-doc sur un second corpus** (préférée) | faible, réutilise l'existant | à vérifier : lab-doc suppose `docs/` + SUMMARY + facts |
| mdBook statique | nul | régénération au rebuild, pas de lecture live |
| Silver Bullet | moyen | second écrivain sur les fichiers, service de plus |

Une UI de lecture ne doit rien imposer au format : du Markdown + git rend l'UI
interchangeable. Silver Bullet ne se justifie que si écrire depuis le téléphone
sans passer par l'agent devient un besoin réel.

### Langage de la CLI

**Rust** (retenu) : invariants testables, cohérent avec `homelab-tools` et
`lab-doc`, packagé par le flake du hub. Nushell reste réservé au glue ; Python
est la direction qu'on quitte.

## Le design

### Arborescence du dépôt

```
semis/
├── README.md
├── AGENTS.md              # conventions et workflow pour l'agent
├── ideas/                 # une fiche par idée
├── specs/                 # une spec par idée promue
├── tickets/               # un fichier par ticket
├── archive/               # index de l'historique rapatrié
├── executions/            # artefacts d'exécution importés (plan, meta, progress)
├── crates/semis/          # CLI Rust (clap + serde)
└── flake.nix              # devshell, package, checks
```

Le hub est **auto-suffisant** : sa spec vit dans `specs/`, pas dans un
`.agents/specs/` séparé. Le skill `semis` prime sur le chemin par défaut de
Superpowers (`.agents/specs/`) quand il travaille sur une idée ; les designs
ponctuels non rattachés à une idée (travail d'infra, comme le présent document)
restent dans le `.agents/specs/` du dépôt concerné.

Rendre Superpowers conscient du projet se fait d'abord sans patch : le
`AGENTS.md` du hub déclare la convention (`specs/`, un fichier par spec avec
`S-id`) et les instructions du projet priment sur le skill ; le skill `semis`
verrouille le chemin au moment de la promotion. Si cela se révèle fragile, un
troisième patch de `superpowers.nix` rendra le répertoire configurable
(variable d'environnement ou fichier de config) avec une assertion de dérive
upstream, comme les deux patchs existants. À n'engager que si le besoin est
constaté.

Les identifiants sont stables et séquentiels : `I-0001` (idée), `S-0001`
(spec), `T-0001` (ticket). Les noms de fichiers sont des slugs datés
(`ideas/2026-12-13-hub-idees.md`) : lisibles, jamais renommés. Un fichier de
projet (`projects/<slug>.md`) n'existe pas en v1 : le champ `projet` est un slug
libre ; un registre viendra avec la factory.

Allocation : `max + 1` sur le clone courant, après un `fetch`/rebase si le
dépôt est en retard (`semis new` refuse de créer hors d'une base à jour, sauf
`--offline`). Deux captures simultanées sur m4 et hyper peuvent produire le
même ID dans deux fichiers différents : `semis check` les signale et
`semis renumber` répare (frontmatter **et** toutes les références). Volume
personnel oblige, c'est assumé plutôt qu'un verrou distribué.

### Schéma et machine à états

Frontmatter YAML (plat), corps Markdown.

```yaml
# idée
id: I-0001
titre: Hub d'idées et de specs
statut: graine          # graine | mure | promue | abandonnee
cree: 2026-12-13
maj: 2026-12-13
origine: session        # session | iphone | import
tags: [workflow, factory]
spec: specs/2026-12-20-hub-idees.md
```

```yaml
# spec
id: S-0001
titre: Hub d'idées et de specs
statut: brouillon       # brouillon | validee | en-cours | livree | abandonnee
idee: ideas/2026-12-13-hub-idees.md
date: 2026-12-20
maj: 2026-12-20
origine: session        # session | iphone | import
tickets: [T-0001, T-0002]
```

```yaml
# ticket
id: T-0001
titre: Schéma et validateur
statut: todo            # todo | doing | bloque | fait | abandonne
spec: specs/2026-12-20-hub-idees.md
projet: semis
origine: session        # session | iphone | import
maj: 2026-12-20
depends: [T-0000]
commits: ["9c41763"]
```

```
capture        maturation         promotion           découpage          exécution
« note: … » →  conversation   →    spec signée    →   tickets        →   plan revu
graine      →  mure          →    promue         →   en-cours       →   livree
```

Transitions refusées par la CLI : promouvoir une `graine`, livrer une spec sans
ticket `fait` (avertissement), repasser un ticket `fait` en `todo` sans
`--force`. Le statut ne change **que** par `semis status`.

### Invariants vérifiés (`semis check`)

- frontmatter complet, champs requis, dates valides, `maj >= cree` ;
- statuts dans le vocabulaire et transitions cohérentes ;
- identifiants uniques ;
- liens résolus : `idee ↔ spec ↔ tickets` dans les deux sens ;
- une idée `promue` a une spec, une spec a une idée ;
- dépendances de tickets acycliques et existantes ;
- pas de ticket orphelin ; un ticket `fait` a au moins un commit ;
- avertissements (jamais bloquants) : spec `validee` sans ticket, idée `graine`
  inchangée depuis 14 j, ticket `doing` depuis 7 j.

Pas de mode `--strict` : `check` échoue sur les erreurs structurelles et
n'émet que des avertissements pour la fraîcheur et les états de pipeline. Une
graine qui dort 15 jours est un état normal, pas un build rouge. Le flake check
du hub exécute `semis check`.

### Surface CLI

```
semis new "<titre>" [--tag …] [--origine session|iphone]   # capture, crée I-nnnn
semis list [--statut …] [--tag …] [--projet …]
semis show <id|slug>                                        # chemin + méta
semis promote <I-id>                                        # graine → mure → spec
semis ticket --spec <S-id> --titre "<titre>"                # crée T-nnnn
semis status <id> <statut> [--force]
semis link <T-id> --commit <sha>
semis check
semis digest [--json]                                       # état des files
```

Principe : **l'agent écrit la prose, la CLI possède les invariants**. Toute
mutation d'état et de lien passe par la CLI ; l'agent édite librement le corps
et le journal.

### Workflow d'interaction

**Capture (desktop)** — « note une idée : un hub d'idées qui se transforment en
specs ». L'agent lance `semis new`, recopie la phrase verbatim, ajoute date et
contexte. Aucune question, aucun tri.

**Capture (iPhone)** — app OpenCode → `hyper` via Tailscale, session ouverte
dans `~/Homelab/semis` (déplacement de session). Même geste, même règle.

**Maturation** — « on travaille l'idée I-0012 ». L'agent relit la fiche et son
journal, mène une passe de questions à la `brainstorming`, ajoute une section
datée, met à jour les questions ouvertes. `semis status I-0012 mure` quand
l'utilisateur le dit.

**Promotion** — « fais la spec ». L'agent déroule le rituel `brainstorming`
(approches → doc → approbation) et écrit `specs/YYYY-MM-DD-<slug>.md` avec son
`S-id` — le skill `semis` prime sur le chemin `.agents/specs/` par défaut de
Superpowers. Puis `semis status I-0012 promue`. La spec passe `validee` après
approbation.

**Découpage** — « découpe ». L'agent propose des tickets (critère
d'acceptation, dépendances), l'utilisateur approuve, la CLI les crée. La spec
passe `en-cours` au premier ticket démarré.

**Exécution** — l'agent implémente, `semis link T-nnnn --commit <sha>`, puis
`semis status T-nnnn fait`. Tous les tickets faits → `livree`. Une exécution
multi-étapes réutilise la forme `multi-agent-plan` : `executions/<date>-<slug>/`
avec plan, méta et progression.

**Rythme** — `semis digest` **imprime** texte ou JSON (jamais de réseau) :
graines sans nouvelles depuis 14 j, specs validées sans tickets, tickets `doing`
depuis 7 j. Une unité de `nixos-config` sur hyper le pipe vers
`homelab-tools ntfy publish` : le crate `semis` ne connaît ni ntfy ni
`nixos-config`, et le couplage ne crée aucun cycle.

### Fiche d'idée (forme)

```markdown
---
id: I-0001
…
---

Idée capturée le 2026-12-13 : « … » (verbatim).

## 2026-12-13 — capture
Contexte : …

## 2026-12-18 — maturation
Questions ouvertes : …
Décisions : …

## 2026-12-20 — promotion
Spec : specs/2026-12-20-hub-idees.md
```

Journal **en ajout seul** : on n'efface jamais une trace de raisonnement.

### Intégration à `nixos-config`

Le hub est **autonome** : `nixos-config` ne le prend pas en input de flake et
n'en dépend à aucun moment de l'évaluation.

- Invocation : depuis le clone, `nix run ~/Homelab/semis#semis -- <cmd>` ou
  `result/bin/semis` quand le binaire a déjà été construit. Le skill connaît
  le chemin et cette préférence.
- Skill OpenCode `modules/features/dev/skills/semis/SKILL.md` : déclencheurs
  (« note une idée », « on travaille l'idée », « fais la spec », « découpe »),
  chemin du hub, interdiction de changer un statut sans la CLI, respect des
  portes humaines.
- Agent `semis` dédié sur hyper (prompt propre : travaille dans
  `~/Homelab/semis`, capture = commit immédiat autorisé, push seulement sur
  demande). Les permissions restent **globales** : le bloc `permission` de
  `opencode.nix` n'est pas dupliqué. `ops` reste l'agent par défaut.
- Deploy key : `secrets/hosts/hyper/github-semis-deploy-key.age` (auto-découverte),
  clé publique `secrets/github-hyper-semis-deploy.pub`, enregistrée en write
  sur le dépôt ; alias SSH `github-semis` + `insteadOf` dans
  `modules/hosts/hyper/home.nix` (m4 utilise la clé de compte).
- Synchronisation : étendre `homelab.repoSync` avec `extraRepos` (une unité par
  dépôt) **sans toucher** aux métriques `nixos_config_*` ni à leurs alertes.
- Digest : unité + timer sur hyper, qui exécute `semis digest` puis
  `homelab-tools ntfy publish` (couplage porté par `nixos-config`, pas par le
  crate).
- Sauvegarde : GitHub privé + deux clones suffisent ; pas de source restic.

### Mutations, commits et push

- `semis new` **écrit et committe** : message `idea(I-0007): <titre>`. La CLI
  détecte `.jj` et utilise `jj commit -m`, sinon `git add` + `git commit`. C'est
  ce qui rend la capture en une phrase possible sans approbation de commit.
- Capture robuste : `new` refuse une working copy en retard ou sale (autres
  fichiers modifiés), sauf `--allow-dirty` ; `jj-sync` reste la routine
  d'entrée de session.
- Le **push reste explicite** : l'agent ne pousse jamais sans demande. En fin
  de session, le skill signale les commits locaux en attente
  (`3 commits non poussés`) et propose de pousser.
- Une capture depuis l'iPhone arrive donc dans le clone d'hyper ; m4 la voit
  après un fetch. Entre deux, `semis digest` peut mentionner les commits
  locaux non poussés.

### UI iPhone (phase 2)

Spike à mener avec deux candidats : lancer une seconde instance `lab-doc` sur
`~/Homelab/semis` (lecture live, recherche, Authelia, route Traefik) ou
générer un mdBook statique. Critère de sortie : lecture mobile correcte,
recherche, aucun code spécifique à écrire. `lab-doc` est préféré s'il accepte un
corpus sans `facts` ; sinon mdBook. Aucune décision v1.

### Rapatriement de l'existant

| Source | Destination | Règle |
|---|---|---|
| `docs/*-plan.md` (~15) | `archive/<slug>.md` | Fiche d'index : titre, date, issue, lien vers la page `docs/` et le commit d'origine. Pas de duplication de prose. |
| Plans encore ouverts | `ideas/…` + spec `origine: import` | Créer l'idée à `mure` ou `promue` qui pointe vers le plan existant ; la rédaction nouvelle se fait dans le hub. |
| `.agent-plans/*` (10 runs) | `executions/<date>-<slug>/` | Importer `00-brief`, `04-final-plan`, `meta.json`, `progress.json` ; ignorer les logs. Relier au projet correspondant. |
| `~/.claude/plans/*.md` (4) | `archive/` | Index seulement : plans générés, vraisemblablement dépassés. |
| Ce document (bootstrap) | `specs/2026-12-13-semis-design.md` | Le hub se dogfoode : ce design devient `S-0001`, rattaché à une idée `I-0001` créée pour l'occasion ; l'original reste dans `nixos-config`. |

La classification « livré / en cours / abandonné » de chaque plan est proposée
par l'agent et **validée par l'utilisateur** avant migration.

## Décisions prises ici (à vérifier)

- Nom **`semis`** (la parcelle où l'on sème, avant repiquage : idée → spec →
  dépôt de projet) ; renommable maintenant seulement.
- **Hub autonome** : pas d'input de flake dans `nixos-config`.
- Tickets en fichiers, Issues différées mais projectibles depuis le modèle.
- Historique **indexé** plutôt que déplacé (préserve `docs/`, docs-coverage et
  les liens publiés).
- Un seul skill `semis`, détails dans l'`AGENTS.md` du hub ; agent `semis`
  dédié, permissions globales inchangées.
- **`semis new` committe**, le push reste explicite.
- Superpowers paramétré par l'`AGENTS.md` du hub d'abord ; patch seulement si
  le besoin est constaté.
- CLI Rust avec dépendances `clap`/`serde`/`serde_yaml`, testée.

## Ce qui reste au builder

- Découper le frontmatter : parseur YAML strict ou sous-ensemble plat maison.
- Choisir le format exact du digest et sa cadence.
- Détail du commit jj vs git (working copy propre, message) et du refus
  `--allow-dirty`.
- Trancher la généralisation de `repoSync` (liste vs second module).
- Mener le spike UI de phase 2 et choisir lab-doc ou mdBook.
- Définir le contenu minimal de l'`AGENTS.md` du hub (règles d'écriture,
  vocabulaire, exemples).
- Décider si le hub porte aussi des ADR (décisions d'architecture) ou seulement
  idées/specs/tickets.
