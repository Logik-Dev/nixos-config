{ inputs, ... }:
{
  perSystem =
    {
      pkgs,
      lib,
      self',
      ...
    }:
    {
      packages.homelab-tools = pkgs.rustPlatform.buildRustPackage {
        pname = "homelab-tools";
        version = "0.1.0";
        # Scope le src au seul crate : sinon toute modif d'un .nix du repo
        # change le hash et relance une compilation complète. `tests` est
        # inclus, sinon `cargo test` (doCheck) ne verrait aucun test.
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./src
            ./tests
          ];
        };
        cargoLock.lockFile = ./Cargo.lock;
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
