---
name: Split a corpus spec into Kaneo tickets and close delivery
description: Use when splitting an approved corpus spec into Kaneo tickets or recording spec delivery in the corpus - not for idea capture or maturation
---

# Corpus split — Kaneo tickets and delivery

The **corpus** lives in `~/Homelab/corpus` (private repo `Logik-Dev/corpus`,
clones on m4 and hyper). If it is missing, stop and say so. Read its
`AGENTS.md`. **Kaneo is the single source of truth for tickets**: no
`tickets/` directory or file in the corpus.

Run every corpus/git command from the corpus directory:

```bash
cd ~/Homelab/corpus && …
```

## Splitting a spec

Read the validated spec with `corpus show <S-id>` / `corpus context`.

Propose the tasks (title, acceptance criterion, dependencies) and wait for
approval. Then **create the tasks in Kaneo via the Kaneo MCP**
(`nixos-config` project or the relevant project). Each description contains
the context, acceptance criteria and the spec identifier/path
(`projects/<projet>/specs/<fichier>.md` or `S-nnnn`).

- Never create a `tickets/` directory or ticket file in the corpus.
- **No bulk mutation without explicit agreement**; Kaneo deletions remain
  under `ask` permission.

## After delivery

- `corpus status <S-id> livree` (statuses go through the CLI, never through a
  manual frontmatter edit);
- update the domain sheet in the same work (`maj` and terms);
- `corpus check --root .`.
- A **bug** or an **evolution** observed after delivery → new Kaneo task
  linked to the same spec, never a new spec.
- A **need that changes meaning** → `corpus new "<titre>" --suite-de I-nnnn`,
  then hand off to the `maturate` agent.

## Rules

- Never edit the CLI-managed fields `statut`, `spec` or `idee` by hand: use
  `corpus status` and `corpus promote`.
- The CLI has no command for `domaines` on the spec or for a domain sheet's
  `maj`/terms: make those manual edits where the stage requires them (link the
  spec in `domaines`, bump `maj`, update terms), then run
  `corpus check --root .`.
- Mutating commands require a clean working copy: commit work in progress
  first; `corpus status` rejects `--allow-dirty`.
- Push only on explicit request; report unpushed commits at the end.
