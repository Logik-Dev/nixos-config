{ inputs, ... }:
let
  p = inputs.self.lib.prompts;
in
{
  flake.modules.homeManager = {
    ai-agent = {
      programs.claude-code = {
        enable = true;

        # Les corps viennent de `dev/prompts/bodies/`, partagés avec les
        # `select.prompts` d'opencode-nvim : une seule formulation de « comment
        # relire », deux points d'entrée. Seul l'en-tête diffère — ici du
        # frontmatter et des `!`cmd`` évalués à l'invocation, donc un contexte
        # frais et non figé au build.
        #
        # `settings` reste volontairement absent : le module home-manager en
        # ferait un symlink en 444 dans ~/.claude, et `/model` ne pourrait plus
        # s'y persister. Le fichier impératif existant est laissé tel quel.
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

          review = p.forClaude {
            name = "review";
            description = "Relis le diff courant";
            allowedTools = [
              "Bash(jj diff:*)"
              "Bash(jj log:*)"
              "Read"
              "Grep"
              "Glob"
            ];
            ctx = "Diff à relire :\n\n!`jj diff --git`";
          };

          commit = p.forClaude {
            name = "commit";
            description = "Propose un message de commit pour le diff courant";
            allowedTools = [
              "Bash(jj diff:*)"
              "Bash(jj log:*)"
            ];
            ctx = ''
              Diff :

              !`jj diff --git`

              Commits récents, pour le ton et les scopes en usage :

              !`jj log -r 'ancestors(@, 8)' --no-graph -T 'description.first_line() ++ "\n"'`
            '';
          };

          tests = p.forClaude {
            name = "test";
            description = "Écrit les tests manquants pour un fichier ou un symbole";
            argumentHint = "[fichier ou symbole]";
            allowedTools = [
              "Read"
              "Grep"
              "Glob"
              "Bash(nix flake check:*)"
            ];
            ctx = "Cible : $ARGUMENTS";
          };
        };
      };
    };
  };
}
