_: {
  flake.modules.homeManager.github = {
    # `gh` est installé partout (le module `dev` est importé par hyper, m4 et
    # sonicmaster). Git reste sur les clés SSH existantes (deploy key hyper,
    # clé de compte m4) : pas de credential helper HTTPS.
    programs.gh = {
      enable = true;
      gitCredentialHelper.enable = false;
      settings.git_protocol = "ssh";
    };

    # GH_TOKEN vient du module `github-token` (jeton d'exécution
    # github-agent-token), importé seulement par hyper et m4.
  };
}
