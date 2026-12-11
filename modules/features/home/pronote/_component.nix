# hass-pronote — intégration Pronote pour Home Assistant.
#
# HACS a été retiré du déploiement HA (configDir non inscriptible) : le
# composant est donc packagé ici. `dependencies` satisfait la contrainte du
# manifest.json (`pronotepy==2.15.7`) et le module nixpkgs ajoute
# automatiquement les `propagatedBuildInputs` aux `extraPackages` de HA.
{
  lib,
  buildHomeAssistantComponent,
  fetchFromGitHub,
  pronotepy,
}:
buildHomeAssistantComponent rec {
  owner = "delphiki";
  domain = "pronote";
  version = "2.7.0";

  src = fetchFromGitHub {
    inherit owner;
    repo = "hass-pronote";
    tag = version;
    hash = "sha256-AxXDY4ea0+zALzllMp609DRLD4Gokckqpt8ywxvMoEk=";
  };

  dependencies = [ pronotepy ];

  meta = {
    description = "Pronote integration for Home Assistant";
    homepage = "https://github.com/delphiki/hass-pronote";
    license = lib.licenses.mit;
  };
}
