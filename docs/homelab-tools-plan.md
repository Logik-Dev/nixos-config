Homelab NixOS · état des lieux mesuré le 3 octobre 2026

# Chantier homelab-tools

Treize actions pour sortir les 5 923 lignes de Python et le shell enfoui dans les chaînes Nix, vers un crate Rust in-repo, Nushell pour le glue, et Deno là où il se justifie. Classées par gain estimé et facilité d'implémentation.

**5 923**LOC Python en production, réparties sur 3 programmes

**0**dépendance tierce — tout en stdlib, par contrainte de packaging

**73**échappements `''${` de shell dans des chaînes Nix

**0**test sur les 11 805 LOC de Nix et de shell

Le critère qui trie

## Ce qui compte n'est pas le langage, c'est le coût de packaging

Zéro dépendance tierce sur 5 923 lignes, ce n'est pas un hasard : `pkgs.python3` + un fichier = packaging Nix à coût nul, et la stdlib couvre IMAP, SQLite, MIME et gzip. Toute alternative doit payer ce coût-là, et c'est le seul critère qui trie sérieusement les candidats. Rust le paie une fois, dans un crate, et l'amortit sur tout ce qui viendra ensuite.

Second constat, moins visible : les **5 031 lignes de tests Python** couvrent le code le moins risqué du repo, tandis que la logique qui notifie, sauvegarde et supervise — celle qui vit dans le shell — n'a **aucun test**. Déplacer du shell vers Rust ou Nushell, c'est autant le mettre sous test que changer de langage. C'est ce qui fait remonter N1 en tête du classement.

Vue d'ensemble

## Les treize actions

| ID | Action | Gain | Effort | Risque | Coût |
| --- | --- | --- | --- | --- | --- |
| P1 | `target/` ignoré par git *et* Syncthing |  |  |  | 2 min |
| P2 | Toolchain Rust dans le devshell |  |  |  | 10 min |
| F1 | Crate `homelab-tools` in-repo, multi-call |  |  |  | 1 soirée |
| F2 | `freeleech-farmer.py` → Rust |  |  |  | 1 soirée |
| N1 | `_ntfy.nix` → sous-commande `ntfy` |  |  |  | 1–2 soirées |
| S1 | Nushell en shell de *terminal* |  |  |  | 20 min |
| S2 | Intégrations fzf / starship / yazi / direnv |  |  |  | 15 min |
| B1 | `musique-import.nix` : shell sorti des chaînes |  |  |  | 2–3 soirées |
| B2 | Pipelines `jq` → Nushell |  |  |  | 1 soirée |
| B3 | `mqtt-clients.nix` → Nushell |  |  |  | 1 h |
| D1 | Expérience Deno, en temps limité |  |  |  | ½ soirée |
| O1 | `orchestrator.py` → Deno ou Rust |  |  |  | 1 semaine+ |
| X1 | `gmail_cleanup.py` — à ne pas toucher | — | — |  | — |

gain

effort

risque

· trois segments = élevé

Détail · les vagues sont une vraie séquence, pas un classement

## Cinq vagues, dans l'ordre

VAGUE 0

### Prérequis — avant la première ligne de Rust

30 min

P1

gain

effort

risque

#### Ignorer `target/` dans `.gitignore` *et* `.stignore`

Aucun des deux fichiers ne l'ignore aujourd'hui, et le repo est répliqué entre le Mac et hyper par Syncthing. Le premier `cargo build` sur le Mac enverra plusieurs gigaoctets d'artefacts vers le serveur.

```
# .gitignore et .stignore
target/
```

**Pourquoi en premier :** c'est la seule action dont l'oubli coûte plus cher que son exécution.

P2

gain

effort

risque

#### Ajouter la toolchain Rust au devshell

`modules/flake/devshells.nix` ne porte aujourd'hui que `agenix-rekey`. Sans `cargo` ni `rust-analyzer` sous direnv, l'éditeur ne verra rien du crate.

```
packages = [
  config.agenix-rekey.package
  pkgs.cargo pkgs.rustc pkgs.clippy
  pkgs.rustfmt pkgs.rust-analyzer
];
```

VAGUE 1

### Fondation — payer le coût de packaging une fois

2 soirées

F1

gain

effort

risque

#### Le crate `homelab-tools`, in-repo et multi-call

Un seul binaire, des sous-commandes, exposé exactement là où vivent déjà `gmail-cleanup` et `multi-agent-plan` : `perSystem.packages`, consommé via `inputs.self.packages.${system}`. C'est l'action structurante — tout le reste en dépend.

```
# modules/features/tools/homelab-tools.nix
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
```

**Deux bénéfices gratuits :** `cargoLock.lockFile` supprime le `vendorHash` à régénérer à la main, et `buildRustPackage` lance `cargo test` en `checkPhase` — les tests partent donc dans `nix flake check` sans le bricolage `runCommand` + `cp` que demandent les tests Python.

**Le coût assumé :** pas de cache binaire. Le déploiement étant `ssh hyper 'nh os switch'`, la compilation se fait sur hyper, et `rustPlatform` recompile aussi les dépendances à chaque changement de source — une à trois minutes ajoutées au switch. Si ça gêne, `crane` (un input de plus) rend les recompilations incrémentales.

F2

gain

effort

risque

#### Porter `freeleech-farmer.py` — le galop d'essai

327 lignes, treize fonctions, aucun état persistant : HTTP vers Torznab, parsing XML, scoring de swarm, ajout qBittorrent. `urllib` + `xml.etree` deviennent `ureq` + `quick-xml` + `serde`, pour environ 250 lignes.

C'est le bon premier portage parce que le risque est borné par construction : unité `oneshot` déclenchée toutes les dix minutes, pire cas aucun torrent ajouté pendant un cycle. Et le rollback est d'une ligne — on remet le `writeShellApplication` qui appelle Python.

**Ce que ça valide :** le pattern `fileset`, le temps de compilation réel sur hyper, le confort `clap`, et la bascule `ExecStart`. Assez gros pour être représentatif, assez petit pour être jeté si le pattern déplaît.

VAGUE 2

### Le vrai gain — mettre le notifieur sous test

1–2 soirées

N1

gain

effort

risque

#### `_ntfy.nix` → `homelab-tools ntfy`

Le meilleur ratio gain/effort du repo. Environ 120 lignes de bash qui portent une logique que personne ne devrait écrire en shell : retry avec backoff, spool disque, rename atomique `.part` → `.msg`, sanitisation d'en-têtes HTTP. Zéro test, alors que tout ce code existe à cause d'un incident documenté — le 28 septembre 2026, l'alerte `cf-ddns` perdue parce que `ntfy-sh` n'écoutait pas encore.

Et la surface de migration est petite : **5 modules consommateurs** seulement — `notification.nix`, `smartd.nix`, `restore-drill/lib.nix`, `musique-import.nix`, `gmail-cleanup.nix` — pour une poignée de sites d'appel. Un binaire garde la même forme d'invocation, donc chaque site change d'une ligne.

```
# avant : source ${pushNtfy} puis une fonction shell
printf '%s' "$body" | push_ntfy backup-verify "Titre" "tags" 3

# après : plus de sourcing, plus de contrat « -e/-u/pipefail »
printf '%s' "$body" | homelab-tools ntfy \
  --topic backup-verify --title "Titre" --tags tags --priority 3
```

**Ce que le shell perd en chemin :** le contrat « `push_ntfy` doit toujours retourner 0 », qui fuit aujourd'hui dans chaque appelant parce qu'un notifieur qui tue son appelant serait pire qu'un message en retard. En Rust, c'est un type de retour, et le comportement de spool devient testable unitairement.

**Comment dérisquer :** une régression ici est du type le plus coûteux — perte silencieuse d'alertes. Faire tourner les deux implémentations en parallèle une semaine, le binaire publiant en double vers un topic de test, et ne retirer le bash qu'après comparaison.

VAGUE 3

### Nushell interactif — indépendant, et réversible

35 min

S1

gain

effort

risque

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

gain

effort

risque

#### Rebrancher les intégrations, sans recopier les alias

Tes cinq intégrations ont toutes un `enableNushellIntegration` dans ton home-manager : fzf, starship, eza, yazi, direnv — et devenv aussi. Rien à réécrire.

Deux pièges, en revanche. `programs.nushell.shellAliases` a un `default = { }` et **n'hérite pas** de `home.shellAliases` : rien ne se propage tout seul. Et surtout, ton alias `ls = "eza -1 -l --icons=auto …"` masquerait le `ls` de Nushell, qui renvoie une table filtrable — l'aliaser sur eza revient à éteindre la fonctionnalité centrale.

```
programs.nushell.shellAliases = {
  cat = "bat"; htop = "btop"; nos = "nh os switch";
  # ls et grep délibérément absents : les builtins structurés
  # de nushell valent mieux. `ls | where size > 100mb`
};
```

**À garder en tête :** cette vague est indépendante de l'usage de Nushell comme langage de script (vague 4). L'une n'impose pas l'autre, dans aucun ordre.

VAGUE 4

### Dette bash — à la carte, selon l'agacement du moment

3–4 soirées

B1

gain

effort

risque

#### Sortir le shell de `musique-import.nix` des chaînes Nix

960 lignes, **33 des 73 échappements `''${` du repo**, six appels `jq`, du `curl`, sept sites `push_ntfy`. C'est le fichier qui concentre la douleur.

De vrais fichiers `.sh` plus `pkgs.replaceVars` pour injecter les chemins du store : shellcheck voit enfin tout le script, l'éditeur retrouve le LSP et la coloration, et les échappements disparaissent. Aucun changement de comportement — c'est de la mécanique pure, donc sans risque, mais fastidieux.

**Alternative :** réécrire ces scripts en Nushell plutôt que de les extraire. Gain supérieur, effort supérieur aussi — l'extraction est le choix pragmatique, la réécriture le choix ambitieux.

B2

gain

effort

risque

#### Les pipelines `jq` → Nushell

`lidarr-metadata.nix` en concentre sept, `_restic-metrics.nix` deux, `postgres-drill.nix` un. C'est le terrain où Nushell gagne le plus nettement : du JSON d'API transformé en métriques Prometheus, exactement son cas d'usage.

Nushell lit le JSON comme une table native — plus de `jq -r` suivi d'un `read` suivi d'un `IFS`, et surtout les erreurs de type apparaissent à l'exécution plutôt que de produire une chaîne vide silencieuse.

B3

gain

effort

risque

#### `mqtt-clients.nix` → Nushell

Le relevé `ss` puis `pid → /proc/<pid>/cgroup` devient une table qu'on filtre, au lieu d'un enchaînement de `grep` et de `cut`. Petit fichier, trois clients attendus, comportement bien compris.

**Gain faible assumé :** ce module marche et personne ne s'en plaint. Il est ici pour sa valeur d'apprentissage — c'est le plus petit script réel sur lequel juger Nushell comme langage, avant d'engager B2.

VAGUE 5

### Reporté, optionnel, et à ne pas faire

décider plus tard

D1

gain

effort

risque

#### Une expérience Deno, en temps limité

Deno est à TypeScript ce que `pkgs.python3` + un fichier est à Python : un binaire unique, TS exécuté sans build step, pas de `node_modules`. Le wiring Nix est identique à l'existant, et les permissions sont refusées par défaut — `--allow-net=hôte:port`, la même philosophie que tes `ProtectSystem = "strict"`, mais dans le process.

**La tension à nommer :** Rust in-repo plus Nushell couvre probablement déjà tout. Deno serait un troisième runtime pour un seul script. D'où le format : un outil jetable, une demi-soirée, pour décider sur pièce plutôt que sur principe.

**La limite à connaître :** un import `jsr:` ou `npm:` télécharge au runtime et casse la pureté du sandbox. Rester sur les built-ins — `fetch`, `Deno.Command`, `Deno.openKv` — préserve le coût zéro qui fait tout l'intérêt.

O1

gain

effort

risque

#### `orchestrator.py` — après D1, pas avant

1 768 lignes plus 2 000 de tests. De l'orchestration de sous-process concurrents avec `subprocess`, `threading` et `sqlite3` — le seul endroit du repo où TypeScript est franchement plus simple que Rust : `Deno.Command` et `await Promise.all` contre `tokio` et `JoinSet`.

**Pourquoi attendre :** c'est de l'outillage de développement personnel, qui évolue encore. Le réécrire pendant qu'il bouge, c'est payer deux fois.

X1

risque

#### `gmail_cleanup.py` — ne pas toucher

3 828 lignes en production qui mettent en quarantaine et purgent une vraie boîte mail, avec re-vérification anti-TOCTOU, whitelist à quatre couches et classifieur Ollama à deux modèles. Les 3 031 lignes de tests sont un bon filet, et l'écosystème Rust existe — `async-imap`, `mail-parser`, `rusqlite`, `flate2`.

Mais le ratio est mauvais : plusieurs semaines de logique métier réécrites pour gagner un typage sur du code qui marche et qu'on ne modifie plus beaucoup. Le candidat suivant après F2, c'est N1 puis O1 — jamais celui-ci.

Ordre recommandé

**P1***→***P2***→***F1***→***F2***→***N1***, avec***S1***+***S2***en parallèle quand l'envie prend ·***B3***pour juger Nushell, puis***B2***et***B1***·***D1***avant de trancher***O1**

Les vagues 0 à 2 sont une chaîne : chaque action dépend de la précédente, et N1 est le point où l'investissement commence à rapporter — une logique critique sans test aujourd'hui, sous test demain. La vague 3 est détachable et se décide en vingt minutes. La vague 4 est un stock de dette à entamer quand `musique-import.nix` aura agacé une fois de trop.
