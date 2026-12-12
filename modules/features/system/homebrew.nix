_: {
  flake.modules.darwin.common = _: {

    system.primaryUser = "logikdev";
    homebrew = {
      enable = true;
      enableFishIntegration = true;
      enableZshIntegration = true;
      global.autoUpdate = false;
      onActivation = {
        autoUpdate = false;
        #cleanup = "uninstall";
        upgrade = false;
      };
      brews = [
        "glow"
      ];
      casks = [
        "audacity"
        "discord"
        "gitify"
        # Dictée locale. Cask plutôt que pkgs.handy : le bundle reste dans
        # /Applications, donc macOS ne redemande pas micro/accessibilité à
        # chaque rebuild (le chemin du store change à chaque génération).
        "handy"
        "lm-studio"
        "secretive"
        "slack"
        "sonos"
        "spotify"
        "steam"
        "syncthing-app"
        "utm"
        "visual-studio-code"
      ];
    };
  };
}
