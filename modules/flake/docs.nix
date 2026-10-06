{ lib, ... }:
{
  perSystem =
    { pkgs, ... }:
    {
      # `src` est un fileset restreint : sans lui, toute modification d'un
      # module .nix du repo change le hash et rebuilde le site.
      packages.docs = pkgs.stdenvNoCC.mkDerivation {
        name = "homelab-docs";
        src = lib.fileset.toSource {
          root = ../..;
          fileset = lib.fileset.unions [
            ../../book.toml
            ../../docs
          ];
        };
        nativeBuildInputs = [ pkgs.mdbook ];
        buildPhase = "mdbook build --dest-dir $out";
        dontInstall = true;
      };

      # `nix run .#docs` depuis la racine du repo : build-dir `book/`
      # (gitignoré) et live-reload via `mdbook serve`.
      apps.docs = {
        type = "app";
        program = "${
          pkgs.writeShellApplication {
            name = "docs-serve";
            runtimeInputs = [ pkgs.mdbook ];
            text = "exec mdbook serve --open \"$@\"";
          }
        }/bin/docs-serve";
      };
    };
}
