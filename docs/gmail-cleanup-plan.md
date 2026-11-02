# gmail-cleanup — runbook

Nettoyage reprenable de la boîte `logikdevfr@gmail.com` : scan IMAP en lecture
seule, protections déterministes (registre d'expéditeurs, whitelist 4 couches,
labels Gmail), classification Ollama à deux modèles, quarantaine réversible
(label `AI-cleanup/Quarantine` + sortie d'inbox), archive `.eml.gz` avant purge,
puis envoi vers `\Trash` par label système Gmail.

- Code : `modules/features/mail/gmail_cleanup.py` (Python 3 stdlib + SQLite),
  emballé par `modules/features/mail/gmail-cleanup.nix` (package, tests, module
  NixOS hyper, module home-manager m4), tests : `modules/features/mail/tests/`.
- **Décision n8n** : `gmail-cleanup` remplace l'étage de tri/suppression mail
  prévu dans n8n (`modules/features/home/n8n.nix:41`) — plus de table
  `mail_meta` ni de pgvector à créer. La base Postgres de n8n reste pour les
  autres workflows ; `ollama.nix` garde ses modèles pour Paperless-AI.
- Hyper est le **seul mutateur** ; m4 n'a que le CLI en lecture seule.

## 1. Architecture et chemins

| | hyper (mutateur) | m4 (lecture seule) |
|---|---|---|
| Rôle | services `gmail-cleanup` (scan → classify → apply, 03:00) et `gmail-cleanup-purge` (05:00), timers `Persistent` + `RandomizedDelaySec=30min` | CLI d'inspection, de `sample`/`eval` et de whitelist |
| État | `/var/lib/gmail-cleanup/` — `0750 gmail-cleanup:logikdev` (`state.db`, `whitelist.d`, `eval.csv`) | `~/.local/state/gmail-cleanup/` |
| Whitelist Nix | `/etc/gmail-cleanup/whitelist.json` (options ci-dessous) | `~/.config/gmail-cleanup/whitelist.json` |
| Archive | `/mnt/storage/gmail-archive/<X-GM-MSGID>.eml.gz` — source restic `gmail-archive` (usb + hetzner) | – |
| Secret | `/run/agenix/gmail-app-password` root:0400, exposé au service via `LoadCredential` | `/run/agenix/gmail-app-password`, owner `logikdev` (fragment `flake.modules.darwin.gmail-cleanup`) |
| Mutations | `apply`/`purge` sous systemd | refusées : le profil `m4` porte `can_mutate = false` |

Métriques textfile (`/var/lib/node-exporter-textfile/gmail-cleanup.prom`) :
`gmail_cleanup_{scanned,protected_by_layer,quarantined,purged,rescued,errors,last_run_timestamp_seconds}`.
Alertes Prometheus : `GmailCleanupRescued` (`increase(rescued[26h]) > 0` — seul
signal terrain de faux positif) et `GmailCleanupPurgeAnomaly`
(`increase(purged[26h]) > 100`, soit la moitié du plafond par run). Notification
ntfy de **fin de run réussi** sur le topic `mail` (`push_ntfy` explicite, car
`notify.services` ne câble que `onFailure`).

La cadence est plafonnée par le profil `hyper` (`limits`) : `classify` 1000,
`purge` 200 par run ; `scan` a un budget de 512 Mio d'octets métadonnées par run
et reprend au curseur UID suivant. Le service `scan` d'hyper cible **toute la
boîte** (`GMAIL_CLEANUP_MIN_AGE_DAYS=0`) ; la CLI garde le défaut 365 j.
Les onglets Gmail **promotions**, **réseaux sociaux** et **notifications**
(`category:promotions|social|updates`) sont détectés au `scan` (absents de
`X-GM-LABELS` côté IMAP) puis mis en quarantaine d'office, sans Ollama ; les
protections déterministes (whitelist, fils envoyés, PDF, `\Important`/étoilé)
restent prioritaires. Le délai de quarantaine est de **7 jours**,
puis Gmail garde la corbeille ~30 jours : la réversibilité « native » court sur
~37 jours, l'archive `.eml.gz` (restic) est le filet au-delà.

## 2. Mot de passe d'application Gmail

Le CLI s'authentifie en IMAP (imap.gmail.com:993) avec un **mot de passe
d'application**, un par machine (révocation granulaire). Il exige la 2FA sur le
compte Google ; le mot de passe applicatif est indépendant du mot de passe du
compte.

### Création

1. Vérifier que la validation en deux étapes est active sur le compte Google.
2. <https://myaccount.google.com/apppasswords> → créer `gmail-cleanup-hyper`
   et `gmail-cleanup-m4` (les espaces du mot de passe affiché sont ignorés par
   le CLI).
3. Chiffrer chaque mot de passe dans le `.age` de l'hôte (le fichier existe
   déjà : `-e` le ré-édite). L'identité maître est locale à m4 :
   `~/.config/age/keys.txt` (ou la YubiKey) :

   ```bash
   cd ~/Homelab/Nixos
   nix run github:ryantm/agenix -- -e secrets/hosts/hyper/gmail-app-password.age -i ~/.config/age/keys.txt
   nix run github:ryantm/agenix -- -e secrets/hosts/m4/gmail-app-password.age   -i ~/.config/age/keys.txt
   nix run .#agenix-rekey   # re-chiffre vers les clés d'hôte (storageMode = local)
   jj st                    # les .age doivent être suivis (le flake ne voit pas l'untracked)
   ```

4. Déployer, puis vérifier :

   ```bash
   ssh logikdev@hyper 'sudo ls -l /run/agenix/gmail-app-password'  # root:0400 attendu
   ls -l /run/agenix/gmail-app-password                            # m4 : logikdev
   ```

### Rotation

1. Créer le nouveau mot de passe d'application dans Google (garder l'ancien
   actif le temps du déploiement).
2. Ré-éditer le `.age` concerné, `agenix-rekey`, déployer l'hôte, vérifier que
   le CLI/service s'authentifie (`gmail-cleanup scan --dry-run --limit 20` sur
   m4, `sudo systemctl start gmail-cleanup` sur hyper).
3. **Révoquer l'ancien** mot de passe dans Google (liste des mots de passe
   d'application). Jamais de mot de passe en clair dans le dépôt ou le store.

### Dépannage secret

- `mot de passe d'application illisible (/run/agenix/gmail-app-password)` :
  secret absent ou mal déchiffré. Vérifier le déploiement, l'owner (m4) et
  refaire `agenix-rekey` après édition.
- `authentification IMAP refusée pour …` : mot de passe révoqué, 2FA désactivée
  ou valeur tronquée — recréer/rotater.
- `le serveur IMAP n'annonce pas X-GM-EXT-1` : mauvais serveur ou proxy ;
  `imap.gmail.com` l'annonce toujours.

## 3. Whitelist 4 couches (premier match protège)

| # | Couche | Support | Portée |
|---|---|---|---|
| 1 | Défauts embarqués | `gmail_cleanup.py` (`DEFAULT_WHITELIST`) | `*.gouv.fr`, `ameli.fr`, `urssaf.fr`, `*.ac-*.fr`, mutuelles/CNP, motifs `mairie|ville|école|…` |
| 2 | Nix (permanente, versionnée) | `gmail-cleanup.whitelist.{domains,senders,patterns}` sur hyper → `/etc/gmail-cleanup/whitelist.json` | déployée avec l'hôte |
| 3 | Overlay runtime | `/var/lib/gmail-cleanup/whitelist.d/*.txt` (hyper, `2770 gmail-cleanup:logikdev`) ; `~/.config/gmail-cleanup/whitelist.d` (m4) | relue à chaque phase, sans rebuild |
| 4 | PDF | `protect_pdf = true` | **toute** pièce `application/pdf` protège le message |

- La couche 3 s'écrit avec `gmail-cleanup whitelist add --domain|--sender|--regex`
  (fichier `local.txt`) ou à la main (`domain:`, `sender:`, `regex:` par ligne ;
  les lignes invalides sont journalisées et ignorées).
- Diagnostiquer : `gmail-cleanup whitelist list` (couches et entrées actives),
  `gmail-cleanup whitelist test fichier.eml` (verdict et couche).
- Ajout permanent (couche 2), dans `modules/hosts/hyper/configuration.nix` :

  ```nix
  gmail-cleanup.whitelist = {
    domains  = [ "exemple.fr" ];        # protège aussi les sous-domaines
    senders  = [ "factures@exemple.fr" ];
    patterns = [ "avis d'échéance" ];   # regex insensible à la casse
  };
  ```

- **Ajouter une entrée ne ressort pas un message déjà en quarantaine** : la
  purge ne regarde que le label. Il faut retirer le label (cf. § 6).

## 4. Protocole d'éval stratifiée

L'éval est le verrou des mutations : `apply` et `purge` refusent d'agir sans
évaluation enregistrée et acceptée, et si le **digest** d'un des deux modèles a
changé depuis (`check_mutation_allowed`). **C'est l'éval de la base d'hyper qui
débloque les mutations d'hyper** (celle de m4 ne sert qu'aux essais en lecture
seule, les deux hôtes ont leur propre `state.db`). Le profil hyper tourne
`qwen3:8b` + `gemma3:4b` ; m4 (lecture seule) `qwen3:14b` + `gemma3:4b`.

1. Faire tourner le service une fois (au moins `scan`) pour remplir `state.db` :

   ```bash
   ssh logikdev@hyper 'sudo systemctl start gmail-cleanup'   # scan + classify + apply
   ```

2. Sur hyper, générer l'échantillon stratifié depuis le checkout du dépôt. Le
   CLI n'est pas dans le `PATH` de l'hôte : le construire, puis l'exécuter en
   tant que compte de service (le state dir lui appartient) :

   ```bash
   cd ~/Homelab/Nixos
   cli="$(nix build --no-link --print-out-paths .#gmail-cleanup)/bin/gmail-cleanup"
   sudo -u gmail-cleanup -g logikdev "$cli" --host hyper sample --n 150
   ```

   `sample` répartit par strates (poids : `rare_sender` 30, `other` 25, `pdf`
   15, `admin` 10, `thread` 10, `frequent_sender` 10 ; redistribué si une
   strate manque). Il écrit `/var/lib/gmail-cleanup/eval.csv` (colonnes
   `msgid,from_addr,from_name,subject,date,has_pdf,protected_by,stratum,label`).

3. **Labelliser** `label` : `important` / `not_important` / `unsure` (alias
   `oui`/`non`/`?`, `1`/`0` ; vide = ligne ignorée). Traiter en priorité les
   strates `admin`, `pdf`, `rare_sender` : ce sont les cas durs. Le CSV contient
   des extraits de mails → il reste dans le state dir, **jamais dans git**.

   ```bash
   cp /var/lib/gmail-cleanup/eval.csv ~/eval.csv
   $EDITOR ~/eval.csv
   install -m 0660 ~/eval.csv /var/lib/gmail-cleanup/whitelist.d/eval-labelled.csv
   sudo -u gmail-cleanup -g logikdev "$cli" --host hyper eval --csv /var/lib/gmail-cleanup/whitelist.d/eval-labelled.csv
   rm /var/lib/gmail-cleanup/whitelist.d/eval-labelled.csv ~/eval.csv
   ```

4. Lire le journal `eval` : matrice de confusion au seuil retenu + balayage
   `50…100` pas de 5. Parmi les seuils sûrs (**0 `important` classé
   `NOT_IMPORTANT` par les deux modèles**), le seuil retenu est celui qui
   quarantine le plus de `not_important`. Les lignes déjà protégées par les
   couches déterministes sont hors critère modèle (comptées à part).
   `eval` enregistre `eval_threshold`, `eval_acceptance` et `eval_digests`.

### Critère d'acceptation et borne

- Critère : **0 `important` classé `NOT_IMPORTANT` par les deux modèles au seuil
  retenu, sur l'échantillon stratifié non protégé** — c'est ce que teste
  `eval` (`accepted = fn == 0`).
- Borne assumée : 0 échec sur 150 borne le taux de faux négatifs à
  ~2 % à 95 % de confiance. L'échantillon ne « prouve » donc pas l'absence de
  faux positifs sur toute la boîte ; ce sont les protections déterministes
  (registre d'expéditeurs, whitelist, labels, archive `.eml`, corbeille)
  qui bornent le risque résiduel. Enrichir l'échantillon en cas durs plutôt que
  le gonfler au hasard.
- Le duo de modèles est un **second étage de confirmation** : le premier étage
  est déterministe. `apply` re-vérifie en plus la whitelist/les labels juste
  avant d'agir (anti-TOCTOU).
- Une mise à jour Ollama (`ollama pull`, digest modifié) périme l'éval :
  `classify` le signale et les mutations restent bloquées jusqu'à un nouvel
  `eval` (même CSV labellisé possible, il re-classe et ré-épingle les digests).

### Résultats

À consigner ici à chaque éval acceptée (les chiffres sortent du journal
`eval --csv` et de `gmail-cleanup status`) :

| Date | Modèles (digests) | Labellisés (imp./not/unsure) | Protégés déterministes | Seuil | FN | TN | FP | Verdict |
|---|---|---|---|---|---|---|---|---|
| _(à remplir)_ | qwen3:8b + gemma3:4b | | | | | | | |

> **État au 2026-10-02** : timers activés sur hyper
> (`gmail-cleanup.timers.enable = true`), pas encore d'éval réelle enregistrée.
> Tant qu'elle manque, `apply`/`purge` restent bloqués (fail-closed). Depuis le
> lot A du 2026-11-02, ce n'est plus un échec d'unité : le run sort en **75**
> (traité en succès), expose `gmail_cleanup_mutation_blocked` et l'alerte
> `GmailCleanupMutationBlocked` (`for: 6h`) ; relancer `sample`/`eval` reste le
> seul moyen de débloquer les mutations.
>
> **Suspension (2026-11-02)** : les timers sont désactivés sur hyper
> (`gmail-cleanup.timers.enable = false`) en attendant le remplacement par n8n.
> Les unités et le CLI restent disponibles pour un run manuel ; la métrique
> `gmail-cleanup.prom` est retirée au switch pour ne pas laisser l'alerte de
> gate allumée.

## 5. Exploitation hyper

- Activer/couper les timers : `gmail-cleanup.timers.enable` dans
  `modules/hosts/hyper/configuration.nix` (actif depuis le 2026-10-02) ;
  `systemctl list-timers 'gmail-cleanup*'`, `journalctl -u gmail-cleanup -f`.
- Forcer un run : `sudo systemctl start gmail-cleanup` (scan → classify →
  apply) ou `sudo systemctl start gmail-cleanup-purge`. Mêmes plafonds et mêmes
  garde-fous que les timers.
- **Première purge réelle, plafonnée et contrôlée** :
  1. après une éval acceptée (`gmail-cleanup --host hyper status` → « critère
     tenu »), laisser `apply` quarantiner (label + sortie d'inbox) ;
  2. contrôler l'échantillon : recherche Gmail
     `label:AI-cleanup/Quarantine`, `gmail-cleanup status`, métrique
     `gmail_cleanup_quarantined` ;
  3. sans faux positif, laisser passer les **7 jours** de quarantaine, puis
     `sudo systemctl start gmail-cleanup-purge` (plafond 200/run, archive
     `.eml.gz` écrite et vérifiée avant chaque `\Trash`, vérification
     post-action « présent dans `\Trash` / absent de `\All` ») ;
  4. fin de run notifiée sur ntfy `mail`.
- En cas d'erreur de vérification post-action, l'état local n'est **pas** marqué
  et le run suivant reprend le message (idempotent) ; l'échec remonte via
  `notify.services`.

## 6. Procédure rescue (faux positif)

État actuel : `rescue --query` est encore un **squelette** (il journalise et
sort 0) — ne pas s'y fier. Le rescue réel repose sur le label, seule source de
vérité inter-machines :

1. Dans Gmail, retrouver le message (`label:AI-cleanup/Quarantine from:…`) et
   **retirer le label `AI-cleanup/Quarantine`** (ou « Déplacer vers la boîte de
   réception »).
2. Au prochain `purge`, le message est marqué `rescued = 1` et **plus jamais
   purgé**, même s'il est re-labellisé plus tard. Le compteur
   `gmail_cleanup_rescued` s'incrémente et l'alerte `GmailCleanupRescued` part.
3. Éviter la récidive : `gmail-cleanup whitelist add --domain …` (couche 3,
   effet immédiat) ou option Nix (couche 2, permanente). La whitelist ne
   ressort pas rétroactivement un message déjà labellisé : l'étape 1 reste
   nécessaire.
4. Si le message est **déjà dans la corbeille** Gmail (pas encore purgée) :
   « Déplacer vers la boîte de réception » le restaure ; `purged_at` étant
   posé, il ne sera plus purgé. Penser à retirer le label résiduel.
5. Au-delà de la corbeille (~37 jours) : restaurer depuis l'archive
   `/mnt/storage/gmail-archive/<X-GM-MSGID>.eml.gz` (`gzip -dc`), réimporter
   dans Gmail (upload/IMAP `APPEND`) ; la base (`msgid`, sujet, expéditeur)
   identifie le message.

## 7. Dépannage

### IMAP

- `connexion IMAP imap.gmail.com:993 impossible` : réseau/DNS (les services
  hyper ne passent pas par le netns VPN) ; tester
  `openssl s_client -connect imap.gmail.com:993 -quiet`.
- Erreurs TLS Python : le wrapper du package exporte
  `SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt` ; lancer le
  `.py` brut sans wrapper peut donner `CERTIFICATE_VERIFY_FAILED`.
- `OVERQUOTA`/`[UNAVAILABLE]` : retentés avec backoff (5 tentatives, base 5 s),
  puis la phase échoue ; le run suivant reprend au curseur.
- `un autre run tient déjà le verrou` : le service est encore actif
  (`TimeoutStartSec=6h`) ; `systemctl status gmail-cleanup` / `pgrep -a -u
  gmail-cleanup`. `flock` libère le verrou à la mort du process.

### Ollama

- `modèle(s) absent(s) d'Ollama` : `ollama list` ; sur hyper
  `ollama pull qwen3:8b gemma3:4b`, sur m4 `qwen3:14b gemma3:4b`.
- `Ollama injoignable (http://…)` : sur hyper vérifier
  `systemctl status ollama` (127.0.0.1:11434) ; sur m4 l'URL est l'IP Tailscale
  `http://100.76.159.66:11434` (Ollama n'écoute pas sur localhost).
- Lenteurs : classification en **deux passes groupées par modèle** (tout le lot
  avec qwen, puis tout avec gemma) pour respecter
  `OLLAMA_MAX_LOADED_MODELS=1` ; un timeout (300 s/appel) ou un JSON invalide
  compte une erreur et laisse le verdict en `UNSURE` (jamais de quarantaine sur
  une erreur).
- Surcharger ponctuellement : `GMAIL_CLEANUP_OLLAMA_URL`,
  `GMAIL_CLEANUP_MODELS="modele_a,modele_b"`.

### Digest / éval

- `aucune évaluation enregistrée` ou `la dernière évaluation n'a pas tenu le
  critère` → dérouler le § 4.
- `digest modifié depuis l'évaluation pour …` → relancer `eval` (re-classifie
  et ré-épingle) ; si le modèle a disparu d'Ollama, le re-pull d'abord.
- `classify: évaluation périmée …` dans le journal : simple avertissement, les
  mutations restent bloquées.

### Archive, purge, état

- `archive … absente ou incomplète — purge refusée` : protection voulue ;
  vérifier l'espace de `/mnt/storage` et relancer la purge (l'archive est
  réécrite de façon atomique).
- `absent d'\All et non confirmé dans \Trash` / `vérification post-action
  échouée` : rien n'est marqué en base, reprise au run suivant ; vérifier dans
  Gmail avant de relancer.
- `base en version X > schéma connu` : CLI plus ancienne que la base —
  redéployer (le schéma est versionné par `SCHEMA_VERSION`).
- Notification ntfy absente : topic `mail` en `write-only` (cf.
  `notification.nix`) ; le script de fin tolère un ntfy indisponible (spool
  `/var/lib/ntfy-spool`).

## 8. Variables d'environnement utiles

| Variable | Défaut (hyper) | Rôle |
|---|---|---|
| `GMAIL_CLEANUP_HOST` | auto (`hyper` sur Linux, `m4` sur darwin) | force le profil |
| `GMAIL_CLEANUP_SECRET` | `/run/agenix/gmail-app-password` | mot de passe d'application |
| `GMAIL_CLEANUP_STATE_DIR` | `/var/lib/gmail-cleanup` | état SQLite/CSV |
| `GMAIL_CLEANUP_WHITELIST_DIR` | `/var/lib/gmail-cleanup/whitelist.d` | couche 3 |
| `GMAIL_CLEANUP_NIX_WHITELIST` | `/etc/gmail-cleanup/whitelist.json` | couche 2 |
| `GMAIL_CLEANUP_ARCHIVE_DIR` | `/mnt/storage/gmail-archive` | `.eml.gz` avant purge |
| `GMAIL_CLEANUP_OLLAMA_URL` | `http://127.0.0.1:11434` | endpoint Ollama |
| `GMAIL_CLEANUP_MODELS` | `qwen3:8b,gemma3:4b` | couple de modèles |
| `GMAIL_CLEANUP_PURGE_DELAY_DAYS` | `7` | quarantaine avant purge |
| `GMAIL_CLEANUP_MIN_AGE_DAYS` | `0` sur hyper (service) ; `365` CLI | borne d'âge du `scan` (`0` = toute la boîte) |
| `GMAIL_CLEANUP_DELETE_CATEGORIES` | `promotions,social,updates` (service) | onglets Gmail mis en quarantaine d'office |
| `GMAIL_CLEANUP_SCAN_BUDGET_BYTES` | `536870912` (512 Mio) | budget `scan`/run |
| `GMAIL_CLEANUP_<PHASE>_LIMIT` | `classify=1000`, `purge=200` | plafond par run |
| `GMAIL_CLEANUP_PROTECT_PDF` | `true` | couche 4 PDF |
| `GMAIL_CLEANUP_LABEL` | `AI-cleanup/Quarantine` (ASCII obligatoire) | label de quarantaine |
| `GMAIL_CLEANUP_CONFIDENCE` | `90` | seuil par défaut si pas d'éval |
