# Restore drill — vérification & restauration des backups

Ce document couvre (1) les vérifications **automatiques** hebdomadaires et (2) les
procédures **manuelles** de restauration. Objectif : prouver que les backups sont
réellement restaurables, pas seulement qu'ils tournent.

Architecture backup : chaque source restic est sauvegardée vers plusieurs cibles
(`usb`, `hetzner` offsite, parfois `local`). Postgres est sauvegardé à part par
**pgBackRest** (base backup hebdo + archivage WAL continu, PITR) vers deux repos
chiffrés : `/mnt/usb/pgbackrest` (repo1) et la Storage Box Hetzner en sftp
(repo2, **PITR offsite**).

## Ordre de priorité (joyaux)

1. **Vaultwarden** — coffre dans Postgres (`vaultwarden`) + `rsa_key.pem`/pièces jointes dans `/var/lib/vaultwarden` (restic).
2. **Zigbee2mqtt** — `database.db` + `coordinator_backup.json` (restic) ; sans ça, ré-appairage complet.
3. **Postgres** — porte aussi prowlarr, immich (métadonnées), etc.
4. **Immich** — ~480 Go de médias (restic : usb + hetzner).

---

## 1. Vérifications automatiques (hebdo, dimanche)

Module : `modules/features/monitoring/restore-drill/` (`lib.nix`, `restic-verify.nix`,
`postgres-drill.nix`). Résultats postés sur le topic ntfy **`backup-verify`** :
échec en `high` (audible), succès en `low` (silencieux mais conservé dans
l'historique — heartbeat sans bruit en santé). Chaque drill écrit aussi son
horodatage dans le textfile node_exporter (dead-man `DrillStale`).

| Service systemd | Quand | Ce qu'il prouve |
|---|---|---|
| `restic-verify` | dim. 10:00 | `restic check` structurel sur **tous** les repos + `--read-data` (blobs réels) sur tout sauf `immich`, qui reçoit `--read-data-subset=10%` — `--retry-lock 30m` ; puis restore réel de **Zigbee depuis Hetzner** (offsite) → validation JSON de `database.db` et `coordinator_backup.json` (`jq -e .`, échoue si l'un des deux manque ou est invalide). Écrit `restic_check_success{repository}` (textfile) pour `ResticCheckFailed`/Grafana |
| `postgres-restore-drill` | dim. 11:00 | Contrôle d'âge (< 9 j) + `pgbackrest check` repo2, puis restore réel **depuis Hetzner (repo2)** → instance jetable → requêtes sur vaultwarden/prowlarr |

Lancer un drill à la main :

```sh
systemctl start restic-verify.service
journalctl -u restic-verify.service -f
```

> **Gros repo (`immich` ~480 Go)** : trop volumineux pour un `--read-data` complet hebdo.
> `restic-verify` ne lit qu'un sous-ensemble `--read-data-subset=10%` (tirage
> aléatoire) à chaque passage → couverture probabiliste. Trafic Hetzner gratuit ;
> coût = ~10 % de la bande passante + I/O disque local.

### Collation version mismatch (glibc)

Après une mise à jour de glibc, PostgreSQL préfixe chaque connexion d'un
`WARNING: database "…" has a collation version mismatch` (ex. 2.42 → 2.44).
Les index texte peuvent être dans l'ancien ordre de tri : il faut **reconstruire
les index avant** de rafraîchir la version (un `REFRESH` seul masque le warning
sans réparer les index).

Procédure, après un full pgBackRest de sécurité (`systemctl start
pgbackrest-default-weekly.service`) et pendant une fenêtre calme :

```sh
# Pour chaque base connectable (hors template0)
for db in $(sudo -u postgres psql -d postgres -Atc \
  "SELECT datname FROM pg_database WHERE datallowconn AND datname <> 'template0' ORDER BY 1"); do
  echo "=== $db ==="
  sudo -u postgres psql -d "$db" -v ON_ERROR_STOP=1 -c "REINDEX DATABASE CONCURRENTLY \"$db\";"
  sudo -u postgres psql -d "$db" -v ON_ERROR_STOP=1 -c "REINDEX SYSTEM \"$db\";"
  sudo -u postgres psql -d postgres -v ON_ERROR_STOP=1 -c \
    "ALTER DATABASE \"$db\" REFRESH COLLATION VERSION;"

  # Un index `_ccnew`/`_ccold` INVALID doit être corrigé avant de continuer.
  sudo -u postgres psql -d "$db" -Atc \
    "SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid WHERE NOT i.indisvalid;"
done
```

`REINDEX DATABASE CONCURRENTLY` couvre les index utilisateur (sans bloquer les
écritures) ; `REINDEX SYSTEM` couvre les catalogues système (non concurrent,
bref). Vérifier ensuite `datcollversion =` version courante partout, relancer un
full pgBackRest (le drill doit restaurer un backup déjà en 2.44), puis
`postgres-restore-drill`.

---

## 2. Procédures manuelles

`restic` et `pgbackrest` sont dans le PATH système. Les binaires serveur postgres
non (chemins nix store) — récupérer le chemin courant :

```sh
PG=$(dirname "$(readlink -f "$(systemctl show postgresql.service -p ExecStart --value \
  | grep -o '/nix/store/[^ ]*/bin/postgres' | head -1)")")
```

Les creds sont dans agenix (`root` uniquement) : `/run/agenix/restic.env` (restic)
et `/run/agenix/pgbackrest.env` (passphrases de chiffrement des repos pgBackRest —
**copie de secours dans Vaultwarden**).

### 2a. Restore fichier restic (n'importe quelle source / cible)

```sh
set -a; . /run/agenix/restic.env; set +a

# Repos possibles pour une source <SRC> :
#   /mnt/usb/restic/<SRC>                                (usb)
#   sftp:u625917@u625917.your-storagebox.de:/home/restic/<SRC>  (hetzner offsite)
REPO=sftp:u625917@u625917.your-storagebox.de:/home/restic/vaultwarden

restic -r "$REPO" snapshots                  # lister
restic -r "$REPO" restore latest --target /mnt/ultra/restore-test/vw
# ou un seul fichier :
restic -r "$REPO" restore latest --target /tmp/x --include /var/lib/vaultwarden/rsa_key.pem
```

Restauration **en place** (après sinistre) : arrêter le service, restaurer sur `/`,
vérifier les droits, redémarrer :

```sh
systemctl stop vaultwarden
restic -r "$REPO" restore latest --target /            # restaure les chemins absolus
systemctl start vaultwarden
```

> **Sources `DynamicUser` (`StateDirectory`)** — `music-assistant`, `n8n`,
> `jellyseerr`, `adguard`, `mealie`, `prowlarr`… : les fichiers restaurés
> reviennent avec les UID **dynamiques du snapshot**, que systemd n'est pas tenu
> de réattribuer à l'identique au démarrage suivant. Si le service ne peut plus
> écrire son état, il faut rendre le `StateDirectory` à l'UID **courant** —
> démarrer le service, puis :
>
> ```sh
> svc=music-assistant
> chown -R "$(systemctl show -p UID --value "$svc"):$(systemctl show -p GID --value "$svc")" \
>   /var/lib/private/"$svc"
> ```
>
> Dette **préexistante** de toutes ces sources (le symlink `/var/lib/<svc>` mène
> à `/var/lib/private/<svc>`, cf. P0-2) : `music-assistant` n'a fait que
> rejoindre la liste.

### 2b. Restore Postgres (pgBackRest → instance jetable, non destructif)

Procédure validée par `postgres-restore-drill`. Restaure vers un `PGDATA` scratch et
démarre une instance **isolée** (port 5433, socket dédiée, archivage coupé) — ne touche
jamais l'instance live. `--repo=1` = USB, `--repo=2` = Hetzner offsite.

```sh
set -a; . /run/agenix/pgbackrest.env; set +a
RDIR=/mnt/ultra/restore-test/pg; SOCK=/mnt/ultra/restore-test/sock
rm -rf "$RDIR" "$SOCK"; mkdir -p "$RDIR" "$SOCK"
chown postgres:postgres "$RDIR" "$SOCK"; chmod 700 "$RDIR"

# Lister les backups disponibles :
runuser -u postgres --whitelist-environment=PGBACKREST_REPO1_CIPHER_PASS,PGBACKREST_REPO2_CIPHER_PASS -- \
  pgbackrest --stanza=default info

# Restore du dernier backup (recovery jusqu'à cohérence, puis promotion) :
runuser -u postgres --whitelist-environment=PGBACKREST_REPO1_CIPHER_PASS,PGBACKREST_REPO2_CIPHER_PASS -- \
  pgbackrest --stanza=default --repo=2 restore --pg1-path="$RDIR" \
    --type=immediate --target-action=promote --archive-mode=off

printf "port = 5433\nunix_socket_directories = '%s'\n" "$SOCK" >> "$RDIR/postgresql.auto.conf"

sudo -u postgres env PGBACKREST_REPO1_CIPHER_PASS="$PGBACKREST_REPO1_CIPHER_PASS" \
  PGBACKREST_REPO2_CIPHER_PASS="$PGBACKREST_REPO2_CIPHER_PASS" \
  "$PG"/pg_ctl -D "$RDIR" -w -t 600 -l "$RDIR/startup.log" start

sudo -u postgres "$PG"/psql -h "$SOCK" -p 5433 -d vaultwarden -tAc 'select count(*) from users'

sudo -u postgres "$PG"/pg_ctl -D "$RDIR" stop
rm -rf /mnt/ultra/restore-test
```

**PITR (point-in-time)** : remplacer `--type=immediate` par
`--type=time --target='2026-07-01 12:00:00+02'` (rejeu des WAL jusqu'à cet instant).

**Restore réel sur l'instance live** (sinistre) : `systemctl stop postgresql`, restaurer
dans le vrai `PGDATA` (`/var/lib/postgresql/16`) avec `--pg1-path=/var/lib/postgresql/16`
**sans** `--archive-mode=off` ni override port/socket, puis `systemctl start postgresql`.

> **n8n (store Postgres depuis le 2026-10-09)** : 2b/2b-bis couvrent la base
> `n8n` comme le reste du cluster ; la **clé de chiffrement des credentials**
> vit dans agenix (`n8n-encryption-key`) — une base restaurée sans elle rend les
> credentials indéchiffrables ; les workflows sont réimportés du repo au
> démarrage (`preStart`, cf. `n8n-workflows-plan.md` § 6).

### 2b-bis. Restore Postgres depuis le dump offsite (désastre, dernier recours)

Quand pgBackRest n'est pas utilisable (passphrase perdue, repos corrompus…),
restaurer depuis le `pg_dumpall` logique offsite — il ne demande que restic + psql :

```sh
set -a; . /run/agenix/restic.env; set +a
REPO=sftp:u625917@u625917.your-storagebox.de:/home/restic/pg-dump
restic -r "$REPO" restore latest --target /mnt/ultra/restore-test
# Recharger le cluster complet (rôles + toutes les bases) :
sudo -u postgres "$PG"/psql -f /mnt/ultra/restore-test/mnt/ultra/pg-dump/pg-dumpall.sql
```

Le dump est fait avec `--clean --if-exists`, donc rejouable sur une instance vierge.

### 2c. Bare-metal / disaster recovery

1. Réinstaller NixOS, cloner le repo, restaurer les identités agenix master.
2. `nixos-rebuild switch --flake .#hyper` → reconstruit tout le système + secrets
   (les secrets rekeyed sont dans le repo ; la **clé SSH Hetzner est dans agenix**,
   donc l'offsite est joignable dès le premier boot — pas de chicken-and-egg).
3. Restaurer les données par ordre de priorité (§ ci-dessus) via 2a + 2b.
4. Zigbee : après restore de `database.db` + `coordinator_backup.json`, si le réseau ne
   se reforme pas, supprimer `coordinator_backup.json` et ré-appairer.
