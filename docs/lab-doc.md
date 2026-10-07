# lab-doc — la documentation dérivée du flake {#lab-doc-meta}

> Référence du dispositif ; l'historique, les décisions et les étapes vivent
> dans [le plan `lab-doc`](lab-doc-plan.md#phase-6-revue). **Le markdown de
> `docs/` reste la source de vérité de la prose** : lab-doc n'est qu'un moteur
> de rendu croisé avec les faits produits par Nix.

## Le problème résolu {#lab-doc-vue}

Les docs mélangeaient trois matières de natures différentes :

| Strate | Nature | Production |
|---|---|---|
| **S1** | faits dérivables : ports, routes Traefik, timers, secrets et leurs consommateurs, mounts, alertes | éval Nix → `facts.json` |
| **S2** | état vivant : unités actives, sondes blackbox, dernier backup | Prometheus + `systemctl` |
| **S3** | prose authorée : le *pourquoi*, les pièges, les journaux de session | Obsidian / éditeur |

S1 ne s'écrit plus à la main ; S3 reste du markdown lisible sans serveur
(`glow`, GitHub, grep) — y compris quand hyper est mort.

## Les faits — `lab-facts` {#lab-doc-faits}

`modules/features/tools/lab-facts.nix` sérialise un sous-ensemble **curé** du
config dans `/etc/homelab/facts.json` : jamais la valeur d'un secret (seulement
`path`, `owner`, `mode`, `rekeyFile`), jamais le config entier. Deux modules :
`nixos` (hyper, sonicmaster) et `darwin` (m4 — sous-ensemble `launchd` +
`homebrew`, ni systemd ni traefik). Champs portés côté nixos : `constants`,
`services`, `timers`, `secrets`, `mounts`, `firewall`, `alerts`,
`backupCoverage`, `vpn`, `postgresql`.

Hyper est le seul agrégateur : `packages.lab-doc-static` lit les faits d'hyper
en **pur eval** (`environment.etc."homelab/facts.json".text`), jamais son
toplevel — c'est la garde anti-récursion du plan (§5.1).

## Le serveur {#lab-doc-service}

Service `lab-doc` sur hyper (port 3010, `lab.hyper.logikdev.fr`, Authelia) : il
lit `docs/` **par chemin** (dossier Syncthing — une édition sur m4 arrive sans
rebuild) et `/etc/homelab/facts.json`. Leçon du 502 : `tiny_http` ferme la
connexion sur un en-tête non-ASCII, d'où le retrait de `Remote-Name` des
`authResponseHeaders` d'Authelia — seul `Remote-User` est consommé.

## Interface {#lab-doc-interface}

Design system « Encre & Lumière » (plan dédié :
[lab-doc-ui-plan.md](lab-doc-ui-plan.md)) : CSS et JS vivent dans
`lab-doc/src/assets/` et sont **embarqués par `include_str!`** — servis en
mémoire (`/assets/style.css`, `/assets/app.js`) et écrits dans le bundle par
`render --out`. Thème sombre par défaut, thème clair commutable (toggle,
`prefers-color-scheme`, `localStorage`, script inline anti-FOUC) ; polices
Inter + JetBrains Mono vendorées en woff2 (`lab-doc-assets`, OFL-1.1) et
référencées en URL relative — lisibles aussi en `file://`.

Ergonomie : sidebar à deux zones (« Le lab » = pages dérivées, puis les
sections de `SUMMARY.md` en `<details>` persistés, avec filtre), palette de
commandes `Ctrl/Cmd+K` (index construit depuis le DOM, fonctionne hors ligne),
sommaire « sur cette page » (ids de titres générés par `lab-core::markdown`,
ancres `{#id}` préservées), fil d'Ariane, précédent/suivant, copie de code,
thème clair, drawer mobile, skip link et `aria-current`. Le JS n'est qu'un
confort : le site reste lisible sans lui.

## Routes {#lab-doc-routes}

| Route | Contenu |
|---|---|
| `/` | index, sidebar dérivée de `SUMMARY.md` |
| `/doc/<slug>` | rendu d'un `.md` (canonicalisé : seuls `docs/**/*.md`, `..` rejeté) |
| `/services` | chaque service : port, unité, pastilles système/sonde (fragment 10 s) |
| `/hosts/<h>` | fiche hôte |
| `/secrets` | inventaire : chemin, owner, consommateurs, date de rekey |
| `/alerts` · `/alerts/<nom>` | une page par règle Prometheus — le clic ntfy pointe dessus |
| `/backups` | couverture : mounts + `StateDirectory` vs `backups.sources.*.paths` |
| `/graph` | graphe mermaid dérivé (Traefik, Authelia, netns VPN, bases, restic) |
| `/diff` | changelog de génération (facts.json de la génération précédente) |
| `/risques` | IDs d'audit + fraîcheur des docs (`?statut=`) |
| `/options` | renvoi vers la référence `nixosOptionsDoc` du bundle statique |
| `/actions` | allowlist `lab.actions` : état des unités, boutons (polkit, CSRF, cooldown, confirmation, audit + ntfy) |
| `/search` · `/fragments/search` | recherche unifiée prose + faits (« Où est X ? ») |
| `/assets/*` | CSS/JS embarqués (`include_str!`) + htmx / mermaid / polices vendorés par `fetchurl` (jamais de CDN) |

Trois conventions Nix alimentent ces pages et sont vérifiées par le check :
`traefik.services.<x>.doc` (chemin + ancre `{#id}` réelle), `.health.unit`
(unité systemd réelle) et `annotations.runbook_url` (posé par
`prometheus-alerts.nix`).

## CLI {#lab-doc-cli}

| Commande | Usage |
|---|---|
| `lab-doc serve --port 3010 --docs-dir … --facts …` | le service (env `LAB_DOC_*` posées par l'unité) |
| `lab-doc render --out <dir>` | export statique → `packages.lab-doc-static` |
| `lab-doc find <termes>` | recherche prose + faits, réutilisable en runbook |
| `lab-doc diff <ancien.json> <nouveau.json>` | changelog de génération |

## Le check anti-dérive — `docs-coverage` {#lab-doc-check}

`modules/flake/checks.nix`, **pur eval**, évalué sur les deux systèmes (sinon
`nix flake check` sur m4 ne verrait que m4). Intégralement strict : complétude
et cibles du `SUMMARY.md`, liens relatifs, `doc`/`health` de chaque service,
ports dupliqués et plage réservée 3000–3010, descriptions des options maison,
`runbook_url` de chaque règle. C'est lui qui transforme « la doc dérive » en
échec de build.

## Hors ligne {#lab-doc-hors-ligne}

- `packages.lab-doc-static` : site complet (docs + faits d'hyper + options),
  lisible en `file://`, constructible hors hyper.
- Bundle d'urgence `lab-doc-bundle` (timer hyper 04:30) : site statique + build
  mdBook + markdown brut + `facts.json`, poussé vers le storageBox — **hors
  hyper et hors m4** (la doc de restauration ne doit pas mourir avec la machine
  qu'elle restaure).
- mdBook (`nix run .#docs`, `docs.hyper.logikdev.fr`, port 3005) reste le rendu
  « confort » de S3 ; lab-doc et lui partagent la même TOC (`docs/SUMMARY.md`).

## Contrôle (`lab.actions`) {#lab-doc-controle}

Phase 6 : la page `/actions` permet de démarrer les unités de l'allowlist
`lab.actions` — règle polkit générée depuis cette même liste, jeton CSRF par
session, cooldown de 60 s, confirmation serveur (`hx-confirm` + paramètre
`confirm=oui`) pour les unités sensibles. Chaque tentative (acceptée ou
refusée) est auditée dans journald (`journalctl -u lab-doc -g 'audit '`) et
notifiée sur ntfy. Le pouvoir de l'interface est exactement l'ensemble déclaré
— pas d'endpoint générique. Décisions :
[plan, revue de la phase 6](lab-doc-plan.md#phase-6-revue).
