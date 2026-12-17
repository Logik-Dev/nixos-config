---
name: Synchronize the git repository
description: Use at the start of a work session, before editing files, or when the repo may be behind/diverged from origin - fetch, fast-forward or rebase, and checkpoint with git
---

# Synchronize the git repository

Each host has its own clone. Golden rule: **fetch before working,
checkpoint before changing topic.**

## Start of session

```bash
git fetch --prune
git status --short --branch
git rev-list --count main..origin/main
```

- `0` and clean `main` branch: up to date.
- Behind, on `main` with a clean tree: fast-forward:

```bash
git merge --ff-only origin/main
```

- On a work branch: rebase only if it is local and the tree is clean;
  otherwise ask. Never rebase while an agent is writing, nor force-push a shared
  branch.

## Checkpoint

```bash
git add -A
git commit -m "type(scope): description"
```

- One commit per atomic step, Conventional Commits message.
- **Never** `git commit`, `git push` or `git reset --hard` without an explicit
  request (permission `ask`). Propose the message and wait.
- Before committing in Nixos: `nix fmt`.

## Publish

- Push only on explicit request; a feature goes out as a branch + PR,
  `main` stays linear (squash on merge).
- The Nixos remote is `git@github.com:Logik-Dev/nixos-config.git`; on hyper,
  `insteadOf` routes it to the `github-nixos` alias (host deploy key).
- An `SSH sign failed` failure means the signing key is missing
  (`/run/agenix/github-signing-key`): report it, do not disable signing on the
  sly.
