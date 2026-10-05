_:
let

  flake.modules.nixos.neovim.imports = [ keymaps ];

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
        if pkgs.stdenv.isDarwin then "sudo darwin-rebuild switch --flake .#m4" else "nh os switch";

      rebuild = ''
        <Cmd>lua
        function rebuild()
          vim.cmd("terminal ${rebuildCommand}")
        end
        rebuild()
      '';

      cargoFix = ''
        <Cmd>lua
        function cargo_fix()
          local root = vim.fn.systemlist("cargo locate-project --workspace --message-format plain 2>/dev/null")[1]
          local cwd = root and vim.fn.fnamemodify(root, ":h") or vim.fn.getcwd()
          vim.notify("cargo fix: running…", vim.log.levels.INFO)
          vim.fn.jobstart({ "cargo", "fix", "--allow-dirty", "--allow-staged" }, {
            cwd = cwd,
            on_exit = function(_, code)
              if code == 0 then
                vim.schedule(function()
                  vim.notify("cargo fix: unused imports removed", vim.log.levels.INFO)
                  vim.cmd("checktime")
                end)
              else
                vim.schedule(function()
                  vim.notify("cargo fix: failed (exit " .. code .. ")", vim.log.levels.ERROR)
                end)
              end
            end,
          })
        end
        cargo_fix()
      '';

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
      programs.nixvim = {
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

          # Explorateur et finders ponctuels
          (normal "Toggle file tree" "<leader>e" "<Cmd>Neotree toggle<CR>")
          (normal "Find all files (hidden)" "<leader>fa"
            ''<Cmd>lua require("telescope.builtin").find_files({ hidden = true, no_ignore = true })<CR>''
          )

          # Code
          (normal "Code action preview" "<leader>ca" ":lua require('actions-preview').code_actions()<CR>")
          (normal "Format buffer" "<leader>cf"
            ''<Cmd>lua require("conform").format({ async = true, lsp_format = "fallback" })<CR>''
          )
          (normal "Organize imports" "<leader>co" organizeImports)
          (normal "Cargo fix (unused imports)" "<leader>cF" cargoFix)

          # Run
          (normal "Nix rebuild" "<leader>rr" rebuild)

          # Buffers
          (normal "Delete buffer" "<leader>bd" "<Cmd>bdelete<CR>")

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
    };
in
{
  inherit flake;
}
