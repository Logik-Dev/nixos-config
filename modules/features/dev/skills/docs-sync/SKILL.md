---
name: Synchroniser la documentation
description: Use when adding or moving a page under docs/, changing a Traefik route, a Prometheus alert, or a service unit - keeps checks.docs-coverage (strict) green
---

# Synchroniser la documentation

`checks.docs-coverage` est **strict (0/0)** et casse `nix flake check` dès que la
doc dérive du config. Il vit dans les deux systèmes (m4 et hyper).

## Règles bloquantes

1. **Tout `.md` sous `docs/`, récursivement, doit figurer dans `SUMMARY.md`.**
   Un fichier créé par un agent (spec, plan, brouillon) hors SUMMARY = build
   cassé. Les artefacts d'agent vont dans `.agents/` (hors `docs/`).
2. Un lien relatif dans `docs/` doit résoudre vers un fichier réel.
3. Une route Traefik déclarée (`traefik.services.<x>`) doit avoir :
   - `doc` → un fichier réel **et** une ancre explicite `{#id}` présente ;
   - `health.unit` → une unité systemd réelle.
4. Chaque règle Prometheus doit porter un `runbook_url` généré par
   `prometheus-alerts.nix` (le clic ntfy pointe sur `/alerts/<nom>`).
5. Titre/description d'option : pas de doc d'option vide.
6. Pas de port dupliqué ni réservé.

## Après une modification

```bash
nix flake check
```

Si le check pointe un fichier « absent du SUMMARY.md », l'ajouter à
`docs/SUMMARY.md` (section pertinente, chemin relatif) — ne jamais déplacer un
fichier hors de `docs/` pour contourner.

## Où publier quoi

| Contenu | Dépôt | Rendu |
|---|---|---|
| Doc de référence, runbook, plan d'audit | `docs/*.md` + SUMMARY | mdBook `docs.hyper.logikdev.fr` (3005) + lab-doc (3010) |
| Spec/plan produit par un agent | `.agents/specs/`, `.agents/plans/` | non publié, versionné |
| Plan d'exécution éphémère, ledger | `.agent-plans/<horodatage>/` | non publié |
| Sortie de build | `book/`, `target/`, `result*` | ignoré git + Syncthing |

## Ancre explicite

```markdown
## Ma section {#ma-section}
```

Puis `doc = "ma-page.md#ma-section";` dans le module Traefik. L'ancre doit être
présente **littéralement** dans le fichier : le check la cherche telle quelle.
