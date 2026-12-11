# Intégration Pronote (hass-pronote) + cartes Lovelace, packagées en nix.
#
# HACS a été retiré (configDir non inscriptible) : les composants custom se
# déclarent via `services.home-assistant.customComponents`, et leurs
# dépendances Python (ici `pronotepy`) remontent automatiquement dans
# `extraPackages` par `propagatedBuildInputs`. Le bundle de cartes se déclare
# via `customLovelaceModules` : le module nixpkgs en fait une ressource
# Lovelace (`/local/nixos-lovelace-modules/pronote.js`).
#
# Les identifiants Pronote ne sont **pas** ici : la configuration se fait à
# l'UI (compte parent → enfant), HA les stocke dans `.storage`. C'est ce qui
# les fait entrer dans les sauvegardes restic, sans jamais passer par le
# dépôt ni par agenix.
#
# Versions couplées : le `manifest.json` de hass-pronote épingle
# `pronotepy==2.15.7` ; toute mise à jour de l'un impose de vérifier l'autre.
_: {
  flake.modules.nixos.home-assistant.imports = [
    ({ pkgs, ... }: {
      services.home-assistant.customComponents = [
        (pkgs.callPackage ./pronote/_component.nix {
          # Même interpréteur que le paquet HA (python3Packages du top-level
          # ne garantit pas 3.14 si nixpkgs change de défaut).
          pronotepy = pkgs.home-assistant.python3Packages.callPackage ./pronote/_pronotepy.nix { };
        })
      ];

      services.home-assistant.customLovelaceModules = [
        (pkgs.callPackage ./pronote/_lovelace.nix { })
      ];
    })
  ];
}
