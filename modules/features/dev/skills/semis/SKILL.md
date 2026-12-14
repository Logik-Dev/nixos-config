---
name: Capturer et mûrir des idées dans semis
description: Use when capturing an idea, maturing an idea, promoting it to a spec, splitting a spec into tickets, or asking where an idea stands - works in the semis hub with its CLI
---

# Semis — idées, specs, tickets

Le **corpus** vit dans `~/Homelab/semis` (clones m4 et hyper) : c'est le hub,
un dépôt autonome de fiches, sans code. S'il manque, s'arrêter et le dire ; ne
pas recréer de structure ailleurs.

L'**outil** est `semis`, la CLI du dépôt public `semis-cli`, installée sur m4 et
hyper. Le corpus est un paramètre : `semis` le trouve par `SEMIS_HOME`,
`--root`, ou en remontant depuis le dossier courant. Les commandes ci-dessous se
lancent depuis le hub.

Le hub épingle une révision de `semis-cli` dans sa flake ; `nixos-config`
épingle la même en input. **Un bump est un ticket unique du hub qui touche les
deux pins** — jamais un effet de bord d'un `nix flake update` global.

## Capture

Quand l'utilisateur dit « note une idée : … » :

```bash
cd ~/Homelab/semis
semis new "<titre court>" --note "<phrase verbatim>"
```

Aucune question, aucun tri. La CLI écrit, committe et affiche `I-nnnn`.

## Maturation

« on travaille l'idée I-0012 » : lire `semis show I-0012`, mener une
passe de questions (skill `brainstorming`), ajouter une section
`## <date> — maturation` au journal, mettre à jour les questions ouvertes. Le
statut `mure` seulement sur décision explicite : `semis status I-0012 mure`.

La passe couvre aussi le vocabulaire du domaine (termes, voisins, frontières,
invariants) : brouillon sous `## Domaine` de la future spec, puis fiche
`domains/<app>.md` (skill `ddd`).

## Promotion

« fais la spec » : dérouler le rituel `brainstorming` (approches → doc →
approbation). **`promote` crée le fichier — ne jamais le créer à la main** :

```bash
semis promote I-0012        # alloue S-nnnn, crée specs/<date>-<slug>.md, lie l'idée
# écrire la prose DANS ce fichier (celui que promote vient de créer)
semis status S-nnnn validee # seulement après approbation
```

À la validation, matérialiser le vocabulaire : `semis domain new <app>`
si la fiche n'existe pas, y déplacer le brouillon `## Domaine`, laisser le lien
dans la spec. La fiche fait ensuite autorité (skill `ddd`).

## Découpage et exécution

« découpe » : proposer des tickets (critère d'acceptation, dépendances),
attendre l'approbation, puis :

```bash
semis ticket --spec S-nnnn --titre "…" [--type bug|evolution|tache] [--depends T-nnnn]
semis link T-nnnn --commit <sha>
semis status T-nnnn fait
semis release S-nnnn        # quand plus rien n'est ouvert
```

Après la livraison :

- un **bug** ou une **évolution** constatés → ticket typé sur la même spec
  (`--type bug|evolution`), jamais une nouvelle spec ; la spec repasse
  `en-cours` toute seule ;
- plus rien d'ouvert → `release S-nnnn` inscrit la livraison et clôt le cycle ;
- un **besoin qui change de sens** → `new "<titre>" --suite-de I-nnnn`, puis
  maturation complète ; l'ancienne spec reste livrée, jamais réécrite ;
- `en-cours` et `livree` ne se posent jamais à la main (`status` les refuse) ;
  un ticket livré est figé, on corrige par un nouveau ticket.

## Règles

- Ne jamais éditer `statut`, `spec`, `idee`, `tickets`, `releases`, `commits`
  ni `suite_de` à la main.
- Une commande mutante exige une working copy propre : committer le travail en
  cours avant.
- **Push seulement sur demande explicite** ; signaler les commits locaux non
  poussés en fin de session.
- `semis check` après toute écriture manuelle ; les avertissements de fraîcheur
  ne bloquent pas.
