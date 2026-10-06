{ lib }:
let
  # Racine du workspace Cargo : modules/features/tools/.
  root = ./.;

  # `src` d'une dérivation : le workspace (manifestes + lock) plus les
  # répertoires des membres listés. Les autres membres sont remplacés par des
  # stubs (`stubMembers`) pour que cargo accepte le workspace sans embarquer
  # leur code — sinon toute édition du serveur rebuilderait le CLI.
  mkSrc =
    members:
    lib.fileset.toSource {
      root = ./.;
      fileset = lib.fileset.unions (
        [
          ./Cargo.toml
          ./Cargo.lock
        ]
        ++ map (m: root + "/${m}") members
      );
    };

  # Cargo refuse un membre sans cible : ces stubs rendent les membres exclus
  # chargeables (résolution du workspace) sans compiler une ligne de leur code.
  stubMembers =
    members:
    lib.concatMapStringsSep "\n" (m: ''
      mkdir -p ${m}/src
      cat > ${m}/Cargo.toml <<'EOF'
      [package]
      name = "${m}"
      version = "0.1.0"
      edition = "2024"

      [lib]
      path = "src/lib.rs"
      EOF
      echo '// stub workspace member (cf. _workspace.nix)' > ${m}/src/lib.rs
    '') members;
in
{
  inherit mkSrc stubMembers;
}
