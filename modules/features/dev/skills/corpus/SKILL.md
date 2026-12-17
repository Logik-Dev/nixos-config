---
name: Capture and mature ideas in the corpus
description: Use when capturing an idea, maturing an idea, promoting it to a spec, splitting a spec into Kaneo tickets, or asking where an idea stands - works in the corpus hub with the corpus CLI and Kaneo MCP
---

# Corpus — ideas, specs and Kaneo tickets

The **corpus** lives in `~/Homelab/corpus` (private repo `Logik-Dev/corpus`,
clones on m4 and hyper). It is a repository of Markdown sheets, with no
executable code. If it is missing, stop and say so; do not recreate a structure
elsewhere.

The `corpus` CLI (public repo `corpus-cli`) is installed on m4 and hyper.
It finds the root via `CORPUS_HOME`, `--root`, or by walking up from the current
directory; the commands below are run from `~/Homelab/corpus`.
**Kaneo is the single source of truth for tickets**: no `tickets/` directory or
file in the corpus.

## Capture

When the user says "note an idea: …":

```bash
cd ~/Homelab/corpus
corpus new "<titre court>" --note "<phrase verbatim>" \
  [--projet <slug>] [--tag <tag>] [--suite-de I-nnnn]
```

No questions, no triage. The CLI writes and commits `I-nnnn` locally and
prints `I-nnnn<TAB>path`. For a need that changes meaning, use
`--suite-de I-nnnn` (new idea linked to the old one).

## Maturation

"let's work on idea I-0012": read `corpus show I-0012`, run a question pass
(skill `brainstorming`), add a `## <date> — maturation` section to the log,
update the open questions and commit. Status `mure` only on explicit decision:

```bash
corpus status I-0012 mure
```

The pass also covers the domain vocabulary (terms, neighbors, boundaries,
invariants): draft under `## Domaine` of the future spec, then the sheet
`projects/<projet>/domains/<app>.md` (skill `ddd`).

## Promotion

"make the spec": run `brainstorming` (approaches → doc → approval).
**`corpus promote` creates the file — never create it by hand**:

```bash
corpus promote I-0012 --projet nixos-config
# écrire la prose DANS le fichier créé, puis committer
git add projects/nixos-config/specs/<fichier>.md && git commit -m "spec(S-nnnn): …"
corpus status S-nnnn validee   # seulement après approbation
```

At validation, materialize the vocabulary: `corpus domain new <app> --projet
<slug>` if the sheet does not exist, move the `## Domaine` draft there, link the
spec (`domaines` in the frontmatter), leave the link in the spec. The sheet then
becomes authoritative (skill `ddd`).

## Splitting and execution (Kaneo)

"split": propose the tasks (title, acceptance criterion, dependencies),
wait for approval, then **create the tasks in Kaneo via the Kaneo MCP**
(`nixos-config` project or the relevant project). Each description contains the
context, acceptance criteria and the spec identifier/path
(`projects/<projet>/specs/<fichier>.md` or `S-nnnn`). Never create a ticket file
in the corpus. **No bulk mutation without explicit agreement**;
Kaneo deletions remain under `ask` permission.

After delivery:

- `corpus status <S-id> livree` (statuses go through the CLI, never through a
  manual frontmatter edit);
- update the domain sheet in the same work (`maj` and terms);
- a **bug** or an **evolution** observed → new Kaneo task linked to the same
  spec, never a new spec;
- a **need that changes meaning** → `corpus new "<titre>" --suite-de I-nnnn`,
  then full maturation; the old spec stays delivered, never rewritten.

## Rules

- Never edit `statut`, `spec`, `idee`, `domaines`, `maj` or the frontmatter
  by hand: use `corpus status`, `corpus promote`, `corpus domain …`.
- Mutating commands require a clean working copy: commit work in progress
  first (or `--allow-dirty` knowingly).
- `corpus check --root .` after any manual write; `corpus context --here`
  for a project's context.
- **Push only on explicit request**; report unpushed local commits at the end
  of the session.
