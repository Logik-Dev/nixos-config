---
name: Capturer et mûrir des idées dans le corpus
description: Use when capturing an idea, maturing an idea, promoting it to a spec, splitting a spec into Kaneo tickets, or asking where an idea stands - works in the corpus hub with the corpus CLI and Kaneo MCP
---

# Corpus — idées, specs et tickets Kaneo

Le **corpus** vit dans `~/Homelab/corpus` (dépôt privé `Logik-Dev/corpus`,
clones m4 et hyper). C'est un dépôt de fiches Markdown, sans code exécutable.
S'il manque, s'arrêter et le dire ; ne pas recréer de structure ailleurs.

La CLI `corpus` (dépôt public `corpus-cli`) est installée sur m4 et hyper.
Elle trouve la racine par `CORPUS_HOME`, `--root`, ou en remontant depuis le
dossier courant ; les commandes ci-dessous se lancent depuis `~/Homelab/corpus`.
**Kaneo est la seule source de vérité des tickets** : aucun dossier ni fichier
`tickets/` dans le corpus.

## Capture

Quand l'utilisateur dit « note une idée : … » :

```bash
cd ~/Homelab/corpus
corpus new "<titre court>" --note "<phrase verbatim>" \
  [--projet <slug>] [--tag <tag>] [--suite-de I-nnnn]
```

Aucune question, aucun tri. La CLI écrit et committe localement `I-nnnn` et
affiche `I-nnnn<TAB>chemin`. Pour un besoin qui change de sens, utiliser
`--suite-de I-nnnn` (nouvelle idée liée à l'ancienne).

## Maturation

« on travaille l'idée I-0012 » : lire `corpus show I-0012`, mener une passe de
questions (skill `brainstorming`), ajouter une section `## <date> — maturation`
au journal, mettre à jour les questions ouvertes et committer. Le statut
`mure` seulement sur décision explicite :

```bash
corpus status I-0012 mure
```

La passe couvre aussi le vocabulaire du domaine (termes, voisins, frontières,
invariants) : brouillon sous `## Domaine` de la future spec, puis fiche
`projects/<projet>/domains/<app>.md` (skill `ddd`).

## Promotion

« fais la spec » : dérouler `brainstorming` (approches → doc → approbation).
**`corpus promote` crée le fichier — ne jamais le créer à la main** :

```bash
corpus promote I-0012 --projet nixos-config
# écrire la prose DANS le fichier créé, puis committer
git add projects/nixos-config/specs/<fichier>.md && git commit -m "spec(S-nnnn): …"
corpus status S-nnnn validee   # seulement après approbation
```

À la validation, matérialiser le vocabulaire : `corpus domain new <app> --projet
<slug>` si la fiche n'existe pas, y déplacer le brouillon `## Domaine`, lier la
spec (`domaines` dans le frontmatter), laisser le lien dans la spec. La fiche
fait ensuite autorité (skill `ddd`).

## Découpage et exécution (Kaneo)

« découpe » : proposer les tâches (titre, critère d'acceptation, dépendances),
attendre l'approbation, puis **créer les tâches dans Kaneo via le MCP Kaneo**
(projet `nixos-config` ou projet concerné). Chaque description contient le
contexte, les critères d'acceptation et l'identifiant/chemin de la spec
(`projects/<projet>/specs/<fichier>.md` ou `S-nnnn`). Ne jamais créer de fichier
de ticket dans le corpus. **Pas de mutation de masse sans accord explicite** ;
les suppressions Kaneo restent en permission `ask`.

Après la livraison :

- `corpus status <S-id> livree` (les statuts passent par la CLI, jamais par une
  édition manuelle du frontmatter) ;
- mettre à jour la fiche de domaine dans le même travail (`maj` et termes) ;
- un **bug** ou une **évolution** constatés → nouvelle tâche Kaneo liée à la
  même spec, jamais une nouvelle spec ;
- un **besoin qui change de sens** → `corpus new "<titre>" --suite-de I-nnnn`,
  puis maturation complète ; l'ancienne spec reste livrée, jamais réécrite.

## Règles

- Ne jamais éditer `statut`, `spec`, `idee`, `domaines`, `maj` ni le frontmatter
  à la main : utiliser `corpus status`, `corpus promote`, `corpus domain …`.
- Les commandes mutantes exigent une working copy propre : committer le travail
  en cours avant (ou `--allow-dirty` en connaissance de cause).
- `corpus check --root .` après toute écriture manuelle ; `corpus context --here`
  pour le contexte d'un projet.
- **Push seulement sur demande explicite** ; signaler les commits locaux non
  poussés en fin de session.
