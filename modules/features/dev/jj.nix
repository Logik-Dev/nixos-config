{ inputs, ... }:
let

  jjStarship = _: {
    nixpkgs.overlays = [ inputs.jj-starship.overlays.default ];
  };

in
{
  flake.modules = {
    # Avoid warnings when using home-manager.useGlobalPkgs
    nixos.common.imports = [ jjStarship ];
    darwin.common.imports = [ jjStarship ];
    homeManager.jj = { config, ... }: {
      programs.jujutsu = {
        enable = true;
        settings = {
          user = {
            email = config.constants.users.logikdev.email;
            name = config.constants.users.logikdev.fullname;
          };
          signing.behavior = "own";
          signing.backend = "ssh";
          # Fichier privé fourni par agenix (m4 et hyper ont chacun le leur,
          # même chemin). La clé publique inline d'avant ne signait pas :
          # `git log --show-signature` répondait « No signature ».
          signing.key = "/run/agenix/github-signing-key";

        };
      };

      programs.starship.settings = {
        custom.jj = {
          when = "jj-starship detect";
          shell = [ "jj-starship" ];
          format = "$output ";
        };
      };
    };
  };
}
