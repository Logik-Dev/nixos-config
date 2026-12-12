{ inputs, ... }:
let
  flake.modules.nixos.common.imports = [
    linux
    agenix
  ];

  flake.modules.darwin.common.imports = [
    darwin
    agenix
  ];

  hostKeys = {
    hyper = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIK2VcspYbzVcMN9I1QjbhEErS52gfrp5rXNPBfG3YvNi";
    m4 = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGuugxcVZbtbO6d/6glN4/ptUF0FcqsJlqaptm/+GQcn";
    sonicmaster = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIIKWq7Zig25N+JdghtVp/T4V1gr1VKNG9egaQjWU4adb";
  };

  yubikeyIdentity = "/Users/logikdev/.config/age/age-yubikey-identity.identity";

  linux =
    { config, lib, ... }:
    {
      imports = [
        inputs.agenix.nixosModules.default
        inputs.agenix-rekey.nixosModules.default
      ];

      # agenix-rekey copie chaque `secrets/rekeyed/<hôte>` dans le store via
      # `builtins.path`. Ces copies ne sont référencées par aucune génération
      # des hôtes qui n'ont pas été déployés depuis longtemps : un
      # `nix-collect-garbage` les supprime, et `nix flake check` échoue alors
      # sur `<hôte>-eval` (« path '…-sonicmaster' is not valid », puis
      # « context with the different path »). On les épingle dans la closure :
      # le chemin étant content-addressed (même NAR, même nom), c'est
      # exactement celui que calcule agenix-rekey.
      system.extraDependencies =
        map (host: builtins.path { path = inputs.self + "/secrets/rekeyed/${host}"; })
          (
            builtins.filter (
              name: (builtins.readDir (inputs.self + "/secrets/rekeyed")).${name} == "directory"
            ) (builtins.attrNames (builtins.readDir (inputs.self + "/secrets/rekeyed")))
          );

      # agenix only derives identityPaths from services.openssh.hostKeys when
      # sshd is enabled; hosts without sshd (sonicmaster) still get their host
      # keys generated (sshd-keygen is independent of enable) and need them to
      # decrypt their secrets.
      age.identityPaths = map (e: e.path) (
        lib.filter (e: e.type == "rsa" || e.type == "ed25519") config.services.openssh.hostKeys
      );
    };

  darwin = {
    imports = [
      inputs.agenix.darwinModules.default
      inputs.agenix-rekey.darwinModules.default
    ];
  };

  agenix =
    { config, ... }:
    {
      age.rekey = {
        storageMode = "local";
        hostPubkey = hostKeys.${config.networking.hostName};
        localStorageDir = inputs.self.outPath + "/secrets/rekeyed/${config.networking.hostName}";
        masterIdentities = [
          yubikeyIdentity
          {
            # Software fallback identity, m4-local: rekeying happens on the
            # Mac (the YubiKey plugin identity above is the primary).
            pubkey = "age12cd6wdnk3su0wkedg7lm5uvcg79hqw28yp6e3h6y944wcaj94cgs53w43h";
            identity = "/Users/logikdev/.config/age/keys.txt";
          }
        ];

      };
    };

in
{
  inherit flake;
}
