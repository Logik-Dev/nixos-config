{ inputs, ... }:
let
  host = inputs.self.lib.mk-host {
    host = "hyper";
    modules =
      (with inputs.self.modules.homeManager; [
        jj
        dev
      ])
      ++ [
        # hyper n'utilise pas les paquets système pour home-manager
        # (`useGlobalPkgs = false`) : le paquet OpenCode vient du flake, en v2.5.1,
        # pour que le CLI voie l'auth et les sessions du serveur distant.
        (
          { pkgs, ... }:
          {
            programs.opencode.package = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.opencode;
            programs.opencode.settings.default_agent = "ops";
          }
        )
      ];
  };

  flake.homeConfigurations."logikdev@hyper" = host.homeConfig.config;
  flake.modules.nixos.hyper.imports = [ host.homeImport ];
in
{
  inherit flake;
}
