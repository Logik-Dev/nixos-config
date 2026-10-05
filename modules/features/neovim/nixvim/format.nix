_:
let

  flake.modules.generic.nixvim.imports = [ conform ];

  conform =
    { lib, pkgs, ... }:
    {
      extraPackages = [
        pkgs.prettier
        pkgs.rustfmt
        pkgs.stylua
      ];
      plugins.conform-nvim = {
        enable = true;
        settings = {
          formatters_by_ft = {
            nix = [ "nixfmt" ];
            lua = [ "stylua" ];
            rust = [ "rustfmt" ];
            javascript = [ "prettier" ];
            javascriptreact = [ "prettier" ];
            typescript = [ "prettier" ];
            typescriptreact = [ "prettier" ];
            vue = [ "prettier" ];
            css = [ "prettier" ];
            scss = [ "prettier" ];
            less = [ "prettier" ];
            html = [ "prettier" ];
            json = [ "prettier" ];
            jsonc = [ "prettier" ];
            yaml = [ "prettier" ];
            markdown = [ "prettier" ];
            graphql = [ "prettier" ];
          };
          formatters.nixfmt.command = lib.getExe pkgs.nixfmt;
          # Bascule par `<leader>uf` (`config.format.toggle`) : le flag global
          # vit dans `vim.g.disable_autoformat`.
          format_on_save = ''
            function(bufnr)
              if vim.g.disable_autoformat or vim.b[bufnr].disable_autoformat then
                return
              end
              return { lsp_format = "fallback", timeout_ms = 500 }
            end
          '';
        };
      };
    };
in
{
  inherit flake;
}
