_: {
  flake.modules.homeManager.github = {
    # `gh` est installé sur hyper et m4 (le module `dev` est importé par les
    # deux). Git reste sur les clés SSH existantes (deploy key hyper, clé de
    # compte m4) : pas de credential helper HTTPS.
    programs.gh = {
      enable = true;
      gitCredentialHelper.enable = false;
      settings.git_protocol = "ssh";
    };

    # PAT fine-grained `github-homelab-token` (agenix, hors store) :
    #   - administration: write  -> enregistrement du runner self-hosted
    #   - pull requests: write   -> créer/commenter les PR
    # Le secret est lu depuis /run/agenix au démarrage du shell et exposé sous
    # GH_TOKEN ; le service opencode-remote le reçoit indépendamment par
    # LoadCredential. Sur un hôte sans le secret, la variable reste vide.
    home.sessionVariables = {
      GH_TOKEN = "$(cat /run/agenix/github-homelab-token 2>/dev/null)";
    };
  };
}
