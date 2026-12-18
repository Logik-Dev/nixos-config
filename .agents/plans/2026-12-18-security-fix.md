# Correction automatique des constats de sécurité (S-0008) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the governed `security-fix` workflow, its edit-only OpenCode agent, deterministic tooling/guardrails, and the daily systemd trigger for spec S-0008.

**Architecture:** A dedicated GitHub Actions workflow runs on `hyper-pr`: `preflight` filters open `audit` + `security` issues by anti-spam markers, `triage` asks the forced-tool-off `security-fixer` agent for a validated JSON plan, and `fix` applies deterministic `cargo update` for OSV anchors then up to 3 agent/check rounds (`nix fmt`, `nix flake check`) before a path guard and human-reviewed PR. A NixOS module reuses the existing fine-grained trigger PAT for a daily 05:00 timer.

**Tech Stack:** GitHub Actions YAML, Python 3.9 stdlib (`unittest`), Bash 5, NixOS module (flake-parts/import-tree), OpenCode agent config JSON.

**Spec:** `~/Homelab/corpus/projects/nixos-config/specs/2026-12-18-correction-automatique-des-constats-de-securite-par-un-agent-opencode.md`

## Global Constraints

- Edit barrier blocklist is exact: `.github/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `modules/features/dev/_opencode-settings.nix`, `secrets/**`. Everything else is editable.
- The agent `security-fixer` has edit/read only inside the workspace; `shell`, `webfetch`, `websearch`, `subagent`, `question`, `external_directory`, `kaneo_*`, `corpus_*` are denied.
- One open PR labelled `security-fix` at a time; never label `automerge`; never merge.
- Agent triage and fix rounds each have at most 3 check rounds; no PR when `nix fmt`/`nix flake check` is red.
- Issue/dépôt content is untrusted data: strict JSON validation, escaped/truncated comment and PR text, markers cannot be forged.
- `security_fix.py` stdlib only, Python 3.9+.
- Never commit/push without explicit user request (repo AGENTS.md); leave verified changes in the worktree.

## Review Focus

- Issue bodies containing literal `<!-- security-fix-diagnostic:... -->` or `<!-- security-fix-failed:... -->` markers must never be echoed as live markers in normalized input, comments, or PR bodies.
- A candidate issue whose body changed must not be hidden by a diagnostic marker computed for the old body.
- A rename or deletion touching a forbidden path must fail the guard even when the other side is allowed.
- OSV anchors outside `modules/features/tools/Cargo.lock` and failed `cargo update` calls must produce a diagnostic and never a PR.
- A failed `gh pr create` (repository setting disabled) must fail the job explicitly, with no `automerge` label.

---

### Task 1: Agent `security-fixer`

**Files:**
- Modify: `modules/features/dev/_opencode-settings.nix` (add `agents.security-fixer`)
- Test: evaluate generated runner JSON with `nix eval`

**Interfaces:**
- Produces: agent name `security-fixer`, mode `all`, model `opencode-go/deepseek-v4.1-flash`, variant `high`, steps 64, denied permissions for shell/network/subagent/question/external_directory/kaneo/corpus.

- [ ] **Step 1: Add the agent config** with a system prompt declaring untrusted issue/repo data, edit-only workspace behavior, the forbidden path blocklist, and no shell/commit/network/MCP.
- [ ] **Step 2: Verify generated config** with `nix eval` extracting `agents.security-fixer` from `/etc/github-pr/opencode/opencode.json` and asserting all denied actions are present and `edit` is not denied.

### Task 2: `scripts/security_fix.py` pure tooling

**Files:**
- Create: `scripts/security_fix.py`
- Create: `scripts/tests/test_security_fix.py`

**Interfaces:**
- `body_hash(body: str) -> str` = sha256(body)[:16]
- `normalize_issues(raw_issues, comments_by_issue, today) -> list[dict]` with fields `number,title,body,labels,state,body_hash,failed_notified`; filters diagnosed (`security-fix-diagnostic:<hash>`) and failed `< 7 days` (`security-fix-failed:<hash>:<YYYY-MM-DD>`), escapes `<!--`/`-->`, bounds fields.
- `extract_plan(raw: str) -> dict` (last valid JSON block).
- `validate_plan(plan: dict, issues_doc: dict) -> dict` (strict keys, action `fix|none`, group 1..10 candidate issues, diagnostics candidate issues, no overlap, bounded text).
- `osv_packages(issues_doc, plan) -> dict` = `{"packages":[{"name":..., "issues":[...]}], "diagnostics":[{issue,reason,suggestion}], "osv_only": bool}`; only `modules/features/tools/Cargo.lock:<pkg>@<version>` is actionable.
- `render_diagnostic(issue, body_hash, reason, suggestion) -> str`, `render_failure(issue, body_hash, date) -> str`, `render_pr_body(issues_doc, plan) -> str`.
- CLI subcommands: `extract --input --out`; `validate-plan --plan --issues --out`; `normalize-issues --issues --comments-dir --out [--now YYYY-MM-DD]`; `osv-packages --issues --plan --out`; `render-diagnostic --issues --diagnostics --issue --out`; `render-failure --issues --issue --date --out`; `render-pr-body --issues --plan --out`.

- [ ] **Step 1: Write failing unittest tests** covering all interfaces and the Review Focus marker/body-change/filter cases.
- [ ] **Step 2: Run** `python3 -m unittest scripts/tests/test_security_fix.py -v` and confirm RED (module missing).
- [ ] **Step 3: Implement `scripts/security_fix.py`** (stdlib only, Python 3.9 syntax).
- [ ] **Step 4: Run** the unittest file and confirm GREEN.

### Task 3: Path guard `scripts/security-fix-guard.sh` + tests

**Files:**
- Create: `scripts/security-fix-guard.sh`
- Create: `scripts/tests/test_security_fix_guard.py`
- Modify: `modules/flake/checks.nix` (`auditFindingsTests` includes `pkgs.git` for guard tests)

**Interfaces:**
- Guard reads `git diff -z --name-only --no-renames HEAD` + untracked (`ls-files -z --others --exclude-standard`), exit `0` allowed paths on stdout, `2` no changes, `3` forbidden path on stderr; forbidden matching exact blocklist `.github/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `modules/features/dev/_opencode-settings.nix`, `secrets/**`.

- [ ] **Step 1: Write failing guard tests** (temp git repo): no changes, allowed paths incl. flake/security/hosts/ordinary script/tests/docs/crate, each forbidden path, forbidden deletion, rename across barrier both directions, untracked forbidden, accented/space paths.
- [ ] **Step 2: Run** `python3 -m unittest scripts/tests/test_security_fix_guard.py -v` and confirm RED.
- [ ] **Step 3: Implement the Bash guard** based on `scripts/ci-autofix-guard.sh` with `-z`, `--no-renames`, robust temp file cleanup.
- [ ] **Step 4: Run** all `python3 -m unittest discover -s scripts/tests -v` and confirm GREEN.

### Task 4: Workflow `.github/workflows/security-fix.yml`

**Files:**
- Create: `.github/workflows/security-fix.yml`

**Interfaces/behavior:**
- `workflow_dispatch` input `dry_run` boolean default false; `concurrency: security-fix-main`, `cancel-in-progress: false`; repo/ref guard; runner `[self-hosted, linux, x64, hyper-pr]`; pinned actions matching `audit.yml`.
- `preflight`: open `security-fix` PR check; fetch open `audit,security` issues + comments; `normalize-issues`; upload `issues.json`; skip cleanly if PR open or no candidates.
- `triage`: run `security-fixer` in isolated temp dir on `issues.json`; `extract` + `validate-plan`; post validated diagnostics via `render-diagnostic` outside `dry_run` (otherwise plan to job summary); upload validated plan; expose `action`.
- `fix` (`contents: write`, `pull-requests: write`, `actions: write`, `issues: write`; action fix and not dry_run): trusted scripts copied to `$RUNNER_TEMP/trusted-scripts` before agent; `.git` fingerprint before/after; deterministic `osv-packages` + `cargo update -p <pkg>` (unsupported/failed → diagnostic + abort without PR); 3-round loop (round 1 skips agent only for OSV-only group) with `git add -A`, `nix fmt`, `nix flake check`, `check.log` attached to repair rounds; green → guard → branch `security-fix/<YYYYMMDD>-issues-...`, commit, push, `gh pr create` with `Fixes #N` body, label `security-fix` only, explicit failure message if PR creation refused, dispatch `ci.yml -f pr=<N>`; red after 3 → one `security-fix-failed` comment per body version (skip if `failed_notified`).
- Agent step receives no GitHub token; `OPENCODE_DISABLE_PROJECT_CONFIG=1`.

- [ ] **Step 1: Write the workflow**; validate YAML syntax (`python3` with no external yaml? use ruby/psy? check via `python3 -c` unavailable yaml; use `ruby -ryaml` if installed or `yq`), and run a static sanity check for label `security-fix` only / dispatch ci / dry_run gates.
- [ ] **Step 2: Add workflow invariant assertions** in `scripts/tests/test_security_fix.py` (workflow file copied alongside scripts in `checks.nix` or conditional path assertion).

### Task 5: Daily trigger module

**Files:**
- Create: `modules/features/dev/security-fix.nix`
- Modify: `modules/hosts/hyper/configuration.nix` (import `security-fix`)

**Interfaces:**
- `flake.modules.nixos.security-fix`: guarded by presence of `secrets/hosts/hyper/github-architecture-audit-trigger-token.age`; declares `age.secrets.<name>` owner logikdev mode 0400; `systemd.services.security-fix-trigger` oneshot running `gh workflow run security-fix.yml --repo Logik-Dev/nixos-config --ref main` with LoadCredential; `systemd.timers.security-fix-trigger` `OnCalendar = "*-*-* 05:00:00"`, `RandomizedDelaySec = "30min"`, `Persistent = true`.

- [ ] **Step 1: Implement module** modeled on `architecture-audit.nix`.
- [ ] **Step 2: Add to hyper imports** and verify `nix flake check --all-systems --no-build` (with new files `git add -N`/staged so flake sees them; staging is not committing).

### Task 6: Verification

**Files:** all above.

- [ ] **Step 1:** `python3 -m unittest discover -s scripts/tests -v` green.
- [ ] **Step 2:** `nix fmt` then check formatting (`nix fmt -- --fail-on-change` or git diff inspection).
- [ ] **Step 3:** `nix flake check --all-systems --no-build` green; also run `nix flake check` on m4 if feasible.
- [ ] **Step 4:** review diff against spec invariants; leave changes uncommitted unless user explicitly requests commits; report proposed commit split and human steps (`Allow GitHub Actions...`, first dry_run, real pass).
