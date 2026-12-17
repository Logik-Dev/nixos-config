---
name: Mature and promote a corpus idea
description: Use when maturing a corpus idea through questions or promoting it to a validated spec and domain sheet - not for capture or Kaneo tickets
---

# Corpus maturation and promotion

The **corpus** lives in `~/Homelab/corpus` (private repo `Logik-Dev/corpus`,
clones on m4 and hyper). If it is missing, stop and say so. Read its
`AGENTS.md`. It is a repository of Markdown sheets with no executable code.

Run every command from the corpus directory:

```bash
cd ~/Homelab/corpus && …
```

## Maturation

When the user wants to work on an idea (`I-nnnn`):

1. Read the idea with `corpus show <I-id>`.
2. Run a question pass with the `brainstorming` skill.
3. Add a `## <date> — maturation` section to the idea log, update the open
   questions, and propose the commit (git commit stays under `ask`).
4. Change the status only on an explicit decision:

```bash
cd ~/Homelab/corpus && corpus status <I-id> mure
```

The pass also covers the domain vocabulary (terms, neighbours, boundaries,
invariants): draft it under `## Domaine` of the future spec, then the sheet
`projects/<projet>/domains/<app>.md` (skill `ddd`).

## Promotion

When the user says "make the spec", run `brainstorming` (approaches → design
doc → approval). **`corpus promote` creates the spec file — never create it by
hand**:

```bash
cd ~/Homelab/corpus && corpus promote <I-id> --projet <slug>
# write the prose INSIDE the created file, then commit
git add projects/<projet>/specs/<fichier>.md && git commit -m "spec(S-nnnn): …"
```

Mark the spec validated only after approval:

```bash
cd ~/Homelab/corpus && corpus status <S-id> validee
```

At validation, materialize the vocabulary: if the domain sheet does not exist,
create it with `corpus domain new <app> --projet <slug>`, move the
`## Domaine` draft there, link the spec (`domaines` in the frontmatter), and
leave the link in the spec. The sheet then becomes authoritative (skill
`ddd`).

## Rules

- Never edit the CLI-managed fields `statut`, `spec` or `idee` by hand: use
  `corpus status` and `corpus promote`.
- The CLI has no command for `domaines` on the spec or for a domain sheet's
  `maj`/terms: make those manual edits where the stage requires them (link the
  spec in `domaines`, bump `maj`, update terms), then run
  `corpus check --root .`.
- Mutating commands require a clean working copy: commit work in progress
  first; `corpus status` and `corpus promote` reject `--allow-dirty`.
- Run `corpus check --root .` after any manual write; `corpus context --here`
  for a project's context.
- Push only on explicit request; report unpushed commits at the end.
- Never create Kaneo tickets or any `tickets/` file.
