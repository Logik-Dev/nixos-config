_:
let

  flake.modules.generic.nixvim.imports = [ keymaps ];

  keymap = mode: desc: key: action: {
    inherit action key mode;
    options = {
      inherit desc;
      silent = false;
    };
  };

  normal =
    desc: key: action:
    keymap [ "n" ] desc key action;

  visual =
    desc: key: action:
    keymap [ "v" ] desc key action;

  insert =
    desc: key: action:
    keymap [ "i" ] desc key action;

  keymaps =
    { pkgs, ... }:
    let
      # `rr` est class-aware : le module est partagé par les trois hôtes.
      rebuildCommand =
        if pkgs.stdenv.hostPlatform.isDarwin then
          "sudo darwin-rebuild switch --flake .#m4"
        else
          "nh os switch";

      rebuild = ''<Cmd>lua require("config.rebuild").run("${rebuildCommand}")<CR>'';

      cargoFix = ''<Cmd>lua require("config.cargo-fix").run()<CR>'';

      crates = fn: ''<Cmd>lua require("crates").${fn}()<CR>'';

      organizeImports = ''
        <Cmd>lua
        vim.lsp.buf.code_action({
          apply = true,
          context = {
            only = { "source.organizeImports" },
            diagnostics = {},
          },
        })
      '';
    in
    {
      keymaps = [
        # Fichier
        (normal "Save" "<leader>w" "<Cmd>w<CR>")
        (normal "Save and quit" "<leader>wq" "<Cmd>wq<CR>")
        (normal "Quit" "<leader>q" "<Cmd>q<CR>")
        (normal "Save (Ctrl-S)" "<C-s>" "<Cmd>w<CR>")

        # Fenêtres et confort
        (normal "Clear search highlight" "<Esc>" "<Cmd>noh<CR>")
        (normal "Window left" "<C-h>" "<C-w>h")
        (normal "Window down" "<C-j>" "<C-w>j")
        (normal "Window up" "<C-k>" "<C-w>k")
        (normal "Window right" "<C-l>" "<C-w>l")

        # Explorateur (les finders f* vivent dans picker.nix)
        (normal "Toggle file tree" "<leader>e" "<Cmd>Neotree toggle<CR>")

        # Jujutsu
        (normal "Describe (buffer)" "<leader>jd" "<Cmd>J describe<CR>")
        (normal "New change" "<leader>jn" "<Cmd>J new<CR>")
        (normal "Squash" "<leader>js" "<Cmd>J squash<CR>")
        (normal "Edit change" "<leader>je" "<Cmd>J edit<CR>")
        (normal "Bookmark" "<leader>jb" "<Cmd>J bookmark<CR>")
        (normal "Log" "<leader>jl" "<Cmd>J log<CR>")
        (normal "Rebase" "<leader>jr" "<Cmd>J rebase<CR>")
        (normal "Undo" "<leader>ju" "<Cmd>J undo<CR>")

        # Recherche-remplacement (grug-far)
        (normal "Search and replace (grug-far)" "<leader>sR" "<Cmd>GrugFar<CR>")

        # Code
        (normal "Code action preview" "<leader>ca" ":lua require('actions-preview').code_actions()<CR>")
        (normal "Format buffer" "<leader>cf"
          ''<Cmd>lua require("conform").format({ async = true, lsp_format = "fallback" })<CR>''
        )
        (normal "Organize imports" "<leader>co" organizeImports)
        (normal "Cargo fix (unused imports)" "<leader>cF" cargoFix)
        (normal "Refactor (menu)" "<leader>cR" ''<Cmd>lua require("refactoring").select_refactor()<CR>'')
        (visual "Refactor (selection)" "<leader>cR"
          ''<Cmd>lua require("refactoring").select_refactor()<CR>''
        )
        (normal "Toggle split/join block" "<leader>cT" ''<Cmd>lua require("treesj").toggle()<CR>'')
        (normal "Split block" "<leader>cS" ''<Cmd>lua require("treesj").split()<CR>'')
        (normal "Join block" "<leader>cJ" ''<Cmd>lua require("treesj").join()<CR>'')

        # Paquets (crates.nvim)
        (normal "Crates: versions" "<leader>pv" (crates "show_versions_popup"))
        (normal "Crates: features" "<leader>pf" (crates "show_features_popup"))
        (normal "Crates: dependencies" "<leader>pd" (crates "show_dependencies_popup"))
        (normal "Crates: update crate" "<leader>pu" (crates "update_crate"))
        (normal "Crates: upgrade crate" "<leader>pU" (crates "upgrade_crate"))
        (normal "Crates: update all" "<leader>pa" (crates "update_all_crates"))

        # Git (gitsigns)
        (normal "Next git hunk" "]c" ''<Cmd>lua require("gitsigns").next_hunk()<CR>'')
        (normal "Previous git hunk" "[c" ''<Cmd>lua require("gitsigns").prev_hunk()<CR>'')

        # Run
        (normal "Nix rebuild" "<leader>rr" rebuild)

        # Buffers
        (normal "Other buffer" "<leader>bb" "<Cmd>b#<CR>")
        (normal "Delete buffer" "<leader>bd" "<Cmd>bdelete<CR>")
        (normal "Close other buffers" "<leader>bo" "<Cmd>BufferLineCloseOthers<CR>")
        (normal "Next buffer" "<Tab>" "<Cmd>BufferLineCycleNext<CR>")
        (normal "Previous buffer" "<S-Tab>" "<Cmd>BufferLineCyclePrev<CR>")

        # UI (lot B)
        (normal "Toggle transparency" "<leader>ut" "<Cmd>TransparentToggle<CR>")
        (normal "Colorschemes" "<leader>uC" "<Cmd>lua Snacks.picker.colorschemes()<CR>")
        (normal "Toggle line numbers" "<leader>un" "<Cmd>lua vim.wo.number = not vim.wo.number<CR>")
        (normal "Toggle relative numbers" "<leader>ur"
          "<Cmd>lua vim.wo.relativenumber = not vim.wo.relativenumber<CR>"
        )
        (normal "Toggle wrap" "<leader>uw" "<Cmd>lua vim.wo.wrap = not vim.wo.wrap<CR>")
        (normal "Toggle spell" "<leader>us" "<Cmd>lua vim.wo.spell = not vim.wo.spell<CR>")
        (normal "Toggle zen mode" "<leader>uz" "<Cmd>ZenMode<CR>")
        (normal "Toggle diagnostics" "<leader>ud"
          "<Cmd>lua vim.diagnostic.enable(not vim.diagnostic.is_enabled())<CR>"
        )
        (normal "Toggle format on save" "<leader>uf" ''<Cmd>lua require("config.format").toggle()<CR>'')

        # Motions (flash)
        (normal "Flash jump" "s" ''<Cmd>lua require("flash").jump()<CR>'')
        (normal "Flash treesitter" "S" ''<Cmd>lua require("flash").treesitter()<CR>'')

        # Replis (nvim-ufo)
        (normal "Open all folds" "zR" ''<Cmd>lua require("ufo").openAllFolds()<CR>'')
        (normal "Close all folds" "zM" ''<Cmd>lua require("ufo").closeAllFolds()<CR>'')
        (normal "Peek fold" "zK"
          ''<Cmd>lua if not require("ufo").peekFoldedLinesUnderCursor() then vim.lsp.buf.hover() end<CR>''
        )

        # Explorateur (oil)
        (normal "Parent directory (oil)" "-" ''<Cmd>lua require("oil").open()<CR>'')

        # Diagnostics
        (normal "Next diagnostic" "]d" "<Cmd>lua vim.diagnostic.jump({ count = 1, float = true })<CR>")
        (normal "Previous diagnostic" "[d" "<Cmd>lua vim.diagnostic.jump({ count = -1, float = true })<CR>")

        # Trouble
        (normal "Diagnostics (workspace)" "<leader>xx" "<Cmd>Trouble diagnostics toggle<CR>")
        (normal "Diagnostics (buffer)" "<leader>xX" "<Cmd>Trouble diagnostics toggle filter.buf=0<CR>")
        (normal "Symbols" "<leader>xs" "<Cmd>Trouble symbols toggle<CR>")
        (normal "LSP definitions/references" "<leader>xr" "<Cmd>Trouble lsp toggle focus=false<CR>")
        (normal "Quickfix" "<leader>xq" "<Cmd>Trouble qflist toggle<CR>")
        (normal "Location list" "<leader>xl" "<Cmd>Trouble loclist toggle<CR>")

        # Commentaires et insertion
        (normal "Toggle comment" "<leader>/"
          ''<Cmd>lua require("Comment.api").toggle.linewise.current()<CR>''
        )
        (visual "Toggle comment" "<leader>/"
          ''<Esc><Cmd>lua require("Comment.api").toggle.linewise(vim.fn.visualmode())<CR>''
        )
        (insert "Escape" "jk" "<Esc>")
        (insert "Escape" "kj" "<Esc>")
      ];

      # Préfixes réservés (lots A/B/E) : chaque lot remplit son groupe sans
      # déplacer les autres.
      plugins.which-key.settings.spec = [
        {
          __unkeyed-1 = "<leader>a";
          group = "AI";
        }
        {
          __unkeyed-1 = "<leader>b";
          group = "Buffers";
        }
        {
          __unkeyed-1 = "<leader>c";
          group = "Code";
        }
        {
          __unkeyed-1 = "<leader>d";
          group = "Debug";
        }
        {
          __unkeyed-1 = "<leader>f";
          group = "Find";
        }
        {
          __unkeyed-1 = "<leader>g";
          group = "Git";
        }
        {
          __unkeyed-1 = "<leader>j";
          group = "Jujutsu";
        }
        {
          __unkeyed-1 = "<leader>p";
          group = "Packages";
        }
        {
          __unkeyed-1 = "<leader>r";
          group = "Run";
        }
        {
          __unkeyed-1 = "<leader>s";
          group = "Search";
        }
        {
          __unkeyed-1 = "<leader>t";
          group = "Tests";
        }
        {
          __unkeyed-1 = "<leader>u";
          group = "UI";
        }
        {
          __unkeyed-1 = "<leader>x";
          group = "Diagnostics";
        }
      ];
    };
in
{
  inherit flake;
}
