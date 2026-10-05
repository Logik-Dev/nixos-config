_: {
  flake.modules.homeManager = {
    ai-agent = {
      programs.claude-code = {
        enable = true;

        commands = {
          # `homelab-deploy` porte toute la logique (branchement local/distant,
          # flags nh, piège nvidia) : la commande reste descriptive. Une seule
          # entrée `allowed-tools` au lieu d'un `Bash(ssh:*)` ou `Bash(nh:*)`
          # qui autoriserait n'importe quoi.
          deploy = ''
            ---
            description: Déploie un hôte du homelab
            argument-hint: hyper | sonicmaster | m4
            allowed-tools: Bash(homelab-deploy:*)
            ---
            Déploie sur `$1` avec `homelab-deploy $1`.

            Le script enchaîne `nix flake check` puis le `nh` adapté ; compte
            plusieurs minutes sans sortie pendant l'évaluation, ce n'est pas un
            blocage. Ne pas relancer en parallèle.

            `m4` est un hôte darwin : son activation passe par Touch ID et tu
            n'as pas de TTY pour y répondre. Lance-la quand même pour le
            `nix flake check`, puis rends la main en indiquant que le switch
            doit être fait à la main (`nos`, ou `<leader>rr` dans nvim).

            Si `nh` échoue sur un hôte distant, la génération n'est PAS
            persistée : ne retente pas `switch`, rapporte la sortie et propose
            `nixos-rebuild boot` suivi d'un redémarrage.
          '';
        };
      };
    };
  };
}
