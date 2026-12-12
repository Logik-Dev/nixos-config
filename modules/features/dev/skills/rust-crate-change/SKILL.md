---
name: Modifier un crate Rust
description: Use when changing modules/features/tools/homelab-tools, lab-doc, lab-core, or the multi-agent-plan orchestrator - workspace stubs, tests and flake checks
---

# Modifier un crate Rust

## Workspace

`modules/features/tools/` est un workspace Cargo (`Cargo.toml`/`Cargo.lock` à la
racine) mais **chaque dérivation scope son `src`** (`_workspace.nix`) et stubbe
les membres exclus en `postPatch` : cargo refuse un membre sans cible
(`src/lib.rs` ou `[[bin]]`). Éditer `lab-doc/` ne doit pas changer le drvPath de
`homelab-tools` (vérifié par eval) — si ça arrive, un stub manque.

- `Cargo.lock` est **commité**.
- Le `fileset` du paquet doit inclure `tests/`, sinon le `cargo test` du build ne
  voit aucun test **en silence**.
- `checks.homelab-tools` aliase le paquet : `nix flake check` compile **et**
  teste le crate.
- Scripts de test HTTP : stub `std::net::TcpListener`, zéro dépendance. Sur
  Darwin, appeler `set_nonblocking(false)` sur le socket **accepté** (il hérite
  `O_NONBLOCK` du listener, sinon `WouldBlock` aléatoire en tests parallèles).

## Boucle locale

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
nix flake check
```

Dans nvim, neotest-rust exécute `cargo nextest run` (pas `cargo test`) : vérifier
un run headless avec `require('neotest').state.status_counts(adapter_id)` —
neotest 5.20 n'a plus `state.results`.

## TDD

Le crate est le seul endroit du dépôt où le vrai TDD (rouge → vert → refactor)
s'applique. Écrire le test qui échoue, le faire échouer pour la bonne raison,
puis implémenter. Les tests de `freeleech-farmer`, `classique-reaper`, `ntfy` et
`lab-doc` sont des décisions déguisées : un test qui change de comportement doit
être justifié dans le commit.

## Après

```bash
nix fmt
nix flake check
```

`nix flake check` lance `cargo test` via `checks.homelab-tools` et le golden test
`restic-metrics.nu` (faux `restic`, faux `date`).
