{ inputs, ... }:
{

  flake.modules.homeManager.logikdev.imports = [ inputs.self.modules.homeManager.cli ];

  flake.modules.homeManager.cli =
    { config, pkgs, ... }:
    let
      linuxPackages = if pkgs.stdenv.hostPlatform.isLinux then [ pkgs.wl-clipboard ] else [ ];
      darwinPackages = if pkgs.stdenv.hostPlatform.isDarwin then [ pkgs.brave ] else [ ];
    in
    {
      imports = [ inputs.self.modules.homeManager.homelab-deploy ];

      home.packages = [
        #pkgs.barman TODO only on nixos
        pkgs.bat
        pkgs.dig
        pkgs.dust
        pkgs.btop
        pkgs.fd
        pkgs.ncdu
        pkgs.rage
        pkgs.ripgrep
        pkgs.sops
        pkgs.ttyper
      ]
      ++ linuxPackages
      ++ darwinPackages;

      programs.nh = {
        enable = true;
        clean.enable = true;
        homeFlake = config.constants.users.logikdev.flakeDir;
        osFlake = config.constants.users.logikdev.flakeDir;
      };

      programs.fzf = {
        enable = true;
        enableFishIntegration = true;
        defaultCommand = "fd --type f";
        changeDirWidget.command = "fd --type d";
        defaultOptions = [
          "--color=fg:#f8f8f2,bg:#282a36,hl:#bd93f9 --color=fg+:#f8f8f2,bg+:#44475a,hl+:#bd93f9 --color=info:#ffb86c,prompt:#50fa7b,pointer:#ff79c6 --color=marker:#ff79c6,spinner:#ffb86c,header:#6272a4"
        ];
      };

      programs.starship = {
        enable = true;
        enableFishIntegration = true;
        enableNushellIntegration = true;
      };

      programs.eza = {
        enable = true;
        enableFishIntegration = true;
        # Keeps nushell's structured builtin `ls`: the integration would
        # alias it to eza (ll/la/lt are recopied in nushell.nix instead).
        enableNushellIntegration = false;
      };

      programs.yazi = {
        enable = true;
        enableFishIntegration = true;
        enableNushellIntegration = true;
        shellWrapperName = "y";
      };

      # `ls`/`lsa`/`grep` are fish-only on purpose: home-manager bridges
      # home.shellAliases into nushell too, where the structured builtins
      # beat the aliases (nushell.nix only recopies ll/la/lt).
      programs.fish.shellAliases = rec {
        grep = "rg";
        ls = "eza -1 -l --icons=auto --group-directories-first";
        lsa = ls + " -a";
      };

      home.shellAliases = {
        cat = "bat";
        htop = "btop";
        nos = "homelab-deploy";
        nrt = "homelab-deploy hyper";
        ffp = ''fzf --preview "bat --color=always {}" --bind "enter:become(vim {1} + {2})" --border'';
      };
    };
}
