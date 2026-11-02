# rust-projects-plan — projets Rust d'apprentissage (type-driven design)

Ce document fige les projets candidats pour progresser en Rust par le
**type-driven design** (« parse, don't validate »). Le projet de démarrage est
`lab-restore` (fiche A) ; les fiches B à G sont des esquisses, chacune choisie
pour une douleur réelle du homelab **et** pour un concept que les précédentes
ne travaillent pas. Ordre d'ouverture conseillé en fin de document.

Axe complémentaire : `rust-clones-plan.md` — des clones minimalistes de
projets existants (`nom`, `sozu`, un exécuteur async) pour les mécaniques du
langage, là où ce document-ci part toujours d'une douleur du homelab.

Méthode de travail : l'utilisateur code, l'assistant supervise. À chaque étape,
relecture des fichiers et validation contre les critères d'acceptation ; en cas
d'écart, on discute du *pourquoi* (concept, invariant, test manquant) — jamais
de patch prêt à coller.

## Règles communes aux projets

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
| Builder typestate | `Family<Declared>` → `Family<WithSamples>` (fiche D) |
| Unités dans le type | `Seconds`/`Bytes` → suffixe `_seconds` par construction (fiche D) |
| Fonctions totales | routage d'une alerte, chemin cible d'un album (fiches E, G) |
| Types fantômes (`PhantomData`) | `Entity<Switch>` vs `Entity<Sensor>` (fiche F) |
| Parsing binaire (`&[u8]`, durées de vie) | STREAMINFO d'un FLAC (fiche G) |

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
2. **Lot 2 — requêtes du catalogue.** Lot 2a (fait le 2026-10-15) : le temps
   typé — décision `jiff`, `Timestamp` (un instant, `Ord` entre offsets,
   `Display` UTC) validé à la frontière comme l'`id`. Lot 2b (fait le
   2026-10-17) : `Target` (enum fermé `usb`/`hetzner`), `Repo`/`Catalog`,
   sélection typée (`SnapshotSelector`, `Resolution { Unique, Ambiguous,
   Empty }`), résolution par préférence de cible, éprouvée sur les fixtures
   réelles.
3. **Lot 3 — effets et plan.** Le typestate vit ici, où il y a des effets :
   `Repo<Locked>` → `unlock` → `Repo<Unlocked>`, parsing de `restic find`/`ls`,
   `RestorePlan` (on ne planifie que depuis un repo déverrouillé), exécution.
   Tests d'intégration avec un faux binaire `restic` sur `PATH` (pattern
   éprouvé par `restic-metrics.nu` et son golden `.prom`).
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

## Fiche B — `lab-deploy`, puis `lab-runbook` (esquisse)

**Objectif** : le pipeline de déploiement en typestate, avant tout moteur
générique. `homelab-deploy.nu` (173 l.) sert tous les jours et ses règles
tacites méritent d'être dans le type : `Target<Unresolved>` → `Resolved` →
`Built` → `Activated`, et surtout le piège nvidia — nh ne persiste pas la
génération si l'activation échoue — encodé comme une transition **absente** :
sur une cible dont le build touche le driver, `switch` n'est pas proposable,
seul `boot` l'est.

**Concepts** : typestate sur un pipeline à effets de bord réels (c'est là qu'il
devient inconfortable, donc instructif : `Built` doit porter la *preuve* du
build, pas sa promesse), erreurs par phase, orchestration de process typée.

**Puis seulement** : généraliser aux runbooks documentés (restore drill, rekey
agenix, correction `musique`) — étapes qui consomment l'état, journal reprenable
après échec, `--dry-run`, notification ntfy.

**Questions ouvertes** : périmètre du journal ; articulation avec `lab.actions`
de lab-doc (phase 6) — les runbooks manuels doivent-ils rester manuels ?

**Pourquoi dans cet ordre** : un runbook concret d'abord évite le framework
jamais utilisé, et les idiomes viennent de `lab-restore`.

## Fiche C — `lab-facts-core` (esquisse)

**Objectif** : schéma typé de `facts.json` (newtypes `Port`, `ServiceName`,
`HostId`, chemins), puis détection de dérive entre les faits et le système
vivant (unités systemd, mounts, listeners).

**Concepts** : parsing aux frontières, validation par type, versionnage de
schéma, comparaison d'ensembles typés.

**Utilité** : sécuriser `lab-doc` (Rust), qui consomme aujourd'hui le JSON
brut ; base pour des vérifications de dérive hors Nix.

**Pourquoi plus tard** : périmètre plus mince (surtout de la désérialisation,
peu de typestate).

**Recoupement** : même famille que les fiches E et F (détection de dérive entre
une déclaration et le système vivant) ; à ouvrir après l'une des deux, dont
elle réutilisera les idiomes.

## Fiche D — `lab-metrics` (esquisse)

**Objectif** : le format d'exposition Prometheus comme type, et le remplacement
de `restic-metrics.nu`, `pgbackrest/metrics.nu` et du rendu de
`cgroup-pressure` (~200 lignes de nu) par une lib testée et des binaires
minces. Le format *est* un problème de validation : `MetricName`/`LabelName`
contraints, paire `(name, labelset)` unique, `# HELP`/`# TYPE` déclarés
exactement une fois **avant** les samples, compteur monotone.

**Périmètre, par lots :**

1. **Noms et étiquettes.** Newtypes contraints, `LabelSet` à clés uniques.
2. **Familles.** `Family<Declared>` → `Family<WithSamples>` : écrire un sample
   avant le `# TYPE` cesse d'être représentable ; rendu par `Display`.
3. **Unités.** `Seconds`/`Bytes` : le suffixe `_seconds` devient une
   conséquence du type, plus une convention de nommage.
4. **Portages.** `restic-metrics` d'abord — son golden
   `restic-metrics.golden.prom` migre tel quel, donc le critère de
   non-régression existe avant la première ligne de Rust — puis `pgbackrest`.

**Concepts neufs** : builder typestate, unités dans le type, collections à
invariant.

**Hors périmètre** : un « crate exporteur générique ». La lib, c'est *le
format* ; chaque source reste un binaire mince qui appelle son outil et dont
l'échec ne doit pas faire échouer l'appelant (cf. l'en-tête de
`restic-metrics.nu`).

## Fiche E — `lab-alerts` (esquisse)

**Objectif** : prouver qu'aucune alerte n'est muette. `prometheus-alerts.nix`
(666 l.) et `notification.nix` (408 l.) ne garantissent pas qu'une règle ait une
route Alertmanager atteignable, un `for` valide, ni qu'elle cible un job
réellement scrapé — une alerte orpheline ne se voit que le jour où elle devait
sonner.

**Périmètre** : parser les règles et la config Alertmanager **rendues** (le JSON
que Nix produit, jamais du Nix), construire `Alert<Routed>` — seule une alerte
dont la route est résolue est représentable — puis exposer un check à côté de
`docs-coverage`, qui vérifie déjà la présence du `runbook_url` mais pas
l'atteignabilité de la route.

**Concepts neufs** : fonctions totales (le matching de route comme `match`
exhaustif sur un enum de sévérités, pas une comparaison de chaînes), propriété
de bout en bout portée par un type.

**Note** : la plus *utile* des quatre nouvelles fiches, la moins formatrice —
surtout de la totalité et des ensembles, peu de typestate.

## Fiche F — `lab-ha` (esquisse)

**Objectif** : typer les entités Home Assistant, le domaine le plus fragile du
dépôt. `home-assistant-dashboard.nix` (500 l.) et
`home-assistant-arrosage.nix` (161 l.) citent des entités par chaîne —
`switch.vanne_sonoff`, `binary_sensor.il_va_pleuvoir`, le capteur
`sensor.meteo_france_forecast_for_city_leognan_…` ; un capteur renommé côté
intégration casse l'arrosage sans aucun signal.

**Périmètre, par lots :**

1. **Identité.** `EntityId` = `(Domain, ObjectId)`, `Domain` en enum, parsé
   depuis `/api/states` (lecture seule, jeton par `LoadCredential`).
2. **Existence.** Vérifier que toute entité citée en nix existe réellement (le
   nix rendu fait foi, comme en fiche E).
3. **Domaines.** `Entity<Switch>` vs `Entity<Sensor>` par `PhantomData`, et
   `ServiceCall` qui n'accepte qu'une entité du bon domaine : `switch.turn_on`
   sur une entité `light.` devient une erreur de compilation côté outil.

**Variante (typestate dur)** : un *vérificateur* de la logique d'arrosage —
machine à états `Idle` → `Watering(zone)` → `Cooldown`, invariants « jamais deux
zones à la fois », « rain delay respecté » — rejoué sur l'historique des
capteurs. HA reste l'exécutant, Rust devient l'oracle.

**Hors périmètre** : piloter HA (aucune écriture d'état), et toucher aux
automatisations bricolées à l'UI — elles restent hors du dépôt par choix (cf.
l'en-tête de `home-assistant-automations.nix`).

## Fiche G — `lab-musique` (esquisse)

**Objectif** : le pipeline d'import musical, mais correct par construction.
`musique-prepare.nu` + `musique-import.nu` font 1077 lignes de nu, et
`music-library-plan.md` documente deux bugs que des types auraient tués
d'avance : la règle morte `albumtype:classical:` (R1) et l'éclatement d'un
coffret multi-œuvres parce que le chemin est calculé *par item* (R2).

**Périmètre, par lots :**

1. **Profondeur.** Parser le STREAMINFO d'un FLAC → `Flac16` et `Flac24` comme
   types **distincts** : la décision « 16 bits » de `lidarr-flac16-plan.md`
   (chantier abandonné côté Lidarr) devient vérifiable localement.
2. **Placement.** `Album<Untagged>` → `Tagged` → `Placed` ; le chemin cible est
   une fonction totale de l'album *typé*, donc R2 n'est plus représentable —
   l'unité « album » est dans la signature.
3. **Exécution.** Planifier les déplacements d'abord (lecture seule), agir
   ensuite.

**Concepts neufs** : parsing binaire (`&[u8]`, durées de vie, zéro-copie),
distinction de types sur une même valeur numérique, fonction totale de
placement.

**Hors périmètre** : remplacer beets (maître du classique) ou Lidarr ; toute
écriture dans la bibliothèque avant le lot 3.

## Ordre d'ouverture conseillé

Après les lots 2 à 4 de la fiche A : **D** (`lab-metrics`), puis **F**
(`lab-ha`).

- **D d'abord** : il réutilise exactement les patterns acquis en A (frontière
  typée, golden tests, faux binaire sur `PATH`) et n'ajoute qu'un concept — le
  builder typestate. Faible friction, et il retire trois scripts nu.
- **F ensuite** : les types fantômes sont le vrai saut conceptuel, sur le
  domaine où le typage rapporte le plus (les chaînes d'entités cassent en
  silence).
- **B** (`lab-deploy`) quand l'envie de typer un pipeline à effets de bord
  réels prend le pas ; **E** puis **C** se suivent bien (même famille :
  dérive) ; **G** est la plus formatrice mais la plus longue — pour un moment
  où le temps ne manque pas.

Un seul projet ouvert à la fois : la supervision ci-dessous suppose un lot
courant unique.

## Progression supervisée

| Étape | Qui | Contenu | Statut |
|---|---|---|---|
| 0 | assistant | ce document + entrée SUMMARY | fait (2026-10-10) |
| 1 | utilisateur | squelette du crate + membre du workspace | fait (2026-10-14) |
| 2 | utilisateur | `SnapshotId`, tests d'abord | fait (2026-10-14) |
| 3 | utilisateur | `ShortId` + dérivation | fait (2026-10-14) |
| 4 | utilisateur | fixtures + `Snapshot` | fait (2026-10-14) |
| 5 | assistant | câblage Nix (`lab-restore.nix`, stubs, `checks`) | fait (2026-10-15) |
| 6 | utilisateur | lot 2a : `Timestamp` typé (`jiff`) et validation du champ `time` | fait (2026-10-15) |
| 7 | utilisateur | lot 2b : catalogue & sélection typées + tests sur fixtures réelles | fait (2026-10-17) |

Reliquats identifiés en relecture de l'étape 4, clos le 2026-10-15 :
`ShortId::matches_str` reste `pub` (le binaire CLI du lot 4 sera un autre crate
du paquet, qui ne voit pas les items `pub(crate)`), et le cas `"tags": null`
est couvert par un test.

Choix actés au lot 2b : `Target` en enum fermé (`usb` avant `hetzner` — la
préférence de restauration est dans l'ordre du type) ; `Latest` rend
`Ambiguous` sur égalité d'instants, plutôt que d'élire arbitrairement ;
`Catalog::resolve` aplatit volontairement les trois cas en `Option` — la doc
du type dit ce que son `None` ne distingue pas.

Critère d'acceptation des lots : `cargo fmt` et `cargo clippy` sans
avertissement, `cargo test` vert en devshell ; puis `nix flake check` (compile
et teste via `checks.lab-restore`, et fait autorité pour ce document via
`docs-coverage`). Les lots suivants se dérouleront au même rythme, un lot à la
fois.
