# rust-projects-plan — projets Rust d'apprentissage (type-driven design)

Ce document fige trois projets candidats pour progresser en Rust par le
**type-driven design** (« parse, don't validate »). Le projet de démarrage est
`lab-restore` (fiche A) ; les fiches B et C restent des esquisses à ouvrir plus
tard.

Méthode de travail : l'utilisateur code, l'assistant supervise. À chaque étape,
relecture des fichiers et validation contre les critères d'acceptation ; en cas
d'écart, on discute du *pourquoi* (concept, invariant, test manquant) — jamais
de patch prêt à coller.

## Règles communes aux trois projets

- **Lib d'abord, CLI ensuite** : le cœur est une bibliothèque pure, testée ; le
  binaire n'est qu'un câblage mince.
- **Tests d'abord** : chaque type nouveau arrive avec ses tests d'entrée
  invalides avant son implémentation.
- **Zéro IO dans la lib** : les frontières (JSON restic, argv, HTTP) produisent
  des types validés une fois pour toutes ; le reste du code ne manipule que des
  valeurs déjà valides.
- **Erreurs std uniquement** au début (`enum` + `Display` + `Error` écrits à la
  main) : `thiserror`/`anyhow` ne sont pas le sujet.
- Crate dans le workspace `modules/features/tools/` (conventions : edition
  2024, `_workspace.nix` pour le scope des dérivations, `checks.<crate>` aliasé
  au paquet pour que `nix flake check` compile **et** teste).

## Concepts travaillés

| Concept | Où il porte |
|---|---|
| Newtypes + constructeurs intelligents (`TryFrom`/`FromStr`) | ids restic (`SnapshotId`, `ShortId`) |
| Parse, don't validate | `RawSnapshot` désérialisé → `TryFrom` → `Snapshot` |
| États illégaux impossibles à représenter | rejet des chaînes vides / combinaisons `Option`+`bool` boiteuses |
| Typestate | `Repo<Locked>`/`Repo<Unlocked>`, `RestorePlan` |
| Enum à données + erreurs typées | états de repo, échecs par cas (pas `Result<_, String>`) |
| Frontières testées | fixtures JSON réelles, faux binaires sur `PATH` |

## Fiche A — `lab-restore` (projet de démarrage)

**Objectif** : catalogue typé des snapshots restic (repos `usb` local et
`hetzner` offsite, cf. `backups.md`), recherche et plan de restauration.
Douleur actuelle : retrouver ou restaurer un fichier se fait à coups de
`restic --json` lus à la main (cf. `restore-drill.md`, § 2).

**Périmètre, par lots :**

1. **Lot 1 — frontière de parsing.** `SnapshotId` (hex 64 → `[u8; 32]`),
   `ShortId` (8 hex, dérivé de `SnapshotId`), `Snapshot` construit via
   `RawSnapshot` (serde) + `TryFrom` (invariants : `short_id` préfixe de `id`,
   champs non vides). Fixtures réelles `traefik-{usb,hetzner}.json` (restic
   0.19.1, dépôt `traefik`).
2. **Lot 2 — typestate repo.** `Repo<Locked>` → `open`/`unlock` →
   `Repo<Unlocked>` ; requêtes `latest`/par tags/chemins ; parsing de
   `restic find`/`ls`. Décision ouverte à ce moment-là : parsing de dates
   (`jiff`/`time`/`chrono`).
3. **Lot 3 — catalogue et plan.** Inventaire multi-repos, recherche typée,
   `RestorePlan` (on ne planifie que depuis un repo ouvert), exécution. Tests
   d'intégration avec un faux binaire `restic` sur `PATH` (pattern éprouvé par
   `restic-metrics.nu` et son golden `.prom`).
4. **Lot 4 — CLI.** Binaire mince (clap), sortie `--json` optionnelle,
   packaging système quand le besoin est là.

**Fixtures (lot 1)** — à capturer sur hyper, en root (l'env agenix est
root-only), déposer dans `modules/features/tools/lab-restore/tests/fixtures/`
et `git add` (sinon invisibles au flake) :

```sh
sudo bash -c 'set -a; . /run/agenix/restic.env; set +a; restic -r /mnt/usb/restic/traefik snapshots --json' | jq . > traefik-usb.json
sudo bash -c 'set -a; . /run/agenix/restic.env; set +a; restic -r sftp:u625917@u625917.your-storagebox.de:/home/restic/traefik snapshots --json' | jq . > traefik-hetzner.json
```

Ne pas passer `--group-by` : le défaut `--json` renvoie un tableau plat. Le
`jq .` n'est qu'un formatage pour garder les diffs lisibles — les clés et
valeurs sont celles de restic, `summary` et `program_version` compris. Le
contenu est purement métadonnées (ids, temps, hostname, chemins, tags) — aucun
secret ; la clé du dépôt reste dans l'env. La correspondance
`(source × cible) → repo` vient de `restic.nix` (`/mnt/usb/restic/<source>` et
`sftp:…:/home/restic/<source>`).

**Hors périmètre** : remplacer `restic-metrics.nu` (il fonctionne, golden
tests compris), toute écriture dans les repos (lecture seule), restauration
sans confirmation.

## Fiche B — `lab-runbook` (esquisse)

**Objectif** : encoder les runbooks documentés (restore drill, rekey agenix,
correction `musique`) en procédures typées — étapes qui consomment l'état
(typestate), journal reprenable après échec, `--dry-run`, notification ntfy.

**Concepts** : typestate pur (sauter une étape devient une erreur de
compilation), journal de type write-ahead, pré/postconditions typées.

**Questions ouvertes** : généricité du moteur (risque de framework jamais
utilisé) vs un binaire par runbook ; périmètre du journal ; articulation avec
`lab.actions` de lab-doc (phase 6) — les runbooks manuels doivent-ils rester
manuels ?

**Pourquoi plus tard** : excellent formateur mais périmètre flou tant que les
idiomes ne sont pas posés par `lab-restore`.

## Fiche C — `lab-facts-core` (esquisse)

**Objectif** : schéma typé de `facts.json` (newtypes `Port`, `ServiceName`,
`HostId`, chemins), puis détection de dérive entre les faits et le système
vivant (unités systemd, mounts, listeners).

**Concepts** : parsing aux frontières, validation par type, versionnage de
schéma, comparaison d'ensembles typés.

**Utilité** : sécuriser `lab-doc` (Rust), qui consomme aujourd'hui le JSON
brut ; base pour des vérifications de dérive hors Nix.

**Pourquoi plus tard** : périmètre plus mince (surtout de la désérialisation,
peu de typestate) ; bon deuxième projet après `lab-restore`.

## Progression supervisée

| Étape | Qui | Contenu | Statut |
|---|---|---|---|
| 0 | assistant | ce document + entrée SUMMARY | fait (2026-10-10) |
| 1 | utilisateur | squelette du crate + membre du workspace | fait (2026-10-14) |
| 2 | utilisateur | `SnapshotId`, tests d'abord | fait (2026-10-14) |
| 3 | utilisateur | `ShortId` + dérivation | fait (2026-10-14) |
| 4 | utilisateur | fixtures + `Snapshot` | fait (2026-10-14) |
| 5 | à décider | câblage Nix (`lab-restore.nix`, stubs, `checks`) | à faire |

Reliquats optionnels identifiés en relecture de l'étape 4, non bloquants :
visibilité de `ShortId::matches_str` (`pub` vs `pub(crate)`) et test
`"tags": null` (absents, `[]` et présents sont couverts).

Critère d'acceptation des lots : `cargo fmt` et `cargo clippy` sans
avertissement, `cargo test` vert en devshell ; puis `nix flake check` (compile
et teste via `checks.lab-restore`, et fait autorité pour ce document via
`docs-coverage`). Les lots 2 à 4 se dérouleront au même rythme, un lot à la
fois.
