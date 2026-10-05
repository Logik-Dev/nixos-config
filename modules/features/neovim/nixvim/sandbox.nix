{ inputs, lib, ... }:
let

  # Le bac à sable n'est ni NixOS ni nix-darwin : on fournit à `lsp.nix` le
  # même arg que le wrapper nix-darwin (`darwinConfig`, documenté), en stub.
  darwinConfig = {
    networking.hostName = "m4";
    constants.users.logikdev.flakeDir = "/Users/logikdev/Homelab/Nixos";
  };

in
{
  # NB : le garde doit porter sur `system` (argument externe) et non
  # `pkgs.stdenv.isDarwin` — évaluer `pkgs` pour décider de la *forme* du
  # module perSystem force `config` pendant son propre calcul (boucle).
  perSystem =
    { pkgs, system, ... }:
    lib.optionalAttrs (system == "aarch64-darwin") {
      packages.nvim = inputs.nixvim.legacyPackages.${system}.makeNixvimWithModule {
        inherit pkgs;
        extraSpecialArgs = { inherit darwinConfig; };
        module = {
          imports = [
            inputs.self.modules.generic.nixvim
            inputs.self.modules.generic.nixvim-full
          ];
        };
      };
    };
}
