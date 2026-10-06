{ lib, ... }:
let
  ws = import ./_workspace.nix { inherit lib; };
in
{
  perSystem =
    {
      pkgs,
      self',
      ...
    }:
    {
      packages.lab-doc = pkgs.rustPlatform.buildRustPackage {
        pname = "lab-doc";
        version = "0.1.0";
        src = ws.mkSrc [
          "lab-core"
          "lab-doc"
        ];
        cargoLock.lockFile = ./Cargo.lock;
        buildAndTestSubdir = "lab-doc";
        postPatch = ws.stubMembers [ "homelab-tools" ];
      };

      # Même leçon que `checks.homelab-tools` : sans alias, les `cargo test`
      # du serveur ne partiraient qu'au déploiement.
      checks.lab-doc = self'.packages.lab-doc;
    };
}
