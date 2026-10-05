_:
let

  flake.modules.generic.nixvim.imports = [ options ];

  options =
    { lib, pkgs, ... }:
    {
      clipboard = {
        register = "unnamedplus";
        providers = lib.mkMerge [
          (lib.mkIf pkgs.stdenv.hostPlatform.isLinux {
            wl-copy.enable = true;
          })
          (lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
            pbcopy.enable = true;
          })
        ];
      };

      globals = {
        mapleader = " ";
        maplocalleader = " ";
      };

      opts = {
        updatetime = 100;
        hidden = true;
        swapfile = false;
        undofile = true;
        number = true;
        relativenumber = true;
        mouse = "a";
        expandtab = true;
        autoindent = true;
        smartindent = true;
        shiftwidth = 2;
        tabstop = 2;
        incsearch = true;
        ignorecase = true;
        smartcase = true;
        scrolloff = 8;
        cursorline = false;
        cursorcolumn = false;
        signcolumn = "yes";
        fileencoding = "utf-8";
        termguicolors = true;
        spell = false;
        wrap = false;
      };
    };
in
{
  inherit flake;
}
