{ inputs, lib, ... }:
let
  ws = import ../_workspace.nix { inherit lib; };
in
{
  perSystem =
    {
      pkgs,
      self',
      ...
    }:
    {
      packages.homelab-tools = pkgs.rustPlatform.buildRustPackage {
        pname = "homelab-tools";
        version = "0.1.0";
        # `src` scope au crate + aux manifestes du workspace (cf. _workspace.nix).
        src = ws.mkSrc [ "homelab-tools" ];
        cargoLock.lockFile = ../Cargo.lock;
        buildAndTestSubdir = "homelab-tools";
        postPatch = ws.stubMembers [
          "lab-core"
          "lab-doc"
          "lab-restore"
        ];
      };

      # `nix flake check` ne construit que `checks`, jamais `packages` :
      # sans cette ligne, les `cargo test` ne partiraient qu'au déploiement.
      checks.homelab-tools = self'.packages.homelab-tools;
    };

  flake.modules.nixos.homelab-tools =
    { pkgs, ... }:
    {
      environment.systemPackages = [
        inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools
      ];
    };
}
