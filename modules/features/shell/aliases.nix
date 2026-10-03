{
  flake.modules.homeManager.common = {
    home.shellAliases = {
      c = "clear";
      g = "git";
      gaa = "git add .";
      gs = "git status";
      gcm = "git commit -m";
    };

    # `$FLAKE` is fish/bash syntax and home.shellAliases is bridged into
    # nushell, where it fails the parser — keep this one fish-only.
    programs.fish.shellAliases.nrs = "sudo nixos-rebuild switch --flake $FLAKE";
  };
}
