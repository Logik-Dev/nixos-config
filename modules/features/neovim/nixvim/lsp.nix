_:
let
  # Profil « lite » (serveurs) : nix, nushell, bash, yaml, plus le socle
  # commun (keymaps LSP, inlay hints). Les serveurs web/TS, `lua_ls` et
  # `rust_analyzer` vivent dans `lsp-full.nix` (`generic.nixvim-full`),
  # importé par le wrapper `neovim-full` (m4) — lot D.
  flake.modules.generic.nixvim.imports = lsp;

  lsp = [
    bash
    common
    nix
    nushell
    yaml
  ];

  common = {
    lsp.inlayHints.enable = true;
    # Buffer-local, posé sur LspAttach : n'existent que quand un serveur
    # est attaché. Les grn/gra/gri/grt/gO sont natifs depuis Neovim 0.11.
    lsp.keymaps = [
      {
        key = "gd";
        mode = "n";
        lspBufAction = "definition";
        options.desc = "Go to definition";
      }
      {
        key = "gD";
        mode = "n";
        lspBufAction = "declaration";
        options.desc = "Go to declaration";
      }
      {
        key = "K";
        mode = "n";
        lspBufAction = "hover";
        options.desc = "Hover";
      }
      {
        key = "<leader>cr";
        mode = "n";
        action.__raw = ''function() return ":IncRename " .. vim.fn.expand("<cword>") end'';
        options = {
          desc = "Rename symbol (inc-rename)";
          expr = true;
        };
      }
    ];
  };

  bash = {
    lsp.servers.bashls.enable = true;
  };

  nushell = {
    lsp.servers.nushell.enable = true;
  };

  yaml = {
    lsp.servers.yamlls.enable = true;
  };

  # `nixosConfig`/`darwinConfig` sont passés par les wrappers nixvim (args
  # documentés) ; le bac à sable fournit un stub `darwinConfig` par
  # `extraSpecialArgs`.
  nix =
    {
      pkgs,
      nixosConfig ? null,
      darwinConfig ? null,
      ...
    }:
    let
      hostConfig = if pkgs.stdenv.hostPlatform.isDarwin then darwinConfig else nixosConfig;
      hostName = hostConfig.networking.hostName;
      flakePath = hostConfig.constants.users.logikdev.flakeDir;
      osConfigurations =
        if pkgs.stdenv.hostPlatform.isDarwin then "darwinConfigurations" else "nixosConfigurations";
      withHost = opts: ''(builtins.getFlake "${flakePath}").${opts}'';
      osConfig = "${osConfigurations}.${hostName}.options";
      homeManagerConfig = ''homeConfigurations."logikdev@${hostName}".options'';
    in
    {
      plugins.lspconfig.enable = true;
      lsp.servers = {
        nil_ls.enable = true;
        nixd = {
          enable = true;

          config.settings.nixd = {
            nixpkgs.expr = "import <nixpkgs> {}";
            options = {
              nixos.expr = withHost osConfig;
              homeManager.expr = withHost homeManagerConfig;
              nixvim.expr = withHost ''homeConfigurations."logikdev@${hostName}".options.programs.nixvim.type.getSubOptions []'';
              flakeParts.expr = withHost "debug.options";
            };
          };
        };
      };
    };

in
{
  inherit flake;
}
