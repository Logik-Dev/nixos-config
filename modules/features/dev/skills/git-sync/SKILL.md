---
name: Synchroniser le dépôt git
description: Use at the start of a work session, before editing files, or when the repo may be behind/diverged from origin - fetch, fast-forward or rebase, and checkpoint with git
---

# Synchroniser le dépôt git

Chaque hôte a son propre clone. Règle d'or : **fetch avant de travailler,
checkpoint avant de changer de sujet.**

## Début de session

```bash
git fetch --prune
git status --short --branch
git rev-list --count main..origin/main
```

- `0` et branche `main` propre : à jour.
- En retard, sur `main` avec un arbre propre : avancer en avance rapide :

```bash
git merge --ff-only origin/main
```

- Sur une branche de travail : ne rebaser que si elle est locale et que
  l'arbre est propre ; sinon demander. Ne jamais rebaser pendant qu'un agent
  écrit, ni force-pousser une branche partagée.

## Checkpoint

```bash
git add -A
git commit -m "type(scope): description"
```

- Un commit par étape atomique, message en Conventional Commits.
- Ne **jamais** `git commit`, `git push` ou `git reset --hard` sans demande
  explicite (permission `ask`). Proposer le message et attendre.
- Avant de committer dans Nixos : `nix fmt`.

## Publier

- Push seulement sur demande explicite ; une feature part en branche + PR,
  `main` reste linéaire (squash au merge).
- Le remote Nixos est `git@github.com:Logik-Dev/nixos-config.git` ; sur hyper,
  `insteadOf` le route vers l'alias `github-nixos` (deploy key de l'hôte).
- Un échec `SSH sign failed` signifie que la clé de signature manque
  (`/run/agenix/github-signing-key`) : le signaler, ne pas désactiver la
  signature en douce.
