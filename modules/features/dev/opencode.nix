{ lib, ... }:
let
  # Bleeding-edge overlay : nixpkgs épingle opencode avec deux derivations
  # fixed-output (src + node_modules en hash récursif), donc bumper revient à
  # recalculer un hash bun install. On prend plutôt l'artefact binaire officiel
  # publié par opencode (le même que le script `curl | bash`), ce qui rend le
  # maintien trivial : version + hashes ci-dessous.
  #
  # 2.5.1 est la version qui parle l'API V2 attendue par l'app iPhone officielle
  # (et par `session import --directory`, utile pour transplanter une session).
  version = "2.5.1";

  assets = {
    aarch64-darwin = {
      file = "opencode-darwin-arm64.zip";
      hash = "sha256-8kuxfHF2qQZIJ7UJjZU1g67U34mwFDKumav+PmBo5co=";
    };
    x86_64-darwin = {
      file = "opencode-darwin-x64.zip";
      hash = "sha256-78DwhckYMMHeJskCKx4PTmIGlaZvD/TcYHCvoCNtFKI=";
    };
    x86_64-linux = {
      file = "opencode-linux-x64.tar.gz";
      hash = "sha256-RPufs95hHJjqQqH1tfwBaVIET2mvr9OSuG+Ge2QpHe8=";
    };
    aarch64-linux = {
      file = "opencode-linux-arm64.tar.gz";
      hash = "sha256-avwblTEnOBUYCCYi4ziuxT1PEfSEDZnDEj47iEXyM3I=";
    };
  };

  opencodeBin =
    pkgs:
    let
      asset =
        assets.${pkgs.stdenv.hostPlatform.system}
          or (throw "opencode: unsupported system ${pkgs.stdenv.hostPlatform.system}");
      isDarwin = pkgs.stdenv.hostPlatform.isDarwin;
      isLinux = pkgs.stdenv.hostPlatform.isLinux;
    in
    pkgs.stdenvNoCC.mkDerivation (_finalAttrs: {
      pname = "opencode";
      inherit version;

      src = pkgs.fetchurl {
        url = "https://github.com/anomalyco/opencode/releases/download/v${version}/${asset.file}";
        inherit (asset) hash;
      };

      nativeBuildInputs = [
        pkgs.makeBinaryWrapper
      ]
      ++ lib.optionals isDarwin [ pkgs.unzip ]
      # `codesign` a besoin de codesign_allocate.
      ++ lib.optionals isDarwin [ pkgs.darwin.sigtool ]
      # L'artefact Linux publié par opencode est lié dynamiquement à un
      # interpréteur générique ; sans autoPatchelf, NixOS refuse de l'exécuter
      # (« Could not start dynamically linked executable »). Le paquet nixpkgs
      # compile depuis les sources pour éviter ça ; ici on patche le binaire.
      ++ lib.optionals isLinux [ pkgs.autoPatchelfHook ];

      buildInputs = lib.optionals isLinux [
        pkgs.stdenv.cc.cc.lib
        pkgs.zlib
        pkgs.openssl
      ];

      dontConfigure = true;
      dontBuild = true;

      unpackPhase = ''
        runHook preUnpack
        mkdir -p source
        ${if isDarwin then "unzip -q \"$src\" -d source" else "tar -xzf \"$src\" -C source"}
        runHook postUnpack
      '';

      installPhase = ''
        runHook preInstall
        install -Dm755 "$NIX_BUILD_TOP/source/opencode" $out/bin/opencode
        wrapProgram $out/bin/opencode \
          --prefix PATH : ${lib.makeBinPath ([ pkgs.ripgrep ] ++ lib.optionals isDarwin [ pkgs.sysctl ])} \
          --set OPENCODE_DISABLE_AUTOUPDATE true
        runHook postInstall
      '';

      # Le wrapping invalide la signature ; on resigne l'exécutable en ad-hoc.
      # `sign` (signingUtils) renseigne CODESIGN_ALLOCATE, requis par le
      # `codesign` de sigtool.
      postInstall = lib.optionalString isDarwin ''
        source ${pkgs.darwin.signingUtils}
        sign $out/bin/.opencode-wrapped
      '';

      dontStrip = true;

      meta = {
        description = "AI coding agent built for the terminal";
        homepage = "https://github.com/anomalyco/opencode";
        changelog = "https://github.com/anomalyco/opencode/releases/tag/v${version}";
        license = lib.licenses.mit;
        mainProgram = "opencode";
        sourceProvenance = with lib.sourceTypes; [ binaryNativeCode ];
        platforms = builtins.attrNames assets;
      };
    });

  overlay = final: _prev: {
    opencode = opencodeBin final;
  };

  # Injecte l'overlay au niveau système (nixos + darwin).
  # `programs.opencode.package` récupère ainsi `pkgs.opencode` overridé.
  applyOverlay = {
    nixpkgs.overlays = [ overlay ];
  };
in
{
  # Paquet flake pour les home-manager qui n'héritent pas des paquets système
  # (`useGlobalPkgs = false`, cas de hyper). Le nom `opencode` correspond à
  # l'attribut de l'overlay : les deux pointent la même version 2.5.1.
  perSystem =
    { pkgs, ... }:
    {
      packages.opencode = opencodeBin pkgs;
    };

  flake.modules = {
    nixos.common.imports = [ applyOverlay ];
    darwin.common.imports = [ applyOverlay ];

    homeManager.opencode = _: {
      # Le paquet reste le défaut (`pkgs.opencode`, alimenté par l'overlay
      # v2.5.1). hyper, dont le home-manager n'utilise pas les paquets
      # système (`useGlobalPkgs = false`), surcharge avec le paquet flake
      # `opencode` (cf. hosts/hyper/home.nix).
      programs.opencode = {
        enable = true;
        settings = import ./_opencode-settings.nix;
      };
    };
  };
}
