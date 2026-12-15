_: {
  flake.modules.homeManager.github-token = {
    # PAT fine-grained d'exécution `github-agent-token` (sans Administration) :
    #   - pull requests: read/write -> créer/commenter les PR
    #   - contents: read            -> lire le dépôt
    # Le secret est lu depuis /run/agenix au démarrage du shell ; le service
    # opencode-remote le reçoit indépendamment par LoadCredential. Sur un hôte
    # sans le secret, la variable reste vide.
    #
    # fish et Nushell sont configurés explicitement (pas via
    # home.sessionVariables) pour que la substitution de commande soit
    # évaluée par le shell lui-même : fish n'est pas garanti d'étendre une
    # valeur échappée par home-manager, et Nushell ne source pas
    # home.sessionVariables (le terminal alacritty/zellij démarre `nu` hors
    # fish).
    programs.fish.shellInit = ''
      if test -r /run/agenix/github-agent-token
        set -gx GH_TOKEN (cat /run/agenix/github-agent-token 2>/dev/null | string trim)
      else
        set -gx GH_TOKEN ""
      end
    '';

    programs.nushell.extraConfig = ''
      $env.GH_TOKEN = (try { open --raw "/run/agenix/github-agent-token" | str trim } catch { "" })
    '';
  };
}
