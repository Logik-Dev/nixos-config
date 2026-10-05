{
  inputs,
  ...
}:
let
  flake.modules.darwin.m4.imports = with inputs.self.modules.darwin; [
    common
    gmail-cleanup
    hetznerStoragebox
    logikdev
    neovim-full
    ollama
    tailscale
  ];

in
{
  inherit flake;
}
