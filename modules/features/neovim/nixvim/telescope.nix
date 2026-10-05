let
  flake.modules.nixos.neovim.imports = [ telescope ];

  map = action: desc: {
    inherit action;
    options.desc = "Telescope: ${desc}";
  };

  telescope =
    { pkgs, ... }:
    {

      environment.systemPackages = [ pkgs.ripgrep ];

      programs.nixvim.plugins.telescope = {
        enable = true;
        extensions.ui-select = {
          enable = true;
        };
        settings.defaults.wrap_results = true;
        keymaps = {
          # Find
          "<leader><space>" = map "find_files" "Find files";
          "<leader>ff" = map "find_files" "Find files";
          "<leader>fr" = map "oldfiles" "Recent files";
          "<leader>fb" = map "buffers" "Buffers";
          "<leader>fh" = map "help_tags" "Help";
          "<leader>fk" = map "keymaps" "Keymaps";
          "<leader>fm" = map "marks" "Marks";
          "<leader>fM" = map "man_pages" "Man pages";

          # Search
          "<leader>sg" = map "live_grep" "Live grep";
          "<leader>sw" = map "grep_string" "Grep word";
          "<leader>sb" = map "current_buffer_fuzzy_find" "Buffer";
          "<leader>ss" = map "lsp_document_symbols" "Document symbols";
          "<leader>sS" = map "lsp_dynamic_workspace_symbols" "Workspace symbols";
          "<leader>sr" = map "lsp_references" "LSP references";
          "<leader>sd" = map "diagnostics" "Diagnostics";
        };
      };

    };
in
{
  inherit flake;
}
