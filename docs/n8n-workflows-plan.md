# n8n — workflows versionnés, store Postgres, task runners external (plan & runbook)

Rendre l'automatisation n8n **déclarative là où ça compte** : les workflows vivent
en JSON dans le repo, sont importés et publiés par l'unité elle-même au démarrage
(`ExecStartPre`), la base passe de SQLite à **PostgreSQL** (couverte par pgBackRest),
et les Code nodes s'exécutent dans les **task runners externes** (obligatoire à
terme : le mode internal est déprécié depuis n8n 3.0).

- Module : `modules/features/home/n8n.nix` (hôte hyper uniquement).
- Script de sync : `modules/features/home/n8n/sync.sh` (monté en wrapper store par
  le module, contrat d'env surchargeable pour les tests).
- Workflows : `modules/features/home/n8n/workflows/` — un `.json` par workflow,
  nom de fichier = ID n8n (clé d'idempotence), exportés par
  `n8n export:workflow --backup`.
- Secrets agenix (hyper) : `n8n-encryption-key` (clé de chiffrement des
  credentials) et `n8n-runners-auth-token` (broker ↔ runners).
- Check : `checks.n8n-workflows` (`modules/flake/checks.nix`).

## 1. Ce que « déclaratif » recouvre exactement

| Élément | Source de vérité | Mécanisme |
|---|---|---|
| Définition des workflows | `workflows/*.json` du repo | `n8n import:workflow --separate` en `preStart`, puis `publish:workflow --id` |
| Publication | liste `publishedIds` dans `n8n.nix` | `publish:workflow --id=<id>` (n8n 2.0 : plus d'actif/inactif, pas de `--all`) |
| Base (store, executions, credentials) | PostgreSQL `n8n` | pgBackRest (PITR) + `pg_dumpall` (filet logique) |
| Clé de chiffrement des credentials | agenix `n8n-encryption-key` | `N8N_ENCRYPTION_KEY_FILE` → `LoadCredential` |
| Task runner JS | module nixpkgs `services.n8n.taskRunners` | mode external, unité `n8n-task-runner` |
| Credentials (contenu) | **hors repo** (UI n8n, chiffrés en base par la clé) | jamais exportés vers le repo |

Le modèle est un **GitOps à sens unique** : le repo écrase l'état des workflows à
chaque (re)démarrage. Toute édition faite dans l'UI est **perdue au prochain
démarrage** — c'est le comportement voulu ; pour la conserver, on la capture
(§ 4) puis on la commit.

## 2. Motifs et pièges vérifiés

- **`sudo -u n8n` depuis l'hôte ne fonctionne pas.** Le `StateDirectory` est
  monté en *idmapped mount* par systemd (DynamicUser) : l'hôte voit tout en
  `nobody:65534` et `/var/lib/private` est 0700 root →
  `EACCES: mkdir '/var/lib/n8n/.n8n'` sur toute commande CLI n8n lancée de
  l'extérieur (testé en prod). Toutes les opérations CLI doivent donc passer par
  l'unité (`preStart`), d'où le mécanisme de flag de capture.
- **Un `ExecStartPre` qui échoue bloque le démarrage de n8n.** La garde « pas
  d'owner » existe pour ça : sur une base neuve (migrations créent les tables mais
  aucun owner), l'import est sauté et le wizard de setup reste accessible. En
  revanche, une erreur d'import/publication réelle est **fatale** (fail-closed) et
  déclenche `notify-failure@n8n` (ntfy).
- **La colonne de rôle de `user` est `roleSlug`** (RBAC), pas `role` : la requête
  `… WHERE role = 'global:owner'` échoue avec « column "role" does not exist ».
  Erreur avalée par `2>/dev/null` = import **sauté en silence** (vécu jusqu'au
  2026-10-10 : la sonde du sync n'avait jamais réussi, aucun workflow n'avait été
  importé avant le premier — test Gmail). L'erreur psql de la sonde doit rester
  visible dans le journal.
- **Les credentials sont référencées par nom dans le JSON** (`"id": null`) :
  `import:workflow` remappe vers l'id réel via `ImportService` →
  `replaceInvalidCredentials` (nom **unique** par type dans le projet de l'owner).
  Corollaire : renommer la credential dans l'UI (ou la dupliquer) casse le lien au
  redémarrage suivant — garder le nom du JSON et celui de l'UI alignés, et
  **jamais** committer l'id réel (le `id: null` rend le repo auto-réparable sur
  toute instance où le nom existe).
- **`import:workflow` désactive les workflows importés** (n8n 2.x) ; la
  publication individuelle par ID est donc obligatoire. `--activeState=fromJson`
  est réservé au mode queue ; `publish:workflow --all` n'existe pas volontairement.
- **L'import ne supprime rien** : retirer un `.json` du repo ne supprime pas le
  workflow en base. La suppression reste un geste manuel (UI). À assumer.
- **Les credentials ne sont jamais versionnés.** `export:credentials --decrypted`
  est interdit ; la clé de chiffrement vit dans agenix et le pair
  base↔clé est la condition de restauration (§ 6).
- **Task runners external** : `NODE_FUNCTION_ALLOW_BUILTIN/_EXTERNAL` vont dans
  `taskRunners.runners.javascript.environment` (env-overrides du launcher) ;
  garder les Code nodes **sans `require`** (bug amont #30848 sur les modules
  externes en mode external, et paquets npm absents du runner sinon).
- **Le mode internal est déprécié depuis n8n 3.0.** L'ancien hack
  `systemd.services.n8n.path = [ pkgs.nodejs ]` (runner enfant) est retiré.
- **Postgres** : `DB_TYPE=postgresdb` (jamais `postgres`, fallback SQLite
  silencieux) ; connexion peer par socket Unix (`/run/postgresql`), comme HA —
  zéro secret ; `after = [ "postgresql.target" ]` pour ne pas démarrer avant le
  cluster.
- **La clé agenix doit être la clé existante tant que `.n8n/config` existe** :
  n8n compare `N8N_ENCRYPTION_KEY` au champ `encryptionKey` du fichier et
  **refuse de démarrer** (« Mismatching encryption keys », crash-loop → 502
  Traefik) s'ils diffèrent. Vécu le 2026-10-09 : le contenu de
  `n8n-encryption-key` a été calqué sur `/var/lib/n8n/.n8n/config` (rekey) —
  la table rase ne dispense pas de cette cohérence, et ça garde la clé
  historique utilisable si des credentials d'avant migration réapparaissent.
- **`EXECUTIONS_DATA_PRUNE`/`MAX_AGE` sont explicités** (14 j) : la base vit
  désormais dans pgBackRest, son volume doit rester borné.

## 3. Options et fichiers

`modules/features/home/n8n.nix` porte :

```nix
services.n8n.environment = {
  DB_TYPE = "postgresdb";
  DB_POSTGRESDB_HOST = "/run/postgresql";
  DB_POSTGRESDB_DATABASE = "n8n";
  DB_POSTGRESDB_USER = "n8n";
  N8N_ENCRYPTION_KEY_FILE = config.age.secrets."n8n-encryption-key".path;
  N8N_RUNNERS_AUTH_TOKEN_FILE = config.age.secrets."n8n-runners-auth-token".path;
  EXECUTIONS_DATA_PRUNE = "true";
  EXECUTIONS_DATA_MAX_AGE = "336";
};
services.n8n.taskRunners = { enable = true; runners.python.enable = false; };
systemd.services.n8n.after = [ "postgresql.target" ];
systemd.services.n8n.preStart = /* wrapper du script sync */;
```

`publishedIds` (liste explicite) et le wrapper qui pose `N8N_BIN`,
`N8N_PSQL_BIN`, `N8N_WORKFLOWS_DIR`, `N8N_PUBLISHED_IDS` puis `exec` le script
sont dans le `let` du module. Le bloc `services.postgresql` existant est
conservé tel quel : rôle `n8n`, base `n8n`, `ensureDBOwnership`, peer socket.
`backups.sources.n8n` reste mais avec `manageService = false` : le répertoire
d'état ne porte plus que la config/clé (le cas échéant) et les logs, plus
d'historique — pas de redémarrage nocturne.

## 4. Fonctionnement du sync

Ordre du script (`sync.sh`, exécuté en `preStart`) :

1. **Sonde owner** : `psql -d n8n -c 'SELECT count(*) FROM "user" WHERE "roleSlug" = ...'`.
   Table absente (base vierge) ou psql en échec → log + `exit 0` (import sauté,
   n8n démarre).
2. **Capture à la demande** (avant l'import, pour saisir l'état vivant de l'UI) :
   si `$N8N_USER_FOLDER/.export-request` existe → `export:workflow --backup` dans
   `$N8N_USER_FOLDER/workflows-export/`, `chmod -R a+rX`, flag supprimé.
3. **Import** : `import:workflow --separate --input=<dossier store>`.
4. **Publication** : un `publish:workflow --id=` par ID de `publishedIds`.

### Capturer un workflow édité à l'UI

```sh
ssh hyper 'sudo touch /var/lib/n8n/.export-request && sudo systemctl restart n8n'
rsync --rsync-path="sudo rsync" -av \
  hyper:/var/lib/private/n8n/workflows-export/ \
  modules/features/home/n8n/workflows/
# revue du diff, git add, commit — puis redéploiement (l'import suivant publie)
```

La traversée de `/var/lib/private` (0700 root) impose le `sudo` des deux côtés.
Un téléchargement ponctuel par l'UI (menu Workflow → Download) produit le même
format pour un cas isolé.

## 5. Migration (réalisée le 2026-10-09, table rase)

L'instance ne portait **aucun workflow** (journal : « Processed 0 draft
workflows, 0 published workflows ») : pas de reprise, l'owner est recréé par le
wizard.

1. Créer les deux secrets (`agenix edit -i`, puis `agenix rekey` depuis le
   devshell) — la valeur de `n8n-encryption-key` reprend celle de
   `/var/lib/n8n/.n8n/config` (cf. § 2, mismatch sinon).
2. Déployer le module complet (Postgres + clé agenix + runners external +
   `preStart`). Premier démarrage : migrations Postgres, garde sans owner,
   wizard de setup dans l'UI.
3. Après le wizard : `sudo systemctl restart n8n` pour que le sync s'exécute
   avec un owner (import du repo — vide au départ).
4. Validation puis nettoyage : l'ancien `database.sqlite` (523 Mo) est supprimé
   de `/var/lib/private/n8n/.n8n/`, la table morte `mail_meta` est droppée de la
   base `n8n`. **Tant que ce nettoyage n'est pas fait, le retour arrière est
   trivial** : retirer les `DB_*` et la clé agenix ramène l'ancienne instance
   SQLite intacte.

## 6. Restore

- **Base** : pgBackRest (PITR) ou `pg_dumpall` — la base `n8n` est dans le
  cluster, rien de spécifique à faire (cf. `restore-drill.md`).
- **Clé** : agenix (`n8n-encryption-key`), indispensable pour déchiffrer les
  credentials. **Base restaurée sans la clé = credentials indéchiffrables.**
- **Workflows** : réimportés du repo par le `preStart` au démarrage.

## 7. Vérifications

- `checks.n8n-workflows` : JSON valides et IDs uniques, câblage (`wires`)
  cohérent, `jsCode` compilable, et contrat du script (garde sans owner,
  import/publication, capture, échec d'import fatal) avec des stubs `n8n`/`psql`.
- Runtime : `journalctl -u n8n -g 'n8n-workflows-sync'`,
  `systemctl status n8n n8n-task-runner`, un Code node JS dans un workflow
  jetable (preuve du runner external), puis la boucle de capture complète.

## 8. Journal

| Date | Étape | Détail | Vérification |
|---|---|---|---|
| 2026-10-09 | Plan + implémentation | Versioning `workflows/`, sync `preStart` (import/publication/capture), bascule Postgres + clé agenix, runners external, check `n8n-workflows`, secrets créés | à déployer |
| 2026-10-09 | Déploiement + incident 1 | Bad Gateway : crash-loop `Mismatching encryption keys` (clé agenix ≠ `.n8n/config`) → `n8n-encryption-key` ré-encrypté avec la clé existante, rekey, `homelab-deploy hyper` | `n8n` + `n8n-task-runner` actifs (0 restart), migrations Postgres OK, broker ready + runner JS enregistré, 0 × 502 |
| 2026-10-09 | Incident 2 | Écran noir : le rate-limit Traefik (`burst=300`, `dynamic.nix`) étranglait le chargement à froid de l'UI n8n 2.x (~1050 assets) → `burst=1500` (`average` inchangé) | burst test 800 req → 0 × 429 ; Traefik rechargé |
| 2026-10-09 | Reset mot de passe owner | Hash bcrypt régénéré avec le `bcryptjs` embarqué dans n8n + UPDATE de `user` (Postgres) — pas de redémarrage | login vérifié par `POST /rest/login` |
| 2026-10-09 | Nettoyage final | `DROP TABLE mail_meta` + suppression des `database.sqlite*` (500 M) du state dir | n8n + task-runner actifs, `/var/lib/private/n8n` ≈ 20 K, racine à 55 % |
| 2026-10-10 | Correctif sonde owner | `sync.sh` interrogeait `WHERE role = 'global:owner'` — colonne inexistante depuis le RBAC (`user."roleSlug"`) ; erreur avalée par `2>/dev/null` → l'import n'avait **jamais** tourné (inaperçu : aucun workflow). Sonde sur `"roleSlug"`, stderr psql logué. | Déployé : `import terminé` dans le journal (06:06), plus aucun « pas d'owner » ; `nix flake check` OK |
| 2026-10-10 | Premier workflow | `workflows/n8nTestGmail0001.json` — Manual Trigger → Gmail `message:getAll` (limit 1) ; credential référencée par **nom** (`id: null`) ; non publié (test manuel). | Importé en base au déploiement ; credential UI `logikdevfr` (OAuth Google, `IOB3pwbEE9za17wh`) liée par nom au redémarrage ; **exécution manuelle OK** |
