---
name: Capturer et mûrir des idées dans semis
description: Use when capturing an idea, maturing an idea, promoting it to a spec, splitting a spec into tickets, or asking where an idea stands - works in the semis hub with its CLI
---

# Semis — idées, specs, tickets

Le hub est un dépôt autonome : `~/Homelab/semis` (clones m4 et hyper). S'il
manque, s'arrêter et le dire ; ne pas recréer de structure ailleurs.

## Capture

Quand l'utilisateur dit « note une idée : … » :

```bash
cd ~/Homelab/semis
nix run . -- new "<titre court>" --note "<phrase verbatim>"
```

Aucune question, aucun tri. La CLI écrit, committe et affiche `I-nnnn`.
Si `result/bin/semis` existe, l'utiliser directement (plus rapide).

## Maturation

« on travaille l'idée I-0012 » : lire `semis show I-0012`, mener une passe de
questions (skill `brainstorming`), ajouter une section `## <date> — maturation`
au journal, mettre à jour les questions ouvertes. Le statut `mure` seulement sur
décision explicite : `semis status I-0012 mure`.

## Promotion

« fais la spec » : dérouler le rituel `brainstorming` (approches → doc →
approbation). Écrire la spec **dans `specs/`** (jamais `.agents/specs/`), puis :

```bash
semis promote I-0012          # crée S-nnnn et lie l'idée
semis status S-nnnn validee   # seulement après approbation
```

## Découpage et exécution

« découpe » : proposer des tickets (critère d'acceptation, dépendances),
attendre l'approbation, puis :

```bash
semis ticket --spec S-nnnn --titre "…" [--depends T-nnnn]
semis link T-nnnn --commit <sha>
semis status T-nnnn fait
```

## Règles

- Ne jamais éditer `statut`, `spec`, `idee`, `tickets`, `commits` à la main.
- Une commande mutante exige une working copy propre : committer le travail en
  cours avant.
- **Push seulement sur demande explicite** ; signaler les commits locaux non
  poussés en fin de session.
- `semis check` après toute écriture manuelle ; les avertissements de fraîcheur
  ne bloquent pas.
- Invocation : `nix run . --` depuis le hub, ou
  `SEMIS_HOME=~/Homelab/semis semis …`.
