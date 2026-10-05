_:
let

  flake.modules.generic.nixvim.imports = [ ui ];

  # Lot B (`docs/nixvim-sur-m4-plan.md` §03) : la pile d'interface. Le thème
  # tokyonight `night` remplace vscode ; lualine n'a pas de composant branch
  # (dépôt jj colocalisé en HEAD détaché permanent).
  ui = _: {
    colorschemes.tokyonight = {
      enable = true;
      settings.style = "night";
    };

    plugins = {
      # Remplace base46.toggle_transparency (`<leader>ut`).
      transparent.enable = true;

      lualine = {
        enable = true;
        settings = {
          options = {
            globalstatus = true;
            disabled_filetypes = {
              statusline = [
                "snacks_dashboard"
                "neo-tree"
                "oil"
                "noice"
              ];
              winbar = [
                "snacks_dashboard"
                "neo-tree"
                "oil"
              ];
            };
          };
          sections = {
            lualine_a = [ "mode" ];
            # Pas de `branch` : le dépôt est en HEAD détaché en permanence.
            lualine_b = [ "diagnostics" ];
            lualine_c = [
              {
                __unkeyed-1 = "filename";
                path = 1;
              }
            ];
            lualine_x = [
              "filetype"
              "encoding"
              "fileformat"
            ];
            lualine_y = [ "progress" ];
            lualine_z = [ "location" ];
          };
          inactive_sections = {
            lualine_a = [ ];
            lualine_b = [ ];
            lualine_c = [ "filename" ];
            lualine_x = [ "location" ];
            lualine_y = [ ];
            lualine_z = [ ];
          };
          extensions = [
            "neo-tree"
            "trouble"
          ];
        };
      };

      # Équivalent de la tabufline NvChad.
      bufferline = {
        enable = true;
        settings.options = {
          mode = "buffers";
          always_show_bufferline = false;
          diagnostics = "nvim_lsp";
          offsets = [
            {
              filetype = "neo-tree";
              text = " Explorer";
              text_align = "left";
              separator = true;
            }
          ];
        };
      };

      # Principe 2 : replis sur les attrsets longs. Le LSP passe en principal —
      # nixd annonce `foldingRangeProvider` et renvoie des plis alignés sur les
      # attrs nommés, et rust-analyzer plie `impl`, groupes d'attributs et
      # grappes d'imports sémantiquement là où treesitter s'arrête aux nœuds
      # syntaxiques. Rien à câbler côté serveurs : nvim 0.12 annonce déjà
      # `foldingRange.lineFoldingOnly` dans ses capacités client par défaut
      # (l'option `setupLspCapabilities` d'ufo écrit dans
      # `plugins.lsp.capabilities`, inopérant ici — on utilise `lsp.servers`).
      #
      # `provider_selector` n'accepte que DEUX entrées, un couple
      # {principal, repli} ; une troisième lève une erreur à l'exécution.
      # Et le repli doit être `indent` : c'est le seul fournisseur qui
      # n'échoue jamais. Mettre `treesitter` en dernier fait remonter une
      # UfoFallbackException non rattrapée sur tout buffer sans parser
      # (buffer vide du démarrage, dashboard).
      #
      # Le `nu` est le cas particulier : son LSP n'annonce pas
      # `foldingRangeProvider`, donc treesitter devient le principal et
      # s'appuie sur la grammaire câblée dans treesitter.nix.
      nvim-ufo = {
        enable = true;
        settings.provider_selector = ''
          function(_, filetype, buftype)
            -- Buffers sans fichier (dashboard, terminal, aide) : pas de replis.
            if buftype ~= "" or filetype == "" then
              return ""
            end
            if filetype == "nu" then
              return { "treesitter", "indent" }
            end
            return { "lsp", "indent" }
          end
        '';
      };

      # Principe 2 : breadcrumbs (winbar) LSP/treesitter. Maigre en nix (les
      # document symbols de nixd sont limités), utile en Rust/TS/nu.
      barbecue.enable = true;

      # Principe 3 : l'arborescence est la configuration (`-` l'ouvre).
      oil.enable = true;

      todo-comments.enable = true;

      # `<leader>uz` — ZenMode.
      zen-mode.enable = true;

      # Ajouté en dernier (le plus susceptible d'entrer en conflit) ;
      # snacks.notifier reste le backend de `vim.notify`.
      noice = {
        enable = true;
        settings.notify.enabled = false;
      };
    };
  };

in
{
  inherit flake;
}
