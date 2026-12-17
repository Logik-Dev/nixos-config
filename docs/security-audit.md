# Audit sécurité automatique GitHub → Kaneo {#security-audit}

Le workflow `.github/workflows/audit.yml` lance un audit sécurité après chaque
`push` sur `main` et sur `workflow_dispatch` (toujours sur `main` via une garde
`github.ref == 'refs/heads/main'`). Le résultat est au plus une issue GitHub
par problème, synchronisée vers Kaneo par `kaneo-relay` (`issues.opened`).

## Déroulement

1. **`scan`** (runner `hyper-pr`, sandboxé) : `gitleaks` sur l'arbre courant
   (valeurs toujours caviardées, rapport brut supprimé), `zizmor` hors ligne
   sur `.github/workflows`, `osv-scanner` sur `Cargo.lock` et
   `package-lock.json`. Sortie normalisée : `scripts/audit_scan.py`. Un code
   de retour inattendu ou un rapport absent/invalide fait échouer le scan
   (fail-closed).
2. **`auditor`** (runner `hyper-pr`) : agent OpenCode `auditor` en lecture seule
   stricte (pas de shell, édition, réseau, sous-agent ni Kaneo), prompt dans
   `modules/features/dev/_opencode-settings.nix`. Il rend un unique bloc JSON
   de constats ; `scripts/audit_findings.py extract` le valide. Le contexte
   `existing-issues.json` ne contient que les issues d'audit encore ouvertes
   (les issues fermées sont exclues par `summarize-issues`).
3. **`publish`** (runner `hyper`, `logikdev`) : fusionne les constats,
   calcule une clé stable `sha256(rule + "\n" + anchor)[:16]` (l'ancrage est
   normalisé sans suffixe de ligne `:LIGNE` ou `:LIGNE:COLONNE`), relit les
   issues labellisées `audit` et applique le plan :
   - absente → création d'une issue avec marqueur `<!-- audit-key:KEY -->` ;
   - ouverte → ignorée ;
   - fermée `completed` → réouverture + commentaire ;
   - fermée `not_planned` → ignorée.

Le publieur utilise le secret agenix `github-audit-token` (PAT fine-grained
`Logik-Dev/nixos-config` limité à `Issues: read/write` + `Metadata: read`,
owner `logikdev` 0400). L'agent et le runner PR n'y ont jamais accès. Le jeton
n'est jamais passé en argument ni journalisé. Comme il ne s'agit pas du
`GITHUB_TOKEN` d'Actions, l'événement `issues` déclenche bien `kaneo-relay` et
crée la tâche Kaneo correspondante.

## Exploitation

```sh
# Créer le secret une seule fois (PAT Issues: read/write sur le dépôt)
tmp=$(mktemp); chmod 600 "$tmp"
printf '%s' '<PAT>' > "$tmp"
agenix edit -i "$tmp" -f secrets/hosts/hyper/github-audit-token.age
rm -f "$tmp"
git add secrets/hosts/hyper/github-audit-token.age
agenix rekey -a
git add -A secrets/rekeyed
```

Déployer hyper, puis redémarrer `github-runner-hyper-pr` si les paquets du
runner ont changé (les runners ne redémarrent pas au switch).

```sh
# Simulation sans création d'issue
gh workflow run audit.yml --ref main -f dry_run=true
gh run watch
```

Les labels (`audit`, `security`, `severity:*`, `source:*`) sont créés de façon
idempotente par le publieur. Un `audit.yml` déclenché sur une autre branche est
ignoré par la garde de `main`.
