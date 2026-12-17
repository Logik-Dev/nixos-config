_:
let

  flake.modules.generic.nixvim.imports = [ picker ];

  # Lot E6 (`~/Homelab/corpus/archive/nixvim-sur-m4-plan.md` §08, décision 2 révisée) : snacks.picker
  # remplace telescope. `ui_select` (défaut snacks, posé explicitement) reprend
  # le rôle de `telescope-ui-select` — il alimente notamment `vim.ui.select` de
  # `refactoring`. `todo-comments` 1.5.0 s'enregistre lui-même dans
  # `Snacks.picker.sources` (`todo_comments`), d'où `todo_comments()` sans
  # code custom.
  picker =
    { pkgs, ... }:
    let
      map = key: desc: fn: {
        inherit key;
        action = "<Cmd>lua Snacks.picker.${fn}<CR>";
        mode = "n";
        options.desc = desc;
      };
    in
    {
      # `live grep` et les sources du picker passent par ripgrep.
      extraPackages = [ pkgs.ripgrep ];

      plugins.snacks.settings.picker = {
        enabled = true;
        ui_select = true;
      };

      keymaps = [
        # Fichiers
        (map "<leader><space>" "Find files" "files()")
        (map "<leader>ff" "Find files" "files()")
        (map "<leader>fa" "Find all files (hidden)" "files({ hidden = true, ignored = true })")
        (map "<leader>fr" "Recent files" "recent()")
        (map "<leader>fb" "Buffers" "buffers()")
        (map "<leader>fh" "Help" "help()")
        (map "<leader>fk" "Keymaps" "keymaps()")
        (map "<leader>fm" "Marks" "marks()")
        (map "<leader>fM" "Man pages" "man()")

        # Recherche
        (map "<leader>sg" "Live grep" "grep()")
        (map "<leader>sw" "Grep word" "grep_word()")
        (map "<leader>sb" "Buffer lines" "lines()")
        (map "<leader>ss" "Document symbols" "lsp_symbols()")
        (map "<leader>sS" "Workspace symbols" "lsp_workspace_symbols()")
        (map "<leader>sr" "LSP references" "lsp_references()")
        (map "<leader>sd" "Diagnostics" "diagnostics()")
        (map "<leader>sn" "Notifications" "notifications()")
        (map "<leader>st" "TODO" "todo_comments()")
      ];
    };

in
{
  inherit flake;
}
