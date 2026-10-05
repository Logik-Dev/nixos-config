{ inputs, ... }:
let

  # Les sous-modules s'enregistrent dans `generic.nixvim` en options nixvim
  # *plates* : le bac à sable standalone (`packages.nvim`) les consomme
  # directement, et les wrappers ci-dessous les importent sous
  # `programs.nixvim.imports`. `enable` et `useGlobalPackages` sont des options
  # de wrapper (absentes du mode standalone) : elles restent ici.
  flake.modules = {
    nixos.neovim.imports = [ nixosWrapper ];
    darwin.neovim.imports = [ darwinWrapper ];
  };

  nixosWrapper = {
    imports = [ inputs.nixvim.nixosModules.nixvim ];
    programs.nixvim = {
      enable = true;
      nixpkgs.useGlobalPackages = true;
      imports = [ inputs.self.modules.generic.nixvim ];
    };
  };

  darwinWrapper = {
    imports = [ inputs.nixvim.nixDarwinModules.nixvim ];
    programs.nixvim = {
      enable = true;
      nixpkgs.useGlobalPackages = true;
      imports = [ inputs.self.modules.generic.nixvim ];
    };
  };

in
{
  inherit flake;
}
