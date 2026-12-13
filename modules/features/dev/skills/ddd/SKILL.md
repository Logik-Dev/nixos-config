---
name: Domaines (DDD léger)
description: Use when starting or coding an application or a feature, or planning one - read and maintain the domain vocabulary in ~/Homelab/semis/domains before writing code
---

# Domaines — DDD léger

Le vocabulaire fait autorité **dans semis**, pas dans le dépôt applicatif :
`~/Homelab/semis/domains/<app>.md` (clones m4 et hyper). Source unique : ne
jamais en copier une version dans le code.

## Quand

Toute tâche qui touche le comportement d'une application (nouveau projet,
fonctionnalité, correction d'une règle métier). Pas pour un changement
purement mécanique (format, bump, doc).

## Avant d'écrire du code

1. Identifier l'application (`semis`, `homelab-tools`, `lab-doc`, …) et lire
   sa fiche : `cd ~/Homelab/semis && nix run . -- domain show <app>`.
2. Si la tâche vient d'un ticket, lire aussi le `## Domaine` de sa spec : le
   vocabulaire du ticket doit être celui de la fiche.
3. Si la fiche n'existe pas, ne pas improviser : la créer pendant la
   conception (`nix run . -- domain new <app>`), remplir les termes avec
   l'humain, puis seulement proposer le code.

## Pendant

- Types, fonctions, modules, commandes et tests prennent leurs noms dans le
  glossaire. Un synonyme est interdit : le terme du glossaire, ou une mise à
  jour du glossaire décidée avec l'humain.
- Un module par contexte délimité ; un contexte ne manipule pas les termes
  d'un autre sans passer par son interface.
- Chaque invariant a le test qui le fige, nommé d'après la règle (le champ
  `test :` de la fiche).
- Un concept manque ? S'arrêter, proposer le terme et sa définition, mettre
  la fiche à jour avant de coder.

## Après

- Mettre la fiche à jour dans le même travail : `maj`, termes ajoutés ou
  redéfinis ; commit dans semis, `nix run . -- check` vert.
- Signaler dans le compte rendu les changements de vocabulaire.

## Non-objectifs

Agrégats, événements, repositories, couches : seulement si le domaine les
justifie. Pas de détection automatique de dérive code ↔ glossaire.
