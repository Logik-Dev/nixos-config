{ inputs, ... }:
let
  # Injecte l'overlay au niveau système (nixos + darwin), cf. dev/jj.nix :
  # `home-manager.useGlobalPkgs` interdit les options `nixpkgs.*` dans un
  # module home-manager. L'overlay est paresseux — les hôtes qui n'importent
  # pas `dev-rust` ne construisent rien.
  rustOverlay = _: {
    nixpkgs.overlays = [ inputs.rust-overlay.overlays.default ];
  };
in
{
  flake.modules = {
    nixos.common.imports = [ rustOverlay ];
    darwin.common.imports = [ rustOverlay ];

    # Toolchain Rust du profil utilisateur : couvre les projets hors repo
    # (~/Dev/aoc…) qui n'ont pas de devshell. Les crates `lab-*` continuent de
    # passer par le devshell du flake (cf. modules/flake/devshells.nix).
    #
    # Une seule dérivation plutôt que pkgs.cargo + pkgs.rustc séparés : les
    # versions ne peuvent pas diverger, et `rust-src` (requis par
    # rust-analyzer pour la stdlib) est disponible en extension.
    homeManager.dev-rust =
      { pkgs, ... }:
      {
        home.packages = [
          (pkgs.rust-bin.stable.latest.default.override {
            # `default` fournit déjà cargo, rustc, rust-std, clippy et rustfmt.
            extensions = [
              "rust-src"
              "rust-analyzer"
            ];
          })
        ];
      };
  };
}
