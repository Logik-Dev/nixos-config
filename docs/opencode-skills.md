# OpenCode — skills et environnement agent

Deux familles de skills sont installées, plus une série de skills maison qui
encodent les pièges du dépôt. Tout est **déclaratif et épinglé** (aucun
`npx skills add`, aucun plugin installé au runtime).

## Ce qui est installé

| Source | Emplacement | Contenu |
|---|---|---|
| Superpowers 7.1.0 (plugin) | `modules/features/dev/superpowers.nix` | 14 skills : brainstorm, plans, TDD, debug, review, vérification |
| mattpocock/skills | `modules/features/dev/agent-skills.nix` | `retro`, `handoff`, `wizard` (les seuls non redondants ici) |
| Skills maison | `modules/features/dev/skills/` | `homelab-deploy`, `systemd-forensics`, `nix-module-change`, `docs-sync`, `rust-crate-change`, `jj-sync`, `using-git-worktrees`, `semis`, `ddd` |

Le plugin Superpowers injecte `using-superpowers` à chaque tour : l'agent
**cherche une skill avant de répondre**. Les instructions d'`AGENTS.md` priment
explicitement sur les skills (clause upstream), d'où les préférences déclarées
plus bas.

## Les deux patchs de Superpowers

1. `docs/superpowers` → `.agents`. `checks.docs-coverage` exige que tout `.md`
   sous `docs/` figure dans `SUMMARY.md` ; les specs et plans produits par
   l'agent ne doivent pas casser le build. Les specs vont dans `.agents/specs/`
   (versionnées), les plans/ledgers éphémères dans `.agent-plans/<horodatage>/`.
2. `using-git-worktrees` est **retiré** de la source et remplacé par la version
   jj (`jj workspace add --colocate`) : `git worktree add` crée un état que jj ne
   voit pas.

Les deux patchs ont une assertion de build : si upstream change ces chemins, la
dérivation échoue bruyamment (pas de dérive silencieuse).

## Préférences déclarées (AGENTS.md)

- Pas de worktree git ; isolation = `jj workspace add --colocate .worktrees/<nom>`.
- Pas de branche git : checkpoints par `jj describe -m` + `jj new`.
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
- Signature : `signing.key = /run/agenix/github-signing-key` dans git **et** jj.
  `~/.config/git/allowed_signers` contient les deux clés publiques de signature
  (vérification locale ; GitHub vérifie de son côté).

Rotation : régénérer la paire, remplacer le `.age` (`agenix edit`), `agenix
rekey`, puis remplacer la clé publique dans GitHub (deploy key et/ou signing
key). Révoquer l'ancienne.

## Synchronisation du clone

Chaque hôte a son clone (`/home/logikdev/Homelab/Nixos`) ; plus de Syncthing sur
le dépôt.

- `homelab-deploy` fait un préflight `jj git fetch` + rebase **si la working copy
  est vide**.
- Sur hyper, `homelab.repoSync` (timer 10 min) maintient `lab-doc` à jour :
  fetch, puis rebase conditionnel (working copy vide). Working copy non vide =
  une session écrit → pas de rebase, métrique
  `nixos_config_sync_skipped`.
- `homelab.repoSync.extraRepos` ajoute le hub `semis` :
  `repo-sync-semis.timer` (même cadence) écrit
  `/var/lib/node-exporter-textfile/repo-sync-semis.prom` avec les métriques
  `repo_sync_semis_*`. Les noms `nixos_config_*` du dépôt principal sont
  inchangés (le script lit `SYNC_PROM`/`SYNC_PREFIX`).
- **Digest semis** : `semis-digest.timer` (lundi 08:00) lance
  `nix run . -- digest` depuis le clone et publie sur le topic ntfy `semis`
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
