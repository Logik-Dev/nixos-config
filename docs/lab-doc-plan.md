# Plan — `lab-doc` : la documentation dérivée du flake {#lab-doc}

> Statut : **phases 0–6 terminées (2026-10-07)**. La phase 6 (`lab.actions`, contrôle) a suivi la revue dédiée du 2026-10-07 puis cinq étapes commitées, vérifiées en production sur hyper.
> Date : 2026-10-06.
> Portée : nouveau workspace Rust (`modules/features/tools/`), nouveau module
> `lab-facts` (nixos + darwin, 3 hôtes), `checks.docs-coverage`, route Traefik
> `lab` sur hyper. Ne remplace pas `docs/documentation-plan.md` (mdBook +
> Obsidian) : **les deux plans sont complémentaires** et partagent la même
> invariante — le markdown de `docs/` reste la source de vérité de la prose.

## 0. Décisions

| Question | Choix |
|---|---|
| Idée de départ | Une interface web qui documente le lab, alimentée dynamiquement par Nix, puis dotée de commandes de contrôle |
| Reformulation retenue | Le gain n'est pas « du HTML donc des tableaux » (mdBook le donne pour une soirée) mais **cesser de décrire le lab pour le dériver**, et faire de la doc un **invariant que `nix flake check` casse quand elle dérive** |
| Stack | **htmx + Rust** (`tiny_http` + `maud` + `pulldown-cmark`), workspace Cargo in-repo |
| Écarté | **Angular + Node** (coût de packaging Nix, runtime Node, API JSON intermédiaire inutile), **axum + tokio** (~150 crates à compiler en plus à chaque build du workspace, contre le critère de packaging du crate) |
| Source de vérité de la prose | **`docs/*.md` sur disque, jamais une base ni des templates** — sinon perte d'Obsidian, `glow`, GitHub, grep, relecture par agent, et enfermement |
| Production des faits | **À l'intérieur de l'éval de l'hôte** (`environment.etc."homelab/facts.json"`), jamais par un `nix eval` imbriqué dans un builder |
| Portée OS de `lab-facts` | Deux modules : `nixos` (services/timers/mounts/firewall) et `darwin` (sous-ensemble — ni `systemd`, ni `traefik`, ni `fileSystems` sur nix-darwin) |
| Phase contrôle | Allowlist d'unités one-shot déclarées en Nix (`lab.actions`) + polkit + CSRF + audit + ntfy. **Jamais** de `POST /exec` générique, **jamais** de rebuild depuis le web |
| Chevauchement Glance | **Glance = lanceur** (points de santé), **lab-doc = référence**. Tranché dès le départ |
| Point de décision | **Fin de phase 1** : une fois `facts.json` sous les yeux, décider si un serveur se justifie, si un préprocesseur mdBook suffit, ou si le projet s'arrête |

## 1. État actuel — ce que le repo rend presque gratuit

| Actif existant | Ce qu'il donne au projet |
|---|---|
| `modules/features/tools/homelab-tools/` — crate Rust, `Cargo.lock` commité, `checks.homelab-tools` | Le **coût de packaging Rust est déjà payé** (cf. `docs/homelab-tools-plan.md` F1). Un serveur = un binaire de plus dans le même workspace. |
| `rust-overlay` ajouté aux inputs du flake (2026-10-06) | Input **présent mais non câblé** : aucun `overlays` dans `perSystem`, ni `devshells.nix` ni `homelab-tools.nix` ne s'en servent — la toolchain reste celle de nixpkgs (rustc 1.97.1). Câbler l'overlay est le préalable si l'épinglage promis en P2 est voulu. |
| `traefik.services` — 28 services typés (`port`, `protocol`, `category`, `icon`, `title`, `enableAuthelia`, `insecureSkipVerify`, `methods`) | Le **catalogue existe déjà en données**. `glance.nix` et `blackbox.nix` le consomment déjà : précédent exact du dispositif visé. |
| `constants` (`flake.modules.generic.constants`, dans les 3 classes) | Topologie déjà structurée : domaine, IPs LAN/IoT, MACs, gateway, storageBox, `media.gid`, `hosts.m4.tailscaleIp`. |
| Prometheus + 7 exporters + 28 règles d'alerte + textfiles restic | L'état runtime est **déjà exposé en HTTP**. On ne construit pas la collecte, seulement une vue. |
| Traefik + Authelia + `stripAuthHeaders` + `secureHeaders` + `ratelimit` | Auth, TLS, en-têtes, rate-limit : **déjà là**. Une ligne suffit pour publier le service. |
| `docs/` — 24 fichiers, ~8 900 lignes, Syncthing m4 ↔ hyper | Le contenu existe. Il ne faut pas le réécrire, il faut le rendre et le vérifier. |
| `modules/flake/checks.nix` — `*-eval`, `nu-check`, `restic-metrics-golden` | Le **précédent du check qui refuse la dérive** est posé : `docs-coverage` s'y range naturellement. |
| `homelab-tools ntfy publish` | Canal de notification prêt pour l'audit de la phase contrôle. |

## 2. Le découpage qui décide de tout : trois strates

C'est le point d'architecture déterminant, et celui où ce type de projet échoue
habituellement. Les docs actuelles mélangent trois matières de natures
différentes :

### S1 — Faits dérivables (build-time, depuis l'éval Nix)

Ports, routes Traefik, secrets agenix et l'unité qui les `LoadCredential`,
timers et horaires, mounts, règles firewall, exporters et jobs, les 28 alertes,
la table « Composant / Port / Module » de `monitoring.md`.
**Ne doit plus jamais être écrit à la main.** C'est le cœur du projet.

### S2 — État vivant (runtime)

`systemctl is-active`, remplissage disque, dernier snapshot restic par repo,
générations nix, température GPU, état du netns `vpn`, dernier `restore-drill`.
Vient de Prometheus (déjà en place) ou de `systemctl`.

### S3 — Prose authorée

Le *pourquoi*. « Pourquoi le mount Bindery est unique » (device IDs →
hardlinks), « pourquoi hyper est le seul mutateur Gmail », les quirks nufmt et
`$env.LAST_EXIT_CODE`, les journaux de session. **Aucune machine ne produira
ça**, et c'est ~80 % de la valeur des docs actuelles.

### Règle de conception, non négociable

> **Le markdown de `docs/` reste la source de vérité de S3 ; le serveur n'est
> qu'un moteur de rendu.**

Conséquences : changer de renderer coûte zéro, Obsidian/`glow`/GitHub/grep
continuent de fonctionner, et la doc reste lisible **quand hyper est mort** (cf.
§5, risque n°2).

## 3. Phases

### Phase 0 — mdBook d'abord (plan existant)

1. Exécuter la **Phase 1 de `docs/documentation-plan.md`** (`book.toml`,
   `docs/SUMMARY.md`, `docs/index.md`, `.gitignore`) et sa **Phase 5**
   (service + route `docs.hyper.logikdev.fr`). Coût : une soirée, pour 80 % du
   rendu (recherche, mermaid, admonitions, thème, hébergement).
2. Ajouter `lab-doc-plan.md` (ce fichier) au `SUMMARY.md`. Ce fichier devient la
   **TOC unique** : mdBook l'utilise, et lab-doc s'en servira pour son menu
   latéral (phase 2) — pas de seconde arborescence à maintenir.

**Pourquoi en premier :** le projet Rust vaut pour S1/S2/le contrôle, pas pour
le rendu de S3. Sans la phase 0, on remplace une soirée par un trimestre et la
doc reste non cherchable entre-temps.

### Phase 1 — `lab-facts` : les faits, et rien d'autre

3. **`modules/features/tools/lab-facts.nix`** — **deux modules**, pas trois :
   `flake.modules.nixos.lab-facts` et `flake.modules.darwin.lab-facts` (le socle
   `homeManager` n'a pas de config système). Chacun écrit un sous-ensemble
   **curé** du config dans `/etc` ; le schéma reste commun (host, constants,
   secrets), les blocs diffèrent par OS :

   ```nix
   flake.modules.nixos.lab-facts =
     { config, lib, ... }:
     {
       environment.etc."homelab/facts.json".text = builtins.toJSON {
         schema = 1;
         host = config.networking.hostName;
         inherit (config) constants;
         services = config.traefik.services;
         nixosVersion = config.system.nixos.version;

         timers = lib.mapAttrs (_: t: {
           inherit (t.timerConfig) OnCalendar;
           unit = t.wantedBy;
         }) config.systemd.timers;

         # jamais la valeur du secret : seulement son existence et son contrat
         secrets = lib.mapAttrs (_: s: {
           inherit (s) path owner mode;
           rekeyFile = toString s.rekeyFile;
         }) config.age.secrets;

         mounts = map (f: { inherit (f) mountPoint device fsType; })
           (lib.attrValues config.fileSystems);

         firewall = {
           inherit (config.networking.firewall) allowedTCPPorts allowedUDPPorts;
         };
       };
     };
   ```

   Côté **darwin (m4)** : ni `services`, ni `timers`, ni `mounts`, ni `firewall`
   — nix-darwin n'expose pas `systemd`, `traefik` ou `fileSystems` (vérifié par
   `nix eval` sur `darwinConfigurations.m4.options` ; `age` et `environment.etc`
   existent bien). Le sous-ensemble m4 : `launchd.agents` (l'équivalent
   fonctionnel des timers), casks `homebrew`, `age.secrets`, et pas de
   `system.nixos.version` (`config.nix.package.version` ou le rev du flake à la
   place).

4. Importer `lab-facts` dans les 3 hôtes (`nixos.lab-facts` pour hyper et
   sonicmaster, `darwin.lab-facts` pour m4). `git add` avant tout deploy (quirk
   connu).
5. Vérif : `nix eval .#nixosConfigurations.hyper.config.environment.etc."homelab/facts.json".text`
   puis, après deploy, `jq . /etc/homelab/facts.json` sur hyper ; sur m4,
   `jq . /etc/homelab/facts.json`.

**Coût d'éval : nul.** Le module system est paresseux et ces attributs sont déjà
évalués ; on les sérialise, on ne les recalcule pas.

**Point de décision.** Lire le `facts.json` produit **avant** d'écrire une ligne
de Rust. S'il est pauvre, trois pages mdBook générées par une dérivation
suffisent et le projet s'arrête là, pour une soirée dépensée. S'il est riche
mais qu'on ne veut pas encore d'un serveur, une voie intermédiaire à ~1 soirée
existe : **un préprocesseur mdBook** qui injecte les tables S1 dans le site de
la phase 0 — 80 % du bénéfice dérivé sans phase 2. Le serveur ne se justifie
qu'une fois ces deux options écartées.

### Phase 2 — `lab-doc` : le serveur

6. **Passer le crate en workspace** — `lab-core` (types des faits, parsing du
   markdown), `homelab-tools` (CLI existant), `lab-doc` (serveur). **Deux
   dérivations** `rustPlatform.buildRustPackage` (`buildAndTestSubdir` par
   binaire, `cargoLock.lockFile` au niveau workspace) : une dérivation unique
   recompilerait tout le workspace à chaque modification du serveur et
   livrerait les deux binaires dans le même output.
7. **Dépendances** : `tiny_http`, `maud` (templates HTML vérifiés à la
   compilation — une balise non fermée = erreur de build), `pulldown-cmark`.
   Trois petites crates, build en secondes.
8. **JS vendoré par `fetchurl`** dans la dérivation, jamais de CDN :
   `htmx.min.js` (~14 ko) et `mermaid.min.js` (les diagrammes de `monitoring.md`
   sont déjà en mermaid).
9. **Routes** : `/` (index), `/doc/<slug>` (rendu d'un `.md` de `docs/`),
   `/services`, `/hosts/<h>`, `/secrets`, `/search`, et `/fragments/*` pour
   htmx. Le serveur lit `docs/` par chemin (passé en env), pas par embed : une
   édition sur m4 arrive par Syncthing sans rebuild. Deux garde-fous : le slug
   est **canonicalisé** (seuls `docs/**/*.md`, rejet de `..`), et le menu
   latéral se dérive de `docs/SUMMARY.md` — TOC unique partagée avec mdBook.
10. **Recherche** : index inversé construit au démarrage sur les ~8 900 lignes,
    servi par un fragment htmx (search-as-you-type, zéro JS de recherche).
    L'index ne voit pas les éditions Syncthing : le reconstruire à chaque
    requête (coût négligeable à cette échelle) ou surveiller les mtime ;
    normaliser les diacritiques pour le français (`é` → `e`).
11. **`lab-doc render --out <dir>`** : export statique, pour la dérivation
    `packages.lab-doc-static` et la lecture hors ligne (§5.2). Caveat :
    construire ce paquet sur m4 force l'éval de hyper/sonicmaster pour leurs
    faits — **pur eval de `facts.json` uniquement, jamais le toplevel** (cf.
    §5.1) ; si ça bloque (quirk agenix-rekey connu sur m4), le construire sur
    hyper et redistribuer l'artefact.
12. **Module nixos** + `traefik.services.lab = { port = 3010; enableAuthelia =
    true; category = "Supervision"; icon = "di:…"; }`. Ports déjà pris : 3002
    grafana, 3004 glance, 3005 réservé par `documentation-plan.md` (mdBook). Le
    service lit `/home/logikdev/Homelab/Nixos/docs` (dossier Syncthing) :
    `ReadOnlyPaths` correspondant, compatible `ProtectSystem=strict` (ou
    exécution en `logikdev`, comme prévu au plan docs).
13. Vérif : `nix build .#lab-doc`, `nix run .#lab-doc`, puis
    `https://lab.hyper.logikdev.fr`.

### Phase 3 — `checks.docs-coverage` : la dérive devient une erreur de build

14. Un check dans `modules/flake/checks.nix` qui vit **dans les deux systèmes**
    (`checks.aarch64-darwin` *et* `checks.x86_64-linux`) et reste un **pur
    eval** : il lit `inputs.self.nixosConfigurations.*.config` (jamais le
    toplevel) et le tree `docs/` avec `builtins.readFile`/`readDir`. Sinon, sur
    m4 — où la doc s'édite — `nix flake check` n'évaluerait que `m4-eval` et la
    dérive passerait au travers (`checks.nix:11` ne gate les hôtes NixOS que sur
    `x86_64-linux`). Il échoue si :
    - un `traefik.services.<x>` n'a **aucune** section de doc le mentionnant
      (grep) — **endgame** : une option explicite `traefik.services.<x>.doc`
      (chemin + ancre) ; le grep ne sert qu'à vider la liste initiale, il
      produirait sinon des faux positifs/négatifs éternels ;
    - une doc référence un service, un port ou un chemin **absent** du config —
      direction inverse à restreindre à une convention explicite (ex.
      identifiants `` `service:foo` ``), sinon inexploitable en prose libre ;
    - un `age.secrets.<x>` n'est documenté nulle part ;
    - un `.md` de `docs/` n'est pas dans `SUMMARY.md` (mdBook ne fait qu'un
      warning) ou une entrée du `SUMMARY.md` ne résout pas vers un fichier ;
    - un lien relatif markdown ne résout pas ;
    - une règle Prometheus n'a pas d'`annotations.runbook_url` (la page d'alerte
      correspondante arrive en phase 5, item 26) ;
    - une option des namespaces maison n'a pas de description non vide
      (précondition de la phase 5, item 20) ;
    - deux `traefik.services` partagent le même port (et cohérence avec les
      ports réservés 3000-3010).
15. Démarrer en **avertissement** (liste imprimée, exit 0), basculer en échec
    quand la liste est vide.

**C'est le plus gros ROI du plan.** 28 services, 157 modules nix, ~8 900 lignes
de prose : l'échelle exacte où la dérive est invisible et certaine. C'est *ça*
qui « remplace les docs » — pas le rendu HTML.

### Phase 4 — S2, l'état vivant

16. Proxy serveur-side vers Prometheus (`/api/v1/query`) pour les pastilles
    d'état, croisé avec `facts.json` : chaque service déclaré sait quelle requête
    l'interroge.
17. `systemctl is-active` par **subprocess** (`systemctl` est déjà dans l'image,
    zéro crate) : le D-Bus en Rust exigerait `zbus`, arbre de dépendances
    contraire au choix `tiny_http` de §5.6. Lecture seule, aucun privilège
    requis.
18. Fragments htmx auto-rafraîchis :

    ```html
    <div hx-get="/fragments/services" hx-trigger="every 10s" hx-swap="innerHTML">
    ```

19. Séries temporelles : `<iframe>` de panels Grafana plutôt que de réimplémenter
    des graphes — Grafana est déjà là et le fait mieux.

### Phase 5 — ce que seul Nix permet

20. **`nixosOptionsDoc`** sur les namespaces maison (`traefik.services`,
    `musique.*`, `gmail-cleanup.*`, `backups`, `notify`, `vpn`, `lab.actions`),
    avec les `description` déjà écrites dans les `mkOption`. **Pas `constants`** :
    `attrsOf types.unspecified` sans sous-options ni descriptions
    (`constants.nix:15`) — il faudrait le refactorer en submodule typé pour
    qu'il rende autre chose que son nom. C'est la Phase 6 reportée de
    `documentation-plan.md`, quasi gratuite ici.
21. **Graphe d'architecture dérivé** : services → ports → routes → Authelia →
    bases Postgres → mounts → netns VPN, en mermaid généré au build. Ne mentira
    jamais, contrairement au diagramme ASCII de `monitoring.md`.
22. **Carte de couverture de sauvegarde** : croiser tous les `fileSystems` et,
    plus fiable que scanner `/var/lib`, les `StateDirectory`/`WorkingDirectory`
    des unités du module system (y compris les `DynamicUser`, dont l'état vit
    dans `/var/lib/private/<svc>` — leçon P0-2) avec les `paths` restic et
    pgBackRest → **la liste de ce qui n'est sauvegardé par rien**. Le genre de
    trou qu'on découvre le jour de la restauration.
23. **Inventaire des secrets sans les secrets** : quel `.age`, quel hôte,
    **quelle unité le consomme** (références à `config.age.secrets.<x>.path`
    dans les `serviceConfig`), date de rekey via `git log -1 -- <fichier>.age`
    (le `.git` est syncthingué). Afficher en rouge l'absence de copie offsite de
    `keys.txt` (gap ouvert de la feuille de route fiabilité).
24. **Diff de générations par `facts.json`** : chaque génération a son propre
    `/nix/store/…-etc/homelab/facts.json` — diffuser l'ancien et le nouveau
    donne le changelog exact du lab (« jellyfin 10.11→10.12, port slskd changé,
    deux alertes ajoutées »). `nix store diff-closures` ne verrait que les
    paquets/versions, pas la config. Aucun wiki ne peut faire ça ; le flake,
    oui.
25. **Tableau de bord de risque et de péremption** : parser les IDs suivis à la
    main (`P0-*`/`SEC-*`/`MON-*`/`BAK-*`/`CLN-*`/`FAC-*`/`ADD-*`/`DOC-*`) depuis
    `audit-2026-09.md` (146 ko) → vue filtrable statut/date/module ; y croiser
    la **fraîcheur** — date du dernier commit git/jj par fichier de `docs/` et
    plans restés « non commencé » de plus de N mois. Vraie valeur du HTML.
26. **Pages d'alerte** : une page par règle Prometheus (expression, sévérité,
    `runbook_url`, extrait de la doc liée), alimentée par
    `config.services.prometheus.rules` + le mapping doc. Le clic ntfy des
    alertes pointe dessus : la boucle **alerte → runbook** est fermée, et le
    check de la phase 3 garantit qu'aucune règle n'atterrit sans page.
27. **Recherche unifiée « Où est X ? »** : l'index couvre la prose **et** les
    faits (port → service → hôte → unité → ancre de doc) ; `lab-doc find` en
    CLI, réutilisable dans les runbooks et l'on-call.
28. **Bundle d'urgence hors ligne** : un timer sur hyper construit/packe
    `lab-doc-static` + le build mdBook + les runbooks de restauration et le
    pousse vers le storageBox — **hors hyper et hors m4**. Un runbook de
    restauration ne doit pas mourir avec la machine qu'il restaure (§5.2), ni
    dormir sur le portable qu'on n'a pas sous la main.

### Phase 6 — contrôle (revue et implémentation 2026-10-07)

29. **`lab.actions`** — option Nix, allowlist nommée (exemple corrigé par la
    revue : `restic-backups-usb.service` n'existe pas, les unités restic sont
    par source) :

    ```nix
    lab.actions = {
      restic-traefik  = { unit = "restic-backups-traefik.service"; confirm = true;  };
      gmail-cleanup   = { unit = "gmail-cleanup.service";          confirm = true;  };
      musique-prepare = { unit = "musique-prepare.service";        confirm = false; };
    };
    ```

30. Le module génère (a) les entrées de l'UI, (b) une règle **polkit**
    autorisant l'utilisateur du service à `start` **ces unités nommées
    uniquement**, (c) une page de doc auto-générée listant le pouvoir exposé.
31. Audit append-only (destination à trancher — journald ou fichier dédié hors
    repo) + notif ntfy sur chaque déclenchement (`homelab-tools ntfy publish`).
    Authelia **et jeton CSRF par session** (htmx `hx-headers`) obligatoires sur
    la route ; les unités sensibles gardent `RefuseManualStart`/rate-limit.

> **L'invariante de la phase 6 :** le pouvoir de l'interface est exactement
> l'ensemble des unités déclarées en Nix. L'allowlist est en git, relue par
> `nix flake check`, et le diff d'un commit montre littéralement « j'ajoute du
> pouvoir à l'UI ».

**Interdits explicites :** pas de `sudo`, pas de passage de chaîne, pas de
paramètre arbitraire, pas d'endpoint générique `POST /exec`, et **pas de
`nixos-rebuild`/`nh os switch` depuis le web** — le déploiement a son outil
(`homelab-deploy`) et un rebuild qui échoue pendant l'activation est le cas
piégeux connu (nvidia : `nh` ne persiste pas la génération).

### Phase 6 — revue dédiée (2026-10-07) {#phase-6-revue}

Préalable exigé par ce plan, mené **avant toute ligne de code**. Vérifications
faites sur hyper (runtime) et par éval ; décisions figées ci-dessous.

**Vérifié**

- polkit est actif et *enforcing* : test négatif en `logikdev` —
  `systemctl start musique-prepare.service` → `Access denied … requires
  interactive authentication`, aucune unité démarrée. C'est exactement le verrou
  que la règle polkit de l'étape 4 ouvrira.
- `lab-doc` tourne déjà un subprocess `systemctl is-active` (chemin store via
  `LAB_DOC_SYSTEMCTL`) sous `ProtectSystem=strict`/`NoNewPrivileges` : l'accès
  D-Bus est prouvé en production ; `start` passera par le même canal.
- `/etc/polkit-1/rules.d/10-nixos.rules` (généré) ne contient aucune règle
  `org.freedesktop.systemd1.manage-units` : rien à contourner,
  `security.polkit.extraConfig` est le bon canal.
- Les trois unités visées sont `RefuseManualStart=no`, `Type=oneshot` ; aucune
  unité du repo ne pose `RefuseManualStart` (le check refusera une action si ça
  change).
- **`systemctl start` bloque jusqu'à la fin d'une unité `oneshot`** (jusqu'à
  `TimeoutStartSec`, 6 h pour `musique-prepare`/`gmail-cleanup`) et le serveur
  `tiny_http` est **mono-thread** : `--no-block` est obligatoire, sinon une
  action gèle tout le site. Le retour est donc « job soumis », l'état réel
  s'affiche via la pastille rafraîchie.
- journald : `Storage=persistent`, 4 Go, `Audit=keep` → destination
  append-only, root-owned, sans nouvel état à sauvegarder.
- Schéma `facts.json` tolérant (`#[serde(default)]` partout) → l'ajout de
  `actions` est additif ; les anciennes générations lues par `/diff` restent
  valides.
- `homelab-tools ntfy publish` : best-effort (sort toujours 0), spool par défaut
  `/var/lib/ntfy-spool`, ntfy local `:2586` → aucun paramètre nouveau.

**Corrigé**

- L'exemple de l'item 29 (`restic-usb-now` → `restic-backups-usb.service`)
  n'existe pas : les unités restic sont **par source**
  (`restic-backups-<source>.service` ; 29 sources sur hyper, chacune pousse usb
  **puis** hetzner). L'action devient `restic-traefik` →
  `restic-backups-traefik.service` : source minuscule (acme.json) et
  `manageService = false` (pas d'arrêt de Traefik, contrairement au défaut).
- Le déclenchement ne change pas l'utilisateur d'exécution : `musique-prepare`
  reste `User=beets`, `gmail-cleanup` reste `User=gmail-cleanup` ; polkit
  n'autorise que le *démarrage* de l'unité.

**Décisions figées**

| Sujet | Décision |
|---|---|
| Allowlist initiale | `musique-prepare` (confirm=false), `restic-traefik` (confirm=true), `gmail-cleanup` (confirm=true — conserve son garde-fou `check_mutation_allowed`) |
| Mécanisme | `systemctl --no-ask-password --no-block start <unité>` en subprocess (chemin store) ; règle polkit **générée depuis `lab.actions`** : `org.freedesktop.systemd1.manage-units`, `verb == "start"`, `unit ∈ allowlist`, `subject.user == "logikdev"` → `YES` |
| CSRF | Cookie `lab_doc_sid` (32 o urandom, `HttpOnly; Secure; SameSite=Strict`) → jeton par session en mémoire, embarqué dans `hx-headers` ; POST sans `X-CSRF-Token` valide → 403 ; restart = refresh de la page |
| Audit | journald uniquement : ligne `audit action=… unit=… result=…` sur stderr (`journalctl -u lab-doc -g 'audit '`), append-only par construction |
| ntfy | `homelab-tools ntfy publish` (env `LAB_DOC_NTFY`), `ReadWritePaths += "-/var/lib/ntfy-spool"` (sinon `MESSAGE PERDU`), jamais bloquant |
| Cooldown | 60 s par action en mémoire → 429 |
| Reliquat phase 3 | convention `` `service:foo` `` : **close, non adoptée** (le `doc` explicite + l'inventaire dérivé couvrent le besoin) |
| Interdits | confirmés : aucun paramètre, aucun endpoint générique, aucun rebuild/`nh` depuis le web |

**Découpage d'implémentation** (un commit par étape, `nix flake check` avant) :

0. `docs/lab-doc.md` — méta-doc du dispositif, prévue au §4 mais jamais créée
   (reliquat relevé par la revue) : architecture, routes, check, phase 6. À
   écrire **avant** l'étape 1 pour servir de référence à la doc du pouvoir.
1. `lab.actions` — nouveau module `modules/features/tools/lab-actions.nix`
   (import hyper uniquement) + `facts.json` + checks : unité existe,
   `description` non vide, refus d'une unité `RefuseManualStart`, namespace
   `lab` dans `lab-options`/`checks.nix`. **Aucun pouvoir.**
2. Page `/actions` en lecture seule : unité, état (`ActiveState` brut, y
   compris `activating`), `confirm`, ancre de doc.
3. Jeton CSRF + POST neutralisé (sans jeton → 403, inconnu → 404, valide →
   501) — la chaîne d'auth est prouvée avant le pouvoir.
4. polkit + premier `start` réel (`musique-prepare`) + cooldown.
5. Audit journald + ntfy.
6. `restic-traefik` et `gmail-cleanup` (`confirm`) + page « pouvoir exposé » +
   `nixosOptionsDoc`.
7. Tests négatifs en production (jeton, nom inconnu, cooldown) et clôture.

## 4. Fichiers créés / modifiés

| Fichier | Action | Phase |
|---|---|---|
| `book.toml`, `docs/SUMMARY.md`, `docs/index.md` | cf. `documentation-plan.md` | 0 |
| `modules/features/tools/lab-facts.nix` | créer (modules `nixos` + `darwin`, `/etc/homelab/facts.json`) | 1 |
| `modules/hosts/{hyper,sonicmaster}/configuration.nix`, `modules/hosts/m4/configuration.nix` | importer `lab-facts` | 1 |
| `modules/features/tools/Cargo.toml` | créer (workspace : `lab-core`, `homelab-tools`, `lab-doc`) | 2 |
| `modules/features/tools/homelab-tools/` | déplacer sous le workspace, ajuster le `fileset` et le `buildAndTestSubdir` | 2 |
| `modules/features/tools/lab-core/` | créer (types des faits, markdown) | 2 |
| `modules/features/tools/lab-doc/` | créer (serveur, templates maud, assets vendorés) | 2 |
| `modules/features/tools/lab-doc.nix` | créer (`packages.lab-doc`, `packages.lab-doc-static`, module nixos + systemd + `traefik.services.lab` + timer bundle) | 2, 5 |
| `modules/features/tools/lab-actions.nix` | créer (option `lab.actions` + règle polkit générée depuis l'allowlist) | 6 |
| `modules/features/networking/traefik/options.nix` | option `doc` par service (fin de phase 3) | 3 |
| `modules/features/monitoring/prometheus-alerts.nix` | `annotations.runbook_url` par règle | 3 |
| `modules/flake/checks.nix` | ajouter `docs-coverage` (pur eval, dans les deux systèmes) | 3 |
| `modules/features/monitoring/glance.nix` | entrée `lab` (catégorie Supervision) | 2 |
| `modules/flake/formatters.nix` | rien (rustfmt déjà requis par le crate existant) | — |
| `AGENTS.md` | commandes + quirks + section architecture | doc |
| `docs/lab-doc.md` | créée (méta-doc du dispositif — étape 0 de la phase 6) | doc |
| `docs/lab-doc-plan.md` | ce fichier | — |

## 5. Risques et pièges

### 1. Récursion d'évaluation — le piège qui bloquerait au jour 2

Le réflexe naturel — une dérivation qui lance `nix eval
.#nixosConfigurations.hyper.config` pour produire `facts.json`, embarqué dans le
binaire — **casse**. Si `facts.json` dépend de l'éval de hyper et que hyper
contient le paquet qui contient `facts.json`, c'est une récursion infinie ; avec
un `nix eval` imbriqué dans un builder, le message d'erreur est
incompréhensible.

**Sortie :** les faits sont produits *à l'intérieur* de l'éval de l'hôte (phase
1). Condition stricte : **ne jamais sérialiser le config entier**, un
sous-ensemble curé qui n'inclut pas `environment.etc` lui-même. Pour les autres
hôtes, lire `inputs.self.nixosConfigurations.<autre>.config` au build : pas de
cycle tant que la relation n'est pas mutuelle — **faire de hyper le seul
agrégateur**.

**Corollaire pratique** : toute construction qui force l'éval d'un *autre* hôte
depuis m4 (`packages.lab-doc-static`, `checks.docs-coverage`) doit rester en pur
eval, sans toplevel ; l'éval croisée sur m4 est déjà fragile (quirk agenix-rekey
connu en `nix flake check --all-systems`). En cas de blocage : construire sur
hyper et redistribuer.

### 2. Une doc hébergée sur la machine qu'elle documente

Un runbook de restauration servi par l'hôte à restaurer est un passif.
`restore-drill.md`, `backups.md`, `add-host.md` doivent être lisibles quand hyper
est mort. Trois réponses : `lab-doc render --out` + `packages.lab-doc-static`
construit hors hyper (m4 — cf. §5.1 si l'éval croisée bloque), **S3 qui reste du
markdown** (`glow docs/restore-drill.md` fonctionne sans serveur), et le bundle
poussé offsite (phase 5, item 28). Deuxième raison de ne pas quitter le
markdown.

### 3. Remplacer une soirée par un trimestre

`documentation-plan.md` est validé, non commencé, et donne 80 % du rendu pour une
soirée. D'où la phase 0. Les deux chemins ne se contredisent pas **tant que S3
reste du markdown**.

### 4. L'app n'écrit pas la prose

~80 % de la valeur des docs est du *pourquoi* qu'aucune éval ne produira. Si
l'enthousiasme technique part dans le renderer, la prose ne progresse pas.

### 5. Chevauchement avec Glance

Glance est déjà la homepage avec points de santé, auto-générée depuis
`traefik.services`. Trancher dès le départ (Glance = lanceur, lab-doc =
référence), sinon on maintient deux vues divergentes des mêmes données —
exactement le problème visé.

### 6. Coût de compilation et dette de dépendances

`axum` + `tokio` = ~150 crates **à compiler** en plus à chaque build du
workspace, y compris pour une modification qui ne touche qu'une sous-commande du
CLI. C'est le coût de build/output qui compte : au niveau Cargo les dépendances
sont **par crate**, le binaire du CLI ne lierait pas tokio s'il ne l'utilise
pas. Contre le critère explicite du plan homelab-tools (« le coût de packaging
est le seul critère qui trie sérieusement »). Pour **un** utilisateur derrière
Traefik, l'async n'achète rien → `tiny_http` synchrone. Deux dérivations
(`buildAndTestSubdir`) si on veut que le CLI ne partage ni le temps de build ni
l'output du serveur.

### 7. Divers

- **Authelia obligatoire** : les pages contiennent IPs, MACs, chemins, topologie,
  et l'inventaire des secrets.
- **Jamais la valeur d'un secret** dans `facts.json` — seulement `path`, `owner`,
  `mode`, `rekeyFile`. Le fichier est en clair dans `/etc` et dans le store.
- **Nouveau `.nix` non suivi par git = invisible à l'éval** (quirk connu).
- **`target/`** est déjà ignoré par git et Syncthing (P1 du plan homelab-tools) ;
  vérifier que le déplacement en workspace ne crée pas un second `target` hors
  motif.
- **`nix-direnv` ne surveille que `flake.nix`/`flake.lock`/`devshell.toml`** :
  après modification du devshell, `.direnv/bin/nix-direnv-reload`.
- **`checks.lab-doc`** doit aliaser le paquet, sinon les `cargo test` ne partent
  qu'au déploiement (leçon de `checks.homelab-tools`).
- **`/doc/<slug>`** : canonicaliser et n'accepter que `docs/**/*.md` (rejet de
  `..`) — le serveur lit des chemins.
- **Recherche** : l'index construit au démarrage ne voit pas les éditions
  Syncthing — rebuild par requête ou watch mtime ; diacritiques normalisées.
- **Service** : les docs sont dans `/home/logikdev/Homelab/Nixos` →
  `ReadOnlyPaths` (ou exécution en `logikdev`), compatible
  `ProtectSystem=strict` ; `/etc/homelab/facts.json` reste lisible.
- **Phase 6** : le `confirm` de l'UI ne remplace pas un jeton CSRF par session ;
  audit append-only à destination explicite ; `RefuseManualStart`/rate-limit sur
  les unités sensibles.

## 6. Alternatives examinées

| Option | Verdict |
|---|---|
| **Angular + Node** | Écarté. `npmDepsHash`/`node2nix`, lockfile qui invalide tout à chaque bump, runtime Node à déployer, deux langages pour un site à un utilisateur, et une API JSON intermédiaire à inventer pour la reconsommer en TypeScript. Angular vise l'état client riche : une doc + des boutons est l'inverse de son domaine. |
| **axum + tokio** | Écarté pour la v1 (§5.6). Reconsidérable si le serveur gagne du websocket ou de la concurrence réelle. |
| **mdBook seul** (plan existant) | Retenu **comme phase 0**, insuffisant comme destination : pas de S1 dérivé, pas de S2 live, pas de contrôle, pas de check anti-dérive. |
| **mdBook + préprocesseur S1** | Option intermédiaire du point de décision de phase 1 : injecte les faits dans le site existant, sans serveur. Couvre le rendu S1, ni S2 ni contrôle. |
| **Serveur HTTP `std`-only** (zéro dépendance) | Viable — le stub `TcpListener` des tests du crate le prouve — mais parser HTTP à la main est un piège gratuit pour ~3 petites crates économisées. |
| **Wiki à base de données** (BookStack, Outline) | Écarté, déjà tranché dans `documentation-plan.md` : casse git comme source de vérité. |
| **Grafana seul** | Complémentaire, pas concurrent : excellent sur S2, muet sur S1 et S3. Réutilisé en `<iframe>` (phase 4). |
| **Tantivy pour la recherche** | Disproportionné pour ~8 900 lignes ; index inversé en mémoire au démarrage. |

## 7. Chemin et coûts

| Phase | Contenu | Coût |
|---|---|---|
| 0 | Phase 1 + 5 de `documentation-plan.md` (mdBook, route Traefik) | 1 soirée |
| 1 | `lab-facts.nix` → `/etc/homelab/facts.json`. Rien d'autre. **Point de décision.** | 1 soirée |
| 2 | Workspace Rust + `lab-doc` (S1 + S3 + recherche + route Authelia) | 2–3 soirées |
| 3 | `checks.docs-coverage` — la dérive devient une erreur de build | 1–2 soirées, **plus gros ROI** |
| 4 | S2 live (Prometheus, subprocess systemctl, fragments htmx) | 1–2 soirées |
| 5 | `nixosOptionsDoc`, graphe mermaid, couverture backup, diff de générations, tableau de risque, pages d'alerte, recherche unifiée, bundle d'urgence | 2–3 soirées |
| 6 | `lab.actions` : allowlist + polkit + CSRF + audit + ntfy | **fait** 2026-10-07 (revue + 5 étapes commitées) |

## 8. Journal de progression

| Date | Phase | État |
|---|---|---|
| 2026-10-06 | — | Plan rédigé et enregistré ; aucune phase commencée. Analyse de faisabilité menée sur le repo (crate Rust existant, `traefik.services`, `constants`, stack Prometheus, `checks.nix`). |
| 2026-10-06 | — | Revue de faisabilité : vérifs `nix eval` sur le config darwin (ni `systemd`, ni `traefik`, ni `fileSystems`), câblage `rust-overlay` inexistant, gating des checks par système. Corrections intégrées (§0, §1, phases 1–6, §4–§7) et cas d'usage 1–7 ajoutés aux phases 3–5. |
| 2026-10-06 | 0 | Phase 0 terminée : mdBook local (`book.toml`, `docs/index.md`, `SUMMARY.md` couvrant les 25 `.md`), `packages.docs` + `apps.docs` (`modules/flake/docs.nix`), service hyper `mdbook-docs` (port 3005) + `traefik.services.docs` (Authelia). Vérifié : `docs.hyper.logikdev.fr` → 302 Authelia, `curl 127.0.0.1:3005` → 200. `book/` est ignoré (git + Syncthing). |
| 2026-10-06 | 1 | Phase 1 terminée : `modules/features/tools/lab-facts.nix` (nixos + darwin) → `/etc/homelab/facts.json`. Hyper : 29 services, 53 timers, 31 secrets, 10 mounts (17 ko, runtime vérifié). m4 : 1 agent launchd, 12 casks, 6 secrets (2,5 ko, runtime vérifié). sonicmaster : eval seulement (hôte hors ligne ; 4 timers, 2 secrets). **Point de décision atteint.** |
| 2026-10-06 | — | Constat phase 0 : `monitoring.md` ne contient **pas** de mermaid (diagramme ASCII) — la mention de §5.2 est fausse ; `mdbook-mermaid`/`mdbook-admonish` ne sont donc pas câblés (aucun contenu ne les utilise), à reprendre en phase 5 si le graphe d'architecture est généré. |
| 2026-10-06 | 3 | `checks.docs-coverage` en place (`modules/flake/checks.nix`, **pur eval**, dans les deux systèmes — `nix flake check --all-systems --no-build` OK). **Strict dès maintenant** (règles déjà vertes) : complétude et cibles du `SUMMARY.md`, liens relatifs, couverture `traefik.services` (tokenisation stricte), ports dupliqués + registre réservés 3000-3010, descriptions non vides des namespaces maison (`musique.autoImport` corrigé au passage). **Avertissement** pour les listes connues, à vider en phase 5 : 18 `age.secrets` sans mention, 42 règles Prometheus sans `annotations.runbook_url`. Restent de la phase 3 : option `traefik.services.<x>.doc` (endgame du grep) et la convention explicite `` `service:foo` `` (direction inverse, non adoptée pour l'instant). |
| 2026-10-06 | 3 | Endgame du grep fait : option `traefik.services.<x>.doc` (`traefik/options.nix`) = chemin relatif à `docs/` + ancre explicite `{#id}` ; les **29 services** l'ont (28 fichiers, `doc` visible dans `facts.json` runtime hyper). 16 chapitres de docs ont reçu une ancre `{#…}`. `docs-coverage` vérifie désormais l'existence du fichier **et** de l'ancre (échec testé) au lieu d'une mention textuelle ; la tokenisation ne sert plus qu'aux secrets (avertissement). Reste non adoptée : la convention `` `service:foo` `` (direction inverse). |
| 2026-10-06 | 2 | Serveur `lab-doc` en production : workspace Cargo (`lab-core`, `homelab-tools`, `lab-doc`) à **dérivations isolées** (stubs `_workspace.nix` — testé : éditer lab-doc ne change pas le drv de homelab-tools) ; routes `/`, `/doc/<slug>` (canonicalisé, `..` rejeté), `/services`, `/secrets`, `/hosts/<h>`, `/search` + `/fragments/*`, sidebar dérivée de `SUMMARY.md`, liens `foo.md#ancre` réécrits vers `/doc/…`, recherche normalisée français. htmx 2.0.11 vendoré (`fetchurl`), service hyper port 3010 + `lab.hyper.logikdev.fr` (Authelia) + `doc`/registre réservés à jour. Item 11 fait : `lab-doc render --out` + `packages.lab-doc-static` (bundle hors ligne, 32 pages, liens relatifs pour `file://`, faits d'hyper en pur eval). Restent : pousser le bundle offsite (phase 5, item 28) et S2 live (phase 4). |
| 2026-10-06 | 2 | Incident **502 `lab.hyper`** après la mise en ligne : Authelia renvoyait `Remote-Name: Cédric Maunier` (UTF-8) et **tiny_http ferme la connexion sur une valeur d'en-tête non-ASCII** → Traefik 502 « Bad Gateway » sans log d'erreur ; mdBook (Go) tolère l'UTF-8, d'où un écart docs/lab. Diagnostic par `tcpdump -i lo -A port 3010` (requête reçue, FIN sans réponse). Fix : `Remote-Name` retiré de `authResponseHeaders` (aucun consommateur ; paperless lit `Remote-User`). `lab-doc` loggue désormais chaque requête (`method path -> status`). |
| 2026-10-06 | 4 | S2 live : option `traefik.services.<x>.health.unit` (30 services annotés, unités vérifiées par `docs-coverage` contre `config.systemd.services`), portée par `facts.json`. `/services` affiche deux pastilles — « Système » (`systemctl is-active` en subprocess, chemin absolu posé par l'unité) et « Sonde » (`probe_success{service=…}` blackbox via un proxy HTTP loopback minimal) — et `/fragments/services` se rafraîchit tout seul en htmx (`every 10s`). Vérifié en prod : 60/60 pastilles vertes. Séries temporelles : lien vers le dashboard Grafana `homelab` (pas d'iframe : `X-Frame-Options: SAMEORIGIN` est globale, on ne desserre pas). |
| 2026-10-06 | 5 | Items 23 + 26 : **pages d'alerte** — `prometheus-alerts.nix` pose `annotations.runbook_url = https://lab.<hôte>.<domaine>/alerts/<nom>` sur chaque règle (`withRunbook`, une seule source), `facts.json` porte les 43 règles aplaties, lab-doc rend `/alerts` + `/alerts/<nom>` (expression, sévérité, labels, annotations), et le bridge ntfy reçoit `X-Click` → la boucle **alerte → runbook** est fermée. **Inventaire des secrets** (`/secrets`) : consommateurs détectés en scannant `/etc/systemd/system/*.service` (ex. `restic-backups-*`, `authelia-main`), date de rekey par `git log -1 --format=%cs -- secrets/hosts/…`, bandeau rouge SEC-15 (`keys.txt` sans copie offsite). `docs-coverage` est désormais **intégralement strict (0/0)** : la règle « secret mentionné dans docs/ » est retirée (l'inventaire dérivé est exhaustif par construction, même bascule que `doc`). |
| 2026-10-06 | 5 | Item 22 : **carte de couverture backup** (`/backups`) — `lab-facts` croise les `backups.sources.*.paths` restic avec les mounts (`fileSystems`) et les `StateDirectory` des unités (public/privé équivalents — P0-2 ; statut `full`/`partial`/`none`), porté par `facts.json`. Constat hyper : 13 états couverts, 1 partiel (`unifi` : seule l'autobackup est sauvée), 19 non couverts à juger (TSDB Prometheus/Alertmanager, caches Redis, modèles Ollama, état `gmail-cleanup`…) — PostgreSQL couvert par pgBackRest, noté sur la page. |
| 2026-10-06 | 5 | Item 21 : **graphe d'architecture** `/graph` — mermaid généré depuis `facts.json` à chaque requête (WAN → Traefik → services avec ports/catégories, Authelia `forwardAuth (N)`, sous-graphe netns VPN, 16 bases PostgreSQL reliées aux services quand dérivable — nom ou unité, racines restic). `facts.json` porte `vpn` et `postgresql` ; mermaid 12.1.0 vendoré (`fetchurl`), rendu en taille naturelle (`useMaxWidth: false`) dans un conteneur scrollable, copié dans le bundle statique. |
| 2026-10-06 | 5 | Item 27 : **recherche unifiée « Où est X ? »** — `search_facts` (lab-core) indexe services (port, unité, ancre de doc), timers, secrets, alertes, mounts, bases PostgreSQL et services du netns ; `/search` + `/fragments/search` affichent « Faits » puis « Documentation », chaque fait pointant vers sa page (`/services#svc-<nom>`, `/alerts/<nom>`, `/secrets`, `/graph`). CLI **`lab-doc find <termes>`** (prose + faits) réutilisable dans les runbooks — testé : `8090` → qbittorrent + unité + ancre, `restic` → 4 alertes + secret + prose. |
| 2026-10-06 | 5 | Item 28 : **bundle d'urgence hors ligne** — service+timer `lab-doc-bundle` sur hyper (04:30, `Persistent`, `RandomizedDelaySec=10m`) : rend `lab-doc render` **au runtime** (docs Syncthing + `/etc/homelab/facts.json`), ajoute le build mdBook (`packages.docs`), les sources markdown brutes et un README daté, puis `scp` le tar.gz (4,3 Mo) + `sha256` vers `storagebox:/home/restic/`. Vérifié de bout en bout depuis m4 : hash identique, 189 entrées. Écueil : embarquer `lab-doc-static` dans le script re-créait une **récursion d'éval** (le paquet dépend du config d'hyper, qui référence le script) → rendu au runtime à la place. |
| 2026-10-07 | 5 | Items 24 + 25 : **diff de générations** — `lab-core::diff` compare deux `facts.json` (services avec port/catégorie/authelia/unité/ancre, timers, secrets, alertes, mounts, bases, netns), CLI `lab-doc diff <ancien> <nouveau>` et page `/diff` qui prend l'avant-dernière génération (`/nix/var/nix/profiles/system-<n>-link/etc/homelab/facts.json`). **Tableau de risque** `/risques` : 96 IDs de l'audit parsés (87 faits / 1 en cours / 6 à faire + rejetés/reportés), filtre `?statut=`, fraîcheur des documents (dernier commit git + statut déclaré) avec marquage « périmé » = plan déclaré non commencé et non touché depuis > 90 j. |
| 2026-10-07 | 5 | Item 20 : **référence des options maison** — `packages.lab-options` = `nixosOptionsDoc` sur `traefik`, `musique`, `gmail-cleanup`, `backups`, `notify`, `vpn` (1057 lignes, sous-options expansées : `traefik.services.<name>.doc.anchor`, `.health.unit`…). Construite **hors clôture d'hyper** (elle dépend de son éval d'options → la référencer dans le service serait une récursion) et injectée dans `packages.lab-doc-static` via `LAB_DOC_OPTIONS_MD` (`options.html`) ; le service live sert une note qui pointe vers le bundle hors ligne. **Phase 5 terminée.** |
| 2026-10-07 | 6 | **Revue dédiée faite** (préalable exigé par le plan). Vérifié sur hyper : polkit actif + *enforcing* (test négatif en `logikdev` : `systemctl start musique-prepare` → `Access denied … requires interactive authentication`, rien démarré), `10-nixos.rules` sans règle `manage-units`, `RefuseManualStart=no` sur les 3 unités, journald persistant (`Storage=persistent`, `Audit=keep`), schéma `facts.json` tolérant (ajout `actions` additif), ntfy best-effort (spool `/var/lib/ntfy-spool`, `:2586`). **Piège trouvé** : `systemctl start` bloque jusqu'à la fin d'une unité `oneshot` (jusqu'à 6 h) et `tiny_http` est mono-thread → `--no-block` obligatoire. **Correction du plan** : `restic-backups-usb.service` n'existe pas (unités restic par source) → action `restic-traefik` → `restic-backups-traefik.service` (`manageService=false`). Décisions figées : règle polkit générée depuis `lab.actions`, CSRF par session (cookie + `X-CSRF-Token`), audit journald, cooldown 60 s, reliquat `service:foo` clos. Reliquat relevé : `docs/lab-doc.md` (méta-doc prévue au §4) jamais créée → étape 0. Implémentation : étapes 0–7, un commit par étape. |
| 2026-10-07 | 6 | **Phase 6 terminée** (étapes commitées : méta-doc `docs/lab-doc.md`, `lab.actions` + checks, page `/actions`, CSRF, polkit/start, audit/ntfy, confirmation). `lab.actions` = 3 entrées (`musique-prepare` directe ; `restic-traefik`, `gmail-cleanup` confirmées) ; règle polkit **générée depuis l'allowlist** (fusionnée avec la règle dhcpcd — `types.lines`), `systemctl --no-ask-password --no-block start`, cooldown 60 s, audit journald `audit action=… result=…`, ntfy best-effort (`LAB_DOC_NTFY`, `ReadWritePaths` du spool). **Vérifié en prod** : `systemctl start musique-prepare` en `logikdev` refusé avant la règle puis accepté ; POST `restic-traefik` avec jeton + `confirm=oui` → 200 et **backup réel terminé** (`Result=success`, 56 s) ; négatifs : sans jeton 403, nom inconnu 404, sans confirmation 422, cooldown 429 ; spool ntfy vide (notification envoyée) ; le bundle statique n'a aucun bouton. Au passage : `cargoTestFlags = [ "--workspace" ]` sur `packages.lab-doc` — les 13 tests de `lab-core` ne tournaient nulle part sous Nix (23 pour `lab-doc`). |
| 2026-10-07 | UI | **Refonte graphique « Encre & Lumière »** (plan dédié : [lab-doc-ui-plan.md](lab-doc-ui-plan.md)) — CSS/JS sortis de `pages.rs` (`src/assets/`, `include_str!`), route `/assets/app.js`, polices Inter + JetBrains Mono woff2 épinglées (assets + `fonts.LICENSE.txt`), prettier sur `*.css`/`*.js`. Ergonomie : sidebar deux zones (pages dérivées visibles partout) + hub d'accueil, palette `Ctrl/Cmd+K` (index DOM, hors ligne), TOC « sur cette page » (ids auto dans `lab-core::markdown`, `{#id}` préservés), fil d'Ariane, prev/next, copie de code, tables scrollables, thème clair commutable, drawer mobile, skip link/`aria-current`/`aria-live`, motion 120–180 ms avec `prefers-reduced-motion`. Bundle : `staticize` réécrit aussi `action="`, fragments htmx seulement si `live` (aucune requête en `file://`). |
| 2026-10-08 | Refactor | **Revue externe traitée en 6 lots** (commit `93df181e`). Diagnostic : trois invariants non portés par des types (routes en 4 copies, « faits absents » re-écrit dans chaque page, états en chaînes) et effets de bord câblés au fond de la pile. (0) gagnants : `freshness` en un seul `git log -1 --format=%cs%x00%ct`, match des consommateurs de secrets sur frontière de token, `CURRENT_SCHEMA` + `/diff` qui refuse deux schémas. (A) `routes.rs` = table `PAGES` unique (serveur, export statique, sidebar, hub, `map_url`) + `Icon` exhaustif ; `ctx.rs` = pages pures d'un `Ctx` (`live: None` = bundle hors ligne, chargements paresseux) ; `ports.rs` = `SystemCtl`/`Probe`/`Git`/`Notify`/`Auditor` injectés, `LAB_DOC_*` lus une fois dans `main` ; `pages.rs` (1570 l.) découpé en `pages/`. (B) types : `Coverage`, `ActiveState`/`UnitState`, `Facts::domain/service_url/grafana_url`, pastille `Dot` partagée. (C) `actions.rs` : chaîne CSRF → allowlist → confirmation → cooldown → start avec `Refusal` (table unique codes/audit/pastille) et `finish` unique (audit + ntfy + réponse) ; CSRF à temps constant (`subtle`) ; cooldown consommé seulement sur job soumis ; 422 désormais « ko ». (D) runtime : `FactsCache` recharge les faits au changement de cible du lien (un switch ne redémarre pas le service), `StatusCache` 5 s (poll htmx 10 s), génération précédente résolue via le lien `system` (correct après rollback). **Vérifié** : `nix flake check` vert, 177 tests (routeur : toutes les pages 200, traversée 404, POST sans session 403 ; bundle : 0 lien absolu), smoke live 403/404/422/500 avec une ligne d'audit par tentative, export 41 pages. **Reste optionnel** : typestate complet ; `map_url` ne conserve pas la query (recherche statique de toute façon inerte hors ligne). **Non déployé sur hyper** à l'écriture. |
