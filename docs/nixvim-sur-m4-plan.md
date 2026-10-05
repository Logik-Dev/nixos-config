Compte rendu de migration · homelab/nixos

# Nixvim sur m4 — le plan

Sortir la config Neovim de m4 du régime impératif (NvChad + lazy.nvim + mason) pour la ramener dans le flake, en profitant du passage pour concevoir une interface adaptée à ce repo plutôt que pour recopier l'ancienne.

**Verdict** faisable, en 5 lots **Effort cœur** ≈ 10–12 h (refonte des keymaps incluse) **Poste principal** l'UI (3–4 h) **Risque de bascule** faible — rollback par génération darwin

[00Avancement](#avancement) [01État des lieux vérifié](#etat) [02L'écart à combler](#ecart) [03L'UI : parti pris](#ui) [04Agents IA](#agents) [05Debug & tests](#tests) [06Refactor](#refactor) [07Le plan par lots](#lots) [Refonte des keymaps](#keymaps) [08Décisions à prendre](#decisions) [09Risques & filets](#risques) [10Annexe : provenance](#annexe)

## Avancement

Session du 2026-10-05 : **lots 0, A, B, C et D faits** — m4 est passé sur nixvim (`sudo darwin-rebuild switch --flake .#m4`, système `fvnrhjb5…`). NvChad archivé en `~/.config/nvim.nvchad` (rollback = `darwin-rebuild --rollback` + renommage inverse). **Lot E soldé dans la foulée** (même session) : checks Nushell, debug/tests Rust, refactor (grug-far, inc-rename, refactoring, treesj, flash, navbuddy), agents opencode/claude-code, `jj-nvim`, barbecue/overseer et `snacks.picker` à la place de telescope.

| Lot | Statut | Notes |
| --- | --- | --- |
| 0 — Le bac à sable | ✅ fait | `packages.nvim` (`nix run .#nvim`) ; partage des modules via la classe `generic.nixvim` |
| A — Parité fonctionnelle | ✅ fait | serveurs LSP manquants + `nushell` + `lua_ls`, réglages fins, `crates`/`render-markdown`/`gitsigns`, formatters étendus, autocmds d'imports, grammaire `nu`, `pbcopy` |
| B — L'interface | ✅ fait | tokyonight `night`, lualine sans branche, bufferline, snacks (dashboard/notifier/input/statuscolumn/indent+scope), nvim-ufo, transparent, oil, todo-comments, noice ; keymaps `u*`, buffers et replis |
| C — La bascule sur m4 | ✅ fait | `neovim` importé par m4 ; `pkgs.neovim`/`pkgs.nixd` retirés de `darwin.common` ; pré-vol `darwin-rebuild build` + smoke sur le profil (LSP `nil_ls`+`nixd`, hover `nix.gc.automatic`, pbcopy, UI pty) ; bascule et post-vérifs |
| D — Profils par hôte | ✅ fait | `nixos.neovim-lite` (hyper, sonicmaster : `bashls`, `nil_ls`, `nixd`, `nushell`, `yamlls`) vs `darwin.neovim-full` (m4 : + web/TS, `lua_ls`, `rust_analyzer`) ; bac à sable full ; fermeture hyper 3,1 → 2,8 Gio (m4 : 3,6 → 3,3) |
| E — Les nouveaux usages | ✅ fait | 1. Checks Nushell (`checks.nu-check` + `checks.restic-metrics-golden`) ; 2. Debug/tests Rust (`dap`+`dap-lldb`+`dap-ui`+`neotest/rust`) ; 3. Refactor complet — `grug-far` (`sR`), `inc-rename` (`cr`), `refactoring` (`cR`), `treesj` (`cT`/`cS`/`cJ`), `flash` (`s`/`S`), `navbuddy` (`cs`, full) ; 4. Agents — `opencode` lecture seule (`aa`/`ap`/`ar`) + `claude-code` (`ac`, full) ; 5. `jj-nvim` ; 6. `snacks.picker` remplace telescope (décision 2 révisée en séance, `sn`/`st` en plus) ; barbecue (breadcrumbs) + overseer (`rt`/`ro`/`rl`, `rr` en tâche suivie) |

**Architecture retenue** — les sous-modules écrivent des options nixvim *plates* dans `flake.modules.generic.nixvim` (socle) et `flake.modules.generic.nixvim-full` (serveurs optionnels), classes `generic` de flake-parts (chargeables dans toute classe, import-tree continue de les découvrir). Le bac à sable (`makeNixvimWithModule`) les consomme directement ; les wrappers `nixos.neovim-lite`/`darwin.neovim-full` les importent sous `programs.nixvim.imports`. `enable` et `nixpkgs.useGlobalPackages` restent côté wrapper (options absentes du mode standalone). Le module partagé lit `nixosConfig`/`darwinConfig` (args documentés du wrapper nixvim) ; le bac à sable fournit un stub `darwinConfig` par `extraSpecialArgs`.

**Écarts au plan constatés à l'implémentation** :

- `hmts.nvim` 1.3.0 (upstream inactif depuis juin 2025) est incompatible Neovim 0.12 : l'API des prédicats treesitter passe désormais `match[id]` comme *liste* de nœuds → patch local de 2 lignes (`treesitter.nix`).
- Le rev `0bb9a60` du doc nixvim a des queries `let-env` incohérentes avec son parser → la grammaire `nu` est construite depuis `pkgs.tree-sitter-grammars.tree-sitter-nu` (nixpkgs épinglé).
- `crates.nvim` 0.7.1 n'a plus de source blink (`completion.blink.enabled` a disparu) → popups/keymaps conservés, intégration completion abandonnée.
- `nixd` class-aware (prévu lot C) implémenté au lot A : le bac à sable darwin en a besoin pour être fidèle.
- Input nixvim bumpé (`41844750` → `1cdfef1`).
- `snacks.dashboard` section `startup` **requiert `lazy.stats`** (lazy.nvim n'est pas installé) : erreur au rendu du dashboard, vérifiée en pty → section retirée. Le dashboard n'affiche donc pas le compteur de plugins lazy (sans objet ici).
- Lot B : `noice` ajouté avec `settings.notify.enabled = false` — `snacks.notifier` reste le backend unique de `vim.notify` (le premier appel bascule `vim.notify` vers snacks, vérifié).
- Lot B — `nvim-ufo`, trois pièges enchaînés. (1) Les plis exigent `foldenable`/`foldlevel = 99`/`foldlevelstart = 99` dans `opts` : au défaut `foldlevel = 0`, nvim ouvre chaque fichier **entièrement replié**, ce qui se lit comme un ufo cassé. (2) `provider_selector` n'accepte que **deux** fournisseurs — un couple {principal, repli} — et le repli doit être `indent`, le seul qui n'échoue jamais : avec `treesitter` en dernier, tout buffer sans parser (buffer vide du démarrage, dashboard) fait remonter une `UfoFallbackException` non rattrapée **au démarrage**. (3) `snacks.statuscolumn` a `folds.open = false` par défaut (`statuscolumn.lua:74`, « show open fold icons ») : combiné à `foldcolumn = "0"` — voulu, pour ne pas doubler la colonne — **rien n'indique qu'une région est pliable** avant de l'avoir pliée. Sélecteur retenu : `""` pour les buffers sans fichier, `{ treesitter, indent }` en `nu` (son LSP n'annonce pas `foldingRangeProvider`), `{ lsp, indent }` ailleurs.
- L'option `setupLspCapabilities` de `plugins.nvim-ufo` écrit dans `plugins.lsp.capabilities`, dont le pont ne s'émet que si `plugins.lsp.enable` est vrai (`modules/lsp/servers/default.nix:184-186` côté nixvim) : **inopérante ici**, on utilise la nouvelle API `lsp.servers`. Sans conséquence — Neovim 0.12 annonce déjà `foldingRange.lineFoldingOnly` dans ses capacités client par défaut.
- Lot C : `pkgs.neovim` devait partir, pas seulement pour le doublon fonctionnel — deux paquets fournissant `sw/bin/nvim` entrent en collision dans le `buildEnv` système. `pkgs.nixd` suit : le binaire vivait dans le PATH ambiant pour personne d'autre que l'éditeur (vérifié), il ne reste que dans le wrapper.
- Lot C — le store path du wrapper reste nommé `neovim-0.12.5` (la dérivation nixvim reprend le nom du paquet) et `nixd` a disparu du PATH ambiant : `which nvim` ne suffit pas à distinguer le wrapper du binaire nu, il faut `head -1`/`VIMINIT`.
- Lot D — le `nix` submodule de `lsp.nix` lit `nixosConfig`/`darwinConfig` : mesurer le profil lite d'hyper depuis m4 demande de fournir un stub `nixosConfig` à `makeNixvimWithModule` (comme le stub `darwinConfig` du bac à sable). Mesure comparative faite sur hyper elle-même (`nix build --impure --expr`) : full 3,1 Gio → lite 2,8 Gio ; sur m4, 3,6 → 3,3 Gio. Le gros de l'écart est `tailwindcss-language-server` (119 Mio), `rust-lib` (68 Mio), `rust-analyzer` (48 Mio), `angular-language-server` (27 Mio), `typescript` (23 Mio), `vscode-langservers-extracted` (20 Mio), `lua-language-server` (18 Mio), `emmet` (10 Mio). Attention à la comparaison avec **la génération hyper actuellement déployée** (1,4 Gio) : elle date d'avant les lots A/B, donc le prochain déploiement d'hyper fera *monter* la taille absolue (treesitter + plugins ajoutés) tout en restant ~300 Mio sous le profil full actuel.
- Lot E2 — cinq écarts. (1) La 5ᵉ config de `dap-lldb` 2.0.1 s'appelle **« Debug test (cursor) »** (au singulier), pas « Debug tests (cursor) » comme le §05 — c'est bien celle que `require('dap-lldb').debug_test()` (keymap `dT`) lance. (2) **macOS CLT-only** : le paquet nixpkgs de `codelldb` (`vscode-extensions.vadimcn.vscode-lldb.adapter`, non présent au cache NixOS → build local une fois) pose `LLDB_DEBUGSERVER_PATH` sur le chemin **Xcode.app** avec un `--set-default` ; sur une machine sans Xcode le chemin n'existe pas et `xcrun --find debugserver` échoue aussi. `debug.nix` sonde donc à l'exécution les deux emplacements connus (Xcode puis CommandLineTools) et exporte le premier trouvé dans `vim.env` — les sous-processus de nvim en héritent et le `--set-default` s'efface. (3) `cargo`/`rustc` sont ajoutés au `PATH` du wrapper : `neotest-rust`, `list_targets()` de `dap-lldb` et `config.cargo-fix` lancent `cargo` hors devshell. (4) **`cargo-nextest` est requis** : neotest-rust exécute `cargo nextest run`, pas `cargo test` — sans lui, aucun run. (5) **Panne « tests ne fonctionnent pas »** : neotest 5.20 appelle `filter_dir` de l'adaptateur pendant la découverte, dans un contexte fast-event (callback uv) où `vim.wait` est interdit ; l'adaptateur y fait `cargo metadata` via `plenary Job:sync()` → `E5560: vim.wait must not be called in a fast event context`, la découverte échoue (`Couldn't find positions`) et l'utilisateur voit « No tests found ». Amont non corrigé → patch local `overrideAttrs` de `filter_dir` (`return rel_path ~= "target"`, l'intention réelle : exclure `target/`). Réserve levée : en neotest 5.20 il n'y a plus de table `state.results` — vérifier un run headless se fait par `require('neotest').state.status_counts(adapter_id)` (asynchrone, poller).
- Lot E3/E6 — conflit upstream `refactoring-nvim` × `nvim-ufo` : `refactoring-nvim` dépend d'`async.nvim`, qui fournit le module `lua/async.lua` (API `async.wrap`/`async.run`), tandis que `nvim-ufo` requiert le module `async` de `promise-async` (callable). L'ordre des `pack/start` n'étant pas garanti, `async.nvim` passe devant et ufo meurt à l'attachement d'un buffer : `attempt to call upvalue 'async' (a table value)`. Patch local double : `async.nvim` expose son module public sous `async_nvim` (rename + `lua/async/misc.lua`) et `refactoring` repointe ses 10 `require "async"` dessus (avec `dependencies` overridées pour que nixvim tire la version patchée).
- Lot E6 — snacks.picker (décision 2 révisée en séance) : telescope est **retiré**, pas gardé en parallèle. `todo-comments` 1.5.0 s'enregistre tout seul dans `Snacks.picker.sources` (`Snacks.picker.todo_comments()`), aucun code custom ; `refactoring` perd `enableTelescope` et sélectionne via `vim.ui.select` → snacks (`picker.ui_select`) ; `fa` devient `files({ hidden = true, ignored = true })` ; ajout de `sn` (notifications) et `st` (TODO), restés sans binding jusqu'ici.
- Lot E4 — opencode-nvim 1.0.0 : l'exemple du module nixvim est périmé — `opts.prompts` a migré en `select.prompts` (valeurs string) et `auto_reload` en `events.reload.enabled` (qui pose `autoread` si non fixé). Le serveur lancé par l'éditeur démarre sur l'agent `editor` (lecture seule, `tools.write/edit/bash = false`) et `ar` mentionne en plus `@reviewer` — garanti sans écriture même si le serveur découvert est un `build` lancé à la main (`reviewer` est `mode = "all"`, donc mentionnable ; le filtre `subagents` d'opencode-nvim ne le liste pas dans l'autocomplétion, la mention reste interprétée par la TUI). `claude-code` est **unfree** : le bac à sable importe désormais `nixpkgs` avec `config.allowUnfree = true` (les configurations système l'ont déjà).
- Lot E3 — `navbuddy` (choix de séance) plutôt qu'`aerial`, réservé au profil full ; `barbecue` (base) tire `nvim-navic` par les dépendances de son paquet, rien à déclarer.

**Vérifié** — `nix flake check` (+ `--all-systems --no-build`) ; `nix run .#nvim` : LSP attaché sur `.rs` (rust_analyzer), `.nu` (nushell), `.nix` (nil_ls + nixd) ; parser et queries `nu` OK ; wrapper darwin évalué en synthétique (`pbcopy`, nixd → `darwinConfigurations.m4`) ; formatters (stylua/rustfmt/prettier) sur le PATH. Lot B : smoke tests sous pty (`script`) — dashboard ouvert et rendu, `statuscolumn` évalué sur un buffer normal, lualine/bufferline chargés, notifications snacks, `:map` sans doublon ; `nix run .#nvim` headless — colorscheme `tokyonight-night`, commandes `TransparentToggle`/`ZenMode`/`BufferLineCloseOthers`, keymaps `u*`/`st`/`bb`/`bo`/`zR`/`-`. Replis mesurés sur le binaire construit : `lsp.nix` 219/219 lignes pliables (nixd annonce `foldingRangeProvider = true`, 50 plages sur ce fichier), `score.rs` 60/64 (rust_analyzer, 13 plages), `restic-metrics.nu` 45/63 (repli treesitter) ; icônes rendues via `nvim_eval_statusline` (`U+F47C` ouvert, `U+F460` fermé) ; `zc` ferme bien L19-64 sur `score.rs` ; démarrage à vide sans aucun message. Les plis n'apparaissent qu'après la réponse `foldingRange` du serveur — ~2 à 4 s, en nix comme en rust. Lot C : pré-vol `darwin-rebuild build --flake .#m4` (profil `fvnrhjb5…`, wrapper `sw/bin/nvim` avec `VIMINIT`) — `tokyonight-night`, `has('clipboard')=1`, `exepath` de `nixd`/`nil`/`stylua`/`rustfmt`/`prettier`, `~/.config/nvim` hors rtp, 0 doublon `:map`, UI pty OK, **hover `nix.gc.automatic` = vrai** (nixd évalue `darwinConfigurations.m4.options`) ; post-bascule sur le `nvim` actif : mêmes checks, `nixd` absent du PATH ambiant, pbcopy aller-retour (`setreg('+')` → `pbpaste` = `nixvim-test`), `rr` présent. Lot D : LSP activés lus à l'éval sur les trois hôtes (hyper/sonicmaster = `bashls`, `nil_ls`, `nixd`, `nushell`, `yamlls` ; m4 = 15 serveurs) ; binaire lite construit (darwin) et `init.lua` relu — 5 `vim.lsp.enable` ; smoke UI pty du bac à sable full ; fermetures mesurées sur hyper (3,1 → 2,8 Gio) et m4 (3,6 → 3,3). Lot E (1/6) : `checks.nu-check` (8 `.nu` parsés) et `checks.restic-metrics-golden` construits, testés en négatif (`.nu` cassé → échec, golden divergé → diff) puis au vert ; `nix flake check` (+ `--all-systems --no-build`) passe. Lot E2 : smoke headless du bac à sable — `dap`/`dapui`/`dap-lldb`/`neotest`/`neotest-rust` chargés, adaptateur `lldb` → `codelldb`, 6 configs `rust` (dont « Debug test (cursor) »), 1 adaptateur neotest, 16 keymaps `d*`/`t*`, `cargo`/`rustc` sur le PATH du wrapper, `debugserver` CLT détecté et exporté ; UI pty toujours verte. Après les deux correctifs (nextest + patch `filter_dir`), un run headless de `tests/cli.rs` rend **`passed = 7`** pour le fichier (109 positions connues, `failed = 0`) via `state.status_counts` — la panne « No tests found » est fermée. Lot E3 : `grug-far`/`inc-rename` chargés, `:GrugFar`/`:IncRename` présentes, `sR` global ; sur un `.nix` ouvert avec `nil_ls`+`nixd` attachés, la map buffer-local `cr` est bien un callback `expr = 1` (desc « Rename symbol (inc-rename) ») — `nvim_buf_get_keymap` rend `callback`, pas `rhs`. Lot E5 : `jj`+`codediff` chargés, `:J` présente, binaire `jj` dans le wrapper (dépendance du module), config relue (picker snacks, `diff.backend = "codediff"`, describe `type = "buffer"`), 8 keymaps `j*` ; **`:J describe` ouvre réellement `DESCRIBE_EDITMSG`** en headless (abandonné sans écrire) — le workflow « describe à côté du diff » fonctionne ; UI pty inchangée. Lot E (fin) : `nix flake check` ; bac à sable headless — telescope absent (`pcall(require,'telescope')` faux), `Snacks.picker.files`/`todo_comments` fonctions après setup, keymaps `f*`/`s*` (dont `sn`/`st`) et `uC` ; `refactoring`/`treesj`/`flash`/`barbecue`/`nvim-navbuddy` chargés, `treesj.split()` éclate bien un attrset nix, **plus d'erreur `BufWinEnter` d'ufo** après le patch `async_nvim` ; agents : `opencode`+`claude-code` chargés, `vim.g.opencode_opts` relu (`events.reload.enabled`, `server.start` fonction), `opencode`/`claude` résolus dans le PATH du wrapper, keymaps `a*` présents ; serveur `opencode serve` interrogé sur `/agent` — `reviewer` (`mode = "all"`, mentionnable) présent, puis **après bascule** l'agent `editor` apparaît (`mode = "all"`, `tools.write/edit/bash = false`) et `nvim` actif est bien le wrapper (`sw/bin/nvim` avec `VIMINIT`, tous modules rechargés) ; démarrage pty sans traceback (seul E1568, artefact DSR de `script`) ; overseer : tâche « Nix rebuild » créée par `config.rebuild.run`, keymaps `rt`/`ro`/`rl`.

## État des lieux vérifié

Constat

Deux choses changent la nature de l'opération par rapport à ce qu'on pourrait croire.

**Le binaire est déjà nix.** `nvim` sur m4 résout vers `/run/current-system/sw/bin/nvim`, posé par `pkgs.neovim` dans `modules/features/system/darwin.nix:48`. Tu ne migres pas l'éditeur, seulement sa configuration. Et nixpkgs épinglé donne **0.12.5**, exactement la version que tu utilises : zéro régression côté éditeur.

**Tu fais déjà tourner deux gestionnaires de paquets qui doublonnent nix.** `lazy-lock.json` épingle 31 plugins, et mason est configuré pour 8 serveurs LSP plus prettier (spec `cmd`-gated : les binaires n'arrivent dans `~/.local/share/nvim` qu'à la première ouverture de `:Mason`). C'est précisément le « non déclaratif » que la migration supprime.

| Élément | m4 aujourd'hui | hyper / sonicmaster |
| --- | --- | --- |
| Binaire | `pkgs.neovim` (nix-darwin) | nixvim |
| Configuration | **impérative** — `~/.config/nvim` | `modules/features/neovim/nixvim/` |
| Plugins | lazy.nvim, 31 entrées | nix, 9 fichiers de module |
| Serveurs LSP | mason (hors store) | `lsp.servers.*` (store) |
| Version | 0.12.5 | 0.12.5 |

Plomberie

Le module nixvim existe déjà, mais le garde `lib.mkIf pkgs.stdenv.isLinux` sur `wl-copy` (`options.nix`) révèle un trou côté darwin plutôt qu'une conception multi-plateforme : les `providers` de presse-papiers restent vides sur macOS (le provider `pbcopy` de nixvim est désactivé par défaut), donc `unnamedplus` ne copie pas vers le presse-papiers système. À traiter pour m4. Le module n'est par ailleurs exposé qu'en `flake.modules.nixos.neovim`, et seuls hyper et sonicmaster l'importent.

L'input nixvim expose `nixosModules`, `nixDarwinModules` *et* `homeModules`.

#### Le câblage n'est pas « deux gestes »

Les 9 sous-modules (`nixvim/{default,lsp,keymaps,plugins,treesitter,options,format,completion,telescope}.nix`) écrivent chacun `flake.modules.nixos.neovim.imports`. Ajouter un wrapper `flake.modules.darwin.neovim` dans `modules/features/neovim/default.nix` ne suffit donc pas : m4 recevrait le wrapper sans aucun réglage. Il faut soit dupliquer l'assignation dans les neuf, soit refactorer les sous-modules en une liste partagée classe-agnostique (classe `generic` ou attrs exportés) et ne garder par classe que le wrapper (`nixosModules.nixvim` vs `nixDarwinModules.nixvim`). C'est le même constat que l'audit CLN-2 (« branche darwin morte »). Ensuite seulement, l'ajouter à la liste de `modules/hosts/m4/configuration.nix:6`.

Vérifié : `nix eval` sur `inputs.nixvim` — `nixDarwinModules` et `homeModules` présents.

#### Le détail de bascule qui évite le piège

Le module darwin/nixos de nixvim applique `wrapRc = true` et `impureRtp = false` par défaut. Dans cet état, le wrapper pose `VIMINIT` *et* retire `~/.config/nvim` ainsi que `~/.config/nvim/after` du runtimepath. Ta config NvChad est donc **neutralisée automatiquement, sans être supprimée** — elle reste sur disque comme chemin de repli.

Attention à l'inverse : le module **home-manager** de nixvim prend les défauts opposés (`wrapRc = false`, `impureRtp = true`) et *lirait* `~/.config/nvim`. Conclusion : rester sur le module darwin, comme le module actuel le fait déjà côté NixOS.

`modules/top-level/output.nix:87-97, 338-352, 425-437` (source nixvim)

## L'écart à combler

Point clé

C'est ici que se trouve le vrai coût, pas dans la plomberie. **Ton module nixvim est en retard sur ta config locale.** Basculer m4 sur le module tel quel serait une régression. Inventaire précis :

| Catégorie | Ce que NvChad a et que le module n'a pas | Dispo dans nixvim |
| --- | --- | --- |
| Serveurs LSP | `html`, `cssls`, `jsonls`, `eslint` | oui — aucun n'est dans la liste des 18 serveurs non supportés |
| Réglages fins | `rust_analyzer` → `check.command = "clippy"` ; inlay hints détaillés et `preferTypeOnlyAutoImports` sur `ts_ls` ; `angularls` sur `angular.json`/`nx.json` ; `tailwindcss` sur 9 filetypes | oui |
| Plugins | `crates.nvim` + tes 6 keymaps `<leader>c*`, `render-markdown`, `gitsigns`, `indent-blankline`, `which-key` | oui — tous packagés |
| Formatters | `stylua`, `rustfmt`, et prettier sur css/scss/json/jsonc/yaml/markdown/graphql (le module ne couvre que js/ts/html + nixfmt) | oui |
| Automatismes | `cargo fix` sur `<leader>rfi`, autocmd `source.addMissingImports.ts`, autocmd `source.removeUnusedImports` Rust | oui — via `autoCmd` + `keymaps` |
| Interface | base46 / `bearded-arc`, nvdash, tabufline, cheatsheet, menu, volt, minty, toggle-transparency | non — NvChad n'existe pas dans nixvim ; voir §03 |

À l'inverse

Le module a des choses que ta config locale n'a pas, et qu'il faut garder : `tiny-inline-diagnostic`, `trouble`, `otter`, `actions-preview`, `hmts`, `treesitter.nixvimInjections`, et surtout **nixd branché sur les options du flake** (`lsp.nix:78-105`) : complétion et hover sur les options NixOS, home-manager, nixvim et flake-parts.

Conclusion : la migration n'est pas « activer un module », c'est **un portage d'une dizaine de réglages plus une conception d'interface**.

## L'UI : parti pris

Cadrage

Tu ne veux pas NvChad à l'identique, tu veux une interface jolie, moderne, fonctionnelle et adaptée à ton usage. Ce n'est donc pas un portage, c'est une conception — et l'avantage, c'est qu'on peut la dériver de ce que ton repo fait réellement plutôt que des défauts d'une distro. Quatre principes en sortent, chacun appuyé sur un constat vérifiable.

Principe 1

### Aucune branche git dans l'interface

`git rev-parse --abbrev-ref HEAD` dans ce repo répond `HEAD` : tu es en detached HEAD, et c'est l'état *normal* chez toi (dépôt jj colocalisé, synchronisé Mac↔hyper par Syncthing). Or toutes les configurations de statusline par défaut — lualine compris — placent un composant `branch` en section B. Il afficherait en permanence `HEAD`, ou rien.

À la place, la section B reçoit quelque chose de vrai : le compte de diagnostics, ou un identifiant de changement jj mis en cache. **En revanche `gitsigns` reste** — avec une réserve : en dépôt colocalisé, jj met `HEAD` sur `@` et resynchronise l'index à chaque commande, donc les hunks montrent les modifications **non encore snapshotées**, pas l'intégralité du changement en cours. À valider en usage réel.

Vérifié dans `/Users/logikdev/Homelab/Nixos` — `.jj` et `.git` présents, HEAD détaché

Principe 2

### La profondeur est l'ennemi, pas la largeur

Tes fichiers nix imbriquent 4 à 6 niveaux : `flake.modules.nixos.neovim.imports`, le DAG `permission.bash` et l'attrset `assets` dans `opencode.nix`, les listes d'imports d'hôtes. Le budget d'interface va donc à la lisibilité de la profondeur, pas à l'horizontale.

Concrètement : `snacks.indent` avec surlignage de *scope* (le bloc actif est mis en valeur, pas seulement les guides verticaux), `nvim-ufo` pour les replis treesitter/LSP sur les attrsets longs, `treesj` pour basculer un bloc entre forme compacte et forme éclatée.

Réserve honnête sur les breadcrumbs : `barbecue` et `navic` s'appuient sur les symboles LSP. Excellents en Rust et TypeScript, maigres en nix — les document symbols de nixd sont limités. Ne les budgète pas comme une fonctionnalité nix.

Principe 3

### L'arborescence *est* la configuration

Avec `import-tree`, créer `modules/features/x/y.nix` constitue **toute** l'étape d'enregistrement : il n'y a aucune ligne d'import à écrire. Créer, déplacer ou supprimer un fichier est donc une opération sémantique sur la configuration, pas une manipulation de disque.

D'où `oil` comme navigateur principal — le système de fichiers comme un buffer normal, `dd` pour supprimer, `:w` pour appliquer. Ça colle mieux à ce modèle qu'une sidebar. Garde `neo-tree` sur `<leader>e` au début pour la mémoire musculaire — sur m4 c'est `nvim-tree` qui occupe ce mapping (`NvimTreeFocus`), mais l'automatisme « `<leader>e` ouvre l'arbre » est conservé. Réserve : `oil-git-status` lit git, pas jj.

Principe 4

### Les tâches longues ne doivent pas prendre la fenêtre

Aujourd'hui `<leader>nrs` (`keymaps.nix:21-27`) fait `vim.cmd("terminal nh os switch")` : ça réquisitionne la fenêtre pour plusieurs minutes, puis source `$MYVIMRC`. Avec `overseer` + `snacks.notifier`, le déploiement devient une tâche suivie : progression en notification, sortie dans un panneau qu'on ouvre et ferme. C'est une amélioration réelle sur un geste quotidien.

Note au passage : sous nixvim, le `source $MYVIMRC` final de ce keymap perd son sens — l'init vit dans le store et le nvim de la nouvelle génération est un autre binaire. Le keymap doit laisser tomber cette ligne et se contenter de notifier la fin.

### La pile proposée

| Couche | Choix | Pourquoi chez toi |
| --- | --- | --- |
| Thème | `tokyonight`, `style = "night"` | déjà déclaré `nixvim/default.nix:14-15`, il suffit de passer `enable` à vrai ; 4 styles, `transparent` et `styles.*` déclaratifs |
| Transparence | `transparent` (`:TransparentToggle`) | remplace ton `<leader>tt` sur `base46.toggle_transparency` |
| Statusline | `lualine`, `globalstatus = true`, **sans composant branch** | principe 1 |
| Tabline | `bufferline` | équivalent de la tabufline NvChad |
| Dashboard | `snacks.dashboard` | actions projet : `nix flake check`, déploiement, fichiers récents |
| Notifications | `snacks.notifier` | principe 4 — déploiements et agents |
| Saisie / select | `snacks.input` | requis par opencode-nvim ; remplace `dressing` |
| Colonne de signes | `snacks.statuscolumn` | replis, signes git et diagnostics dans une seule colonne compacte |
| Indentation | `snacks.indent` (scope) | principe 2 ; remplace `indent-blankline` |
| Replis | `nvim-ufo` | principe 2 |
| Icônes | `web-devicons` | déjà activé dans `plugins.nix` |
| Diagnostics inline | `tiny-inline-diagnostic` | déjà activé — bon choix déjà fait, c'est l'affichage moderne |
| Liste diagnostics | `trouble` | déjà activé |
| Keymaps | `which-key` | tu as une trentaine de mappings leader ; groupes explicites |
| TODO | `todo-comments` | tes commentaires sont denses et explicatifs — les rendre navigables a de la valeur ici |
| Cmdline / messages | `noice` | le plus gros gain « moderne » visible ; à ajouter en dernier (voir §09) |
| Breadcrumbs | `barbecue` | optionnel, utile Rust/TS seulement |

#### Une limite technique à connaître avant de câbler snacks

Le module nixvim de `snacks` ne type que cinq sous-modules : `bigfile`, `notifier`, `quickfile`, `statuscolumn`, `words`. Tout le reste — `picker`, `dashboard`, `indent`, `input`, `scroll`, `terminal`, `zen`, `lazygit` — passe par le `settings` freeform, transmis tel quel à `require("snacks").setup()`.

Conséquence pratique : **une faute de frappe dans ces clés atterrit à l'exécution, pas à l'évaluation**. C'est l'argument décisif pour faire le lot 0 (bac à sable) avant le lot B : tu ajoutes un sous-module à la fois et tu vérifies en quelques secondes avec `nix run`.

`plugins/by-name/snacks/default.nix` — options typées aux lignes 14, 42, 144, 153, 202

## Agents IA dans l'éditeur

Le levier

### nixvim réutilise *ton* opencode, pas celui de nixpkgs

`plugins.opencode` déclare `dependencies = [ "opencode" ]`, et ton module a `nixpkgs.useGlobalPackages = true` (`nixvim/default.nix:8`). nixvim résout donc `pkgs.opencode` **à travers ton overlay** de `dev/opencode.nix` : l'artefact binaire officiel 1.18.32, resigné pour darwin. Pas de seconde installation, pas de version qui dérive, pas de hash bun à recalculer.

Surtout, `opencode-nvim` parle à un **serveur** opencode via `settings.port`, pas à un binaire jetable. L'éditeur devient client de la configuration que tu as déjà réglée : tes six agents (`plan`, `build`, `reviewer`, `synth`, `explore`, `scout`), l'économie cache-hit de DeepSeek V4.1 Flash, la compaction à 12 tours, et ton DAG de permissions où `jj commit`, `git push` et `rm` passent en `ask`. Rien à redéclarer.

Usages

### Ce que ça change concrètement

**Le contexte vient du buffer, pas de ta description.** Sélection visuelle dans `freeleech/score.rs`, keymap, l'agent reçoit la sélection et le fichier. Le gain se situe sur les tâches courtes, là où expliquer le contexte coûte plus cher que la tâche elle-même.

**`settings.prompts` rend tes prompts déclaratifs et invocables.** C'est le point le plus spécifique à ton repo. Tu as déjà `modules/features/dev/multi-agent-plan/prompts/` avec `plan.claude.md`, `review.claude.md`, `synth.opencode.md`, `capture.opencode.md`. L'option `prompts` prend des entrées nommées `{ description, prompt }` : tu peux exposer ton prompt de review derrière un keymap, appliqué au buffer courant, avec le texte lu depuis le même fichier markdown qu'aujourd'hui via `builtins.readFile`. Un seul endroit de vérité, deux points d'entrée.

**`auto_reload = true` avec `opts.autoread = true`** — la doc du plugin insiste sur la paire. Sans ça, tu travailles sur une vue périmée dès que l'agent a touché un fichier ouvert.

**Dépendance à snacks.** Le terminal embarqué d'opencode-nvim *requiert* `plugins.snacks.enable`, et la doc recommande `settings.input.enabled = true` pour la saisie. Heureuse convergence : c'est exactement le plugin dont le lot B a besoin.

| Intégration | Modèle | Verdict |
| --- | --- | --- |
| `opencode` | client d'un serveur opencode | réutilise ta config d'agents, prompts déclaratifs — **le plus de valeur chez toi** |
| `claude-code` | split terminal, `window.split_ratio` / `position` | tu as déjà `programs.claude-code.enable` (`dev/ai.nix:4`) ; symétrie à coût quasi nul |
| `codecompanion` | agent **in-buffer**, chat en buffer markdown | les éditions arrivent en diff à accepter hunk par hunk — le modèle le plus aligné avec ta philosophie de garde-fous |

#### Le piège à traiter en amont

Ton `permission.edit = "allow"`. Dans un terminal, tu vois l'agent travailler. Derrière un keymap, c'est une frappe. Un agent déclenché depuis l'éditeur doit tourner sur un profil **en lecture seule** — et ta config sait déjà l'exprimer : `reviewer`, `synth` et `scout` ont `write = false` et `edit = false`. Donc : un agent dédié à l'invocation éditeur, jamais `build`.

Corollaire plus large : l'éditeur est le pire endroit pour une boucle agentique longue. Ta config est dimensionnée pour des sessions à 7,9 M tokens de moyenne avec compaction automatique — ça appartient à un terminal ou un tmux. L'intégration éditeur paie sur le court et le contextuel. Garde les deux, ne remplace pas l'un par l'autre.

## Debug & tests

Rust

### `dap-lldb` embarque déjà ta configuration

Le module ne fournit pas une base générique à régler : il livre un jeu de configurations **spécifiques à Rust**, avec sélection automatique des cibles cargo (`list_targets`, repli sur une saisie) :

- `Debug` et `Debug (+args)`
- **`Debug tests`** → `args = [ "--test-threads=1" ]`
- `Debug tests (+args)`
- **`Debug tests (cursor)`** → `select_test()` → `--exact <test> --test-threads=1`

Le module **assert** `plugins.dap.enable` : `dap` est un prérequis, à activer avec `dap-lldb`.

Les deux dernières sont taillées pour `homelab-tools`. Tes 5 fichiers de tests d'intégration tournent tous autour de `tests/common/mod.rs` : un serveur HTTP stub qui bind un `TcpListener` sur le port 0, enregistre les requêtes dans un `Arc<Mutex<Vec<Request>>>` et s'arrête sur un `AtomicBool`. Donc des tests **concurrents, avec threads et sockets**. D'où deux gains directs : `--test-threads=1` supprime l'entrelacement qui rend ces tests pénibles à lire quand un seul échoue ; et pouvoir poser un point d'arrêt *dans la closure handler du stub* pour inspecter ce qu'il a reçu remplace la boucle `eprintln!` → recompile → relire. Sur `ntfy/spool.rs` et `ntfy/drain.rs` (machine à états spool/drain) et `freeleech/score.rs`, c'est du temps récupéré.

Rust

### `neotest` sur ta structure de tests

L'adaptateur `rust` existe. Ce que ça change par rapport à `cargo test` : des signes en gouttière à côté de chaque `#[test]` (savoir *lequel* a cassé sans lire la sortie complète, sur 5 fichiers), et la possibilité de lancer le test sous le curseur — ta boucle actuelle étant `cargo test` → mur de sortie → retrouver le nom → `cargo test --exact nom -- --nocapture`. Sur des tests qui ouvrent des sockets, la distinction « ça échoue » / « ça pend » devient immédiate au lieu d'un `cargo test` silencieux.

Et `overseer.settings.dap = true` patche nvim-dap pour supporter `preLaunchTask` et `postDebugTask` : une tâche déclarative qui fait `cargo build --tests` avant d'attacher le debugger.

Tu ne perds rien : ni `dap` ni `neotest` n'existent dans aucune de tes deux configs aujourd'hui.

#### Décision — `rustaceanvim` ou `dap-lldb` nu ?

`rustaceanvim` interroge rust-analyzer pour les cibles (`:RustLsp debuggables`), donc plus de sélection manuelle, et ajoute expand-macro, open-cargo-toml, parent-module. Sur un repo à dominante Rust c'est probablement le meilleur défaut. Mais il **remplace** `lsp.servers.rust_analyzer.enable` — les deux entrent en conflit — et ton réglage `check.command = "clippy"` migre dans ses settings serveur.

Nushell

### C'est ici que le trou est le plus large — et ce n'est pas du debug

État vérifié : 8 fichiers `.nu`, tous injectés par `builtins.readFile` (dont 3 pour la stack musique : `musique-import.nix`, `musique-prepare.nu`, `musique.nu` dans `musique-import.nix:38,117,321`). `nufmt` est câblé à la main dans treefmt. Et :

- **aucun LSP Nushell** — ni dans `configs/lspconfig.lua`, ni dans `lsp.nix`
- **aucune grammaire treesitter `nu`** — `grammarPackages` vaut `allGrammars`, qui ne contient pas `nu`
- **aucun test, aucun `nu-check`** dans `modules/flake/checks.nix`, qui ne fait que l'eval des hôtes et le paquet Rust

Autrement dit : pendant que tu portes activement bash → Nushell (commits B2/B3), un `.nu` dans ton éditeur est du texte brut. Pas de coloration, pas de complétion, pas de diagnostics. Les trois correctifs sont des lignes.

| Correctif | Comment | Ce que ça donne |
| --- | --- | --- |
| nouveau LSP | `lsp.servers.nushell.enable = true` | nixvim tire `pkgs.nushell` et lance son LSP intégré — complétion sur `str starts-with`, `parse --regex`, `complete`, hover sur les builtins, diagnostics sur la syntaxe `def`/closure |
| nouveau Grammaire | `tree-sitter.buildGrammar` + `extraPlugins` + `languageRegister.nu = "nu"` | coloration, indentation, textobjects sur les corps de `def` et les closures. La doc de nixvim utilise **Nushell comme exemple canonique** d'ajout de grammaire : copier-coller depuis la doc de l'option (ne pas oublier `extraPlugins = [ treesitter-nu-grammar ]`) |
| Portée | rien à faire | tes `.nu` vivant *hors* de toute chaîne nix (lus par `readFile`), tout ça s'applique directement, sans bidouille d'injection. Ton architecture a déjà fait le travail |

Nushell

### Les tests : les seams existent, rien ne les appelle

Il n'y a pas d'adaptateur neotest pour `nu` (la liste contient `bash`, pas `nu`), et Nushell n'a pas d'adaptateur DAP. Donc **pas de debugger pas-à-pas**, autant le dire franchement.

Mais tu as déjà conçu pour la testabilité. `restic-metrics.nu` porte le commentaire explicite : *« `RESTIC_METRICS_DIR` n'est qu'un seam de test : l'unité laisse le défaut »*. Le seam est là, personne ne s'en sert. Deux étages :

- **`overseer`** avec des templates de tâches déclarés en nix : une tâche « `nu-check` sur tous les `.nu` », et une tâche « exécute ce `.nu` avec `RESTIC_METRICS_DIR` sur un tmpdir, puis diffe le `.prom` produit contre un golden ».
- **Mieux : remonter ça dans `modules/flake/checks.nix`**, pour que Nushell soit couvert comme Rust l'est déjà via `checks.homelab-tools`. La tâche overseer devient alors la boucle rapide qui lance la même chose.

Ça ferme un trou réel. Aujourd'hui une erreur de syntaxe dans un `.nu` passe `nix flake check` et n'échoue qu'à l'exécution dans une unité systemd sur hyper. Et comme `restic-metrics.nu` est appelé *après* un backup réussi, avec pour contrat « seule l'écriture du fichier peut faire échouer l'appelant », l'erreur est silencieuse jusqu'à ce que tu regardes Grafana.

## Refactor

Point de départ

Telescope avec 12 keymaps, `trouble`, `actions-preview`. Pas de surround, pas de recherche-remplacement structurée, pas d'outline, pas de motion. Classé par ce que ton repo rend réellement utile :

1 · Fort

### `grug-far` — recherche-remplacement adossée à ripgrep

Dans un buffer, avec `showReplaceDiff = true` et `engine = "ripgrep"` (tu installes déjà `pkgs.ripgrep`, `telescope.nix:13`). Ton repo est exactement le cas d'usage : les renommages trans-modules. Retirer l'oracle bash ntfy (`_ntfy.nix` + `checks.ntfy-parity`, commit `f2fc8d7`), décommissionner rustfs/barman — ce sont des opérations qui touchent `.nix`, `.nu`, `.rs` et `docs/` en même temps. Aujourd'hui : `rg` dans un terminal, puis éditer fichier par fichier. Là : le motif, tous les matches avec le diff de remplacement en direct, exclusion inline, apply.

2 · Fort

### `inc-rename` — rename LSP avec aperçu direct

Tous les sites d'appel se mettent à jour pendant que tu tapes le nouveau nom. Sur un crate avec `lib.rs`, 6 modules et 5 fichiers de tests qui référencent les mêmes symboles, c'est la différence entre un renommage confiant et un renommage espéré.

3 · Bon

### `refactoring` — le catalogue de Fowler

Extract function, extract variable, inline variable, extract block, en treesitter. Avec `enableTelescope = true`, la sélection passe par le `telescope-ui-select` que tu actives déjà (`telescope.nix:17-18`) : ça se branche sur tes réflexes. `freeleech/score.rs` et `freeleech/candidates.rs` ont exactement la forme « cette closure veut devenir une fonction nommée ».

Limite honnête : rien pour `nu`, et le support Rust est correct sans être parfait — c'est une transformation treesitter, pas rust-analyzer. Pour un renommage, utilise le LSP (point 2).

4 · Confort

### `treesj`, `flash`, `aerial` ou `navbuddy`

`treesj` : split/join structurel, un keymap pour basculer entre la forme une-ligne et la forme éclatée. Petit, mais sollicité en permanence en nix. `flash` : motion de saut, améliore aussi `f`/`t` et la sélection treesitter. `navbuddy` : vue en colonnes de l'arbre de symboles, avec rename depuis la vue — sur `tests/common/mod.rs` et ses `impl` imbriqués, ça remplace le scroll.

5 · Spécifique

### `jj-nvim` — piloter jj depuis l'éditeur

nixvim le package (« Drive Jujutsu VCS from Neovim »), avec `dependencies = [ "jujutsu" ]` donc jj est tiré automatiquement. Options notables : `picker.snacks`, `diff.backend = "codediff"`, et surtout `cmd.describe.editor.type = "buffer"`, qui ouvre le message de `jj describe` dans un buffer au lieu de relancer `$EDITOR` dans nvim.

Vu que ta convention `AGENTS.md` fait *proposer* le message de commit par l'agent sans qu'il committe, écrire le describe dans un buffer à côté du diff est le workflow aligné.

À écarter

`spectre` (grug-far le remplace), `nvim-surround` contre `mini-surround` (choisis-en un, les deux vont), et `treesitter-refactor` que tu as déjà à `enable = false` (`treesitter.nix:16-17`) — laisse-le éteint, LSP et treesitter-textobjects le couvrent.

## Le plan par lots

Ordre

L'ordre compte : chaque lot réduit le risque du suivant. Le lot 0 en particulier n'est pas optionnel — c'est lui qui transforme « rebuild darwin pour tester un plugin » en « `nix run`, deux secondes », et c'est la seule façon raisonnable de concevoir une interface (lot B) ou de câbler le `settings` freeform de snacks.

0

### Le bac à sable

≈ 1 h

Déclarer un `nixvimConfiguration` standalone dans le flake, exposé en `packages.nvim`. Il vit **à côté** de ta config NvChad actuelle, sans l'affecter.

**Critère de sortie** `nix run .#nvim` ouvre un éditeur, et une modification de module est visible en quelques secondes.

A

### Parité fonctionnelle

≈ 2–3 h

Tout le tableau du §02 : les 4 serveurs LSP manquants, **plus `nushell`** ; les réglages fins (clippy, inlay hints TS, root markers Angular, filetypes Tailwind) ; `crates` et ses 6 keymaps, `render-markdown`, `gitsigns`, `which-key` ; les formatters manquants ; les deux autocmd d'imports et le keymap `cargo fix` ; la grammaire treesitter `nu` avec `languageRegister` et `extraPlugins`. Au passage : implémenter la base de la refonte des keymaps (§Refonte) — groupes which-key, préfixes `f`/`s`, crates déplacés sur `p`, `cargo fix` sur `cF` (la collision `<leader>ca` entre crates et actions-preview disparaît par construction), et activer `clipboard.providers.pbcopy` sur darwin.

Au passage : déplacer le Lua non trivial dans de vrais fichiers via l'option `files` ou `builtins.readFile`, pour conserver `stylua` et `lua_ls` dessus — ton `.stylua.toml` reste utile.

**Critère de sortie** `nix run .#nvim` ouvre `homelab-tools` et un `.nu` avec LSP complet des deux côtés ; `nix flake check` passe.

B

### L'interface

≈ 3–4 h poste principal

La pile du §03, ajoutée **un élément à la fois** dans le bac à sable — obligatoire pour snacks, dont la majorité des sous-modules passe par un `settings` freeform non validé à l'évaluation. Thème, statusline sans branche, tabline, dashboard, notifier, statuscolumn, indent, folds, which-key.

`noice` en dernier : c'est le plus visible, et aussi le plus susceptible d'entrer en conflit avec le reste.

**Critère de sortie** subjectif, et c'est normal — tu la trouves jolie et tu sais où tout est sans réfléchir.

C

### La bascule sur m4

≈ 2 h

- Exposer `flake.modules.darwin.neovim` — en réalité **réassigner les 9 sous-modules** sur les deux classes (ou refactorer en liste partagée) et importer `nixDarwinModules.nixvim` comme wrapper darwin ; puis l'ajouter à `hosts/m4/configuration.nix:6`
- **Rendre l'expression nixd class-aware** : `lsp.nix:82` utilise `nixosConfigurations.${hostName}.options` ; sur m4 il faut viser `darwinConfigurations.${hostName}.options` (brancher sur `pkgs.stdenv.isDarwin` plutôt qu'une chaîne en dur)
- Retirer `pkgs.neovim` de `darwin.nix:48` (le wrapper nixvim le remplace) ainsi que `pkgs.nixd:49`, redondant — nixvim embarque déjà nixd pour `lsp.servers.nixd`
- Adapter le keymap rebuild : `keymaps.nix` lance `nh os switch` (NixOS) ; sur m4, `sudo darwin-rebuild switch --flake .#m4` (déjà class-aware dans la refonte)
- Fournir des stubs (`networking.hostName`, `constants`) ou exclure le sous-module `nix` de `lsp.nix` pour que le bac à sable standalone (lot 0) puisse évaluer la même liste de modules
- Nettoyer le `source $MYVIMRC` du keymap de rebuild (`keymaps.nix:21-27`), devenu sans objet
- Archiver `~/.config/nvim` — **sans le supprimer** : le wrapper l'ignore déjà (voir §01), et il reste ton filet

**Critère de sortie** `nvim` sur m4 est celui du flake ; `darwin-rebuild --rollback` ramène l'ancien état, éditeur compris.

D

### Profils par hôte

≈ 1 h

Aujourd'hui hyper et sonicmaster tirent `angularls`, `tailwindcss`, `ts_ls` et `emmet_ls` — ce qui n'a aucun sens sur un serveur. Séparer en `neovim-lite` (nix, bash, yaml, nushell) et `neovim-full` (m4). Ton `lsp.nix` a déjà la bonne forme : des attrs nommés `angular`, `rust`, `ts`… il ne manque que les options pour choisir.

**Critère de sortie** la closure de hyper diminue, `nix flake check` passe toujours sur les trois hôtes.

E

### Les nouveaux usages

incrémental

Plus un lot qu'une file d'attente — chaque entrée est indépendante, à prendre quand l'envie ou le besoin vient. Ordre de valeur décroissante :

1. **Checks Nushell dans le flake** (`nu-check` + golden `.prom`) — ferme un trou réel, indépendant de nvim
2. **Debug et tests Rust** — `rustaceanvim`, ou `dap` + `dap-lldb` + `neotest`
3. **Refactor** — `grug-far` et `inc-rename` d'abord, le reste ensuite
4. **Agents** — `opencode` sur un profil lecture seule
5. **`jj-nvim`**
6. Éventuellement `snacks.picker` à la place de telescope (voir §08)

**Critère de sortie** aucun — c'est le lot qui ne se termine pas.

## Refonte des keymaps

Objectif : **un préfixe = un domaine, jamais deux**. Convention LazyVim (`f` = fichiers, `s` = recherche), la plus répandue et donc la plus documentée ; les groupes sont déclarés dans which-key ; les maps non-leader reprennent les standards Neovim 0.12 (les `grn`/`gra`/`gri`/`grt`/`gO` sont déjà natifs, ne pas les redéclarer).

Décisions actées : convention LazyVim `f`/`s` ; crates déplacés sur `p` ; rebuild sur `rr` ; niveau standard complet (flash, oil, motions `]`/`[`).

### Taxonomie

| Préfixe | Domaine | Bindings |
| --- | --- | --- |
| `f` | Fichiers | `<leader><space>` files · `ff` files · `fa` tout (hidden, no-ignore) · `fr` récents · `fb` buffers · `fh` aide · `fk` keymaps · `fm` marks · `fM` man |
| `s` | Recherche | `sg` grep projet · `sw` mot sous curseur · `sb` buffer courant · `ss`/`sS` symboles doc/workspace · `sr` références · `sR` grug-far · `sd` diagnostics · `sn` notifications · `st` TODO |
| `g` | Git | `gs` status · `gc` commits · `gf` historique fichier · `gb` branches · `ghs`/`ghr`/`ghp`/`ghb`/`ghd` hunks |
| `j` | Jujutsu | `jd` describe (buffer) · `jn` new · `js` squash · `je` edit · `jb` bookmark · `jl` log · `jr` rebase · `ju` undo |
| `c` | Code | `ca` action · `cr` rename · `cf` format · `co` organize imports · `cR` refactoring · `cF` cargo fix |
| `p` | Paquets | `pv`/`pf`/`pd`/`pu`/`pU`/`pa` (crates, ex-`c*`) |
| `d` | Debug | `db`/`dB` breakpoints · `dc` · `di`/`do`/`dO` · `dT` debug test (cursor) · `dl` · `dr` REPL · `du` UI |
| `t` | Tests | `tt` nearest · `tT` fichier · `ta` tous · `ts` summary · `to` output · `tS` stop |
| `r` | Run/Rebuild | `rr` rebuild nix (class-aware) · `rt`/`ro`/`rl` overseer |
| `x` | Diagnostics | `xx`/`xX` trouble · `xs` symboles · `xr` LSP · `xq` quickfix · `xl` loclist |
| `b` | Buffers | `bb` switch · `bd` close · `bo` fermer les autres (＋ `<Tab>`/`<S-tab>` bufferline) |
| `u` | UI | `ut` transparent · `uC` colorschemes · `un`/`ur` numéros · `uw`/`us`/`uz`/`ud`/`uf` |
| `a` | IA | `aa` opencode · `ap` prompts déclaratifs · `ar` review (profil lecture seule) · `ac` claude-code |
| direct | Explorateur/Fichier | `<leader>e` arbre · `-` oil · `w`/`wq`/`q` · `<leader>/` commentaire · `<C-/>` terminal |

Non-leader : `gd` définition, `gD` déclaration, `K` hover, `cr` rename (buffer-local LSP), `]d`/`[d` diagnostics, `]c`/`[c` hunks, `<C-hjkl>` fenêtres, `<Esc>` nohl, `gc`/`gcc`, `zR`/`zM`/`zK` (ufo), `s`/`S` flash (lot E), `jk`/`kj`.

### Migration depuis l'existant

| Ancien | Nouveau |
| --- | --- |
| NvChad `ff`/`fa`/`fw`/`fb`/`fh`/`fo`/`fz` | `ff`/`fa`/`sg`/`fb`/`fh`/`fr`/`sb` |
| NvChad `gt`/`cm`/`ma`/`pt` | `gs`/`gc`/`fm`/abandonné |
| NvChad `th`/`tt` | `uC`/`ut` |
| NvChad `ch`/`cs` (cheatsheet) | which-key (`<leader>` puis explorer) |
| NvChad `n`/`rn` (numéros) | `un`/`ur` |
| NvChad `fm` (format) | `cf` |
| NvChad `x` (close buffer) | `bd` |
| NvChad `b` (nouveau buffer), `h`/`v`/`<A-*>` (terminaux), `wa`/`wr`/`wl`, `ra`, `ds` | abandonnés (zellij/which-key/oil couvrent) |
| Module nixvim `sf`/`so`/`ss`/`sb`/`sk`/`sr`/`sm` | `ff`/`fr`/`sg`/`fb`/`fk`/`sr`/`fM` |
| Module `<leader>d` (diagnostics) | `sd` (picker) et `xx` (trouble) |
| Module `sd`/`sa`/`sD` (defs/actions/type defs) | `gd`/`ca`/`grt` (natif) |
| Module `<leader>nrs` | `rr` |
| Module `<leader><leader>d`/`u` (pagination) | abandonné (`<C-d>`/`<C-u>` natifs) |
| Perso `rfi` | `cF` |
| Perso crates `cv`/`cf`/`cd`/`cu`/`cU`/`ca` | `pv`/`pf`/`pd`/`pu`/`pU`/`pa` |
| Perso `tt`, `rfi`, `;`, `w`, `q`, `jk`/`kj` | `ut`, `cF`, `;` conservé, `w`/`q` conservés, `jk`/`kj` conservés |

### Câblage nixvim

- Maps globales dans `keymaps.nix` ; groupes which-key dans `plugins.which-key.settings.spec` (option vérifiée) ; LSP dans `lsp.keymaps` (buffer-local `LspAttach`, option vérifiée) ; pickers dans `plugins.telescope.keymaps` (seul `fa` — `no_ignore`/`hidden` — passe par une map brute, l'option `keymaps` de telescope n'acceptant que le nom de l'action).
- Par plugin via `plugins.*.keymaps` (`gitsigns`, `dap`, `neotest`) ; les préfixes `p`/`d`/`t`/`r`/`u`/`g`/`j`/`a`/`sR` sont **réservés** : chaque lot E remplit son groupe sans jamais déplacer les autres.
- `rr` class-aware : `nh os switch` sur Linux, `sudo darwin-rebuild switch --flake .#m4` sur darwin (via `pkgs.stdenv.isDarwin`).

### Phasage

Le schéma est figé ici. Le **lot A** implémente la base (globales, LSP, telescope, groupes which-key, ports NvChad, `cF`, `rr`) ; le **lot B** ajoute `u*` avec les plugins d'interface (transparence, colorschemes, zen) ; le **lot E** remplit `g`/`j`/`p`/`d`/`t`/`r`/`a`/`sR` plugin par plugin. La vérification est un tour de which-key par groupe dans le bac à sable (`nix run`), plus un `:map <leader>` sans doublon.

## Décisions à prendre

#### Décision 1 — thème

`tokyonight` et `catppuccin` (`flavour = "mocha"`) sont **déjà déclarés** dans `nixvim/default.nix:13-19`, juste à `enable = false`, et c'est `vscode` qui est actif. Attention : l'option réellement posée aujourd'hui est `settings.light_style = "night"`, pas `style = "night"` — activer tel quel donnerait le style sombre par défaut, pas `night`. Il faut écrire `settings.style = "night"`. Si aucun des deux ne te convainc après essai dans le bac à sable, `kanagawa`, `rose-pine`, `cyberdream` et `oxocarbon` sont packagés (33 colorschemes au total). `bearded-arc`, ton thème NvChad actuel, n'y est pas.

**Recommandation :** tokyonight `night`, parce qu'il est déjà là et que ses `styles.*` déclaratifs couvrent ton habitude de transparence.

#### Décision 2 — telescope ou `snacks.picker` ?

snacks.picker est plus rapide et unifie l'UI avec le reste de snacks, qu'on ajoute de toute façon. Mais telescope a 12 keymaps déjà déclarés et dans tes réflexes, l'extension `ui-select` câblée, et `refactoring.enableTelescope` *assert* sur `plugins.telescope.enable`.

**Recommandation :** garder telescope pour les lots A–D, et traiter snacks.picker comme une expérimentation du lot E. Ça garde la migration concentrée sur l'interface qui te manque vraiment, au lieu de changer deux choses à la fois.

#### Décision 3 — `rustaceanvim` ou `rust_analyzer` via `lsp.servers` ?

Mutuellement exclusifs. rustaceanvim est le meilleur défaut sur un repo à dominante Rust, mais déplace ton `check.command = "clippy"` et change la façon dont rust-analyzer est démarré. À trancher au lot E2, pas avant — le lot A garde `lsp.servers.rust_analyzer` tel quel.

#### Décision 4 — `neo-tree`, `oil`, ou les deux ?

**Recommandation :** les deux au lot B (`neo-tree` reste sur `<leader>e`, oil arrive sur un nouveau mapping), puis décider après deux semaines d'usage réel. Le principe 3 dit qu'oil devrait gagner, mais autant le vérifier plutôt que le postuler.

## Risques & filets

| Risque | Réalité | Filet |
| --- | --- | --- |
| Perte de l'éditeur de travail pendant la migration | écarté par construction | les lots 0–B ne touchent pas `~/.config/nvim` ; au lot C le wrapper l'ignore sans le supprimer ; rollback = génération darwin précédente |
| `settings` freeform de snacks : fautes de frappe non détectées à l'eval | réel | un sous-module à la fois dans le bac à sable ; c'est la raison d'être du lot 0 |
| nixd évalue tout le flake pour la complétion d'options | réel — c'est le prix de la fonctionnalité | `builtins.getFlake` sur un gros flake rend l'ouverture d'un `.nix` lente au premier appel. À mesurer au lot A ; si c'est insupportable, restreindre les expressions `options.*` de `lsp.nix` |
| Agent déclenché au keymap avec `permission.edit = "allow"` | réel | profil lecture seule dédié à l'éditeur (§04) |
| `noice` entre en conflit avec le reste de l'UI | fréquent | ajouté en dernier au lot B, retrait trivial |
| `vim.lsp.buf.execute_command` déprécié | mineur | `lsp.nix:68` l'utilise encore ; la fonction existe toujours en 0.12.5 (vérifié), mais la remplacer par un `buf_request_sync` comme tu l'as déjà fait côté NvChad |
| Input nixvim en retard | cosmétique | le lock a environ un mois de retard sur l'upstream ; bumper avant de commencer |

## Annexe : provenance

Méthode

Tout ce qui est affirmé ici a été vérifié soit dans ton repo, soit dans la source de l'input nixvim épinglé (`rev 41844750`), soit par exécution. Les références permettent de recontrôler.

| Affirmation | Source |
| --- | --- |
| nvim de m4 vient de nix | `modules/features/system/darwin.nix:48` ; `which nvim` |
| nixpkgs épinglé = neovim 0.12.5 | `nix eval inputs.nixpkgs…neovim.version` |
| 31 plugins lazy, mason configuré (lazy) | `~/.config/nvim/lazy-lock.json`, `lua/plugins/init.lua` |
| `nixDarwinModules` / `homeModules` exposés | `nix eval` sur `inputs.nixvim` |
| 459 plugins packagés dans nixvim | `plugins/by-name/` |
| Dépôt jj colocalisé, HEAD détaché | `jj root` ; `git rev-parse --abbrev-ref HEAD` → `HEAD` |
| Wrapper neutralise `~/.config/nvim` | `modules/top-level/output.nix:87-97, 338-352, 425-437` |
| LSP nushell packagé | `modules/lsp/servers/packages.nix:425` — `nushell = "nushell"` |
| Nushell = exemple canonique de grammaire | doc de l'option `plugins.treesitter.grammarPackages` |
| Configs Rust de `dap-lldb` | `plugins/by-name/dap-lldb/default.nix` — bloc `rust-config` |
| Adaptateur neotest `rust` ; pas de `nu` | `plugins/by-name/neotest/adapters-list.nix` |
| `opencode` dépend du paquet `opencode` | `plugins/by-name/opencode/default.nix` |
| snacks : 5 sous-modules typés seulement | `plugins/by-name/snacks/default.nix:14,42,144,153,202` |
| `refactoring` assert sur telescope | `plugins/by-name/refactoring/default.nix` |
| 8 fichiers `.nu`, zéro test, zéro LSP | `glob` sur `modules/`, `modules/flake/checks.nix` |
| 5 fichiers de tests Rust + stub HTTP | `modules/features/tools/homelab-tools/tests/` |
| `cargo test` tourne dans `nix flake check` | `homelab-tools.nix` — `checks.homelab-tools` |

Compte rendu établi le 4 octobre 2026, sur l'état du dépôt à `c06ab54`.

Les estimations d'effort supposent que tu connais déjà le système de modules nix — ce que le repo démontre. Le lot B est le seul dont la durée dépend surtout de ton goût, pas de la technique.
