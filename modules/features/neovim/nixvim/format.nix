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
          format_on_save = {
            lsp_format = "fallback";
            timeout_ms = 500;
          };
        };
      };
    };
in
{
  inherit flake;
}
