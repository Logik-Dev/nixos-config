---
name: Capture an idea in the corpus
description: Use when capturing one sentence as a new idea in the corpus - draft, confirm, commit and push; not for maturation, specs or Kaneo tickets
---

# Corpus capture — one sentence to an idea

The **corpus** lives in `~/Homelab/corpus` (private repo `Logik-Dev/corpus`,
clones on m4 and hyper). If it is missing, stop and say so. Read its
`AGENTS.md`. It is a repository of Markdown sheets with no executable code.

Run every command from the corpus directory:

```bash
cd ~/Homelab/corpus && …
```

## Capture

From the user's sentence, draft:

- a short title (`<titre court>`);
- the note **verbatim** (the user's sentence, not a rewrite);
- `--projet <slug>` and `--tag <tag>` when they are clear from the sentence;
- `--suite-de I-nnnn` only when the need extends an existing idea.

Show the full draft and wait for an explicit confirmation. Never run the
command before the user says yes. Then:

```bash
cd ~/Homelab/corpus && corpus new "<titre court>" --note "<phrase verbatim>" \
  [--projet <slug>] [--tag <tag>] [--suite-de I-nnnn]
```

The CLI writes and commits `I-nnnn` locally and prints `I-nnnn<TAB>path`.
Report the id and path.

## Publish

The corpus working copy must be clean: if `git status --short` is non-empty
before capture, report the dirt and stop — never commit unrelated changes.

After `corpus new`, push:

```bash
cd ~/Homelab/corpus && git push
```

The push stays subject to the global `ask` permission. If the push is rejected
as non-fast-forward: run `git fetch`, then `git pull --rebase`, then push once
more. If it still fails, report the local commit and stop.

## Boundaries and rules

- Never edit files directly; `corpus new` is the only writer.
- Never run `corpus status`, `corpus promote` or `corpus domain`.
- Never create Kaneo tickets or any `tickets/` file.
- Never edit the frontmatter (including `statut`, `date`, `maj`) by hand.
- Do not maturate, promote or split; those are other stages.
