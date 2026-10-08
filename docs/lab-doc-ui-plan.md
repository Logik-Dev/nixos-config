# Plan — refonte graphique de lab-doc (« Encre & Lumière ») {#lab-doc-ui}

> Statut : **implémentée et déployée en production le 2026-10-07/08** (phases
> 0–4 + finitions), vérifiée par `nix flake check` + service local + bundle
> statique, puis sur hyper (service redémarré à 23:08, correctif contraste à
> 23:18, finitions à 23:25 et 06:07).
> Date : 2026-10-07.
> Portée : couche de rendu de `lab-doc` (`pages.rs`, `src/assets/`,
> `render.rs`, `server.rs`, `lab-doc.nix`, `formatters.nix`). **Le markdown de
> `docs/` reste la source de vérité** : aucun contenu n'est déplacé dans des
> templates. Aucune dépendance Rust ni JS ajoutée, aucun CDN.

## Le problème {#lab-doc-ui-probleme}

L'interface d'origine (CSS de 40 lignes dans `pages.rs`) avait des manques
d'ergonomie mesurables :

| # | Constat | Correctif |
|---|---|---|
| 1 | Les 10 pages dérivées n'existaient que dans un paragraphe de liens sur l'accueil — invisibles dans la sidebar, sans état actif | zone « Le lab » dans la sidebar + hub de cartes sur l'accueil |
| 2 | Sidebar de 30+ entrées toujours dépliées, sans filtre ni repli | sections `<details>` persistées + filtre instantané |
| 3 | Aucun sommaire « sur cette page » (docs > 1000 lignes, 27 ancres explicites sur 553 titres) | ids auto + TOC sticky avec scroll-spy |
| 4 | `autofocus` sur la recherche, pas de raccourci clavier | palette `Ctrl/Cmd+K`, `/` pour la recherche |
| 5 | Aucune media query : la grille `19rem 1fr` écrasait les écrans < 700 px | drawer < 980 px (CSS-only, amélioré au clavier) |
| 6 | Design plat, zéro transition, pastilles remplacées en bloc sans repère | tokens « Encre & Lumière », motion 120–180 ms, `live` horodaté |

## Direction artistique {#lab-doc-ui-direction}

Thème sombre par défaut (cohérent Glance `hsl(225 14% 12%)` et mdBook navy),
thème clair commutable (toggle + `prefers-color-scheme`, persisté en
`localStorage`, script inline anti-FOUC). Tokens dans `:root` /
`[data-theme="light"]` / `[data-theme="dark"]`.

| Token | Sombre | Clair |
|---|---|---|
| fond / surfaces | `#0b0e14` · `#11151d` · `#161b26` | `#fafbfc` · `#ffffff` · `#f4f6f9` |
| texte / muted | `#e6e9ef` · `#98a2b3` | `#1a1d24` · `#5b6472` |
| accent | `#7c9cff` | `#4460e6` |
| ok / ko / warn | `#34d399` · `#fb7185` · `#fbbf24` | `#047857` · `#e11d48` · `#b45309` |

Typographie : Inter variable (UI) + JetBrains Mono (code), sous-ensembles
latins **woff2 vendorés** par `fetchurl` épinglé (comme htmx/mermaid),
référencés en URL relative (`url("inter-variable.woff2")`) — identiques sur le
serveur (`/assets/`) et en `file://` (bundle). Repli sur la pile système si
absents. Échelle fluide (`clamp`), mesure de lecture ~70 ch.

## Ergonomie {#lab-doc-ui-ergonomie}

- **Navigation** : sidebar à deux zones (« Le lab » avec icônes, sections
  `SUMMARY.md` en `<details>` persistés, filtre, scroll-spy), état actif sur
  toutes les routes, fil d'Ariane, précédent/suivant en bas des docs.
- **Palette `Ctrl/Cmd+K`** : index construit depuis le DOM de la sidebar (donc
  les `href` réécrits du bundle hors ligne fonctionnent), fuzzy, récents
  (`localStorage`), navigation clavier complète.
- **Lecture** : ids de titres générés côté serveur (`lab-core::markdown`,
  slugification française, unicité par page, `{#id}` explicites préservés),
  TOC sticky + scroll-spy, ancres au survol, blocs de code avec badge de
  langage + bouton copier, tables en conteneur scrollable (zebra, en-tête
  sticky), admonitions, états vides.
- **Vivant** : pastille pulsée, « maj il y a Xs » (`data-ts` + JS relatif),
  fondu au swap htmx, `aria-live` sur les résultats d'action et de recherche.
- **Motion** : `--dur-fast: 120ms` / `--dur: 180ms`, `transform`/`opacity`
  uniquement, `prefers-reduced-motion` respecté.
- **A11y** : skip link, `:focus-visible`, `aria-current`, contrastes AA sur les
  deux thèmes, `role`/`aria-label` sur les pastilles d'état.
- **Responsive** : TOC masquée < 1200 px, drawer < 980 px (checkbox CSS + Esc,
  fermeture au clic), recherche masquée < 640 px (palette et `/` restent).
- **Finitions (post-déploiement)** : confirmation des actions dans un `<dialog>`
  stylé (interception `htmx:confirm`, `issueRequest(true)`, repli
  `window.confirm` sans JS), surlignage `<mark>` des résultats de recherche
  (repli accents/casse, échappement maud), view transitions progressives
  coupées par `prefers-reduced-motion`, palette groupée par sections
  (Récents / Actions / Le lab / `SUMMARY.md`) et navigation clavier
  `↓`/`↑`/`Échap` dans les résultats de recherche.

## Technique {#lab-doc-ui-technique}

- **Assets embarqués** : `lab-doc/src/assets/style.css` et `app.js` sont
  embarqués par `include_str!` — servis en mémoire (`/assets/style.css`,
  `/assets/app.js`) et écrits dans le bundle par `render.rs`. Pas d'asset à
  copier pour le CSS/JS, pas de route Nix supplémentaire.
- **Polices** : ajoutées à la dérivation `lab-doc-assets` (`lab-doc.nix`) avec
  un `fonts.LICENSE.txt` (OFL-1.1) ; copiées à plat dans le bundle par
  `render.rs` (le dossier `LAB_DOC_ASSETS` est copié fichier par fichier).
- **Hors ligne** : `staticize` réécrit désormais aussi `action="` (les
  formulaires de recherche/filtre fonctionnent en `file://`) ; les fragments
  `/services` et `/search` n'embarquent les attributs htmx que si `live` (le
  bundle ne tente aucune requête) ; favicon en data-URI ; palette 100 %
  client-side.
- **Tests** : ids/TOC dans `lab-core` (accents, unicité, ancres explicites),
  `pages` (skip link, palette, `aria-current`, TOC/fils, fragments `live`),
  `render` (`action=` réécrit). `checks.lab-doc` compile et exécute le
  workspace.
- **Formatters** : `prettier` rejoint treefmt pour `*.css`/`*.js` uniquement
  (les includes par défaut toucheraient markdown/json/yaml du dépôt).

## Vérifications {#lab-doc-ui-verifs}

- `nix flake check` : cargo tests (`--workspace`), `docs-coverage`,
  `treefmt-check` — vert.
- Service local (`cargo run -p lab-doc -- serve`) : 13 routes + 2 fragments en
  200, 404 propre, `app.js`/`style.css` servis, `data-ts` présent.
- Bundle `lab-doc render` : `file://` — palette, TOC, polices relatives,
  formulaires réécrits, aucun `hx-get` résiduel.
- Contrôles manuels : clavier seul (skip link → palette → TOC), thème clair,
  `prefers-reduced-motion`, drawer mobile.

## Journal {#lab-doc-ui-journal}

| Date | Étape |
|---|---|
| 2026-10-07 | Plan proposé (3 directions artistiques, 4 questions) puis validé : direction A « Encre & Lumière », thème clair, polices vendorées, tous les chantiers d'ergonomie. |
| 2026-10-07 | Phase 0 : `style.css` (tokens + composants), `app.js` (palette, thème, TOC, copie, horodatage, Mermaid), `include_str!`, route `/assets/app.js`, polices woff2 épinglées, prettier. |
| 2026-10-07 | Phase 1–4 : layout (topbar, sidebar deux zones, drawer, palette, skip link), pages dérivées dans la sidebar + hub d'accueil, ids/TOC serveur, tables scrollables, badges, `live` horodaté, thème clair, responsive, a11y. |
| 2026-10-07 | **Vérifié** : `nix flake check` et `--all-systems --no-build` verts (cargo tests, `docs-coverage`, `treefmt-check`) ; serveur local — 13 routes + 2 fragments en 200, `/assets/app.js` + polices servis, `data-ts` présent ; flux CSRF complet (403 sans jeton, 422 sans confirmation, 200 avec) ; bundle `lab-doc-static` — polices + `app.js` présents, `action="search.html"` réécrit, aucun `hx-get` de template, 7/7 ancres de TOC résolues. |
| 2026-10-07 | **Déployée sur hyper et vérifiée en production** (service redémarré à 23:08) : `/` sert la palette, le toggle de thème, le script anti-FOUC et `app.js` ; polices woff2 + licence en 200 ; `/services` porte `hx-get` + `data-ts` ; `/doc/monitoring` rend son sommaire. |
| 2026-10-07 | **Contrastes AA vérifiés** (calcul WCAG sur les tokens) : 4 ajustements — faint sombre `#828da0` (5.76), faint clair `#6b7484` (4.55), accent clair `#4460e6` (4.99), ok clair `#047857` (5.29) ; tous les autres couples texte/fond ≥ 4.5 sur les deux thèmes. |
| 2026-10-07 | **Correctif contraste redéployé** (`nh os switch`, service redémarré à 23:18) : les tokens ajustés sont servis en production ; `nix flake check` reste vert. |
| 2026-10-07 | **Finitions** : confirmation stylée (`<dialog>` + `htmx:confirm`), surlignage `<mark>` des résultats, view transitions, input de recherche sans style inline ; 32 tests, `nix flake check` vert, smoke local (marques, dialogue, CSS). |
| 2026-10-07 | **Finitions déployées sur hyper** (service redémarré à 23:25) : `@view-transition` + `confirm-dialog` servis, dialogue présent sur `/actions`, `<mark>` dans `/fragments/search`. |
| 2026-10-08 | **Finitions 2** : palette groupée par sections (en-têtes, tri par groupe puis score, `Enter` lit la liste rendue) et navigation clavier des résultats de recherche (`↓`/`↑` depuis le champ, `Échap` y revient, `:focus-within`) ; 32 tests, `nix flake check` vert. |
| 2026-10-08 | **Finitions 2 déployées** (activation 06:07, lab-doc redémarré) : `app.js` sert `palette-group` + `ArrowDown`. Incident au passage : le switch est tombé pile pendant les timers restic → 3 unités en échec, relancées avec succès (`docs/backups.md` § Piège). |
