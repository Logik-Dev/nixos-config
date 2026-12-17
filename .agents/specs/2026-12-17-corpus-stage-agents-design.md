# Corpus stage agents — design

## Intent

Make the corpus workflow (idea → maturation → spec → Kaneo split → delivery)
easier to drive by switching OpenCode primary agent per stage instead of using
one generalist `corpus` agent whose prompt covers the whole lifecycle. The same
three agents must work from the TUI on m4 and from the iPhone app through the
remote OpenCode server on hyper.

## Goals

- Three primary agents: `ideas`, `maturate`, `split`, replacing `corpus`.
- A matching skill per stage, replacing the single `corpus` skill.
- `ideas`: a sentence becomes a confirmed, committed and pushed `I-nnnn`.
- `maturate`: question pass, log update, promotion to spec, domain sheet.
- `split`: task breakdown, Kaneo tickets via MCP, delivery status updates.
- Identical behavior on m4 and hyper/iPhone (shared `_opencode-settings.nix`
  and house skills bundle).

## Non-goals

- No change to the `corpus` CLI or corpus sheet structure.
- No change to the Kaneo MCP server or its query scope.
- No automatic status transitions (`mure`, `validee`, `livree` still require
  an explicit human decision).
- No new ticket files in the corpus.

## Anti-goals

- A stage agent silently doing another stage's work (e.g. `ideas` splitting
  into tickets or marking `mure`).
- Losing the human gates or committing unrelated dirty corpus changes.
- Making hyper's corpus clone writable through a broader credential than the
  existing repo-scoped deploy key.

## Constraints

- Agents, prompts and permissions live in
  `modules/features/dev/_opencode-settings.nix` (Nix-managed, shared by m4,
  hyper and the CI runner).
- Skills live in `modules/features/dev/skills/`, bundled by
  `modules/features/dev/agent-skills.nix`.
- Global `git commit*` and `git push*` stay `ask`; per-agent rules are appended
  after globals and can only narrow or explicitly allow.
- Corpus repo is `~/Homelab/corpus` on both hosts (`/home/logikdev/...` on
  hyper, `/Users/logikdev/...` on m4); always use `~/Homelab/corpus`, never a
  host-specific absolute path.
- `corpus new` mutates only a clean working copy and commits locally itself.
- On hyper, corpus remote is `git@github-corpus:Logik-Dev/corpus.git` using
  `github-corpus-deploy-key`. The key is currently registered read-only in
  GitHub; it must be toggled to "Allow write access" for pushes from iPhone
  sessions to succeed. m4 uses the account key and needs no change.
- OpenCode rules: last matching permission wins; no default rule asks for
  `external_directory`, so `~/Homelab/corpus` is accessible without extra
  rules.

## Approaches considered

- **A. Three stage skills, one per agent (chosen).** Replace
  `skills/corpus/` with `skills/corpus-capture/`, `skills/corpus-maturate/`,
  `skills/corpus-split/`. Small duplication of shared rules (never edit
  frontmatter by hand, `corpus check`), but each skill is self-contained and a
  stage agent cannot pull in the rest of the lifecycle.
- **B. One skill with three sections.** Three thin prompts select a section of
  the same skill. Less duplication, but the skill still hands every agent the
  whole lifecycle, which is the overload we are removing.
- **C. Prompts only, keep the skill.** Thinnest diff, but the prompt would
  contradict the skill's full-lifecycle instructions.

## Design

### Agents (`modules/features/dev/_opencode-settings.nix`)

All three are `mode = "primary"`, `model = "opencode-go/deepseek-v4.1-flash"`,
`variant = "high"`, and their system prompt names the stage skill to load,
the mandatory working rule `cd ~/Homelab/corpus` for CLI commands, and reads
the corpus `AGENTS.md`. The old `corpus` agent is deleted.

- **`ideas`** (`permissions`: deny `kaneo_*`, deny `edit` `*` — the CLI writes
  the files):
  - On a sentence: draft short title, verbatim note, optional `--projet`,
    `--tag`, and `--suite-de I-nnnn` only when the need extends that idea.
  - Show the full draft and wait for explicit confirmation. On yes, run
    `corpus new` and report `I-nnnn` + path, then `git push` in the corpus
    repo.
  - If push is rejected as non-fast-forward, `git fetch` + `git pull --rebase`
    once and push again; if it still fails, report the local commit and stop.
  - Dirty corpus working copy: report the dirt and stop, never commit it.
  - Never maturate, promote, change status, or create Kaneo tickets.
  - Push remains subject to the global `ask` permission (second confirmation
    in addition to the draft confirmation).

- **`maturate`** (`permissions`: deny `kaneo_*`):
  - Uses Superpowers `brainstorming` and `ddd` skills, `corpus show/list/
    search/context`.
  - Maturation: question pass, append `## <date> — maturation` to the idea
    log, update open questions, propose commit; `corpus status <I-id> mure`
    only on explicit request. Domain vocabulary drafted (terms, neighbours,
    boundaries, invariants).
  - Promotion: approaches → design doc → approval → `corpus promote <I-id>
    --projet <slug>`, write the spec prose inside the created file, commit,
    `corpus status <S-id> validee` only after approval, materialize the domain
    sheet with `corpus domain new` when missing and link it (`domaines`).
  - Runs `corpus check --root .` after manual writes. Push only on explicit
    request. Never creates Kaneo tickets.

- **`split`** (Kaneo MCP stays allowed; `permissions` unchanged from globals):
  - Reads the validated spec with `corpus show/context`; proposes tasks with
    title, acceptance criteria, dependencies; waits for approval; creates them
    via the Kaneo MCP in the matching project, each description carrying the
    context, criteria and spec id/path (`S-nnnn`, `projects/<projet>/specs/…`).
  - No bulk mutation without explicit agreement; deletions stay `ask`.
  - After delivery: `corpus status <S-id> livree`, update the domain sheet
    (`maj`, terms), `corpus check --root .`.
  - Bug/evolution after delivery → new Kaneo task linked to the same spec,
    never a new spec. Changed need → `corpus new "<titre>" --suite-de I-nnnn`
    and hand off to `maturate`.
  - Never writes ticket files in the corpus.

### Skills (`modules/features/dev/skills/`)

- Delete `skills/corpus/SKILL.md`.
- Add `skills/corpus-capture/SKILL.md`, `skills/corpus-maturate/SKILL.md`,
  `skills/corpus-split/SKILL.md`, each self-contained for its stage: working
  directory rule, CLI commands, gates, forbidden actions, shared rules
  (frontmatter/status/domain only via CLI, clean working copy, `corpus check`,
  push on explicit request except the confirmed capture push).
- Skill frontmatter `description` mentions only its stage so OpenCode only
  surfaces the right skill for the current task.

### Documentation (corpus repo)

- `docs/projects/nixos-config/opencode-skills.md`: skills table becomes the
  three corpus stage skills; replace the `corpus` agent description with the
  three agents and their permissions; update the hyper key row to state the
  corpus deploy key is write-enabled (repo-scoped, used by repo-sync and agent
  pushes).
- `docs/projects/nixos-config/remote-opencode.md`: note that `ideas`,
  `maturate`, `split` are available per session from the iPhone app, that
  approvals (draft confirmation + push ask) appear in the app, and that hyper
  pushes corpus through `github-corpus`.

### Rollout

1. Nix repo: worktree `feat/corpus-agents`, implementation, `nix fmt`,
   `nix flake check --all-systems --no-build`, commit, push branch, PR.
2. Corpus repo: docs edits on `main`, commit locally (push on explicit
   request).
3. Human: GitHub corpus repo → Settings → Deploy keys → `github-corpus` →
   enable "Allow write access".
4. Merge PR (CI deploys hyper; OpenCode watches config files and reloads
   agents/skills live). On m4:
   `sudo darwin-rebuild switch --flake .#m4`.
5. Smoke test on m4 and iPhone: switch to `ideas`, give a sentence, check the
   draft confirmation, approve, verify `I-nnnn` is pushed on GitHub.

## Left to the builder

- Exact wording of agent prompts and skill bodies, keeping every rule above.
- Whether the design doc and plan are committed in the feature branch (they
  are, by path).
