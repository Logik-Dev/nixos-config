# pronotepy — dépendance Python de l'intégration Pronote (hass-pronote).
#
# Absent de nixpkgs, et le manifest de hass-pronote l'épingle **exactement**
# (`pronotepy==2.15.7`) : la version de cette dérivation doit suivre celle du
# manifest, sinon le manifest-requirements-check hook de
# `buildHomeAssistantComponent` casse le build (ou HA refuse de charger
# l'intégration au runtime).
{
  lib,
  autoslot,
  beautifulsoup4,
  buildPythonPackage,
  fetchPypi,
  pycryptodome,
  requests,
  setuptools,
}:
buildPythonPackage rec {
  pname = "pronotepy";
  version = "2.15.7";

  # Le sdist ne porte pas de pyproject.toml (setup.py seul) : setuptools en
  # backend PEP 517 est la voie supportée par nixpkgs.
  pyproject = true;
  build-system = [ setuptools ];

  src = fetchPypi {
    inherit pname version;
    hash = "sha256-5IxHIWk3iX60oeMxykOZn0+p+L7ARh4abGX/2wu8mOw=";
  };

  dependencies = [
    autoslot
    beautifulsoup4
    pycryptodome
    requests
  ];

  pythonImportsCheck = [ "pronotepy" ];

  meta = {
    description = "A wrapper for the Pronote API";
    homepage = "https://github.com/bain3/pronotepy";
    license = lib.licenses.mit;
  };
}
