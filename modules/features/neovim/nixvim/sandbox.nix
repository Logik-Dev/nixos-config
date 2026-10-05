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
    { system, ... }:
    lib.optionalAttrs (system == "aarch64-darwin") {
      packages.nvim = inputs.nixvim.legacyPackages.${system}.makeNixvimWithModule {
        # Les configurations système ont déjà `allowUnfree = true` ; le bac à
        # sable doit le poser explicitement pour `claude-code` (unfree), que
        # `plugins.claude-code` ajoute via les `dependencies` nixvim.
        pkgs = import inputs.nixpkgs {
          inherit system;
          config.allowUnfree = true;
        };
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
