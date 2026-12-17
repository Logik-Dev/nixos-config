{
  inputs,
  ...
}:
let
  flake.modules.darwin.m4 = {
    imports = with inputs.self.modules.darwin; [
      common
      corpus-cli
      gmail-cleanup
      hetznerStoragebox
      lab-facts
      logikdev
      neovim-full
      ollama
      tailscale
    ];

    # Clé de signature de m4 (commits vérifiés). Pas de deploy key : m4
    # utilise sa clé de compte personnelle pour tous les dépôts (choix « B » :
    # seul hyper, qui exécute un agent, reste repo-scoped).
    age.secrets."github-signing-key" = {
      owner = "logikdev";
      mode = "0400";
    };

    # PAT fine-grained d'exécution (sans Administration) : `gh pr create` /
    # commentaires et lecture du dépôt. Exposé sous GH_TOKEN par le module
    # home-manager `github-token` (lu depuis /run/agenix au démarrage).
    age.secrets."github-agent-token" = {
      owner = "logikdev";
      mode = "0400";
    };

    # Clé API Kaneo (MCP des agents OpenCode) : lue par les shells (module
    # home-manager `kaneo-mcp`) et, sur hyper, par `opencode-remote`.
    age.secrets."kaneo-api-key" = {
      owner = "logikdev";
      mode = "0400";
    };
  };

in
{
  inherit flake;
}
