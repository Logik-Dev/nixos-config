{
  inputs,
  ...
}:
let
  flake.modules.darwin.m4 = {
    imports = with inputs.self.modules.darwin; [
      common
      gmail-cleanup
      hetznerStoragebox
      lab-facts
      logikdev
      neovim-full
      ollama
      semis-cli
      tailscale
    ];

    # Clé de signature de m4 (commits vérifiés). Pas de deploy key : m4
    # utilise sa clé de compte personnelle pour tous les dépôts (choix « B » :
    # seul hyper, qui exécute un agent, reste repo-scoped).
    age.secrets."github-signing-key" = {
      owner = "logikdev";
      mode = "0400";
    };
  };

in
{
  inherit flake;
}
