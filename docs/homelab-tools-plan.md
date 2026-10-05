Homelab NixOS · état des lieux mesuré le 3 octobre 2026

# Chantier homelab-tools

Treize actions pour sortir les 5 923 lignes de Python et le shell enfoui dans les chaînes Nix, vers un crate Rust in-repo, Nushell pour le glue, et Deno ou Go là où ils se justifient. Classées par gain estimé et facilité d'implémentation.

**5 923**LOC Python en production, réparties sur 3 programmes

**0**dépendance tierce — tout en stdlib, par contrainte de packaging

**73**échappements `''${` de shell dans des chaînes Nix

**0**test sur la logique shell — sur 11 855 LOC de Nix, seuls treefmt et l'éval des hôtes sont vérifiés

Le critère qui trie

## Ce qui compte n'est pas le langage, c'est le coût de packaging

Zéro dépendance tierce sur 5 923 lignes, ce n'est pas un hasard : `pkgs.python3` + un fichier = packaging Nix à coût nul, et la stdlib couvre IMAP, SQLite, MIME et gzip. Toute alternative doit payer ce coût-là, et c'est le seul critère qui trie sérieusement les candidats. Rust le paie une fois, dans un crate, et l'amortit sur tout ce qui viendra ensuite. Go paierait le même prix avec une compilation nettement plus rapide, souvent d'un ordre de grandeur : il mérite l'expérience D1 autant que Deno (voir « Alternatives examinées »).

Second constat, moins visible : les **5 031 lignes de tests Python** couvrent le code le plus testé du repo, tandis que la logique qui notifie, sauvegarde et supervise — celle qui vit dans le shell — n'a **aucun test**. Déplacer du shell vers Rust ou Nushell, c'est autant le mettre sous test que changer de langage. C'est ce qui fait remonter N1 en tête du classement.

Vue d'ensemble

## Les treize actions

| ID | Action | Gain | Effort | Risque | Coût |
| --- | --- | --- | --- | --- | --- |
| P1 | `target/` ignoré par git *et* Syncthing | ●●● | ●○○ | ●○○ | 2 min |
| P2 | Toolchain Rust dans le devshell | ●●○ | ●○○ | ●○○ | 10 min |
| F1 | Crate `homelab-tools` in-repo, multi-call | ●●● | ●●○ | ●●○ | 1 soirée |
| F2 | `freeleech-farmer.py` → Rust | ●●○ | ●●○ | ●●○ | 1 soirée |
| N1 | `_ntfy.nix` → sous-commande `ntfy` | ●●● | ●●○ | ●●● | 1–2 soirées |
| S1 | Nushell en shell de *terminal* | ●●○ | ●○○ | ●○○ | 20 min |
| S2 | Intégrations nushell : eza off, `ls`/`grep` rendus à fish | ●●○ | ●○○ | ●●○ | 15 min |
| B1 | `musique-import.nix` : shell sorti des chaînes | ●●● | ●●● | ●●○ | 2–3 soirées |
| B2 | Pipelines `jq` → Nushell | ●●○ | ●●○ | ●●○ | 1 soirée |
| B3 | `mqtt-clients.nix` → Nushell | ●○○ | ●○○ | ●○○ | 1 h |
| D1 | Expérience Deno, en temps limité | ●○○ | ●●○ | ●●○ | ½ soirée |
| O1 | `orchestrator.py` → Deno, Go ou Rust | ●●● | ●●● | ●●● | 1 semaine+ |
| X1 | `gmail_cleanup.py` — à ne pas toucher | — | — | ●●● | — |

Légende : ●○○ faible · ●●○ moyen · ●●● élevé. Le risque de N1 et X1 est celui d'une perte silencieuse d'alertes ou de courrier, pas celui de l'exécution.

Détail · les vagues sont une vraie séquence, pas un classement

## Six vagues, dans l'ordre

VAGUE 0

### Prérequis — avant la première ligne de Rust

30 min

P1

gain ●●●

effort ●○○

risque ●○○

#### Ignorer `target/` dans `.gitignore` *et* `.stignore`

Aucun des deux fichiers ne l'ignore aujourd'hui, et le repo est répliqué entre le Mac et hyper par Syncthing. Le premier `cargo build` (ou même `rust-analyzer`) sur le Mac enverra plusieurs gigaoctets d'artefacts vers le serveur.

```
# .gitignore — le motif git `target/` matche à toute profondeur
target/
```

```
# .stignore — attention, la syntaxe Syncthing diffère de git :
# `target/` n'ignore que le CONTENU d'un dossier `target`, pas le dossier
# lui-même ; `target` (sans slash) l'ignore entièrement, à toute profondeur.
# `(?d)` l'autorise à être supprimé s'il bloque la suppression du parent.
(?d)target
```

**Pourquoi en premier :** c'est la seule action dont l'oubli coûte plus cher que son exécution.

P2

gain ●●○

effort ●○○

risque ●○○

#### Ajouter la toolchain Rust au devshell

`modules/flake/devshells.nix` ne porte aujourd'hui que `agenix-rekey` (`devshells.nix:13`). Sans `cargo`/`rustc`/`clippy` sous direnv, rien ne compile hors Nix.

```
packages = [
  config.agenix-rekey.package
  pkgs.cargo pkgs.rustc pkgs.clippy
  pkgs.rustfmt pkgs.rust-analyzer
];
```

**Trois dépendances à ne pas oublier :**

- **treefmt.** `modules/flake/formatters.nix` ne connaît que nixfmt, deadnix, statix et ruff : un `.rs` ne serait **jamais formaté** par `nix fmt`, que le hook jj pré-commit lance à chaque commit. Ajouter `programs.rustfmt.enable = true` (et garder ruff tant que `gmail_cleanup.py` est là).
- **Toolchain épinglée.** `pkgs.cargo`/`pkgs.rustc` suivent nixpkgs-unstable : une montée de rustc casse le build sans prévenir. `fenix` ou `rust-overlay` fixent la version (un input de plus, à assumer).
- **Le devshell est bash.** `nix develop` ne s'applique pas à Nushell : le PATH du devshell n'arrivera dans `nu` que par direnv + `programs.direnv.enableNushellIntegration`. Autrement dit, l'intégration direnv de S2 est un **prérequis de P2**, pas un bonus.

Côté éditeur, `rust_analyzer` est déjà activé dans nixvim (`lsp.nix:44`) et le serveur est embarqué par nixvim : ce qui manque, ce sont les outils de CLI, pas le LSP.

VAGUE 1

### Fondation — payer le coût de packaging une fois

2 soirées

F1

gain ●●●

effort ●●○

risque ●●○

#### Le crate `homelab-tools`, in-repo et multi-call

Un seul binaire, des sous-commandes, exposé exactement là où vivent déjà `gmail-cleanup` et `multi-agent-plan` : `perSystem.packages`, consommé via `inputs.self.packages.${system}`. C'est l'action structurante — tout le reste en dépend.

**Layout à fixer :** le crate vit dans son propre dossier (`modules/features/tools/homelab-tools/`, avec `Cargo.toml`, `Cargo.lock` **commité**, `src/` et le fichier module) pour que le `fileset` reste local et qu'aucun `.nix` étranger ne soit aspiré au passage.

```
# modules/features/tools/homelab-tools/homelab-tools.nix
perSystem =
  { pkgs, lib, self', ... }:
  {
    packages.homelab-tools = pkgs.rustPlatform.buildRustPackage {
      pname = "homelab-tools";
      version = "0.1.0";
      # Scope le src au seul crate : sinon toute modif d'un .nix
      # du repo change le hash et relance une compilation complète.
      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ];
      };
      cargoLock.lockFile = ./Cargo.lock;
    };

    # `nix flake check` ne construit que `checks`, jamais `packages` :
    # sans cette ligne, les `cargo test` (doCheck = true par défaut)
    # ne tourneraient qu'au déploiement. Corollaire : le check compile
    # le crate, donc le premier `nix flake check` prend quelques minutes.
    checks.homelab-tools = self'.packages.homelab-tools;
  };
```

**Bénéfices gratuits :** `cargoLock.lockFile` supprime le `vendorHash` à régénérer à la main (mais des dépendances git exigeraient des `outputHashes`), et `buildRustPackage` active `doCheck = true` — le `cargo test` fait partie de la construction. Piège à connaître : `nix flake check` ne construit **pas** les `packages`, seulement les `checks` ; sans l'alias ci-dessus, les tests ne partent qu'au `nh os switch`. Les tests Python, eux, ont besoin de leur `runCommand` dédié (`gmail-cleanup.nix:409`) parce qu'ils ne sont accrochés à aucune construction de paquet.

**Definition of done :** `nix flake check` vert, `checks.homelab-tools` construit, `homelab-tools --help` disponible sur hyper après déploiement.

**Le coût assumé :** pas de cache binaire. Le déploiement étant `ssh hyper 'nh os switch'`, la compilation se fait sur hyper, et `rustPlatform` recompile aussi les dépendances à chaque changement de source — une à trois minutes ajoutées au switch. Si ça gêne, `crane` (un input de plus) rend les recompilations incrémentales.

F2

gain ●●○

effort ●●○

risque ●●○

#### Porter `freeleech-farmer.py` — le galop d'essai

327 lignes, treize fonctions, aucun état persistant : HTTP vers Torznab, parsing XML, scoring de swarm, ajout qBittorrent. `urllib` + `xml.etree` deviennent `ureq` + `quick-xml` + `serde`, pour environ 250 lignes.

C'est le bon premier portage parce que le risque est borné par construction : unité `oneshot` déclenchée toutes les dix minutes, pire cas aucun torrent ajouté pendant un cycle. Et le rollback est d'une ligne — on remet le `writeShellApplication` qui appelle Python.

**Ce que ça valide :** le pattern `fileset`, le temps de compilation réel sur hyper, le confort `clap`, et la bascule `ExecStart`. Assez gros pour être représentatif, assez petit pour être jeté si le pattern déplaît.

**Definition of done :** deux cycles consécutifs sans écart d'ajouts ni de score de swarm face à la version Python, puis rollback testé (une ligne).

VAGUE 2

### Le vrai gain — mettre le notifieur sous test

1–2 soirées

N1

gain ●●●

effort ●●○

risque ●●●

#### `_ntfy.nix` → `homelab-tools ntfy`

Le meilleur ratio gain/effort du repo. 115 lignes de bash (dont ~85 utiles) qui portent une logique que personne ne devrait écrire en shell : retry avec backoff, spool disque, rename atomique `.part` → `.msg`, sanitisation d'en-têtes HTTP. Zéro test, alors que tout ce code existe à cause d'un incident documenté — le 28 septembre 2026, l'alerte `cf-ddns` perdue parce que `ntfy-sh` n'écoutait pas encore.

Et la surface de migration est petite : **5 modules consommateurs** — `notification.nix`, `smartd.nix`, `restore-drill/lib.nix`, `musique-import.nix`, `gmail-cleanup.nix` — pour **huit sites d'appel** (4 dans `musique-import.nix`, 1 dans chacun des quatre autres). Un binaire garde la même forme d'invocation, donc chaque site change d'une ligne.

```
# avant : source ${pushNtfy} puis une fonction shell
printf '%s' "$body" | push_ntfy backup-verify "Titre" "tags" 3

# après : plus de sourcing, plus de contrat « -e/-u/pipefail »
printf '%s' "$body" | homelab-tools ntfy \
  --topic backup-verify --title "Titre" --tags tags --priority 3
```

**Deux variables à ne pas perdre :** `notification.nix:274-275` exporte `NTFY_CLICK` (le lien Grafana des alertes de service) et `NTFY_ACTIONS` (les boutons) avant l'appel, et `_ntfy.nix:43-47` les lit dans l'environnement. Le CLI ci-dessus les oublie — il faut les exposer en `--click`/`--actions` ou continuer de lire l'environnement, sinon les alertes perdent silencieusement leur lien. Bonne nouvelle : ce sont exactement les noms d'environnement reconnus par le CLI `ntfy` officiel.

**Le contrat caché, c'est le drain.** `ntfy-spool-drain.service` (`notification.nix:315+`) rejoue les fichiers du spool — format `Topic:`, un header par ligne, ligne vide —, publie `ntfy_spool_pending`/`oldest_age`/`drain_timestamp` et une alerte feu au-delà de 15 minutes. Le portage doit garder le format **octet pour octet**, ou porter le drain aussi ; sinon trancher explicitement que le drain reste bash, mais alors N1 laisse derrière lui une partie de la logique. L'écriture doit rester possible pour un UID non-root (le drill postgres écrit dans le drop-box `1733`) et toujours retourner 0, spool raté compris.

**Ce que le shell perd en chemin :** le contrat « `push_ntfy` doit toujours retourner 0 », qui fuit aujourd'hui dans chaque appelant parce qu'un notifieur qui tue son appelant serait pire qu'un message en retard. En Rust, c'est un type de retour, et le comportement de spool devient testable unitairement.

**Les tests à écrire, précisément :** 4xx = échec (équivalent `curl -f`), sanitisation `\n`/`\r` des headers, rename atomique `.part` → `.msg`, spool illisible = perte bruyante, retour 0 systématique, somme des attentes ≈ 28 s < 90 s de `DefaultTimeoutStartSec`, UTF-8 (emoji, tirets longs) intact dans les headers, exécution sous un UID non-root.

**Comment dérisquer :** une régression ici est du type le plus coûteux — perte silencieuse d'alertes. Mieux qu'une semaine de double-run manuel : un check Nix qui lance l'ancien bash et le nouveau binaire contre un stub HTTP et compare headers et octets du spool. Le transport, lui, est trivial — ntfy local en HTTP clair, donc pas de TLS : `ureq` suffit, voire déléguer l'encodage à `ntfy publish` (`pkgs.ntfy-sh` est déjà dans la fermeture, et son CLI accepte `--click`/`--actions`).

VAGUE 3

### Nushell interactif — indépendant, et réversible

35 min

S1

gain ●●○

effort ●○○

risque ●○○

#### Nushell en shell de terminal, pas de login

Ta `flake.factory.user` pose `users.users.${username}.shell = pkgs.fish` pour m4 *et* hyper. Laisse-la : le déploiement passe par `ssh hyper 'nh os switch'`, et un shell de login cassé sur hyper coupe précisément le canal nécessaire pour réparer.

```
# alacritty.nix
terminal.shell = "${pkgs.nushell}/bin/nu";
# zellij.nix
default_shell = "nu";
```

**Pourquoi le coût est faible chez toi :** tu es déjà sur fish, donc la rupture POSIX est déjà payée et absorbée. Il ne reste à perdre que l'expansion d'historique (`!!`, `!$`) et les heredocs.

S2

gain ●●○

effort ●○○

risque ●●○

#### Rebrancher les intégrations, sans recopier les alias

Correction (vérifiée sur le rev home-manager réellement utilisé) : les cinq outils — fzf, starship, eza, yazi, direnv — ont bien une option `enableNushellIntegration`, et **toutes s'activent par défaut** dès que `programs.nushell.enable = true` : leur défaut suit `home.shell.enableNushellIntegration`, lui-même piloté par `home.shell.enableShellIntegration = true`. Rien à basculer ; le travail réel est ailleurs.

**eza est la première exception :** son intégration aliase `ls → eza`, or les builtins structurés valent mieux → `programs.eza.enableNushellIntegration = false`, et on recopie seulement `ll`/`la`/`lt` dans `programs.nushell.shellAliases`.

**`ls`/`grep` sont la seconde, et le vrai piège :** home-manager **pont** `home.shellAliases` vers nushell (`home-environment.nix` : `programs.nushell.shellAliases = cfg.shellAliases`), contrairement à ce qu'on croyait. Tant que `ls = "eza …"` et `grep = "rg"` vivent dans `home.shellAliases`, ils masquent les builtins de `nu` quoi qu'on fasse. Il faut les déplacer vers `programs.fish.shellAliases` : fish garde ses alias, `nu` retrouve ses builtins.

C'est un point de dépendance, pas du confort : `nix develop` tombe en bash ; l'intégration direnv nushell étant active par défaut, `cargo` (P2) apparaît dans `nu` sans ligne supplémentaire.

```
programs.nushell.shellAliases = {
  # ls et grep délibérément absents : les builtins structurés
  # de nushell valent mieux. `ls | where size > 100mb`
  ll = "eza -1 -l --icons=auto --group-directories-first";
  la = "eza -1 -l --icons=auto --group-directories-first -a";
  lt = "eza --tree --icons=auto --group-directories-first";
};
```

**À garder en tête :** cette vague est indépendante de l'usage de Nushell comme langage de script (vague 4). L'une n'impose pas l'autre, dans aucun ordre.

VAGUE 4

### Dette bash — à la carte, selon l'agacement du moment

3–4 soirées

B1

gain ●●●

effort ●●●

risque ●●○

#### Sortir le shell de `musique-import.nix` des chaînes Nix

960 lignes, **33 des 73 échappements `''${` du repo**, environ 7 invocations `jq`, du `curl`, **4 sites `push_ntfy`** (8 dans tout le repo). C'est le fichier qui concentre la douleur.

**Le piège d'objectif :** extraire vers de vrais fichiers `.sh` ne supprime pas le bash, ça le déplace — contraire à l'objectif « plus de bash ». La cible alignée est une réécriture **Nushell**, ou Rust pour les parties à état (marqueurs, découpage, décisions d'import). L'extraction `.sh` reste une étape 0 acceptable : elle élimine déjà les 33 échappements et rend shellcheck/LSP/coloration possibles, à condition de la porter ensuite.

Le packaging d'un script nu n'est pas `writeShellApplication` : nixpkgs fournit `writers.writeNu`/`writeNuBin`, qui lancent `nu --no-config-file` et n'ont **pas** de `runtimeInputs` — les dépendances passent par `makeWrapperArgs = [ "--prefix" "PATH" ":" "${lib.makeBinPath [ … ]}" ]`. À câbler une fois pour toutes en vague 4.

Aucun changement de comportement attendu dans la version extraite ; la version Nushell doit se valider sur les mêmes sorties, y compris les marqueurs de `/var/lib/musique/prepared`.

B2

gain ●●○

effort ●●○

risque ●●○

#### Les pipelines `jq` → Nushell

`lidarr-metadata.nix` en concentre sept, `_restic-metrics.nix` deux, `postgres-drill.nix` un. C'est le terrain où Nushell gagne le plus nettement : du JSON d'API transformé en métriques Prometheus, exactement son cas d'usage.

Nushell lit le JSON comme une table native — plus de `jq -r` suivi d'un `read` suivi d'un `IFS`, et surtout les erreurs de type apparaissent à l'exécution plutôt que de produire une chaîne vide silencieuse.

B3

gain ●○○

effort ●○○

risque ●○○

#### `mqtt-clients.nix` → Nushell

Le relevé `ss` puis `pid → /proc/<pid>/cgroup` devient une table qu'on filtre, au lieu d'un enchaînement de `grep` et de `cut`. Petit fichier, trois clients attendus, comportement bien compris.

**Gain faible assumé :** ce module marche et personne ne s'en plaint. Il est ici pour sa valeur d'apprentissage — c'est le plus petit script réel sur lequel juger Nushell comme langage, avant d'engager B2.

VAGUE 5

### Reporté, optionnel, et à ne pas faire

décider plus tard

D1

gain ●○○

effort ●●○

risque ●●○

#### Une expérience Deno, en temps limité

Deno est à TypeScript ce que `pkgs.python3` + un fichier est à Python : un binaire unique, TS exécuté sans build step, pas de `node_modules`. Le wiring Nix est identique à l'existant, et les permissions sont refusées par défaut — `--allow-net=hôte:port`, la même philosophie que tes `ProtectSystem = "strict"`, mais dans le process.

**La tension à nommer :** Rust in-repo plus Nushell couvre probablement déjà tout. Deno serait un troisième runtime pour un seul script. D'où le format : un outil jetable, une demi-soirée, pour décider sur pièce plutôt que sur principe.

**La limite à connaître :** un import `jsr:` ou `npm:` télécharge au runtime et casse la pureté du sandbox. Rester sur les built-ins — `fetch`, `Deno.Command`, `Deno.openKv` — préserve le coût zéro qui fait tout l'intérêt.

**Deuxième limite, décisive pour O1 :** Deno n'a pas de SQLite natif. `Deno.openKv` est un magasin clé-valeur, pas une base relationnelle, et `node:sqlite` est une couche de compatibilité Node encore jeune. Or `orchestrator.py` s'appuie sur `sqlite3` : soit un paquet npm (qui casse la pureté), soit une compatibilité à valider. À mettre dans la balance avant de trancher O1.

O1

gain ●●●

effort ●●●

risque ●●●

#### `orchestrator.py` — après D1, pas avant

1 768 lignes plus 2 000 de tests. De l'orchestration de sous-process concurrents avec `subprocess`, `threading` et `sqlite3`.

**Go est le candidat oublié pour ce cas précis.** `os/exec` + goroutines + `database/sql` (avec `modernc.org/sqlite`, pur Go) couvrent tout avec la stdlib, pour un coût de packaging équivalent (`buildGoModule` + `vendorHash` à regénérer) et une compilation nettement plus rapide que Rust, souvent d'un ordre de grandeur. Type system plus faible et binaire plus gros en échange — mais c'est le meilleur rapport simplicité/vitesse pour un orchestrateur de sous-process. À mettre dans D1, voire à lui substituer Deno.

Rust reste l'autre option : `tokio` + `JoinSet` + `rusqlite`, plus verbeux mais cohérent avec le crate. Deno est franchement plus simple à écrire (`Deno.Command`, `await Promise.all`), mais butte sur l'absence de SQLite natif (voir D1).

**Pourquoi attendre :** c'est de l'outillage de développement personnel, qui évolue encore. Le réécrire pendant qu'il bouge, c'est payer deux fois.

X1

risque ●●●

#### `gmail_cleanup.py` — ne pas toucher

3 828 lignes en production qui mettent en quarantaine et purgent une vraie boîte mail, avec re-vérification anti-TOCTOU, whitelist à quatre couches et classifieur Ollama à deux modèles. Les 3 031 lignes de tests sont un bon filet, et l'écosystème Rust existe — `async-imap`, `mail-parser`, `rusqlite`, `flate2`.

Mais le ratio est mauvais : plusieurs semaines de logique métier réécrites pour gagner un typage sur du code qui marche et qu'on ne modifie plus beaucoup. Le candidat suivant après F2, c'est N1 puis O1 — jamais celui-ci.

## Alternatives examinées

- **Go — le grand absent.** Même coût de packaging que Rust (`buildGoModule`, `vendorHash` à regénérer à chaque changement de dépendance), mais une compilation nettement plus rapide, souvent d'un ordre de grandeur — ce qui compte : sans cache binaire, chaque switch recompile le crate sur hyper. `os/exec`, `database/sql` (`modernc.org/sqlite`, pur Go), `net/http`, `encoding/xml` couvrent F2 et O1 sans dépendances tierces. Type system plus faible, binaire plus gros en échange. À évaluer sérieusement pour O1, et comme base possible du crate si la compilation devient pénible.
- **Deno.** Bon candidat pour un script jetable, avec deux réserves nommées : les imports `jsr:`/`npm:` cassent la pureté du sandbox, et l'absence de SQLite natif pèse sur O1. D1 reste une expérience bornée.
- **Écartés sans regret :** Nim, Zig, OCaml, Crystal — aucun ne change le rapport packaging/tests/expressivité par rapport à Rust, Go ou Nushell, et chacun serait un runtime de plus.

## Outillage à câbler

- `programs.rustfmt.enable = true` dans `formatters.nix` (P2) — sinon `nix fmt` et le hook jj ignorent les `.rs`.
- Formateur Nushell (vague 4) : `nufmt` a été **retiré de treefmt-nix en amont**, donc câblé à la main via `settings.formatter.nufmt` (`pkgs.nufmt`) — attention, il n'atteint son point fixe qu'à la deuxième passe (cf. journal, session 5), et le cache de treefmt peut masquer cette passe (0 fichier changé alors que le check échoue) : `nix fmt -- --no-cache` fait autorité (session 7).
- `shellcheck`/`shfmt` si l'extraction `.sh` de B1 est faite : c'est ce qui justifie l'étape intermédiaire.
- `fenix` ou `rust-overlay` pour épingler la toolchain (P2) ; `writers.writeNu` pour packager les scripts nu (B1).
- Optionnel, seulement si le besoin se prouve : `cargo-nextest`, `cargo-deny`, `cargo-machete`, `sccache`. Pas de chaîne d'outils Rust complète pour cinq scripts.

## Après le plan

- **Python :** `gmail_cleanup.py` (3 828 lignes) reste, par choix assumé (X1). C'est le seul Python de production restant.
- **Bash :** `musique-import.nix`, `_ntfy.nix` et `mqtt-clients.nix` traités, il reste ~30 lignes d'échappements `''${` dans `notification.nix` (dont le drain du spool, si N1 ne le porte pas), `qbittorrent.nix`, `cgroup-pressure.nix`, `gmail-cleanup.nix`, `restore-drill/lib.nix` et `vpn.nix`. Les 73 occurrences ne tomberont pas à zéro : juger le plan sur la disparition de la logique critique, pas sur un compteur.
- **Runtimes :** bash + python aujourd'hui ; rust + nu après ; Deno (ou Go) seulement si D1 le justifie. Fish reste le shell de login (choix de S1).

Ordre recommandé

**P1***→***P2***→***F1***→***F2***→***N1***, avec***S1***+***S2***en parallèle quand l'envie prend ·***B3***pour juger Nushell, puis***B2***et***B1***·***D1***(Deno et Go) avant de trancher***O1***

Les vagues 0 à 2 sont une chaîne : chaque action dépend de la précédente, et N1 est le point où l'investissement commence à rapporter — une logique critique sans test aujourd'hui, sous test demain. La vague 3 est détachable et se décide en vingt minutes. La vague 4 est un stock de dette à entamer quand `musique-import.nix` aura agacé une fois de trop. La vague 5 attend D1 pour trancher O1.

**Si l'objectif premier est de ne plus écrire de bash** (et pas seulement de sortir du Nix), inverser l'ambition de B1 — réécriture Nushell plutôt qu'extraction `.sh` — et remonter la vague 4 après N1 : dans ce cas, un formateur nu et `writers.writeNu` deviennent des prérequis, pas des détails.

## Journal

### 2026-10-03 — Session 1 : vagues 0 et 3

- **P1 fait** — `target/` dans `.gitignore`, `(?d)target` dans `.stignore`.
- **P2 fait** — `cargo`/`rustc`/`clippy`/`rustfmt`/`rust-analyzer` dans le devshell (`modules/flake/devshells.nix`), `programs.rustfmt.enable` dans `formatters.nix`. Toolchain nixpkgs, pin reporté. Vérifié : cargo 1.97.0 / rustc 1.97.1 dans `nix develop`.
- **S1 fait** — alacritty (`terminal.shell`) et zellij (`default_shell`) passent à `nu` ; fish reste le shell de login.
- **S2 fait** — `modules/features/shell/nushell.nix` : `programs.nushell.enable` + `ll`/`la`/`lt`. Les intégrations nushell (fzf, starship, yazi, direnv) s'activent **par défaut** via `home.shell.enableShellIntegration` — rien à basculer. `programs.eza.enableNushellIntegration = false` pour garder le builtin `ls`.
- **Correction du plan** — le rev home-manager réellement utilisé (`home-manager_2`, pas le transitif d'agenix) a bien `enableNushellIntegration` sur les cinq outils, fzf compris, et **ponte `home.shellAliases` vers nushell**. D'où deux déplacements vers `programs.fish.shellAliases` : `ls`/`lsa`/`grep` et `nrs` (`$FLAKE`, invalide en nu). Le § S2 a été réécrit ; pas d'autoload fzf manuel.
- **Piège consigné dans AGENTS.md** — nix-direnv ne surveille que `flake.nix`/`flake.lock`/`devshell.toml` : après une édition de `devshells.nix`, le cache `.direnv/flake-profile-*` reste périmé sans message (`cargo` absent de `nu`). Forcer avec `.direnv/bin/nix-direnv-reload`.
- **Reste** — F1 (crate `homelab-tools` + alias `checks`), puis F2 et N1.

### 2026-10-03 — Session 2 : F1

- **F1 fait** — crate `modules/features/tools/homelab-tools/` : `Cargo.toml` (edition 2024, clap 4 derive), `Cargo.lock` commité, `src/main.rs` multi-call (`arg_required_else_help`), `tests/cli.rs` (zéro dev-dépendance : `CARGO_BIN_EXE_*` + `std::process::Command`). `homelab-tools.nix` : `fileset` sur `[ Cargo.toml Cargo.lock src tests ]` (les tests sont dans le fileset, sinon `cargo test` lancé par le build en verrait zéro en silence), `cargoLock.lockFile`, alias `checks.homelab-tools = self'.packages.homelab-tools`, et `flake.modules.nixos.homelab-tools` → `environment.systemPackages` (importé par hyper).
- **TDD adopté pour la suite** — `tests/cli.rs` écrit avant l'implémentation : 3 tests rouges (`--help`, `--version`, sans arguments), passés au vert avec clap. Convention F2/N1 : tests d'abord, y compris stub HTTP via `std::net::TcpListener` (zéro dépendance).
- **Vérifié** — `nix flake check` vert (le check compile le crate et exécute `cargo test`), `nix flake check --all-systems --no-build` vert, déploiement hyper OK, `homelab-tools --version` → `0.1.0` et `--help` disponibles sur hyper.
- **Reste** — F2 (`freeleech-farmer.py` → sous-commande Rust, en TDD), puis N1.

### 2026-10-04 — Session 3 : F2

- **F2 fait** — `freeleech-farmer.py` (327 lignes) porté dans le crate : `src/freeleech/{parse,score,candidates,config,qbt}.rs` + orchestration `run()`/`run_from_env()` derrière `homelab-tools freeleech-farmer [--dry-run]`. Dépendances : `ureq` (rustls/ring + gzip), `quick-xml`, `serde_json`, `libc` ; le RFC 2822 de `pubDate` est parsé maison (GMT/±HHMM/`UT`, zones US) pour rester testable sans crate de dates. Comportement identique : scoring rareté+fraîcheur, filtres catégorie/seeders/leechers/taille, dédup cross-feed, cleanup ratio/âge, multipart qBittorrent avec `.part` → rename, `sleep 1 s` entre ajouts, mêmes lignes de log préfixées `[freeleech-farmer]`.
- **Tests d'abord** — 28 tests unitaires (parsing torznab, `size`/`peers`, dates, score, filtres/cleanup/rank, config+env, multipart octet pour octet, JSON qbt) + 4 tests d'intégration (`tests/freeleech_run.rs`) contre un stub HTTP maison (`tests/common/mod.rs`, `std::net::TcpListener`, zéro dépendance de test) : A/B ajoutés, `KEEP` dédupliqué, `OLDCLEAN` supprimé, 409 toléré, `--dry-run` ne mute rien, disque plein coupe avant tout fetch. `nix flake check` compile **et** exécute tout via `checks.homelab-tools`.
- **Parité mesurée sur hyper** — deux dry-runs back-to-back dans le netns VPN, binaire Rust vs Python monkeypatché (delete/add neutralisés) : sorties identiques (mêmes `cleanup:`/`added:`/`done:`), seules les formulations d'erreur HTTP 429 diffèrent. Cycle réel `systemctl start freeleech-farmer` : succès (96 torrents, 303,3 GiB ; 0 ajout car `MAX_TOTAL_GB=300` atteint).
- **Rollback testé** — `ExecStart` remis sur le wrapper Python (`writeShellApplication`), déploiement + run réels OK, puis re-bascule Rust. Le `.py` reste dans le repo comme chemin de secours, à supprimer après quelques cycles confirmés.
- **Reste** — N1 (`_ntfy.nix` → `homelab-tools ntfy`), puis vagues 4 et 5.
- **Pour reprendre** — N1 en premier : sous-commande `ntfy` en TDD (tests listés au § N1), trancher le sort du drain (`ntfy-spool-drain.service`) et garder `NTFY_CLICK`/`NTFY_ACTIONS` ; la parité bash↔Rust contre stub HTTP se câble comme pour F2. Le `.py` du farmer se supprime après quelques cycles confirmés.

### 2026-10-04 — Session 4 : N1

- **N1 fait** — `_ntfy.nix` (115 lignes de bash) porté dans le crate : `src/ntfy/{config,spool,publish,drain}.rs` + `homelab-tools ntfy publish|drain`. Le **drain est porté aussi** (rejeu, `.bad`, purge des `.part` > 1 h, métriques textfile) : décision prise avec le § N1 plutôt que de laisser la moitié critique en bash. Contrats conservés : spool octet pour octet (`Topic:` + un header par ligne + ligne vide + corps), retries `0 1 2 5` (≈ 28 s < 90 s), 4xx/5xx = échec (équivalent `curl -f`), `publish` sort **toujours 0** ; `drain` ne sort ≠ 0 que si le textfile ne peut pas être écrit (l'échec de rejeu reste couvert par `NtfySpoolStuck`). `NTFY_CLICK`/`NTFY_ACTIONS` restent lus dans l'environnement, avec `--click`/`--actions` en priorité ; seul `NTFY_ATTEMPT_DELAYS` est un seam de test (défaut inchangé). Sanitisation `\n`/`\r` étendue à tous les en-têtes (durcissement assumé vs bash). `read_body` reproduit `$(cat)` (suppression des newlines finales) pour la compatibilité du spool. Zéro nouvelle dépendance (`ureq::http::HeaderValue::from_bytes` pour l'UTF-8 brut).
- **Tests d'abord** — 75 tests au total : 54 unitaires (format/parse `.msg` sur fixtures bash, sanitisation, budget des retries, write atomique, metrics au byte près) + 6 `ntfy_publish` + 5 `ntfy_drain` (stub `tests/common/mod.rs`) + 6 CLI + 4 freeleech. Piège corrigé au passage : sur Darwin un socket accepté **hérite `O_NONBLOCK`** du listener (contrairement à Linux), d'où des `WouldBlock` aléatoires sous tests parallèles — `set_nonblocking(false)` dans les deux stubs.
- **Parité automatisée** — `checks.ntfy-parity` (dans `homelab-tools.nix`) : stub HTTP python3, ancien bash vs binaire sur le même message (titre emoji/tiret long, clic, actions), compare le chemin + les valeurs d'en-têtes (hex latin-1) + le corps pour un 200, et les octets du `.msg` pour un 503. Tourne dans `nix flake check`. Piège : un stub lancé en arrière-plan retient le tube de `$( )` et bloque le build — stdout redirigé.
- **Migration des consommateurs** — 8 sites / 5 modules basculés sur le chemin store absolu du binaire : `notification.nix` (notify-failure@ + drain remplacé par `ExecStart = "… ntfy drain"`, suppression du `script`/`path`), `smartd.nix`, `restore-drill/lib.nix`, `musique-import.nix` (4 sites), `gmail-cleanup.nix` (1 site). Bonus : `musique-prepare` et `classique-reaper` n'avaient **pas** `/var/lib/ntfy-spool` dans leurs `ReadWritePaths` — sous `ProtectSystem=strict` le spool y était structurellement impossible (l'alerte devenait un `MESSAGE PERDU`) ; ajouté, même idiome que gmail-cleanup.
- **Validé sur hyper** — deploy `nh os switch` (le closure perd `push-ntfy.sh` et `unit-script-ntfy-spool-drain-start`) ; `ntfy-spool-drain` → `.prom` frais (`pending 0`) ; `notify-failure@test-n1` sort OK sans spooler (donc POST accepté, `NTFY_CLICK`/`ACTIONS` compris) ; scénario arrêt de `ntfy-sh` → fichier spoolé → redémarrage → drain → `ntfy-spool: rejoué sur service-failure — Test N1 spool` puis spool vide ; écriture **non-root** depuis le compte `postgres` dans le drop-box 1733 confirmée (fichier spoolé, rejoué par le timer suivant).
- **Connu, pré-existant** — `nix flake check --all-systems --no-build` échoue au HEAD propre sur m4 (`path '…-hyper' is not valid`, via agenix-rekey dans l'activation de hyper) ; indépendant de N1, `nix eval .#nixosConfigurations.hyper…drvPath` et le deploy passent. `nix flake check` (système courant) est vert.
- **Reste** — après quelques cycles propres : supprimer `_ntfy.nix` + `checks.ntfy-parity` (le bash est l'oracle du check, les deux partent ensemble), puis `freeleech-farmer.py`. Ensuite vagues 4 (B3 → B2 → B1) et 5.

### 2026-10-04 — Session 5 : B3 + suppression du farmer Python

- **Nettoyage fait** — `freeleech-farmer.py` (327 lignes) supprimé, avec le `__pycache__` local : plus aucune référence hors docs, le rollback passe désormais par l'historique jj. `AGENTS.md` mis à jour.
- **B3 fait** — le script bash inline de `mqtt-clients.nix` devient `modules/features/monitoring/lib/mqtt-clients.nu` (fichier réel, formaté, testable), packagé par `pkgs.writers.writeNuBin` + `makeWrapperArgs --prefix PATH` (coreutils, iproute2) et lancé par `ExecStart` sur le chemin store ; la liste des clients attendus est injectée par `environment.MQTT_EXPECTED_UNITS` (le script reste statique). Sandbox, timer et `notify.services` inchangés. Comportement conservé : `ss`/`open /proc` tolérants (`complete`/`try`), échec de l'unité **uniquement** si l'écriture du `.prom` échoue (`exit` sur le code de `mv`), équivalent du `set +e` dont la dernière commande portait le code.
- **Testé avant deploy** (nu 0.115.1, fixtures locales) : happy path (3×`1`, total 3), `ss` en échec (zéros, exit 0), `MQTT_EXPECTED_UNITS` absente (pas de lignes clients, exit 0), répertoire non inscriptible (exit 1). Sur hyper : `Result=success`, `ExecMainStatus=0`, `.prom` **identique octet pour octet hors timestamp**. Le closure gagne `mqtt-clients` (paquet writeNuBin) et perd `unit-script-mqtt-monitor-start`.
- **Formateur nu** — `programs.nufmt` a été **retiré de treefmt-nix en amont** (absent du rev épinglé `27b3b12a`, la suggestion de l'erreur ne liste que dfmt/efmt/fnlfmt) : câblé à la main via `settings.formatter.nufmt` + `pkgs.nufmt` (0-unstable-2026-08-12). Il formate en place, mais n'atteint son point fixe qu'à la **deuxième passe** — le premier `nix fmt` d'un nouveau `.nu` ne suffit pas, relancer une fois. Le piège est aussi consigné dans `AGENTS.md`.
- **Reste** — B2 (jq → nu : `lidarr-metadata.nix` 7×, `_restic-metrics.nix` 2×, `postgres-drill.nix` 1×), puis B1 (`musique-import.nix`, pattern writeNuBin désormais rodé). `_ntfy.nix` + `checks.ntfy-parity` toujours en place, en attente d'une vraie alerte spoolée→drainée.

### 2026-10-04 — Session 6 : ménage N1

- **Oracle retiré** — `_ntfy.nix` (115 lignes de bash) et `checks.ntfy-parity` supprimés. Condition remplie : deux replays spool→drain réels observés sur hyper (`ntfy-spool: rejoué sur service-failure — Test N1 spool` et `… sur musique — Test non-root`), drain vert toutes les 2 min depuis, spool vide. `homelab-tools.nix` perd tout son `let` (stub python, script de parité) ; `notification.nix` et `docs/monitoring.md` ne citent plus l'ancien bash ; AGENTS.md idem. Le binaire reste couvert par `checks.homelab-tools` (compilation + `cargo test`).
- **Sans effet runtime** — tout était build-time : aucun closure d'hôte ne change, pas de déploiement nécessaire.
- **Reste** — B2 (jq → nu : `lidarr-metadata.nix` 7×, `_restic-metrics.nix` 2×, `postgres-drill.nix` 1×, plus `pgbackrest/metrics.nix` 1× repéré hors plan), puis B1 (`musique-import.nix`).

### 2026-10-04 — Session 7 : B2, les 4 sites (jq → Nushell)

- **Reprise après plantage** — la session interrompue laissait `lidarr-metadata` et `_restic-metrics` portés mais **non déployés** ; la reprise a fini `postgres-drill` et `pgbackrest/metrics`, puis validé l'ensemble.
- **Les 4 sites portés** (11 invocations jq évaporées) :
  - `lidarr-metadata.nix` → `medias/lib/lidarr-metadata-switch.nu` (`writeNuBin` ; plus de `path` curl/jq/sed, HTTP et JSON natifs — 7 jq).
  - `_restic-metrics.nix` supprimé → `monitoring/lib/restic-metrics.nu` : appelé avec les mêmes arguments depuis `restic.nix`, seam `RESTIC_METRICS_DIR`, `pkgs.jq` retiré du `path` des unités de backup (2 jq).
  - `postgres-drill.nix` → `restore-drill/pgbackrest-last-full.nu` : le seul jq (max `timestamp.stop` des fulls réussis, `null` si aucun) devient un binaire qui lit le JSON sur stdin ; `path` revient à `commonPath` (1 jq).
  - `pgbackrest/metrics.nix` → `storage/pgbackrest/metrics.nu` : group-by par dépôt, taille du spool via `du`, écriture atomique du `.prom` ; seam `PGBACKREST_METRICS_DIR` ; toute erreur laisse le `.prom` précédent en place (1 jq).
- **Vérifié avant deploy** — parité jq `diff`-identique sur fixtures pour les deux métriques (HELP/TYPE/lignes/largeur) ; `null`/max identiques pour le helper ; échec `restic` → compteurs à 0 ; 6 chemins du switch Lidarr contre un stub HTTP Python (déjà conforme, healthz KO, PUT refusé, PUT sans effet, cfg absente, clé absente, API down).
- **Piège outillage** — le cache de treefmt **court-circuite la 2e passe de nufmt** (0 fichier changé alors que le check échoue sur `treefmt-check`) : `nix fmt -- --no-cache` fait autorité. Consigné dans AGENTS.md avec deux idiomes nu 0.115 : `(rc=($x))` parse `rc=` comme une commande (interpolation = pipeline), et un script lancé par son chemin ne reçoit pas stdin (`open --raw /dev/stdin`).
- **Validé sur hyper** — deploy : les 4 binaires nu entrent au closure (`lidarr-metadata-switch`, `pgbackrest-metrics`, `pgbackrest-last-full`, `restic-metrics`), `restic-metrics.sh` et deux `unit-script-*-start` en sortent. `pgbackrest-metrics` relancé → `.prom` **identique octet pour octet** ; `restic-metrics` exécuté sur les deux dépôts zigbee (usb + hetzner) → exit 0, compteurs et tailles inchangés, timestamps seuls à bouger ; `lidarr-metadata-switch` restart → « déjà conforme » ; helper vs jq en live sur `pgbackrest info` → même max ; `systemctl --failed` vide.
- **Reste** — B1 (`musique-import.nix` : 33 `''${`, 7 sites jq, 4 `push_ntfy`) : le pattern `writeNuBin` + `open --raw /dev/stdin` est désormais rodé, et les seams d'env (`RESTIC_*`, `PGBACKREST_METRICS_DIR`) donnent le modèle pour tester sans muter.

### 2026-10-04 — Session 8 : B1, tranche 1/3 — le reaper en Rust

- **`classique-reaper` porté** — la décision de purge (le seul code du fichier qui efface des données) quitte le bash pour le crate : `src/classique/{config,cross_seed,reaper}.rs` derrière `homelab-tools classique-reaper`. Le script de 148 lignes est supprimé de `musique-import.nix`, l'unité passe au binaire (`script = "${homelabTools}/bin/homelab-tools classique-reaper"`), `path = [ curl jq coreutils ]` disparaît, `CLASSIQUE_QBT_BASE=${qbtBase}` entre dans `Environment`, `LoadCredential` inchangé. Bonus : l'ancien `find -type l -exec readlink -f` avec `findutils` en chemin store devient un walk natif, liens morts ignorés.
- **Comportement identique, par construction** — mêmes gardes dans l'ordre (dossier, préfixe `content_path`, marqueur, cross-seed mergerfs `/mnt/mediasN/medias`), même seuil `completion_on > 0` + ratio OU âge, mêmes messages (ratio floor 2 décimales comme jq, âge en jours), plafond qui compte les dry-runs, `blocked` agrégés en une notif `warning`, titre/tags/priorité/click identiques, message ntfy spoolé si injoignable (appel in-process à `ntfy::publish::run`, mêmes retries). `num()` conservé : jours/plafond non numériques → 30/5 ; ratio invalide → erreur nommée (le bash mourait dans jq). Seams d'env pour les tests, valeurs de production par défaut : `CLASSIQUE_TORRENT_DIR`/`MARKER_DIR`/`STORAGE_ROOT`/`CROSS_LINKS`/`CLICK`.
- **TDD d'abord** — 31 tests propres au reaper : 18 unitaires (parsing JSON, candidats/bornes, display_ratio, gardes dans l'ordre, `num()`, préfixes/canonicalisation/cibles), 12 d'intégration contre le stub qBittorrent+ntfy d'`tests/common` (delete exact `hashes=…`+`deleteFiles=true`, note « Seed purgé » avec Click, agrégat des refus, single-file silencieux, cross-seed par symlink réel, dry-run, plafond, HTTP 500 → exit ≠ 0, seuils bas ignorés, login 401, JSON illisible), 1 CLI. `cargo clippy --all-targets` silencieux. **106 tests au total** dans le crate.
- **Client qBittorrent partagé** — `agent()`/`login()` extraits dans `src/qbt.rs` ; `freeleech::qbt` les ré-exporte (aucun changement pour F2), le reaper les consomme. `torrents/delete` et `torrents/info` restent locaux car le reaper garde le code HTTP pour le journal (`curl -w '%{http_code}'`).
- **Validé sur hyper** — deploy, `systemctl --failed` vide ; run réel du timer → `status=0/SUCCESS`, `reaper : 0 purgé(s), 0 conservé(s), 0 échec(s)` ; dry-run élargi (ratio 0.1, plafond 3) → 1 candidat, spool ntfy vide (POST accepté). **Parité A/B sur données réelles** : reaper bash extrait du commit parent (`git worktree` + `nix eval` du script de l'ancienne unité) exécuté contre le même qBittorrent → sorties identiques à l'octet près (même candidat, même ligne `dry-run`, même résumé). Le drop-in systemd est impossible sur hyper (`/etc` en lecture seule, NixOS) : validation par exécution manuelle avec `CREDENTIALS_DIRECTORY=/run/agenix`.
- **Reste** — B1 tranches 2/3 et 3/3 : `musique-prepare` (slskdPass + torrentsPass + autoImport → `.nu`, 24 `''${` et 3 vrais jq restants, dont `torrentsPass`) puis le CLI `musique-import` (`liste`/`add`/`brut`/`corriger` + `imp`) et le wrapper `musique` de m4.

### 2026-10-04 — Session 9 : B1, tranche 2/3 — `musique-prepare` en Nushell

- **`musique-prepare` porté** — les trois passes (slskd, torrents, auto-import) et la notification de transition quittent les chaînes Nix pour `modules/features/medias/lib/musique-prepare.nu` (455 lignes), packagé par `writeNuBin` + `makeWrapperArgs --prefix PATH` (coreutils, findutils, unflac, util-linux). L'unité passe au binaire (`script = "${musiquePrepare}/bin/musique-prepare"`), `path = [ bash curl findutils gnugrep jq unflac … ]` disparaît, les chemins et le gating arrivent par `environment` (`MUSIQUE_QUEUE`/`SOURCES`/`TORRENT_DIR`/`STATE`/`BEET`/`BEET_LOCK`/`BEET_DIR`/`SETTLE_MINUTES`/`NTFY`/`CLICK`, plus `MUSIQUE_SLSKD=1`, `MUSIQUE_AUTO_IMPORT=1`, `MUSIQUE_QBT_BASE` selon les prérequis déployés) ; `LoadCredential` et `ReadWritePaths` inchangés. `musique-import.nix` : 806 → 625 lignes, 24 → 22 `''${`, 3 → 2 jq (le reste est la tranche 3).
- **Comportement identique** — mêmes compteurs (`prepared`/`failed`/`autoTried`/`skipped`/`importFailed`), mêmes messages, mêmes fichiers d'état (`pending`, `import-failed`, format `printf '%s\n'` conservé pour ne pas casser la transition au premier run), même corps ntfy et même priorité (high si échec), `exit 0` systématique. Le client qBittorrent passe en HTTP/JSON natif (`http post`/`http get`, plus de curl/jq) ; `find` est conservé pour la sémantique exacte (`-iname`, `-ipath`, `-newermt`) ; `unflac`/`flock`/beets restent des appels externes (beets par `MUSIQUE_BEET`). Durcissement assumé : champs JSON `null` ou absents traités par `?` + `default` (le bash laissait jq produire des vides).
- **Tests avant deploy** — harnais local non commité (fixtures + stub qBittorrent Python + faux `unflac`/`flock`/beet/ntfy, shims `mv -t/-T` et `rmdir` pour macOS) : **42 checks** sur 13 scénarios — slskd plat/niché/image+cue/en cours, torrents copie+marqueur/hors dir/single-file/déjà marqué/incomplet/champs null, autoImport ok/skip/beets mort/verrou 42, transitions `pending` et `import-failed`. Pièges nu 0.115 consignés : `(sklsd+torrents)` dans une chaîne est un pipeline (échappement `\(…\)`), `and` ne peut pas ouvrir une ligne dans une closure `where`, un accès cellule manquant exige `$t.champ?` avant `default`, et `default -1` est lu comme un flag → `default (-1)`.
- **Validé sur hyper** — deploy : `unit-script-musique-prepare-start` **−9,86 KiB**, paquet `musique-prepare` **+34,4 KiB** ; run réel du timer → `Result=success`, état de prod intact (`pending` vide, `import-failed` 0), timer stable. Validation hermétique du binaire déployé avec les **vrais** outils GNU + unflac + ffmpeg (fixtures sous `/tmp`, auto-import off, faux ntfy) : **10/10** — plat déplacé, niché descendu, `image+.cue` réellement découpé par unflac (`01 - Un.flac`), original évincé vers sources, vrais torrents classique scannés et refusés « hors dir » sans mutation, notif `3 préparé(s)`.
- **Reste** — B1 tranche 3/3 : CLI `musique-import` (`liste`/`add`/`brut`/`corriger` + `imp`, 2 jq et les 22 `''${`) puis wrapper `musique` de m4.

### 2026-10-04 — Session 10 : B1, tranche 3/3 — CLI `musique-import` et wrapper `musique`

- **CLI porté** — `modules/features/medias/lib/musique-import.nu` (B1 tranche 3/3) remplace le `writeShellApplication` : `liste` (pistes/tailles, torrents avec marques ↑↓‖!… et ratio floor 2 décimales, queue du log beets), `prepare`/`journal` (`systemctl`/`journalctl`), `brut` (sélection fzf → `import --noautotag` → `edit`), `add` (magnet et `.torrent` par stdin), `corriger` (flux M16 complet) et l'import interactif par défaut. Wrapper m4 `lib/musique.nu` (writeNuBin) : `add` transfère stdin en binaire via `complete` (pas de `-t`), `corriger` normalise l'URL MusicBrainz, le reste `exec ssh -t`. `musique-import.nix` : 625 → 324 lignes, **0 `''${` et 0 jq** (les 5 bindings `qbtMark`/`qbtHelpers`/`listeTorrents`/`addCommand`/`corrigerCommand` supprimés), chemins/outillage fixés par `--set MUSIQUE_*` sur le paquet.
- **Comportement conservé** — mêmes messages et codes de sortie, même flux `corriger` (sélection → confirmation → verrou → copie `--no-preserve=ownership` → `remove -d` → import `-S` → sauvetage de la copie vers `musique-sources` si l'album a quitté la bibliothèque → résidus de l'ancien emplacement → scan Navidrome complet → trace M4). Différence assumée : le verrou beets est pris **par appel** (`flock -n -E 42`, le code 42 distingue « occupé ») au lieu d'être tenu sur toute la commande — l'auto-import ne touche pas `.tmp-*`, la sûreté DB est identique. Seams de test : `MUSIQUE_CONFIRM` (remplace `input`) et `MUSIQUE_PID` (dossier `.tmp-corriger` pré-créé). L'`add` vérifie désormais le statut HTTP (un 403/415 sort en erreur au lieu du repli « pas encore visible »).
- **Deux découvertes qBittorrent/nu, testées sur le vrai serveur** — (1) un part multipart `torrents` **sans `filename`** est refusé **409** par qBittorrent, et le sérialiseur de nu 0.115 n'émet pas de filename : le corps multipart est construit à la main (champs + fichier binaire, `bytes add --end`) et posté via `--headers` (nu refuse un corps binaire dès que `--content-type` vaut multipart). (2) sans cookie de session, `torrents/add` répond **403** — les trois POST du CLI portent `Cookie` et le stub du harnais valide désormais cookies et identifiants (un add rejeté n'est plus journalisé).
- **Pièges nu consignés** — une variable ne peut pas contenir `-` (`$now-seconds`), une affectation s'écrit `$corrected = …`, `describe` d'une liste de records dit `table` (d'où le test `list`/`table` de `qbt-get`), `and` ne peut pas ouvrir une ligne dans une `where`, les parenthèses littérales d'un `$"…"` s'échappent (`\(actuel : …\)`), nufmt casse `((a) - (b))` (passer par deux `let`), `open --raw /dev/stdin` pour l'entrée binaire, `exec` pour le TTY, et nu propage le code du dernier externe (d'où les `exit 0` explicites).
- **Tests** — harnais local non commité : **49 checks** sur 16 scénarios (liste, add magnet/.torrent/vide/viewtopic/identifiants refusés, corriger nominal + déjà appliqué + release-group + uuid invalide + espace insuffisant + travail interrompu + hors bibliothèque + annulation + verrou occupé, brut, import). Sur hyper avec le binaire déployé : `liste`, les quatre refus, **add `.torrent` et add magnet réels** contre qBittorrent (catégorie `classique`, `save_path` et `tags` vérifiés par hash, torrent de test supprimé ensuite). Sur m4 : `musique liste` via SSH, refus `add`/`corriger` (piège : le `ssh` Nix ignore `UseKeychain` du `~/.ssh/config` Apple → pas d'openssh dans le PATH du wrapper).
- **Reste** — B1 terminé. Le plan n'a plus que la vague 5 (D1 puis O1) et X1 (`gmail_cleanup.py`, à ne pas toucher) ; `musique-import.nix` ne porte plus aucun échappement shell ni jq.
