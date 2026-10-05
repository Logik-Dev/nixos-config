_:
let

  flake.modules.generic.nixvim.imports = [ plugins ];

  plugins =
    { pkgs, ... }:
    let
      # Conflit upstream : `refactoring-nvim` dépend d'`async.nvim`, qui fournit
      # le module `async` (API `async.wrap`/`async.run`), alors que `nvim-ufo`
      # requiert le module `async` de `promise-async` (callable). Dès
      # qu'async.nvim passe devant dans le runtimepath — l'ordre des
      # `pack/start` n'est pas garanti — ufo meurt sur « attempt to call upvalue
      # 'async' (a table value) ». On expose donc le module public d'async.nvim
      # sous `async_nvim` et on repointe refactoring dessus.
      async-nvim-namespaced = pkgs.vimPlugins.async-nvim.overrideAttrs (old: {
        postPatch = (old.postPatch or "") + ''
          mv lua/async.lua lua/async_nvim.lua
          substituteInPlace lua/async/misc.lua \
            --replace-fail "require('async')" "require('async_nvim')"
        '';
      });

      refactoring-namespaced = pkgs.vimPlugins.refactoring-nvim.overrideAttrs (old: {
        dependencies = [ async-nvim-namespaced ];
        postPatch = (old.postPatch or "") + ''
          find lua -name '*.lua' | while read -r f; do
            substituteInPlace "$f" --replace 'require "async"' 'require "async_nvim"'
          done
        '';
      });
    in
    {
      plugins = {
        emmet.enable = true;
        tiny-inline-diagnostic.enable = true;
        trouble.enable = true;
        nui.enable = true;
        web-devicons.enable = true;
        web-devicons.autoLoad = true;
        which-key.enable = true;
        neo-tree.enable = true;
        otter.enable = true;
        comment.enable = true;
        nvim-autopairs.enable = true;
        render-markdown.enable = true;
        gitsigns.enable = true;

        # Refactor : recherche-remplacement (ripgrep, diff de remplacement) et
        # renommage LSP avec aperçu direct (buffer de saisie snacks).
        grug-far = {
          enable = true;
          settings = {
            engine = "ripgrep";
            engines.ripgrep.showReplaceDiff = true;
          };
        };
        inc-rename = {
          enable = true;
          settings.input_buffer_type = "snacks";
        };

        # Refactor résiduel (lot E3) : catalogue Fowler en treesitter
        # (`refactoring`), bascule compact/éclaté d'un bloc (`treesj`), motions
        # de saut (`flash`). `refactoring` sélectionne via `vim.ui.select` —
        # snacks.picker depuis la bascule de `picker.nix`.
        refactoring = {
          enable = true;
          package = refactoring-namespaced;
        };
        treesj = {
          enable = true;
          # Défauts `<leader>m`/`<leader>j`/`<leader>s` : collisions avec les
          # groupes Jujutsu et Search de la taxonomie.
          settings.use_default_keymaps = false;
        };
        flash = {
          enable = true;
          # `/` et `?` affichent les labels de saut (comme le mode char sur f/t).
          settings.modes.search.enabled = true;
        };

        # Jujutsu : describe en buffer (à côté du diff), log, squash, undo…
        # `codediff` est le backend de diff choisi ; `jujutsu` arrive par les
        # dépendances du module.
        jj = {
          enable = true;
          settings = {
            picker.snacks = { };
            diff.backend = "codediff";
            cmd.describe.editor.type = "buffer";
          };
        };
        codediff.enable = true;

        crates = {
          enable = true;
          settings = {
            lsp = {
              enabled = true;
              actions = true;
              completion = true;
              hover = true;
            };
          };
        };
        neo-tree.settings = {
          window.mappings = {
            l = "open";
            h = "close_node";
            "<space>" = "none";

          };
        };

      };
    };
in
{

  inherit flake;
}
