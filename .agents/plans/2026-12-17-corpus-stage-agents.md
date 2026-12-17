# Corpus stage agents Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the single `corpus` OpenCode agent and skill with three stage-specific primary agents (`ideas`, `maturate`, `split`) and matching skills, usable from m4 and from the iPhone via the remote OpenCode server on hyper.

**Architecture:** All agents stay declarative in `modules/features/dev/_opencode-settings.nix` (Nix-managed home-manager settings shared by m4/hyper). The house skills bundle in `modules/features/dev/skills/` replaces `corpus/` with three self-contained stage skills; `agent-skills.nix` already copies the whole `skills/` directory into the bundle. Corpus documentation lives in the separate `~/Homelab/corpus` repo; the only host-side requirement is enabling write access on hyper's existing `github-corpus` deploy key in GitHub.

**Tech Stack:** Nix (flake-parts, home-manager), OpenCode V2 JSON config, Markdown skills, corpus CLI, Kaneo MCP, MkDocs corpus docs.

**Spec:** `.agents/specs/2026-12-17-corpus-stage-agents-design.md`

## Global Constraints

- Working directory for all corpus commands: `~/Homelab/corpus` (never `/home/logikdev/...` or `/Users/logikdev/...`); CLI commands are run as `cd ~/Homelab/corpus && corpus …`.
- Never edit `statut`, `spec`, `idee`, `domaines`, `maj` or frontmatter by hand; use `corpus status`, `corpus promote`, `corpus domain …`.
- Global `git commit*` and `git push*` stay `ask`; agent rules only append.
- `ideas` and `maturate` deny `kaneo_*`; `ideas` also denies `edit` `*`.
- Human gates: `mure`, `validee`, `livree` and splitting happen only on explicit decision.
- No ticket files in the corpus; Kaneo is the ticket source of truth.
- New `.md`/`.nix` files must be `git add`ed before `nix flake check`; run `nix fmt` before each Nix repo commit.
- Nix repo branch: `.worktrees/corpus-agents` on `feat/corpus-agents`; Conventional Commits, no push without explicit request.

## Review Focus

- **Dirty corpus working copy:** `corpus new` fails on dirty trees; `ideas` must report dirt and stop rather than commit unrelated user changes.
- **Push rejected as non-fast-forward** (m4 and hyper racing): `ideas` must fetch + `git pull --rebase` once and retry, then report the local commit if still rejected.
- **Prompt path on m4 vs hyper:** any absolute `/home/logikdev/...` path in a new prompt or skill is a bug; must use `~/Homelab/corpus`.
- **Skill leakage across stages:** `corpus-capture` must never mention promotion/Kaneo as an action to take, and `corpus-maturate` must not create Kaneo tickets; each skill description names only its stage.
- **Old `corpus` agent gone everywhere:** `agents` eval on both `logikdev@m4` and `logikdev@hyper` lists `ideas`, `maturate`, `split` and not `corpus`; bundle has no `corpus/` directory.

---

### Task 1: Replace the `corpus` agent with `ideas`, `maturate`, `split`

**Files:**
- Modify: `modules/features/dev/_opencode-settings.nix` (the `corpus = { … };` block under `agents`, around lines 341–381)

**Interfaces:**
- Consumes: existing global permission array in the same file (unchanged).
- Produces: three agent entries `agents.ideas`, `agents.maturate`, `agents.split`, each `mode = "primary"`, `model = "opencode-go/deepseek-v4.1-flash"`, `variant = "high"`, `description`, `system`, and optional `permissions`.

- [ ] **Step 1: Write the three agent entries**

Delete the `corpus = { … }` block. Add in its place, keeping a short French comment consistent with the file style:

`ideas`:
- `description = "Capture a sentence as a corpus idea and push after confirmation.";`
- `mode = "primary"; model = "opencode-go/deepseek-v4.1-flash"; variant = "high";`
- `permissions`: `{ action = "kaneo_*"; resource = "*"; effect = "deny"; }` and `{ action = "edit"; resource = "*"; effect = "deny"; }`.
- `system`: instructs: call the `corpus-capture` skill; work only in `~/Homelab/corpus` (`cd ~/Homelab/corpus` for CLI/git commands); read its `AGENTS.md`; from one sentence draft a short title, the note verbatim, optional `--projet`/`--tag`, `--suite-de I-nnnn` only if the need extends that idea; display the full draft and wait for an explicit yes; on yes run `corpus new`, report `I-nnnn` and path, then `git push`; on non-fast-forward rejection run `git fetch` + `git pull --rebase` once and push again, else report the local commit; if `git status --short` is dirty before `corpus new`, report and stop; never maturate, promote, change status, edit files, or call Kaneo; push permission remains `ask` so the client may prompt again.

`maturate`:
- `description = "Maturation and promotion of a corpus idea into a validated spec.";`
- same `mode`/`model`/`variant`.
- `permissions`: `{ action = "kaneo_*"; resource = "*"; effect = "deny"; }`.
- `system`: instructs: call the `corpus-maturate` skill; work only in `~/Homelab/corpus` (`cd ~/Homelab/corpus`); read its `AGENTS.md`; use `brainstorming` and `ddd` skills; maturation = question pass from `corpus show`, append `## <date> — maturation` to the idea log, update open questions, propose the commit, `corpus status <I-id> mure` only on explicit decision; promotion = approaches → design doc → approval → `corpus promote I-nnnn --projet <slug>`, write prose inside the created spec file, commit, `corpus status <S-id> validee` only after approval, materialize/update the domain sheet via `corpus domain new` when missing and link it (`domaines`); run `corpus check --root .` after manual writes; push only on explicit request; never create Kaneo tickets or ticket files.

`split`:
- `description = "Split a validated spec into Kaneo tickets and close delivery in the corpus.";`
- same `mode`/`model`/`variant`, no `permissions` key (inherits globals, keeps Kaneo MCP).
- `system`: instructs: call the `corpus-split` skill; work only in `~/Homelab/corpus` (`cd ~/Homelab/corpus`); read its `AGENTS.md`; read the spec with `corpus show`/`corpus context`; propose tasks (title, acceptance criteria, dependencies) and wait for approval; create them via the Kaneo MCP in the matching project with context, criteria and spec id/path (`S-nnnn`, `projects/<projet>/specs/<fichier>.md`); no bulk mutation without explicit agreement, deletions stay `ask`; never create `tickets/` or ticket files; after delivery `corpus status <S-id> livree`, update the domain sheet (`maj`, terms), `corpus check --root .`; bug/evolution → new Kaneo task linked to the same spec; changed need → `corpus new "<titre>" --suite-de I-nnnn` then hand off to `maturate`; push only on explicit request; never edit frontmatter/status/domain fields by hand.

- [ ] **Step 2: Verify the evaluated config**

Run:
```bash
cd ~/Homelab/Nixos/.worktrees/corpus-agents
nix eval --json '.#homeConfigurations."logikdev@m4".config.programs.opencode.settings.agents' --apply 'a: builtins.attrNames a'
nix eval --json '.#homeConfigurations."logikdev@hyper".config.programs.opencode.settings.agents' --apply 'a: builtins.attrNames a'
```
Expected: both lists contain `ideas`, `maturate`, `split` and not `corpus`. Also inspect:
```bash
nix eval --json '.#homeConfigurations."logikdev@m4".config.programs.opencode.settings.agents.ideas.permissions'
nix eval --json '.#homeConfigurations."logikdev@m4".config.programs.opencode.settings.agents.maturate.permissions'
```
Expected: `ideas` has `kaneo_*` deny and `edit` deny; `maturate` has `kaneo_*` deny; no absolute host paths in the three `system` values (`nix eval --raw` grep for `/home/logikdev` and `/Users/logikdev` returns nothing).

- [ ] **Step 3: Format and commit**

```bash
cd ~/Homelab/Nixos/.worktrees/corpus-agents
nix fmt
git add modules/features/dev/_opencode-settings.nix
git commit -m "feat(agents): split corpus agent into ideas, maturate and split"
```

---

### Task 2: Replace the `corpus` skill with three stage skills

**Files:**
- Delete: `modules/features/dev/skills/corpus/SKILL.md` (and its directory)
- Create: `modules/features/dev/skills/corpus-capture/SKILL.md`
- Create: `modules/features/dev/skills/corpus-maturate/SKILL.md`
- Create: `modules/features/dev/skills/corpus-split/SKILL.md`

**Interfaces:**
- Consumes: skill names used by Task 1 prompts: `corpus-capture`, `corpus-maturate`, `corpus-split`.
- Produces: three skill directories auto-copied into the bundle by `modules/features/dev/agent-skills.nix` (`cp -r ${./skills}/. $out/`).

- [ ] **Step 1: Create `corpus-capture/SKILL.md`**

Frontmatter:
```markdown
---
name: Capture an idea in the corpus
description: Use when capturing one sentence as a new idea in the corpus - draft, confirm, commit and push; not for maturation, specs or Kaneo tickets
---
```
Body must state: corpus at `~/Homelab/corpus`, stop if missing; all commands run as `cd ~/Homelab/corpus && …`; read `AGENTS.md`; capture command
`corpus new "<titre court>" --note "<phrase verbatim>" [--projet <slug>] [--tag <tag>] [--suite-de I-nnnn]`
and that it writes and commits `I-nnnn` locally; draft shown to user (title, note verbatim, project/tags, suite-de only when the need extends that idea) and explicit confirmation required before `corpus new`; clean-working-copy prerequisite (if dirty, report and stop); after success report `I-nnnn` + path then `git push` (if non-fast-forward: `git fetch`, `git pull --rebase`, push once more, otherwise report local commit); never edit files (CLI only), never run `corpus status`, `corpus promote`, `corpus domain`, never create Kaneo tickets; shared rules (no manual frontmatter edits, no ticket files). The skill must not instruct maturation/promotion/splitting actions.

- [ ] **Step 2: Create `corpus-maturate/SKILL.md`**

Frontmatter:
```markdown
---
name: Mature and promote a corpus idea
description: Use when maturing a corpus idea through questions or promoting it to a validated spec and domain sheet - not for capture or Kaneo tickets
---
```
Body must state: corpus at `~/Homelab/corpus`, commands via `cd ~/Homelab/corpus && …`, read `AGENTS.md`; maturation: `corpus show <I-id>`, question pass using skill `brainstorming`, add `## <date> — maturation` section to the idea log, update open questions, propose commit; `corpus status <I-id> mure` only on explicit decision; domain vocabulary (terms, neighbours, boundaries, invariants) drafted under `## Domaine` of the future spec then sheet `projects/<projet>/domains/<app>.md` (skill `ddd`); promotion: run `brainstorming` (approaches → doc → approval), **`corpus promote <I-id> --projet <slug>` creates the file — never create it by hand**, write prose in the created file, commit (`git add projects/<projet>/specs/<fichier>.md && git commit -m "spec(S-nnnn): …"`), `corpus status <S-id> validee` only after approval, materialize vocabulary with `corpus domain new <app> --projet <slug>` if missing, move `## Domaine` draft there, link the spec (`domaines`), leave link in spec; rules: never edit frontmatter/status/domaines/maj by hand, mutating commands need clean working copy, `corpus check --root .` after manual writes, `corpus context --here` for project context, push only on explicit request, report unpushed commits, never create Kaneo tickets or ticket files.

- [ ] **Step 3: Create `corpus-split/SKILL.md`**

Frontmatter:
```markdown
---
name: Split a corpus spec into Kaneo tickets and close delivery
description: Use when splitting an approved corpus spec into Kaneo tickets or recording spec delivery in the corpus - not for idea capture or maturation
---
```
Body must state: corpus at `~/Homelab/corpus`, commands via `cd ~/Homelab/corpus && …`, read `AGENTS.md`; read validated spec with `corpus show`/`corpus context`; propose tasks (title, acceptance criterion, dependencies) and wait for approval; **create tasks in Kaneo via the Kaneo MCP** (`nixos-config` project or matching project), each description with context, acceptance criteria and spec id/path (`projects/<projet>/specs/<fichier>.md` or `S-nnnn`); never create a `tickets/` directory or file in the corpus; no bulk mutation without explicit agreement, Kaneo deletions stay `ask`; after delivery: `corpus status <S-id> livree`, update domain sheet (`maj`, terms) in same work, `corpus check --root .`; bug/evolution after delivery → new Kaneo task linked to same spec, never a new spec; changed need → `corpus new "<titre>" --suite-de I-nnnn` then hand off to `maturate`; shared rules: statuses/domains only via CLI, never edit frontmatter by hand, clean working copy for mutating commands, push only on explicit request, report unpushed commits.

- [ ] **Step 4: Remove old skill and verify the bundle**

```bash
cd ~/Homelab/Nixos/.worktrees/corpus-agents
git rm -r modules/features/dev/skills/corpus
git add modules/features/dev/skills/corpus-capture/SKILL.md modules/features/dev/skills/corpus-maturate/SKILL.md modules/features/dev/skills/corpus-split/SKILL.md
ls modules/features/dev/skills
grep -rn '/home/logikdev\|/Users/logikdev' modules/features/dev/skills/corpus-* || true
```
Expected: `corpus/` gone, three `corpus-*` dirs present, grep prints nothing. Confirm the settings still reference the bundle:
```bash
nix eval --json '.#homeConfigurations."logikdev@m4".config.programs.opencode.settings.skills'
```
Expected: a JSON list with one `/nix/store/…-opencode-skills` path (the bundle derivation copies all of `modules/features/dev/skills/`, so the three stage skills replace `corpus/`).

- [ ] **Step 5: Format, check and commit**

```bash
cd ~/Homelab/Nixos/.worktrees/corpus-agents
nix fmt
nix flake check --all-systems --no-build
git add modules/features/dev/skills modules/features/dev/_opencode-settings.nix
git commit -m "feat(skills): add corpus stage skills for ideas, maturate and split"
```
Expected: `nix flake check --all-systems --no-build` passes.

---

### Task 3: Update corpus documentation for stage agents and hyper write access

**Files (in `~/Homelab/corpus`, not the worktree):**
- Modify: `docs/projects/nixos-config/opencode-skills.md`
- Modify: `docs/projects/nixos-config/remote-opencode.md`

**Interfaces:**
- Consumes: behavior and names from Tasks 1–2.
- Produces: corpus docs consistent with the three agents/skills and the writable `github-corpus` deploy key.

- [ ] **Step 1: Update `opencode-skills.md`**

- Skills table row "Skills maison": replace `corpus` with `corpus-capture`, `corpus-maturate`, `corpus-split`.
- Replace the `corpus` agent description with `ideas`, `maturate`, `split`: primary agents, `variant = "high"`, `ideas`/`maturate` deny `kaneo_*`, `ideas` denies `edit`, `split` keeps Kaneo MCP; summarize each stage's gates and that `ideas` confirms the draft then runs `corpus new` + `git push`.
- Key table: hyper row says corpus deploy key is write-enabled (repo-scoped; used by repo-sync and agent pushes); m4 row unchanged.
- Deploy keys paragraph: remove "corpus en lecture seule"; state `github-corpus` has **Allow write access** enabled so iPhone/hyper `ideas` pushes work.

- [ ] **Step 2: Update `remote-opencode.md`**

Add a short paragraph or section: `ideas`, `maturate`, `split` are primary agents available per session from the iPhone app (default remains `ops`); selecting `ideas` shows the draft confirmation then the `git push` permission ask in the app; hyper pushes the corpus via `github-corpus`, whose deploy key has write access enabled on the corpus repo.

- [ ] **Step 3: Verify and commit in the corpus repo**

```bash
cd ~/Homelab/corpus
corpus check --root .
git add docs/projects/nixos-config/opencode-skills.md docs/projects/nixos-config/remote-opencode.md
git commit -m "docs(nixos-config): document corpus stage agents and writable corpus key"
```
Expected: `corpus check --root .` passes; commit created locally (do **not** push unless asked).

---

### Task 4: Branch verification and handoff

**Files:** none.

- [ ] **Step 1: Verify worktree state**

```bash
cd ~/Homelab/Nixos/.worktrees/corpus-agents
git status --short
nix fmt -- --fail-on-change
nix flake check --all-systems --no-build
```
Expected: clean tree, format check passes, flake check passes.

- [ ] **Step 2: Report to user (no push)**

Report: branch `feat/corpus-agents` commits, corpus docs commit, and the remaining human steps:
1. GitHub → corpus repo → Settings → Deploy keys → edit `github-corpus` → enable "Allow write access".
2. After user approves push/PR: push branch, `gh pr create` with title `feat(agents): split corpus workflow into stage agents`.
3. After merge: `sudo darwin-rebuild switch --flake .#m4` on m4; OpenCode reloads agents/skills live on hyper.
4. Smoke test `ideas` on m4 and iPhone.
