# Boucle de revue CI, correction agentique et auto-merge — Implementation Plan

> Plan d'implémentation historique : en cas de divergence, la spec
> `.agents/specs/2026-12-14-boucle-review-ci-design.md` et le code font foi.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Faire tourner la CI de PR en boucle `check → review → fix → check…`, avec merge squash automatique sur label `automerge` quand le reviewer rend `OK`, le tout sur deux runners isolés (PR sandboxé, deploy privilégié).

**Architecture:** Un runner NixOS `github-pr` (user dédié sandboxé) exécute `check`, `review`, `fix`, `merge`, tandis que le runner `hyper` (user `logikdev`) reste réservé à `deploy.yml`. `ci.yml` (PR) produit un verdict `OK|FIX|UNKNOWN`, corrige via l'agent `fixer` (max 3 tours) et merge sur label ; `GITHUB_TOKEN` ne déclenchant pas `push`/`pull_request`, la boucle et le deploy sont relancés par `workflow_dispatch`.

**Tech Stack:** NixOS (flake-parts, import-tree), GitHub Actions, OpenCode 2.5.1 (config V2), bash helpers, agenix, ntfy.

**Spec:** `.agents/specs/2026-12-14-boucle-review-ci-design.md`

## Global Constraints

- Runners : `hyper` (`logikdev`, labels `self-hosted,linux,x64,hyper`) = deploy seulement ; `hyper-pr` (user `github-pr`, labels `self-hosted,linux,x64,hyper-pr`) = PR seulement.
- Workdirs : `/var/lib/github-runner-work/<nom-du-runner>` dans un `StateDirectory` systemd ; défaut de `workDir` dérivé du `name`.
- Secrets agenix : `github-homelab-token` (admin, hyper uniquement, runner/bootstrap), `github-agent-token` (hyper + m4, `GH_TOKEN` shells/`opencode-remote`, sans `Administration`), `opencode-auth` (hyper uniquement, owner `github-pr` `0400`).
- Seuils : verdict `OK` = aucun constat bloquant ou important ; plafond `3` commits `fix(ci): autofix` ; timeouts `check` 30, `review` 50 (`opencode` borné à 40 min), `fix` 35, `merge` 10, `deploy` 75 ; garde-fou deploy 1800 s.
- Concurrence : `ci-pr-<n>` (`cancel-in-progress: true`) ; `deploy-main` (`cancel-in-progress: false`).
- `main` reste protégée : PR obligatoire, status check `check` requis, linéaire, squash-only, admins inclus. Jamais de PAT dans les secrets Actions, jamais `pull_request_target`.
- `fix`/`merge` uniquement sur PR interne (`isCrossRepository == false`), non draft, `state == OPEN`, label `automerge` présent.
- Le fixer ne pousse jamais de modification sous `.github/workflows/` ni `secrets/` ; diff vide ou interdit = pas de push + commentaire.
- Formatage/check : `nix fmt -- --no-cache` avant commit, `nix flake check` vert avant chaque commit ; les nouveaux `.nix` sont `git add`-és (l'arbre du flake est git).

## Review Focus

1. Sortie reviewer sans `VERDICT:` unique en dernière ligne → `UNKNOWN`, ni fix ni merge, commentaire visible. Test : Task 2 (`scripts/ci-review-verdict.sh`).
2. Diff du fixer vide, ou touchant `.github/workflows/**` / `secrets/**` → aucun push, commentaire, boucle arrêtée. Test : Task 2 (`scripts/ci-autofix-guard.sh`).
3. PR fermée, draft, issue d'un fork ou sans label `automerge` → `eligible=false`, aucun fix ni merge ; comptage des commits autofix plafonné. Test : Task 2 (`scripts/ci-pr-meta.sh`).
4. Échec, timeout ou sortie du deploy → les timers de sauvegarde sont réarmés malgré tout, et aucun déploiement n'est lancé après timeout. Test : Task 6 (stubs de `systemctl`/`homelab-deploy` dans `scripts/ci-deploy-hyper.sh`).
5. Push ou merge faits avec `GITHUB_TOKEN` ne déclenchent pas `push`/`pull_request` → la boucle et le deploy doivent être rappelés par `workflow_dispatch` explicite. Test : Task 9 (vérification bout en bout sur PR d'essai).

---

### Task 1: Réglages OpenCode partagés, agent `fixer`, permissions par agent

**Files:**
- Create: `modules/features/dev/_opencode-settings.nix`
- Modify: `modules/features/dev/opencode.nix`

**Interfaces:**
- Consumes: rien.
- Produces: `modules/features/dev/_opencode-settings.nix` = attrset JSON-ready au schéma OpenCode V2 (`permissions`, `agents.<id>.permissions`), importable par `opencode.nix` et par `github-runner.nix` (Task 5) via `import ./_opencode-settings.nix`.

- [ ] **Step 1: Extraire les réglages dans `_opencode-settings.nix` en V2**

Créer le fichier (préfixe `_` : ignoré par import-tree) et y déplacer le contenu actuel de `programs.opencode.settings` en migrant `agent`→`agents`, `permission`→`permissions`, `prompt`→`system`, `tools = { write=false; edit=false; bash=false; }`→règles `permissions` (dernière règle gagnante) :

```nix
{
  "$schema" = "https://opencode.ai/config.json";
  model = "opencode-go/deepseek-v4.1-flash";
  small_model = "opencode/mimo-v2.6-flash-free";
  tool_output = { max_lines = 300; max_bytes = 16384; };
  compaction = { auto = true; tail_turns = 12; };
  share = "disabled";

  permissions = [
    { action = "shell"; resource = "*"; effect = "allow"; }
    # règles "ask" : reprendre exactement les motifs actuels de permission.bash
    # SAUF git commit*, git push*, gh pr create* (réservés à ops ci-dessous)
    # ex. gh pr merge*, git reset --hard*, git clean*, rm *, sudo *, nh *,
    # nixos-rebuild *, darwin-rebuild *, home-manager *, homelab-deploy *,
    # systemctl restart|stop|start|enable|disable|reload|daemon-reload|mask|unmask *,
    # podman *, docker *, nix-collect-garbage *, nix-store --delete *,
    # reboot, poweroff, shutdown
    # règles "deny" : reprendre exactement mkfs*, wipefs*, parted*, fdisk*,
    # sgdisk*, zpool destroy*, zfs destroy*, dd if=*of=/dev/*, cryptsetup*
    { action = "edit"; resource = "*"; effect = "allow"; }
  ];

  agents = {
    # conserver plan, build, ops, semis, editor, reviewer, synth, explore, scout
    # (prompts existants ; ops.system : remplacer « Ne merge jamais une PR … » par
    # « Ne pose pas le label automerge toi-même et ne merge pas manuellement : la CI
    # merge quand check est vert, le verdict reviewer est OK et le label est posé. »)
    ops.permissions = [
      { action = "shell"; resource = "git commit*"; effect = "allow"; }
      { action = "shell"; resource = "git push*"; effect = "allow"; }
      { action = "shell"; resource = "gh pr create*"; effect = "allow"; }
    ];
    reviewer.permissions = [
      { action = "shell"; resource = "*"; effect = "deny"; }
      { action = "edit"; resource = "*"; effect = "deny"; }
      { action = "webfetch"; resource = "*"; effect = "deny"; }
      { action = "websearch"; resource = "*"; effect = "deny"; }
      { action = "subagent"; resource = "*"; effect = "deny"; }
      { action = "question"; resource = "*"; effect = "deny"; }
      { action = "external_directory"; resource = "*"; effect = "deny"; }
    ];
    fixer = {
      description = "Corrige les constats de revue CI ou un check rouge dans le workspace de la PR.";
      mode = "all";
      model = "opencode-go/deepseek-v4.1-flash";
      variant = "high";
      system = ''
        Tu corriges une PR dans son workspace CI. Corrige les constats bloquants et
        importants du fichier de revue joint, ou l'échec de nix flake check joint.
        Mets à jour doc/spec si nécessaire. Formate les fichiers modifiés. N'exécute aucune commande shell.
        Ne commite pas, ne pousse pas, ne merge pas, ne lis pas de secrets, ne modifie
        jamais .github/workflows/ ni secrets/.
      '';
      permissions = [
        { action = "external_directory"; resource = "*"; effect = "deny"; }
        { action = "webfetch"; resource = "*"; effect = "deny"; }
        { action = "websearch"; resource = "*"; effect = "deny"; }
        { action = "subagent"; resource = "*"; effect = "deny"; }
        { action = "question"; resource = "*"; effect = "deny"; }
        { action = "shell"; resource = "*"; effect = "deny"; }
        { action = "shell"; resource = "nix fmt*"; effect = "allow"; }
        { action = "shell"; resource = "nix flake check*"; effect = "allow"; }
        { action = "shell"; resource = "git status*"; effect = "allow"; }
        { action = "shell"; resource = "git diff*"; effect = "allow"; }
        { action = "shell"; resource = "git log*"; effect = "allow"; }
        { action = "shell"; resource = "git show*"; effect = "allow"; }
      ];
    };
  };
}
```

Vérifier que `editor`, `synth` (deny edit/shell) et `scout` (deny edit) gardent leur comportement actuel en règles V2.

- [ ] **Step 2: Brancher `opencode.nix` sur ce fichier**

Dans `modules/features/dev/opencode.nix`, remplacer le bloc inline `settings = { ... }` par `settings = import ./_opencode-settings.nix;` (garder `enable = true`, le commentaire paquet, et la surcharge hyper `programs.opencode.settings.default_agent = "ops"` inchangée).

- [ ] **Step 3: Vérifier l'éval et le parsing par OpenCode 2.5.1**

```bash
nix eval --json .#homeConfigurations.\"logikdev@m4\".config.programs.opencode.settings \
  --apply 's: { fixer = s.agents ? fixer; reviewerShellDeny = builtins.any (r: r.action == "shell" && r.resource == "*" && r.effect == "deny") s.agents.reviewer.permissions; opsPushAllow = builtins.any (r: r.action == "shell" && r.resource == "git push*" && r.effect == "allow") s.agents.ops.permissions; globalPush = builtins.any (r: r.action == "shell" && r.resource == "git push*" && r.effect == "ask") s.permissions; }'
# attendu : {"fixer":true,"reviewerShellDeny":true,"opsPushAllow":true,"globalPush":true}

tmp=$(mktemp -d)
nix eval --raw .#homeConfigurations.\"logikdev@m4\".config.xdg.configFile.\"opencode/opencode.json\".text > "$tmp/opencode.json"
mkdir -p "$tmp/cfg/opencode" && cp "$tmp/opencode.json" "$tmp/cfg/opencode/opencode.json"
XDG_CONFIG_HOME="$tmp/cfg" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" \
  opencode debug config --standalone | jq -e '.[0].info.agents.fixer and .[0].info.permissions'
rm -rf "$tmp"
```

- [ ] **Step 4: Commit**

```bash
nix fmt -- --no-cache
git add .agents/specs/2026-12-14-boucle-review-ci-design.md .agents/plans/2026-12-15-boucle-review-ci.md modules/features/dev/_opencode-settings.nix modules/features/dev/opencode.nix
git commit -m "feat(opencode): réglages partagés, agent fixer et permissions par agent"
```

---

### Task 2: Helpers CI testables (`verdict`, `autofix guard`, `pr meta`)

**Files:**
- Create: `scripts/ci-review-verdict.sh`
- Create: `scripts/ci-autofix-guard.sh`
- Create: `scripts/ci-pr-meta.sh`

**Interfaces:**
- `bash scripts/ci-review-verdict.sh <review.md>` → stdout `OK`, `FIX` ou `UNKNOWN`, exit 0. Règle : la dernière ligne non vide doit être exactement `VERDICT: OK` ou `VERDICT: FIX`, et il ne doit exister qu'une seule ligne commençant par `VERDICT:` dans le fichier ; sinon `UNKNOWN`. Tolérer CRLF et lignes vides finales.
- `bash scripts/ci-autofix-guard.sh` (depuis la racine du checkout) → exit `0` si changements autorisés (imprime les chemins modifiés/ajoutés/supprimés, y compris non suivis) ; exit `2` si aucun changement ; exit `3` si au moins un chemin commence par `.github/workflows/` ou `secrets/` (imprime les chemins interdits sur stderr). Inspecte working tree + index + non suivis par rapport à `HEAD`.
- `bash scripts/ci-pr-meta.sh <pr.json>` → imprime sur stdout des lignes `clé=valeur` lisibles par `$GITHUB_OUTPUT` : `valid=` (`true` si `state == "OPEN"`), `head_sha=` (`headRefOid`), `head_ref=` (`headRefName`), `eligible=` (`true` si `valid && !isCrossRepository && !isDraft && labels[].name` contient `automerge`), `autofix_count=` (nombre de `commits[].messageHeadline` commençant par `fix(ci): autofix`). Utilise `jq`.

- [ ] **Step 1: Écrire les trois scripts**

Les rendre exécutables (`chmod +x` non requis si appelés via `bash`, mais le faire pour cohérence), en-têtes `#!/usr/bin/env bash` et `set -euo pipefail`.

- [ ] **Step 2: Tester `ci-review-verdict.sh` (les 5 cas)**

```bash
d=$(mktemp -d)
printf 'RAS.\n\nVERDICT: OK\n\n' > "$d/ok.md"          # CRLF à tester aussi ci-dessous
printf 'Problème.\nVERDICT: FIX\n' > "$d/fix.md"
printf 'Pas de verdict.\n' > "$d/none.md"
printf 'VERDICT: OK\nVERDICT: FIX\n' > "$d/two.md"
printf 'VERDICT: OK\nmais une ligne après\n' > "$d/notlast.md"
printf 'CRLF.\nVERDICT: OK\r\n' > "$d/crlf.md"
[ "$(bash scripts/ci-review-verdict.sh "$d/ok.md")" = OK ]
[ "$(bash scripts/ci-review-verdict.sh "$d/fix.md")" = FIX ]
[ "$(bash scripts/ci-review-verdict.sh "$d/none.md")" = UNKNOWN ]
[ "$(bash scripts/ci-review-verdict.sh "$d/two.md")" = UNKNOWN ]
[ "$(bash scripts/ci-review-verdict.sh "$d/notlast.md")" = UNKNOWN ]
[ "$(bash scripts/ci-review-verdict.sh "$d/crlf.md")" = OK ]
rm -rf "$d"
```

- [ ] **Step 3: Tester `ci-autofix-guard.sh`**

```bash
d=$(mktemp -d); git -C "$d" init -q; git -C "$d" config user.email t@t; git -C "$d" config user.name t
echo base > "$d/a.txt"; git -C "$d" add a.txt; git -C "$d" commit -qm init
set +e
(cd "$d" && bash "$OLDPWD/scripts/ci-autofix-guard.sh" >/dev/null); [ $? -eq 2 ]   # aucun changement
echo new > "$d/docs-note.md"; (cd "$d" && bash "$OLDPWD/scripts/ci-autofix-guard.sh" >/dev/null); [ $? -eq 0 ] # non suivi autorisé
mkdir -p "$d/.github/workflows"; echo x > "$d/.github/workflows/ci.yml"; (cd "$d" && bash "$OLDPWD/scripts/ci-autofix-guard.sh" >/dev/null 2>&1); [ $? -eq 3 ]
rm -rf "$d/.github"; mkdir -p "$d/secrets/hosts/hyper"; echo x > "$d/secrets/hosts/hyper/x.age"; (cd "$d" && bash "$OLDPWD/scripts/ci-autofix-guard.sh" >/dev/null 2>&1); [ $? -eq 3 ]
set -e; rm -rf "$d"
```

- [ ] **Step 4: Tester `ci-pr-meta.sh`**

```bash
d=$(mktemp -d)
cat > "$d/open.json" <<'JSON'
{"state":"OPEN","headRefName":"feat/x","headRefOid":"abc123","isCrossRepository":false,"isDraft":false,
 "labels":[{"name":"automerge"}],
 "commits":[{"messageHeadline":"feat: x"},{"messageHeadline":"fix(ci): autofix (tour 1)"},{"messageHeadline":"fix(ci): autofix (tour 2)"}]}
JSON
bash scripts/ci-pr-meta.sh "$d/open.json" | sort
# attendu : autofix_count=2 / eligible=true / head_ref=feat/x / head_sha=abc123 / valid=true
jq '.labels=[]' "$d/open.json" > "$d/nolabel.json"; bash scripts/ci-pr-meta.sh "$d/nolabel.json" | grep -qx 'eligible=false'
jq '.isDraft=true' "$d/open.json" > "$d/draft.json"; bash scripts/ci-pr-meta.sh "$d/draft.json" | grep -qx 'eligible=false'
jq '.isCrossRepository=true' "$d/open.json" > "$d/fork.json"; bash scripts/ci-pr-meta.sh "$d/fork.json" | grep -qx 'eligible=false'
jq '.state="MERGED"' "$d/open.json" > "$d/merged.json"; bash scripts/ci-pr-meta.sh "$d/merged.json" | grep -qx 'valid=false'
rm -rf "$d"
```

- [ ] **Step 5: Commit**

```bash
git add scripts/ci-review-verdict.sh scripts/ci-autofix-guard.sh scripts/ci-pr-meta.sh
git commit -m "feat(ci): helpers verdict, garde-fou autofix et métadonnées PR"
```

---

### Task 3: Wizard bootstrap — nouveaux PAT, auth OpenCode, atomicité

**Files:**
- Modify: `scripts/github-bootstrap.sh`
- Create (par l'exécution humaine du wizard) : `secrets/hosts/hyper/github-agent-token.age`, `secrets/hosts/m4/github-agent-token.age`, `secrets/hosts/hyper/opencode-auth.age`
- Modify/supprimer (par le wizard) : `secrets/hosts/hyper/github-homelab-token.age` (réécrit), `secrets/hosts/m4/github-homelab-token.age` (supprimé au profit du token agent)
- Update : `secrets/rekeyed/{hyper,m4}` (rekey)

**Interfaces:**
- Produit les secrets nécessaires à Tasks 4 et 5 ; le PAT admin n'est plus écrit que pour hyper.
- `.env` clés : `GITHUB_HOMELAB_TOKEN` (existant), `GITHUB_AGENT_TOKEN` (nouveau).

- [ ] **Step 1: Modifier les stages du wizard (sous le marqueur STAGES uniquement)**

1. Stage PAT admin : préciser « réservé à l'enregistrement du runner et au wizard (pas aux shells/agents) » ; permissions `Administration: Read and write`, `Issues: Read and write`, `Pull requests: Read and write`, `Contents: Read-only` ; `TOTAL_STAGES` ajusté.
2. Nouveau stage PAT agent `GITHUB_AGENT_TOKEN` : instructions fine-grained `Logik-Dev/nixos-config`, `Pull requests: Read and write`, `Contents: Read-only`, **pas Administration** ; `ask_secret GITHUB_AGENT_TOKEN`.
3. Stage secrets agenix : helper `write_age_new <host> <nom> <fichier_contenu>` qui écrit dans `secrets/hosts/<host>/<nom>.age.new` via `agenix edit -i <contenu> -f <dest>.new` ; ne remplace les destinations par `mv` qu'après succès de tous les chiffrements ; trap nettoie tous les `*.age.new` et fichiers temporaires ; écrire `github-homelab-token` pour hyper uniquement, `github-agent-token` pour hyper et m4, `opencode-auth` pour hyper à partir de `opencode auth export` capturé dans un fichier `chmod 600` (ne jamais l'afficher ; si `opencode auth export` échoue ou sort vide → `SKIPPED` + `warn`, pas de fichier). Supprimer `secrets/hosts/m4/github-homelab-token.age` s'il existe (le retirer de la liste des secrets générés). Faire `git add` des 3 `.age` + suppression m4 **avant** `agenix rekey -a`, puis `git add secrets/rekeyed` après rekey. En cas d'échec de rekey, restaurer les `.age` et `secrets/rekeyed` dans leur état initial (sauvegarde du wizard + `git reset` sur ces chemins) et signaler.
4. Stage réglages GitHub : en cas d'échec `curl` du PATCH méthodes de merge ou du PUT protection, ajouter une entrée explicite à `SKIPPED` (ex. « Protection de main non appliquée — Settings → Branches ») en plus du `warn`.
5. Stage vérification : deux runners (`hyper`, `hyper-pr`), commentaire de revue avec `VERDICT:`, label `automerge`.

- [ ] **Step 2: Valider la syntaxe**

```bash
bash -n scripts/github-bootstrap.sh
```

- [ ] **Step 3: Geste humain — exécuter le wizard**

Demander à l'utilisateur d'exécuter depuis le devshell dans le worktree `bash scripts/github-bootstrap.sh`, de créer/coller les deux PAT et de valider `opencode auth export` + rekey (YubiKey). Attendre sa confirmation, puis vérifier :

```bash
ls -l secrets/hosts/hyper/github-agent-token.age secrets/hosts/m4/github-agent-token.age secrets/hosts/hyper/opencode-auth.age
test ! -e secrets/hosts/m4/github-homelab-token.age
git status --short secrets/
```

- [ ] **Step 4: Commit**

```bash
git add scripts/github-bootstrap.sh
git add -A secrets/hosts secrets/rekeyed
git commit -m "feat(ci): wizard — PAT agent, auth OpenCode runner et secrets atomiques"
```

---

### Task 4: Jeton d'exécution `github-agent-token` (JWT séparé du PAT admin)

**Files:**
- Modify: `modules/features/dev/github.nix`
- Create: `modules/features/dev/github-token.nix`
- Modify: `modules/features/dev/opencode-remote.nix`
- Modify: `modules/hosts/hyper/home.nix`
- Modify: `modules/hosts/m4/home.nix`
- Modify: `modules/hosts/hyper/configuration.nix`
- Modify: `modules/hosts/m4/configuration.nix`

**Interfaces:**
- Consomme `secrets/hosts/{hyper,m4}/github-agent-token.age` (Task 3).
- Produit `flake.modules.homeManager.github-token` (expose `GH_TOKEN` dans `programs.fish.shellInit` et `programs.nushell.extraConfig` depuis `/run/agenix/github-agent-token`) ; `github` ne pose plus que `programs.gh` ; `opencode-remote.githubTokenFile` par défaut `/run/agenix/github-agent-token`.

- [ ] **Step 1: Séparer le module home-manager**

`modules/features/dev/github.nix` : garder `programs.gh` et enlever `home.sessionVariables`. Créer `modules/features/dev/github-token.nix` :

```nix
_: {
  flake.modules.homeManager.github-token = {
    programs.fish.shellInit = ''
      if test -r /run/agenix/github-agent-token
        set -gx GH_TOKEN (cat /run/agenix/github-agent-token 2>/dev/null | string trim)
      else
        set -gx GH_TOKEN ""
      end
    '';
    programs.nushell.extraConfig = ''
      $env.GH_TOKEN = (try { open --raw "/run/agenix/github-agent-token" | str trim } catch { "" })
    '';
  };
}
```

Ajouter `github-token` aux listes `modules = with inputs.self.modules.homeManager; [ ... ]` de `modules/hosts/hyper/home.nix` et `modules/hosts/m4/home.nix` uniquement (pas sonicmaster).

- [ ] **Step 2: Basculer `opencode-remote.nix` et les secrets d'hôte**

Dans `modules/features/dev/opencode-remote.nix`, `githubTokenFile` default = `/run/agenix/github-agent-token` et mettre à jour la description (token d'exécution sans Administration). Dans `modules/hosts/hyper/configuration.nix` : commenter `github-homelab-token` comme réservé runner/bootstrap, ajouter `age.secrets."github-agent-token" = { owner = "logikdev"; mode = "0400"; };`. Dans `modules/hosts/m4/configuration.nix` : ajouter le même bloc `github-agent-token` ; supprimer le bloc `github-homelab-token`. Laisser `opencode-auth` à Task 5.

- [ ] **Step 3: Vérifier l'éval**

```bash
nix eval --raw .#homeConfigurations.\"logikdev@m4\".config.programs.fish.shellInit | grep -q github-agent-token
nix eval --json .#homeConfigurations.\"logikdev@sonicmaster\".config.programs.fish.shellInit
# attendu : ""
nix eval --json .#nixosConfigurations.hyper.config.age.secrets.github-agent-token.owner
# attendu : "logikdev"
nix flake check
```

- [ ] **Step 4: Commit**

```bash
git add modules/features/dev/github.nix modules/features/dev/github-token.nix modules/features/dev/opencode-remote.nix modules/hosts/hyper/home.nix modules/hosts/m4/home.nix modules/hosts/hyper/configuration.nix modules/hosts/m4/configuration.nix
git commit -m "feat(github): jeton d'exécution github-agent-token séparé du PAT admin"
```

---

### Task 5: Deux runners — `hyper` (deploy) et `hyper-pr` (PR sandboxé)

**Files:**
- Create: `modules/features/dev/github-runner.nix`

**Interfaces:**
- Consomme `import ./_opencode-settings.nix` (Task 1), `secrets/hosts/hyper/opencode-auth.age` (Task 3), `config.age.secrets."github-homelab-token".path`.
- Produit : user système `github-pr` (home `/var/lib/github-pr`), runner `hyper-pr` (labels `hyper-pr`), fichier `/etc/github-pr/opencode/opencode.json`, import de `opencode-auth` dans la base SQLite V2 au démarrage (`preStart` : `opencode auth import`, tmpfiles retire l'ancien `auth.json`), déclaration `age.secrets."opencode-auth" = { owner = "github-pr"; mode = "0400"; }`.

- [ ] **Step 1: Refactorer les options et le workdir**

Ajouter dans `github-runner.nix` le helper `workDirFor = n: "/var/lib/github-runner-work/${n}";` ; `workDir.default = workDirFor config.homelab.githubRunner.name;`. Ajouter options `prName` (default `"hyper-pr"`, description non vide) et `prLabels` (default `[ "self-hosted" "linux" "x64" "hyper-pr" ]`, description non vide). Garder `name` default `"hyper"` et `labels` par défaut inchangés.

- [ ] **Step 2: Déclarer user, config OpenCode et secret du runner PR**

Dans `config = lib.mkIf cfg.enable` :

```nix
users.groups.github-pr = { };
users.users.github-pr = {
  isSystemUser = true;
  group = "github-pr";
  home = "/var/lib/github-pr";
  createHome = true;
};
age.secrets."opencode-auth" = { owner = "github-pr"; mode = "0400"; };

environment.etc."github-pr/opencode/opencode.json".text =
  builtins.toJSON (import ./_opencode-settings.nix);

systemd.tmpfiles.rules = [
  "d /var/lib/github-pr/.local/share 0700 github-pr github-pr -"
  "d /var/lib/github-pr/.local/share/opencode 0700 github-pr github-pr -"
  "d /var/lib/github-pr/.cache 0700 github-pr github-pr -"
  "r /var/lib/github-pr/.local/share/opencode/auth.json - - - -"
];
```

Et sur `systemd.services."github-runner-${cfg.prName}"` :
`preStart = "${lib.getExe pkgs.opencode} --standalone auth import ${config.age.secrets."opencode-auth".path}";`.

- [ ] **Step 3: Déclarer le runner `hyper-pr` et garder le durcissement**

Conserver `services.github-runners.${cfg.name}` (deploy, `logikdev`, labels `cfg.labels`, `HOME=/home/logikdev`, `PATH` explicite actuel, durcissement retiré). Ajouter :

```nix
services.github-runners.${cfg.prName} = {
  enable = true;
  inherit (cfg) url;
  name = cfg.prName;
  workDir = workDirFor cfg.prName;
  tokenFile = config.age.secrets."github-homelab-token".path;
  user = "github-pr";
  group = "github-pr";
  noDefaultLabels = true;
  extraLabels = cfg.prLabels;
  replace = true;
  extraPackages = with pkgs; [ gh opencode jq gnugrep gnused findutils ];
  extraEnvironment = {
    HOME = "/var/lib/github-pr";
    USER = "github-pr";
    LOGNAME = "github-pr";
    XDG_CONFIG_HOME = "/etc/github-pr";
    OPENCODE_DISABLE_AUTOUPDATE = "true";
  };
  serviceOverrides = { };
};
```

Ne pas poser `ProtectHome=false`/`NoNewPrivileges=false` sur ce runner : garder les defaults du module (`ProtectSystem=strict`, `ProtectHome=true`, `NoNewPrivileges=true`, `PrivateUsers=true`, etc.). Dans `systemd.services` : garder le bloc existant de `github-runner-${cfg.name}` (deploy) et ajouter pour `"github-runner-${cfg.prName}"` : `restartIfChanged = false; stopIfChanged = false;` et `serviceConfig.StateDirectory = lib.mkForce [ "github-runner/${cfg.prName}" "github-runner-work/${cfg.prName}" ];` (même contrainte StateDirectory que le deploy pour le workdir). Ajouter aussi le StateDirectory workdir pour le deploy (réutiliser une logique commune si possible). Vérifier que `nix.settings.allowed-users` reste `[ "*" ]` (aucune modif).

- [ ] **Step 4: Vérifier l'éval**

```bash
nix eval --json .#nixosConfigurations.hyper.config.services.github-runners \
  --apply 'r: builtins.mapAttrs (n: v: { user = v.user; labels = v.extraLabels; }) r'
# attendu : hyper -> logikdev + labels hyper ; hyper-pr -> github-pr + labels hyper-pr
nix eval --json .#nixosConfigurations.hyper.config.users.users.github-pr.isSystemUser
# attendu : true
nix eval --json .#nixosConfigurations.hyper.config.environment.etc --apply 'e: builtins.hasAttr "github-pr/opencode/opencode.json" e'
# attendu : true
nix eval --json .#nixosConfigurations.hyper.config.age.secrets.opencode-auth.owner
# attendu : "github-pr"
nix eval --json .#nixosConfigurations.hyper.config.systemd.services.\"github-runner-hyper-pr\".serviceConfig.StateDirectory
nix fmt -- --no-cache && nix flake check
```

- [ ] **Step 5: Commit**

```bash
git add modules/features/dev/github-runner.nix
git commit -m "feat(ci): runner PR dédié github-pr sandboxé, runner hyper réservé au deploy"
```

---

### Task 6: `deploy.yml` séparé et garde-fou timers testable

**Files:**
- Create: `scripts/ci-deploy-hyper.sh`
- Create: `.github/workflows/deploy.yml`
- Modify: `.github/workflows/ci.yml` (retirer le job `deploy` ; le reste sera remplacé en Task 7)

**Interfaces:**
- `bash scripts/ci-deploy-hyper.sh` : liste les timers `restic-backups-*.timer`, `pgbackrest-*.timer`, `restic-verify.timer`, `postgres-restore-drill.timer` actifs (lus via `sudo systemctl list-units --type=timer --state=active --no-legend --no-pager`), les arrête, installe un trap `EXIT` qui réarme uniquement les timers effectivement arrêtés ; attend que `restic-backups-*.service`, `pgbackrest-*.service`, `restic-verify.service`, `postgres-restore-drill.service` ne soient plus `running,activating` (borne `CI_DEPLOY_TIMEOUT_SECONDS`, défaut 1800, poll `CI_DEPLOY_POLL_SECONDS`, défaut 30) ; timeout → stderr + exit 1 sans déployer ; puis exécute `homelab-deploy --skip-sync`. Le trap s'exécute en succès comme en échec.
- `.github/workflows/deploy.yml` : `on: push branches [main], workflow_dispatch` ; `concurrency: { group: deploy-main, cancel-in-progress: false }` ; job `deploy` sur `[self-hosted, linux, x64, hyper]`, `timeout-minutes: 75`, `permissions: { contents: read }`, env `NH_OS_FLAKE`/`NH_FLAKE` = `${{ github.workspace }}`, `PATH=/run/wrappers/bin:/home/logikdev/.nix-profile/bin:/run/current-system/sw/bin` ; étapes `actions/checkout@v4`, `bash scripts/ci-deploy-hyper.sh`, notification ntfy `if: always()` (même texte/format qu'actuellement, topic `homelab-alerts`, `NTFY_CLICK` vers le run).

- [ ] **Step 1: Écrire `scripts/ci-deploy-hyper.sh`**

Utiliser `set -euo pipefail` et un trap `EXIT` qui boucle sur le tableau des timers arrêtés (`sudo systemctl start "$t"`). Ne pas utiliser `grep -v` sur des noms de services inexistants sans `|| true` (le script doit rester robuste sous `set -e`). Ne pas lancer `homelab-deploy` si le timeout est atteint.

- [ ] **Step 2: Tester `scripts/ci-deploy-hyper.sh` avec des stubs**

```bash
d=$(mktemp -d); mkdir -p "$d/bin"
cat > "$d/bin/sudo" <<'SH'
#!/usr/bin/env bash
exec "$@"
SH
cat > "$d/bin/systemctl" <<'SH'
#!/usr/bin/env bash
echo "SYSTEMCTL $*" >> "$CALLS"
case "$*" in
  *"list-units --type=timer"*) printf '%s\n' "${TIMERS:-restic-backups-foo.timer restic-verify.timer}" ;;
  *"list-units --type=service"*)
    if [ -n "${ACTIVE_ONCE:-}" ] && [ ! -f "$STATE/seen" ]; then touch "$STATE/seen"; printf '%s\n' "$ACTIVE_ONCE"; fi ;;
esac
SH
cat > "$d/bin/homelab-deploy" <<'SH'
#!/usr/bin/env bash
echo "DEPLOY $*" >> "$CALLS"
exit "${DEPLOY_RC:-0}"
SH
chmod +x "$d/bin/"*; export CALLS="$d/calls" STATE="$d"
# cas succès : timers stoppés, puis deploy, puis timers relancés
: > "$CALLS"; PATH="$d/bin:$PATH" DEPLOY_RC=0 bash scripts/ci-deploy-hyper.sh
# vérifier : SYSTEMCTL stop ...timer avant DEPLOY --skip-sync, puis SYSTEMCTL start ...
# cas échec deploy : timers relancés quand même, exit != 0
: > "$CALLS"; (PATH="$d/bin:$PATH" DEPLOY_RC=1 bash scripts/ci-deploy-hyper.sh) && exit 1
grep -q 'SYSTEMCTL start restic-backups-foo.timer' "$CALLS"
# cas timeout : service actif avec timeout 0 -> pas de DEPLOY, timers relancés, exit != 0
: > "$CALLS"; rm -f "$STATE/seen"; (PATH="$d/bin:$PATH" CI_DEPLOY_TIMEOUT_SECONDS=0 CI_DEPLOY_POLL_SECONDS=0 ACTIVE_ONCE=restic-backups-foo.service bash scripts/ci-deploy-hyper.sh) && exit 1
! grep -q '^DEPLOY' "$CALLS"; grep -q 'SYSTEMCTL start restic-verify.timer' "$CALLS"
# cas attente : actif au premier poll puis vide -> deploy appelé
: > "$CALLS"; rm -f "$STATE/seen"; PATH="$d/bin:$PATH" CI_DEPLOY_POLL_SECONDS=0 ACTIVE_ONCE=restic-backups-foo.service bash scripts/ci-deploy-hyper.sh
grep -q '^DEPLOY --skip-sync' "$CALLS"
rm -rf "$d"
```

Adapter le stub `systemctl` à la forme exacte des arguments de `list-units` écrite à l'étape 1, et vérifier l'ordre exact (`stop` avant attente/deploy, `start` après) plutôt que seulement la présence.

- [ ] **Step 3: Écrire `deploy.yml` et retirer le job `deploy` de `ci.yml`**

Copier la notification ntfy du job deploy actuel dans `deploy.yml` (succès/échec, `job.status`, `GITHUB_REPOSITORY`, `GITHUB_SHA`, `GITHUB_RUN_ID`). Retirer de `ci.yml` tout le bloc `deploy:` et l'env `NH_*` devenu inutile (garder les jobs PR en attendant Task 7).

- [ ] **Step 4: Valider YAML/expressions**

```bash
nix run nixpkgs#actionlint -- .github/workflows/deploy.yml .github/workflows/ci.yml
```

- [ ] **Step 5: Commit**

```bash
git add scripts/ci-deploy-hyper.sh .github/workflows/deploy.yml .github/workflows/ci.yml
git commit -m "feat(ci): workflow deploy séparé et garde-fou timers testable"
```

---

### Task 7: Boucle CI dans `ci.yml` (`meta`, `check`, `review`, `fix`, `merge`)

**Files:**
- Modify: `.github/workflows/ci.yml`

**Interfaces:**
- Consomme `scripts/ci-review-verdict.sh`, `scripts/ci-autofix-guard.sh`, `scripts/ci-pr-meta.sh` (Task 2) ; runners `hyper-pr` (Task 5) ; `deploy.yml` (Task 6).
- Déclencheurs : `pull_request` types `[opened, synchronize, reopened, labeled, unlabeled, converted_to_draft, ready_for_review]` ; `workflow_dispatch` input `pr` (string, required). Concurrence `ci-pr-${{ github.event.pull_request.number || inputs.pr }}`, `cancel-in-progress: true`. Permissions top-level `{ contents: read, pull-requests: read }`. Env global `PR_NUMBER: ${{ github.event.pull_request.number || inputs.pr }}`.

- [ ] **Step 1: Écrire les jobs `meta`, `check`, `review`**

- `meta` (runs-on `[self-hosted, linux, x64, hyper-pr]`, timeout 5) : `gh pr view "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --json state,headRefName,headRefOid,isCrossRepository,isDraft,labels,commits > pr.json` (GH_TOKEN=`${{ github.token }}`), puis `bash scripts/ci-pr-meta.sh pr.json >> "$GITHUB_OUTPUT"` ; job outputs `valid`, `head_sha`, `head_ref`, `eligible`, `autofix_count`. Ce job n'a pas besoin de checkout : soit appeler le script depuis un checkout léger `actions/checkout@v4` (ref `github.sha`, `sparse-checkout` inutile), soit copier les helpers ; **choisir le checkout** pour rester simple (`persist-credentials: false`).
- `check` (`needs: meta`, `if: needs.meta.outputs.valid == 'true'`, timeout 30, permissions `{ contents: read }`) : `actions/checkout@v4` avec `ref: ${{ needs.meta.outputs.head_sha }}`, `persist-credentials: false` ; étape `nix flake check 2>&1 | tee check.log` avec `shell: bash` et `set -o pipefail` (ou `pipesfail` dans `bash -e`), artefact `check-log` uploadé en `if: always()` (`path: check.log`, `retention-days: 1`).
- `review` (`needs: [meta, check]`, timeout 50, `opencode` borné à 40 min par `timeout --kill-after=30s 40m`, permissions `{ contents: read, pull-requests: write }`) : `actions/checkout@v4` `ref: ${{ needs.meta.outputs.head_sha }}`, `persist-credentials: false` ; vérification `headRefOid == head_sha` puis `gh pr diff "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" > pr.diff` (GH_TOKEN=`${{ github.token }}`) ; `timeout --kill-after=30s 40m opencode run --standalone --agent reviewer --archived --auto --file pr.diff "<prompt>" > review.md` avec le prompt :

```text
Relis ce diff de pull request du dépôt nixos-config. Ton périmètre est uniquement les bugs de la feature : défauts de logique, régressions, références ou configuration cassées, rupture de build ou d'évaluation introduits par le diff. Le checkout du dépôt est à côté de pr.diff : vérifie les symboles et options plutôt que de supposer. Limite tes lectures aux fichiers du diff et à leurs dépendances directes : pas d'audit exhaustif du reste du dépôt. N'audite pas l'architecture, la sécurité, les choix de conception, la dérive doc/spec/plan, le style ni les problèmes préexistants : ces sujets sont hors périmètre de cette revue. Ne signale que des défauts étayés par le diff ou le checkout, classe-les par sévérité (bloquant, important, mineur), cite chemin/fichier.ext:ligne et donne une recommandation actionnable. Un problème bloquant casse le build ou l'évaluation ; un problème important est un bug ou une régression fonctionnelle. Termine par une dernière ligne unique et exacte : VERDICT: OK si aucun problème bloquant ou important (les mineurs seuls donnent OK), sinon VERDICT: FIX. Ne modifie rien. Réponds en français.
```

  Puis `verdict="$(bash scripts/ci-review-verdict.sh review.md)"`, écrire `verdict=$verdict` dans `$GITHUB_OUTPUT` (job output `verdict`), upload artefact `review-output` (`review.md`), et `gh pr comment "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --body-file review.md` (GH_TOKEN=`${{ github.token }}`). Si `verdict=UNKNOWN`, ajouter un commentaire (ou une ligne en tête du commentaire) « verdict illisible : ni correction ni merge automatique ». Le job n'est pas un status requis par `main`.

- [ ] **Step 2: Écrire le job `fix`**

Déclenchement : `needs: [meta, check, review]`, `if: always() && needs.meta.result == 'success' && needs.meta.outputs.eligible == 'true' && (needs.check.result == 'failure' || needs.review.outputs.verdict == 'FIX')`, timeout 35, permissions `{ contents: write, pull-requests: write, actions: write }`.

Étapes :
1. **Budget** : si `needs.meta.outputs.autofix_count >= 3` → `gh pr comment` « plafond de 3 tours autofix atteint : intervention humaine requise » puis marquer la suite sautée (step output), pas de push.
2. **Checkout** : `actions/checkout@v4` `ref: ${{ needs.meta.outputs.head_sha }}`, `fetch-depth: 0`, `persist-credentials: false`.
3. **Artefacts** : télécharger `check-log` vers `${{ runner.temp }}/check-log` et, si `needs.review.outputs.verdict == 'FIX'`, `review-output` vers `${{ runner.temp }}/review-output` (`actions/download-artifact@v4`). Jamais dans le workspace (ne pas polluer le diff du fixer).
4. **Fixer** : `opencode run --standalone --agent fixer --archived --auto` avec `--file "$RUNNER_TEMP/check-log/check.log"` (si check rouge) et/ou `--file "$RUNNER_TEMP/review-output/review.md"` (si verdict FIX), prompt « Corrige les points indiqués, mets à jour doc/spec si nécessaire en respectant le formatage du dépôt. N'exécute aucune commande shell, ne commite pas et ne pousse pas. » Sans `GH_TOKEN` dans l'environnement du fixer.
5. **Garde-fou** : `set +e; out="$(bash scripts/ci-autofix-guard.sh 2>guard.err)"; rc=$?; set -e`. `rc=2` → commentaire « aucune correction proposée », fin (succès). `rc=3` → commentaire avec les chemins interdits, fin (succès, pas de push). `rc=0` → continuer.
6. **Commit + push + dispatch** (env `GH_TOKEN: ${{ github.token }}` uniquement sur cette étape) :
   - `git config user.name "github-actions[bot]"`, `user.email "41898282+github-actions[bot]@users.noreply.github.com"` ;
   - avec `AUTOFIX_COUNT: ${{ needs.meta.outputs.autofix_count }}` et `HEAD_REF: ${{ needs.meta.outputs.head_ref }}` dans l'env de l'étape : `git add -A` ; `git commit -m "fix(ci): autofix (tour $((AUTOFIX_COUNT + 1)))"` ;
   - `git push "https://x-access-token:${GH_TOKEN}@github.com/${GITHUB_REPOSITORY}.git" "HEAD:refs/heads/${HEAD_REF}"` avec `HEAD_REF` = `needs.meta.outputs.head_ref` ;
   - `gh workflow run ci.yml --repo "$GITHUB_REPOSITORY" --ref "$HEAD_REF" -f pr="$PR_NUMBER"` (relance la boucle, le push par `GITHUB_TOKEN` ne déclenchant pas `pull_request`).

- [ ] **Step 3: Écrire le job `merge`**

`needs: [meta, check, review]`, `if: always() && needs.meta.result == 'success' && needs.meta.outputs.eligible == 'true' && needs.check.result == 'success' && needs.review.outputs.verdict == 'OK'`, timeout 10, permissions `{ contents: write, pull-requests: write, actions: write }`, pas de checkout. Étapes (GH_TOKEN=`${{ github.token }}`) :
1. `gh pr merge "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --squash --delete-branch` ;
2. vérifier `gh pr view "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --json state --jq .state` == `MERGED` sinon exit 1 ;
3. `gh workflow run deploy.yml --repo "$GITHUB_REPOSITORY" --ref main` (le merge par `GITHUB_TOKEN` ne déclenche pas `push main`).

- [ ] **Step 4: Valider le workflow**

```bash
nix run nixpkgs#actionlint -- .github/workflows/ci.yml .github/workflows/deploy.yml
```

Vérifier aussi que chaque job déclare `timeout-minutes`, que `pull_request_target` est absent, et que les permissions de chaque job sont exactement celles listées ci-dessus.

- [ ] **Step 5: Commit**

```bash
git add .github/workflows/ci.yml
git commit -m "feat(ci): boucle check/review/fix/merge avec verdict et auto-merge sur label automerge"
```

---

### Task 8: Documentation, AGENTS, spec usine à tickets et template PR

**Files:**
- Modify: `docs/ci-github-actions.md`
- Modify: `AGENTS.md`
- Modify: `.agents/specs/2026-12-14-usine-a-tickets-design.md`
- Modify: `.github/pull_request_template.md`

**Interfaces:**
- Aucune interface code ; aligne la doc sur Tasks 1–7.

- [ ] **Step 1: Réécrire `docs/ci-github-actions.md`**

Mettre à jour : schéma de flux (`check` → `review` verdict → `fix` → dispatch → merge sur `automerge` → deploy) ; tableau des deux runners (`hyper`, `hyper-pr`) ; secrets (admin hyper seulement, agent hyper+m4, `opencode-auth` hyper) et rotation ; `ci.yml` vs `deploy.yml` ; verdict `OK/FIX/UNKNOWN` et signification ; boucle plafonnée à 3 et garde-fous `.github/workflows/**`/`secrets/**` ; auto-merge seulement label `automerge`, PR interne non draft, `check` vert + verdict `OK`, merge puis `workflow_dispatch deploy.yml` ; garde-fou timers arrêtés/réarmés ; permissions par agent (`ops` seul commit/push/pr create) ; vérification bout en bout mise à jour ; dépannage (`hyper-pr` sandbox, auth `opencode-auth`, dispatch).

- [ ] **Step 2: Mettre à jour `AGENTS.md`**

Actualiser le bullet pipeline GitHub Actions (ligne ~23), le bullet secret `github-homelab-token` + nouveaux secrets (ligne ~63), et le quirk CI (ligne ~100) : deux runners, boucle, label `automerge`, auto-merge conditionnel, tokens séparés, dispatch deploy ; ne plus écrire « le merge squash est un geste humain » sans qualification.

- [ ] **Step 3: Aligner la spec usine à tickets et le template PR**

Dans `.agents/specs/2026-12-14-usine-a-tickets-design.md` : remplacer « Pas de merge automatique » et les passages « l'humain merge » par : la PR est mergée par l'humain ou automatiquement par la CI quand elle porte le label `automerge`, `check` est vert et le verdict du reviewer est `OK`. Dans `.github/pull_request_template.md` : préciser la case revue (verdict `OK`/`FIX`, boucle autofix) et le label `automerge` (opt-in humain).

- [ ] **Step 4: Vérifier docs et format**

```bash
nix fmt -- --no-cache
nix flake check
```

- [ ] **Step 5: Commit**

```bash
git add docs/ci-github-actions.md AGENTS.md .agents/specs/2026-12-14-usine-a-tickets-design.md .github/pull_request_template.md
git commit -m "docs(ci): boucle review/fix, runners séparés et auto-merge sur label"
```

---

### Task 9: Déploiement et vérification bout en bout (T-0026)

**Files:**
- Aucun fichier prévu ; mises à jour éventuelles de doc/AGENTS si la vérification révèle des ajustements, et clôture semis.

**Interfaces:**
- Consomme tout le travail Tasks 1–8.

- [ ] **Step 1: Déployer m4 et hyper**

  - m4 (geste humain Touch ID) : `sudo darwin-rebuild switch --flake .#m4` depuis le worktree ; vérifier dans un nouveau shell que `GH_TOKEN` est non vide et `gh auth status` OK (token agent), et que le secret admin m4 a disparu (`test ! -e /run/agenix/github-homelab-token`).
  - hyper (via le runner existant ou `homelab-deploy hyper` depuis m4) : vérifier `/run/agenix/github-agent-token` et `/run/agenix/opencode-auth` présents, `github-pr` peut lire `opencode-auth` (`sudo -u github-pr test -r /run/agenix/opencode-auth`), ne peut pas lire le PAT admin (`sudo -u github-pr test ! -r /run/agenix/github-homelab-token`).
  - Vérifier `systemctl --failed` vide, `systemctl is-system-running`, `github-runner-hyper` et `github-runner-hyper-pr` actifs ; sur GitHub (`gh api repos/.../actions/runners`) deux runners online avec labels exacts `hyper` et `hyper-pr`.

- [ ] **Step 2: Tester les jobs sandboxés sur hyper**

  - Lancer une PR d'essai (modif doc mineure, branche interne) sans label `automerge` : vérifier que `check` et `review` tournent sur `hyper-pr` (pas `hyper`), que le checkout est présent dans `review`, que le commentaire contient le verdict, et qu'aucun `fix`/`merge` ne tourne ; vérifier que la PR reste ouverte.
  - Tester le sandbox : dans un job (ou via un échec volontaire de check), vérifier que `sudo -n true` échoue et que `/run/agenix/github-homelab-token` est illisible pour `github-pr` ; ajuster `serviceOverrides` si `nix flake check`/`gh`/`opencode` échoue dans le durcissement (documenter l'exception minimale).
  - PR d'essai avec label `automerge` : vérifier `check` vert, `review` `VERDICT: OK`, `merge` squash + suppression de branche, puis `deploy.yml` lancé par `workflow_dispatch`, hyper activé, notification ntfy de succès. Si le reviewer rend `FIX`, vérifier que `fix` pousse un commit `fix(ci): autofix (tour 1)`, que `ci.yml` est relancé par dispatch, et que le tour suivant conclut ; tester le plafond 3 tours si un cycle ne converge pas (sinon vérifier le comptage via `scripts/ci-pr-meta.sh` sur la PR).
  - PR avec `check` rouge (sans label) : `mergeable_state=blocked` / merge impossible ; vérifier qu'un `workflow_dispatch` manuel ou une PR avec label relance la boucle correctement.

- [ ] **Step 3: Revert et clôture**

  - Ouvrir une PR de revert du commit squash d'une PR d'essai, la faire passer par la CI (label `automerge` ou merge humain), vérifier le redéploiement de hyper et la disparition de la feature.
  - Mettre à jour le hub semis (`~/Homelab/semis`) : lier les commits, passer les tickets concernés `fait`, `semis release S-0005` si plus rien d'ouvert, committer/pousser selon la demande humaine. Nettoyer worktree/branche après merge si applicable.
