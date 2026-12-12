---
name: Using Git Worktrees (jj)
description: Use when starting feature work that needs isolation from the current workspace or before executing a plan - creates an isolated workspace with jj, never a bare git worktree
---

# Using Git Worktrees (jj-native)

Version jj de `using-git-worktrees`. Ce dépôt est un repo **jj colocated** :
`git worktree add` crée un état que jj ne voit pas. La seule isolation valide est
`jj workspace add --colocate`.

**Principe :** détecter d'abord, demander le consentement, puis utiliser jj.
Annonce : « J'utilise using-git-worktrees pour isoler ce travail. »

## Étape 0 — détecter

```bash
jj workspace list
git rev-parse --git-dir
```

- Plus d'un workspace (autre que `default@`) : tu es **déjà isolé**, ne crée
  rien, va à l'étape 2.
- Un seul workspace : tu es dans l'arbre principal. **Demande le consentement**
  (« veux-tu un workspace isolé ? il protège ta copie de travail ») sauf si une
  préférence est déjà déclarée dans AGENTS.md (ici : travail en place par
  défaut).

## Étape 1 — créer le workspace

```bash
mkdir -p .worktrees
git check-ignore -q .worktrees/ || printf '\n.worktrees/\n' >> .gitignore
jj workspace add --colocate .worktrees/<nom> -r @
cd .worktrees/<nom>
```

- `.worktrees/` doit être ignoré **avant** la création, sinon le workspace est
  committé par erreur.
- `--colocate` crée aussi le worktree git correspondant : `git`, `nix flake` et
  `jj` fonctionnent tous dans ce dossier.
- Ne **jamais** utiliser `git worktree add` seul : jj n'a aucune métadonnée du
  workspace, et un `jj workspace list` ne le voit pas.

## Étape 2 — vérifier la base

```bash
nix flake check
git rev-parse HEAD
jj log -r @ --no-graph -T 'change_id ++ "\n"'
```

Si le check échoue, le signaler et demander s'il faut continuer : une base
sale rend toute panne ultérieure ambiguë.

## Étape 3 — travailler

Travaille dans le workspace. Les checkpoints suivent la convention du dépôt :
`jj describe -m "<type>(<scope>): …"` puis `jj new` — jamais `git commit`.

## Étape 4 — terminer

```bash
cd ../..
jj workspace forget <nom>
git worktree remove --force .worktrees/<nom>
```

Si des fichiers y existent sans être commités, le signaler avant de forcer :
`jj workspace forget` seul laisse les fichiers, `git worktree remove --force`
les supprime.

## Référence rapide

| Situation | Action |
|---|---|
| Déjà dans un workspace lié | Ne rien créer (étape 2) |
| Pas de consentement | Travailler en place |
| `.worktrees/` non ignoré | Ajouter au `.gitignore` d'abord |
| Besoin d'un base commit précis | `-r <revset>` sur `jj workspace add` |
| Nettoyage | `jj workspace forget` + `git worktree remove --force` |
