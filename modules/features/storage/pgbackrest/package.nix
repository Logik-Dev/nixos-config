_:
let
  # pgBackRest 2.58 has two SFTP bugs that make the offsite drill unreliable on
  # the Hetzner Storage Box:
  #  - bundled restore leaves one read handle open per bundle file and eventually
  #    fails with `libssh2 error [-31]: sftp error [4]` (fixed in 2.60.0,
  #    pgbackrest#2884);
  #  - an idle read session is never reopened when the server drops it
  #    (fixed in 2.59.0, pgbackrest#2793).
  # The pinned nixpkgs still ships 2.58.0; override to the current release until
  # the input catches up.
  packageModule = _: {
    nixpkgs.overlays = [
      (_final: prev: {
        pgbackrest = prev.pgbackrest.overrideAttrs (old: {
          version = "2.60.1";
          src = prev.fetchFromGitHub {
            owner = "pgbackrest";
            repo = "pgbackrest";
            tag = "release/2.60.1";
            hash = "sha256-F/BAvdmUhXavvj75IY7lN+WhK4o4WwSH5wrDOsYHQcw=";
          };
          # 2.60 added an optional libsystemd dependency, and the Nix meson
          # hook sets -Dauto_features=enabled, so it becomes mandatory.
          buildInputs = old.buildInputs ++ [ prev.systemd ];
          # The source tree already has a `build/` directory (config.yaml and
          # the build scripts); Meson's default in-source `build/` collides
          # with it and the generated help target cannot find config.yaml.
          mesonBuildDir = "meson-build";
          # 2.60 runs build/build.py (and its helpers) during buildPhase;
          # their `#!/usr/bin/env python3` does not exist in the Nix sandbox.
          postPatch = (old.postPatch or "") + ''
            patchShebangs build
          '';
          # Those scripts import PyYAML; the plain python3 in
          # nativeBuildInputs does not have it.
          preBuild = (old.preBuild or "") + ''
            export PYTHONPATH="${prev.python3Packages.pyyaml}/lib/python${prev.python3.pythonVersion}/site-packages''${PYTHONPATH:+:$PYTHONPATH}"
          '';
        });
      })
    ];
  };
in
{
  flake.modules.nixos.pgbackrest.imports = [ packageModule ];
}
