_: {
  flake.modules.homeManager.github-token = {
    # PAT fine-grained d'exécution `github-agent-token` (sans Administration) :
    #   - pull requests: read/write -> créer/commenter les PR
    #   - contents: read            -> lire le dépôt
    # Le secret est lu depuis /run/agenix au démarrage du shell ; le service
    # opencode-remote le reçoit indépendamment par LoadCredential. Sur un hôte
    # sans le secret, la variable reste vide.
    home.sessionVariables = {
      GH_TOKEN = "$(cat /run/agenix/github-agent-token 2>/dev/null)";
    };
  };
}
