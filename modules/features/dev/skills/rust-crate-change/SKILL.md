---
name: Change a Rust crate
description: Use when changing modules/features/tools/homelab-tools or lab-restore - workspace stubs, tests and flake checks
---

# Change a Rust crate

## Workspace

`modules/features/tools/` is a Cargo workspace (`Cargo.toml`/`Cargo.lock` at the
root) with two members: `homelab-tools` and `lab-restore`. **Each
derivation scopes its own `src`** (`_workspace.nix`) and stubs the excluded
member in `postPatch`: cargo rejects a member without a target (`src/lib.rs` or
`[[bin]]`). Editing `lab-restore/` must not change `homelab-tools`'s drvPath
(verified by eval) — if it does, a stub is missing.

- `Cargo.lock` is **committed**.
- The package `fileset` must include `tests/`, otherwise the build's `cargo test`
  sees no test **silently**.
- `checks.homelab-tools` and `checks.lab-restore` alias their packages:
  `nix flake check` compiles **and** tests each crate.
- HTTP test scripts: stub `std::net::TcpListener`, zero dependencies. On
  Darwin, call `set_nonblocking(false)` on the **accepted** socket (it inherits
  `O_NONBLOCK` from the listener, otherwise random `WouldBlock` in parallel
  tests).

## Local loop

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
nix flake check
```

In nvim, neotest-rust runs `cargo nextest run` (not `cargo test`): check a
headless run with `require('neotest').state.status_counts(adapter_id)` —
neotest 5.20 no longer has `state.results`.

## TDD

The crate is the only place in the repo where real TDD (red → green → refactor)
applies. Write the test that fails, make it fail for the right reason, then
implement. Tests in `homelab-tools` (`freeleech-farmer`, `classique-reaper`,
`ntfy`) and `lab-restore` are disguised decisions: a test that changes behavior
must be justified in the commit.

## After

```bash
nix fmt
nix flake check
```

`nix flake check` runs `cargo test` via `checks.homelab-tools` and
`checks.lab-restore`, plus the golden test `restic-metrics.nu` (fake `restic`,
fake `date`).
