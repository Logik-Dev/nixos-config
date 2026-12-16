# OpenCode — skills et environnement agent

Deux familles de skills sont installées, plus une série de skills maison qui
encodent les pièges du dépôt. Tout est **déclaratif et épinglé** (aucun
`npx skills add`, aucun plugin installé au runtime).

## Ce qui est installé

| Source | Emplacement | Contenu |
|---|---|---|
| Superpowers 7.1.0 (plugin) | `modules/features/dev/superpowers.nix` | 14 skills : brainstorm, plans, TDD, debug, review, vérification |
| mattpocock/skills | `modules/features/dev/agent-skills.nix` | `retro`, `handoff`, `wizard` (les seuls non redondants ici) |
| Skills maison | `modules/features/dev/skills/` | `homelab-deploy`, `systemd-forensics`, `nix-module-change`, `docs-sync`, `rust-crate-change`, `git-sync`, `semis`, `ddd` |

Le plugin Superpowers injecte `using-superpowers` à chaque tour : l'agent
**cherche une skill avant de répondre**. Les instructions d'`AGENTS.md` priment
explicitement sur les skills (clause upstream), d'où les préférences déclarées
plus bas.

## Le patch de Superpowers

`docs/superpowers` → `.agents`. `checks.docs-coverage` exige que tout `.md`
sous `docs/` figure dans `SUMMARY.md` ; les specs et plans produits par
l'agent ne doivent pas casser le build. Les specs vont dans `.agents/specs/`
(versionnées), les plans/ledgers éphémères dans `.agent-plans/<horodatage>/`.

Le patch a une assertion de build : si upstream change ce chemin, la dérivation
échoue bruyamment (pas de dérive silencieuse). Le skill upstream
`using-git-worktrees` est conservé tel quel (git worktrees natifs).

## Préférences déclarées (AGENTS.md)

- Worktrees git natifs (skill upstream `using-git-worktrees`) pour isoler un
  travail ; `.worktrees/` est ignoré.
- Branche par feature ; checkpoints par `git add`/`git commit -m`, message
  Conventional Commits.
- Jamais `git commit`/`push` sans demande explicite.
- Plans/specs hors `docs/` (voir ci-dessus).
- TDD réel uniquement sur `homelab-tools`, `lab-doc`, l'orchestrateur Python ;
  ailleurs la boucle de test est `nix flake check`.

## Domaines (DDD léger)

Le vocabulaire d'une application vit dans **semis** (`~/Homelab/semis/domains/<app>.md`),
source unique : les dépôts applicatifs n'en gardent aucune copie. La fiche naît
à la validation d'une spec (section `## Domaine`), via `semis domain new <app>`,
puis vit avec le code. La skill `ddd` impose de la lire avant d'écrire, de
nommer types/fonctions/tests d'après le glossaire, d'isoler chaque contexte
délimité et de figer chaque invariant par un test ; `semis check` valide la
structure des fiches.

## Clés git (choix « B » : moindre privilège sur l'hôte agent)

| Hôte | Authentification | Signature |
|---|---|---|
| **m4** | clé de compte personnelle (tous les dépôts) | `github-signing-key` (compte) |
| **hyper** | `github-deploy-key` (dépôt Nixos) + `github-semis-deploy-key` (hub semis) — deploy keys **repo-scoped** (write), une par dépôt | `github-signing-key` (compte) |

- Les deux clés de signature sont en agenix (`secrets/hosts/{m4,hyper}/github-signing-key.age`, `owner = logikdev`, `mode = 0400`), clés publiques dans
  `secrets/github-{m4,hyper}-signing.pub`.
- Les deploy keys d'hyper : `secrets/hosts/hyper/github-deploy-key.age` (dépôt
  Nixos, clé publique `secrets/github-hyper-deploy.pub`) et
  `secrets/hosts/hyper/github-semis-deploy-key.age` (hub `semis`, clé publique
  `secrets/github-hyper-semis-deploy.pub`), enregistrées chacune dans **dépôt →
  Settings → Deploy keys** avec write access. Une deploy key ne peut pas signer.
- Auth hyper : alias `github-nixos` + `url."git@github-nixos:…".insteadOf`
  (`modules/hosts/hyper/home.nix`) et alias `github-semis` pour le hub —
  **hyper uniquement**. m4 et sonicmaster n'ont ni les alias ni les deploy keys :
  m4 utilise sa clé de compte, sonicmaster n'a pas d'accès GitHub.
- Signature : `signing.key = /run/agenix/github-signing-key` dans git.
  `~/.config/git/allowed_signers` contient les deux clés publiques de signature
  (vérification locale ; GitHub vérifie de son côté).

Rotation : régénérer la paire, remplacer le `.age` (`agenix edit`), `agenix
rekey`, puis remplacer la clé publique dans GitHub (deploy key et/ou signing
key). Révoquer l'ancienne.

## Pipeline PR, `gh` et agents

- **`gh`** est installé via le module home-manager `github` (importé par
  `dev`, donc partout). Git reste sur les clés SSH ci-dessus (`gh` sans
  credential helper HTTPS, `git_protocol = ssh`).
- **`GH_TOKEN`** vient du PAT d'exécution `github-agent-token` (fine-grained
  `Logik-Dev/nixos-config` : `Pull requests: read/write`, `Contents: read`,
  **sans** `Administration` ; jamais dans le store). Exposé au service
  `opencode-remote` sur hyper par `LoadCredential`, et aux shells de m4/hyper
  uniquement par le module `github-token` (`programs.fish.shellInit` pour fish
  et `programs.nushell.extraConfig` pour Nushell, lisant
  `/run/agenix/github-agent-token` ; pas sur sonicmaster). Le PAT admin
  `github-homelab-token` est réservé au wizard et à l'enregistrement des runners
  (`tokenFile`).
- **Permissions OpenCode** (`modules/features/dev/_opencode-settings.nix`,
  schéma V2 `permissions`/`agents`, partagé avec le runner CI `github-pr`) :
  `git commit*`, `git push*` et `gh pr create*` sont en `ask` globalement et
  autorisés pour le seul agent `ops` ; `gh pr merge*`, `git reset --hard*`,
  `git clean*`, `sudo`, `nh`, `nixos-rebuild`, `homelab-deploy`, `systemctl`,
  `rm` en `ask` ; les commandes disque destructrices restent en `deny`.
  `reviewer` est en lecture seule (`shell`, `edit`, `webfetch`, `websearch`,
  `subagent`, `question`, `external_directory` refusés), en variante `high`
  avec `steps = 16`, et `fixer` (CI) peut seulement éditer le
  workspace (`shell` refusé) ; les chemins interdits (`.github/**`,
  `secrets/**`, `scripts/ci-*`, `scripts/github-bootstrap.sh`, `flake.nix`,
  `modules/hosts/*/{configuration,home}.nix`, `modules/features/security/**`,
  `modules/features/dev/{github-runner,_opencode-settings,opencode-remote,opencode,github-token,github}.nix`)
  sont listés dans [`ci-github-actions.md`](ci-github-actions.md).
- **Prompt `ops`** : clone principal sur `main` propre ; worktree
  `.worktrees/<slug>` sur `feat/<slug>`, commit, `nix flake check`, push de la
  branche et `gh pr create` (titre = message final, corps = template de PR). Il
  ne pose pas le label `automerge` lui-même et ne merge pas manuellement : la CI
  merge en squash quand `check` est vert, le verdict reviewer est `OK` et le
  label `automerge` est posé par l'humain (sinon merge humain sur GitHub).
  Après merge, `git fetch` + `git pull --ff-only` sur `main`, suppression du
  worktree et de la branche.
- **Agent `ops` unique** : `ops` porte tout le flux git/PR. Le `reviewer`
  local reste pour les plans ; la revue du diff d'une PR est le job CI
  `review` (verdict `OK`/`FIX`/`UNKNOWN`), suivi de la boucle `fix` bornée à
  3 tours et du `merge` sur label `automerge` — détail dans
  [`ci-github-actions.md`](ci-github-actions.md).
- **Protection de `main`** : PR obligatoire, status check `check` requis,
  historique linéaire, squash-only, push direct interdit. Bootstrap humain :
  `scripts/github-bootstrap.sh` (deux PAT, auth OpenCode, secrets agenix,
  protection/labels). Doc complète : [`ci-github-actions.md`](ci-github-actions.md).

## Synchronisation du clone

Chaque hôte a son clone (`/home/logikdev/Homelab/Nixos`) ; plus de Syncthing sur
le dépôt.

- `homelab-deploy` fait un préflight `git fetch` + avance rapide
  **seulement sur `main` avec un arbre propre**.
- Sur hyper, `homelab.repoSync` (timer 10 min) maintient `lab-doc` à jour :
  fetch, puis avance rapide conditionnelle (sur `main`, arbre propre). Un arbre
  sale ou une autre branche = une session travaille → pas de synchronisation,
  métrique `nixos_config_sync_skipped`.
- `homelab.repoSync.extraRepos` ajoute le hub `semis` et `semis-cli` :
  `repo-sync-semis.timer` / `repo-sync-semis_cli.timer` (même cadence)
  écrivent leur `.prom` avec les métriques `repo_sync_semis_*` /
  `repo_sync_semis_cli_*`. Les noms `nixos_config_*` du dépôt principal sont
  inchangés (le script lit `SYNC_PROM`/`SYNC_PREFIX`).
- **Digest semis** : `semis-digest.timer` (lundi 08:00) lance
  `semis digest` depuis le clone et publie sur le topic ntfy `semis`
  (grant `write-only` dans `ntfy-setup`) ; les deux unités `repo-sync-semis` et
  `semis-digest` ont `ConditionPathExists` pour être sautées tant que le clone
  manque.
- Métriques : `nixos_config_behind_commits`, `nixos_config_fetch_ok`,
  `nixos_config_sync_timestamp` (textfile
  `/var/lib/node-exporter-textfile/repo-sync.prom`) ; équivalent
  `repo_sync_semis_*` pour le hub.

## Mettre à jour

| Quoi | Comment |
|---|---|
| Superpowers | bumper `version` + `hash` dans `superpowers.nix` (`nix flake prefetch github:obra/superpowers/vX.Y.Z --json`) |
| mattpocock/skills | bumper `rev` (sha de commit, **jamais** une branche) + `hash` : `nix flake prefetch github:mattpocock/skills/<sha> --json` |
| Skill maison | éditer `modules/features/dev/skills/<id>/SKILL.md`, `nix fmt`, rebuild |

## Vérifier

```bash
# skills découvertes par OpenCode
opencode run --standalone "liste les skills disponibles" | head -40

# plugin chargé
opencode run --standalone --print-logs "hello" 2>&1 | grep -i superpowers

# bundle et plugin
nix eval --json .#darwinConfigurations.m4.config.home-manager.users.logikdev.programs.opencode.settings \
  --apply 'x: { inherit (x) plugins skills; }'
```

Un skill inconnu ou ignoré : vérifier son `description` (sans description, il
n'est pas annoncé), l'ID dérivé du **nom de dossier**, et
`metadata.opencode/autoinvoke: false` s'il est volontairement manuel.
