_: {
  flake.modules.homeManager.desktop =
    {
      lib,
      pkgs,
      ...
    }:
    {
      programs.alacritty = {
        enable = true;
        theme = "tokyo_night";
        settings = {
          font.normal.family = "FiraCode Nerd Font";
          terminal.shell = "${pkgs.nushell}/bin/nu";
          window = {
            padding.x = 5;
            padding.y = 5;
            startup_mode = "Maximized";
            opacity = 0.7;
            blur = true;
            decorations = "Buttonless";
          }
          // lib.optionalAttrs pkgs.stdenv.hostPlatform.isDarwin { option_as_alt = "OnlyLeft"; };
        };
      };
    };
}
