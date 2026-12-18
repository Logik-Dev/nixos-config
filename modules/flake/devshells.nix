{ inputs, ... }:
{

  imports = [
    inputs.agenix-rekey.flakeModule
    inputs.devshell.flakeModule
  ];

  perSystem =
    { config, pkgs, ... }:
    {
      devshells.default = {
        packages = [
          config.agenix-rekey.package
          pkgs.cargo
          pkgs.rustc
          pkgs.clippy
          pkgs.rustfmt
          pkgs.rust-analyzer
          # Linker pour les build scripts Rust (cargo clippy sur hyper-pr,
          # dont le PATH du devshell n'a pas de cc système).
          pkgs.stdenv.cc
        ];
        env = [
          {
            name = "AGENIX_REKEY_ADD_TO_GIT";
            value = true;
          }
        ];
      };
    };
}
