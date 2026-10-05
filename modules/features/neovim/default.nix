{ inputs, ... }:
let

  # Les sous-modules s'enregistrent dans `generic.nixvim` (socle) et
  # `generic.nixvim-full` (serveurs optionnels : web/TS, lua_ls,
  # rust_analyzer) en options nixvim *plates* : le bac à sable standalone
  # (`packages.nvim`) les consomme directement, et les wrappers ci-dessous
  # les importent sous `programs.nixvim.imports`. `enable` et
  # `useGlobalPackages` sont des options de wrapper (absentes du mode
  # standalone) : elles restent ici.
  #
  # Deux profils (lot D) : `neovim-lite` pour les serveurs (nix, nushell,
  # bash, yaml) et `neovim-full` pour le poste de travail (m4).
  base = [ inputs.self.modules.generic.nixvim ];
  full = base ++ [ inputs.self.modules.generic.nixvim-full ];

  wrapper = systemModule: profile: {
    imports = [ systemModule ];
    programs.nixvim = {
      enable = true;
      nixpkgs.useGlobalPackages = true;
      imports = profile;
    };
  };

  flake.modules = {
    nixos.neovim-lite.imports = [ (wrapper inputs.nixvim.nixosModules.nixvim base) ];
    darwin.neovim-full.imports = [ (wrapper inputs.nixvim.nixDarwinModules.nixvim full) ];
  };

in
{
  inherit flake;
}
