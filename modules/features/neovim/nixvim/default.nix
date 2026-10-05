let

  flake.modules.generic.nixvim.imports = [ default ];

  # Options nixvim *plates* : ce module est consommé tel quel par le bac à
  # sable standalone (`makeNixvimWithModule`) et importé sous
  # `programs.nixvim.imports` par les wrappers NixOS/nix-darwin. `enable` et
  # `nixpkgs.useGlobalPackages` n'existent qu'en mode wrapper : ils vivent
  # dans `modules/features/neovim/default.nix`.
  default = _: {
    viAlias = true;
    vimAlias = true;
    plugins.actions-preview.enable = true;

    # tokyonight
    colorschemes.tokyonight.enable = false;
    colorschemes.tokyonight.settings.light_style = "night";

    # catppuccin
    colorschemes.catppuccin.enable = false;
    colorschemes.catppuccin.settings.flavour = "mocha";

    # vscode
    colorschemes.vscode.enable = true;

    autoCmd = [
      {
        event = [ "TextYankPost" ];
        callback = {
          __raw = "function() vim.highlight.on_yank() end";
        };
      }
    ];
  };
in
{
  inherit flake;
}
