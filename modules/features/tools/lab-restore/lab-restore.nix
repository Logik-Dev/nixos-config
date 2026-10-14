{ lib, ... }:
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
      packages.lab-restore = pkgs.rustPlatform.buildRustPackage {
        pname = "lab-restore";
        version = "0.1.0";
        # `src` scope au crate + aux manifestes du workspace (cf. _workspace.nix).
        src = ws.mkSrc [ "lab-restore" ];
        cargoLock.lockFile = ../Cargo.lock;
        buildAndTestSubdir = "lab-restore";
        postPatch = ws.stubMembers [
          "homelab-tools"
          "lab-core"
          "lab-doc"
        ];
      };

      # `nix flake check` ne construit que `checks`, jamais `packages` :
      # sans cette ligne, les `cargo test` du crate ne partiraient pas dans le
      # flake (le crate sera installé comme binaire au lot 4, pas avant).
      checks.lab-restore = self'.packages.lab-restore;
    };
}
