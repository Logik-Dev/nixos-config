{
  flake.modules.homeManager.dev-direnv =
    { pkgs, ... }:
    {
      programs.direnv = {
        enable = true;
        nix-direnv.enable = true;
        enableNushellIntegration = true;
      };

      home.packages = [ pkgs.devenv ];

      programs.fish.shellInitLast = "devenv hook fish | source";
    };
}
