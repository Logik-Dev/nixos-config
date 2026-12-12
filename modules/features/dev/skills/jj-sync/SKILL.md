---
name: Synchroniser le dépôt jj
description: Use at the start of a work session, before editing files, or when the repo may be behind/diverged from origin - fetch, rebase and checkpoint with jj
---

# Synchroniser le dépôt jj

Chaque hôte a son propre clone (plus de Syncthing sur le dépôt). Règle d'or :
**fetch avant de travailler, checkpoint avant de changer de sujet.**

## Début de session

```bash
jj git fetch
jj st
jj log -r '@-..main@origin' --no-graph -T 'commit_id.short() ++ " " ++ description.first_line() ++ "\n"'
```

- Rien à afficher : à jour.
- Des commits : rebase la working copy dessus, **seulement si elle est vide** :

```bash
jj log -r @ --no-graph -T 'empty'      # doit afficher true
jj rebase -d main@origin
```

Si la working copy n'est pas vide, ne pas rebaser : committer/checkpointer
d'abord, ou demander. Ne jamais lancer un rebase pendant qu'un agent écrit.

## Checkpoint (remplace `git commit`)

```bash
jj describe -m "type(scope): description"
jj new
```

- Un checkpoint par étape atomique, message en Conventional Commits.
- `jj describe` **réécrit** la description du change courant (aucune perte) ;
  `jj new` ouvre le suivant. C'est plus sûr que `git commit` et ça donne la même
  granularité.
- Ne **jamais** `git commit`, `git push` ou `jj git push` sans demande explicite
  (permission `ask`).

## Publier

```bash
jj bookmark set main -r @-
jj git push --bookmark main
```

- Avant : `jj git fetch` + rebase (une divergence se règle par rebase, jamais par
  force-push).
- Le remote est `git@github.com:Logik-Dev/nixos-config.git` ; `insteadOf` le
  route vers l'alias `github-nixos` (deploy key de l'hôte).
- Un échec `SSH sign failed` signifie que la clé de signature manque
  (`/run/agenix/github-signing-key`) : le signaler, ne pas désactiver la
  signature en douce.
