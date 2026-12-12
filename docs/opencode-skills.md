# OpenCode — skills et environnement agent

Deux familles de skills sont installées, plus une série de skills maison qui
encodent les pièges du dépôt. Tout est **déclaratif et épinglé** (aucun
`npx skills add`, aucun plugin installé au runtime).

## Ce qui est installé

| Source | Emplacement | Contenu |
|---|---|---|
| Superpowers 7.1.0 (plugin) | `modules/features/dev/superpowers.nix` | 14 skills : brainstorm, plans, TDD, debug, review, vérification |
| mattpocock/skills | `modules/features/dev/agent-skills.nix` | `retro`, `handoff`, `wizard` (les seuls non redondants ici) |
| Skills maison | `modules/features/dev/skills/` | `homelab-deploy`, `systemd-forensics`, `nix-module-change`, `docs-sync`, `rust-crate-change`, `jj-sync`, `using-git-worktrees` |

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

## Clés git (choix « B » : moindre privilège sur l'hôte agent)

| Hôte | Authentification | Signature |
|---|---|---|
| **m4** | clé de compte personnelle (tous les dépôts) | `github-signing-key` (compte) |
| **hyper** | `github-deploy-key` — deploy key **repo-scoped** (write), ce dépôt seulement | `github-signing-key` (compte) |

- Les deux clés de signature sont en agenix (`secrets/hosts/{m4,hyper}/github-signing-key.age`, `owner = logikdev`, `mode = 0400`), clés publiques dans
  `secrets/github-{m4,hyper}-signing.pub`.
- La deploy key d'hyper : `secrets/hosts/hyper/github-deploy-key.age`, clé
  publique `secrets/github-hyper-deploy.pub`, enregistrée dans **dépôt →
  Settings → Deploy keys** avec write access. Une deploy key ne peut pas signer.
- Auth hyper : alias `github-nixos` (`modules/hosts/hyper/home.nix`) +
  `url."git@github-nixos:…".insteadOf` — **hyper uniquement**. m4 et
  sonicmaster n'ont ni l'alias ni la deploy key : m4 utilise sa clé de compte,
  sonicmaster n'a pas d'accès GitHub.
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
- Métriques : `nixos_config_behind_commits`, `nixos_config_fetch_ok`,
  `nixos_config_sync_timestamp` (textfile
  `/var/lib/node-exporter-textfile/repo-sync.prom`).

## Mettre à jour

| Quoi | Comment |
|---|---|
| Superpowers | bumper `version` + `hash` dans `superpowers.nix` (`nix flake prefetch github:obra/superpowers/vX.Y.Z --json`) |
| mattpocock/skills | bumper `rev`/`hash` (`rev = "main"` + hash = contenu épinglé) |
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
