---
name: Domains (lightweight DDD)
description: Use when starting or coding an application or a feature, or planning one - read and maintain the domain vocabulary in ~/Homelab/corpus/projects/<projet>/domains before writing code
---

# Domains — lightweight DDD

The vocabulary is authoritative **in the corpus**, not in the application repo:
`~/Homelab/corpus/projects/<projet>/domains/<app>.md` (clones on m4 and hyper).
Single source: never copy a version of it into code.

## When

Any task that touches an application's behavior (new project, feature, fix to a
business rule). Not for a purely mechanical change (formatting, bump, docs).

## Before writing code

1. Identify the application (`corpus`, `homelab-tools`, `nixos-config`, …) and
   read its sheet: `corpus domain show <app>` from `~/Homelab/corpus` (or
   `corpus domain list` for the index).
2. If the task comes from a spec or a Kaneo task, also read the `## Domaine`
   of its spec: the task's vocabulary must match the sheet's.
3. If the sheet does not exist, do not improvise: create it during design
   (`corpus domain new <app> --projet <projet>`), fill in the terms with the
   human, then only propose code.

## During

- Types, functions, modules, commands and tests take their names from the
  glossary. A synonym is forbidden: the glossary term, or an update to the
  glossary decided with the human.
- One module per bounded context; a context does not manipulate another
  context's terms without going through its interface.
- Every invariant has the test that pins it, named after the sheet's rule.

## After

- Update the sheet in the same work: `maj`, added or redefined terms; commit in
  the corpus (`~/Homelab/corpus`), `corpus check` green.
- Report vocabulary changes in the summary.

## Non-goals

Aggregates, events, repositories, layers: only if the domain justifies them. No
automatic code ↔ glossary drift detection.
