{
  inputs,
  ...
}:
let
  package = pkgs: inputs.semis.packages.${pkgs.stdenv.hostPlatform.system}.semis;
in
{
  # Le binaire `semis` n'est pas un service : rien à configurer, seulement le
  # paquet, comme `homelab-tools`. Il sert à muter le corpus du hub et au
  # digest ; la même définition vaut pour NixOS et nix-darwin.
  flake.modules.nixos.semis-cli = { pkgs, ... }: {
    environment.systemPackages = [ (package pkgs) ];
  };

  flake.modules.darwin.semis-cli = { pkgs, ... }: {
    environment.systemPackages = [ (package pkgs) ];
  };
}
