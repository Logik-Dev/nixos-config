{ inputs, ... }:
let
  package = pkgs: inputs.corpus-cli.packages.${pkgs.stdenv.hostPlatform.system}.default;
in
{
  # Le binaire `corpus` n'est pas un service : seule l'installation du paquet
  # est nécessaire, comme pour `homelab-tools`. La même définition vaut pour
  # NixOS et nix-darwin.
  flake.modules.nixos.corpus-cli = { pkgs, ... }: {
    environment.systemPackages = [ (package pkgs) ];
  };

  flake.modules.darwin.corpus-cli = { pkgs, ... }: {
    environment.systemPackages = [ (package pkgs) ];
  };

  # Contexte et MCP du corpus pour les agents OpenCode (hyper et m4).
  flake.modules.homeManager.corpus =
    { config, pkgs, ... }:
    let
      corpus = package pkgs;
      corpusHome = "${config.home.homeDirectory}/Homelab/corpus";
    in
    {
      programs.fish.shellInit = ''
        set -gx CORPUS_HOME "${corpusHome}"
      '';

      programs.nushell.extraConfig = ''
        $env.CORPUS_HOME = "${corpusHome}"
      '';

      programs.opencode.settings.mcp.servers.corpus = {
        type = "local";
        command = [
          "${corpus}/bin/corpus"
          "mcp"
        ];
        environment = {
          CORPUS_HOME = corpusHome;
        };
      };
    };
}
