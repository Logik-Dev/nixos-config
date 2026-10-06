{
  flake.modules.homeManager.common =
    { pkgs, ... }:
    {
      programs.zellij = {
        enable = true;
        enableFishIntegration = !pkgs.stdenv.hostPlatform.isDarwin;
        attachExistingSession = !pkgs.stdenv.hostPlatform.isDarwin;
        settings = {
          default_shell = "nu";
          theme = "cyber-noir";
          mouse_mode = false;
        };
      };
    };
}
