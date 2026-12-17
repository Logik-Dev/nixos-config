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
            description: Deploy a homelab host
            argument-hint: hyper | sonicmaster | m4
            allowed-tools: Bash(homelab-deploy:*)
            ---
            Deploy to `$1` with `homelab-deploy $1`.

            The script chains `nix flake check` then the appropriate `nh`; it takes
            several minutes without output during evaluation, this is not a hang.
            Do not run it in parallel.

            `m4` is a darwin host: its activation goes through Touch ID and you
            have no TTY to answer it. Run it anyway for the `nix flake check`,
            then hand back stating that the switch must be done by hand (`nos`, or
            `<leader>rr` in nvim).

            If `nh` fails on a remote host, the generation is NOT persisted: do
            not retry `switch`, report the output and suggest `nixos-rebuild boot`
            followed by a reboot.
          '';

          review = p.forClaude {
            name = "review";
            description = "Review the current diff";
            allowedTools = [
              "Bash(git diff:*)"
              "Bash(git log:*)"
              "Read"
              "Grep"
              "Glob"
            ];
            ctx = "Diff to review:\n\n!`git diff HEAD`";
          };

          commit = p.forClaude {
            name = "commit";
            description = "Propose a commit message for the current diff";
            allowedTools = [
              "Bash(git diff:*)"
              "Bash(git log:*)"
            ];
            ctx = ''
              Diff:

              !`git diff HEAD`

              Recent commits, for the tone and scopes in use:

              !`git log -n 8 --oneline`
            '';
          };

          tests = p.forClaude {
            name = "test";
            description = "Write the missing tests for a file or symbol";
            argumentHint = "[file or symbol]";
            allowedTools = [
              "Read"
              "Grep"
              "Glob"
              "Bash(nix flake check:*)"
            ];
            ctx = "Target: $ARGUMENTS";
          };
        };
      };
    };
  };
}
