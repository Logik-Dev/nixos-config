# lovelace-pronote — cartes agenda / devoirs / notes pour l'intégration.
#
# L'édition 2.6.2 publie un bundle unique `pronote.js` en asset de release :
# pas de build npm, on installe le fichier tel quel. `passthru.entrypoint`
# est ce que le module nixpkgs utilise pour déclarer la ressource Lovelace.
{
  lib,
  fetchurl,
  stdenvNoCC,
}:
stdenvNoCC.mkDerivation rec {
  pname = "lovelace-pronote";
  version = "2.6.2";

  src = fetchurl {
    url = "https://github.com/delphiki/lovelace-pronote/releases/download/${version}/pronote.js";
    hash = "sha256-yQyDGXsXU7Lpz6iKOYoeMwYOUwP4+snFcHrNc0PZe3g=";
  };

  dontUnpack = true;

  installPhase = ''
    runHook preInstall
    install -Dm644 $src $out/pronote.js
    runHook postInstall
  '';

  passthru.entrypoint = "pronote.js";

  meta = {
    description = "Lovelace cards for the Pronote Home Assistant integration";
    homepage = "https://github.com/delphiki/lovelace-pronote";
    license = lib.licenses.mit;
  };
}
