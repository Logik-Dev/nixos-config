{ inputs, ... }:
let
  host = inputs.self.lib.mk-host {
    host = "hyper";
    modules =
      (with inputs.self.modules.homeManager; [
        corpus
        dev
        github-token
        kaneo-mcp
      ])
      ++ [
        # hyper n'utilise pas les paquets système pour home-manager
        # (`useGlobalPkgs = false`) : le paquet OpenCode vient du flake, en v2.5.1,
        # pour que le CLI voie l'auth et les sessions du serveur distant.
        (
          { pkgs, ... }:
          {
            programs.opencode.package = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.opencode;
            programs.opencode.settings.default_agent = "ops";
          }
        )
        # Routage git de hyper : seul cet hôte a la deploy key repo-scoped.
        # m4 et sonicmaster n'ont pas de `github-deploy-key` — l'alias et le
        # `insteadOf` restent donc locaux à hyper.
        {
          programs.ssh.settings."github-nixos" = {
            hostname = "github.com";
            user = "git";
            identityFile = "/run/agenix/github-deploy-key";
            identitiesOnly = true;
            # hyper n'a pas de known_hosts pré-rempli et `opencode-remote`
            # tourne sans TTY.
            StrictHostKeyChecking = "accept-new";
          };
          # Deploy key repo-scoped du hub semis (créée au Task 12).
          programs.ssh.settings."github-semis" = {
            hostname = "github.com";
            user = "git";
            identityFile = "/run/agenix/github-semis-deploy-key";
            identitiesOnly = true;
            StrictHostKeyChecking = "accept-new";
          };
          # Deploy key repo-scoped du corpus (lecture seule pour repo-sync).
          programs.ssh.settings."github-corpus" = {
            hostname = "github.com";
            user = "git";
            identityFile = "/run/agenix/github-corpus-deploy-key";
            identitiesOnly = true;
            StrictHostKeyChecking = "accept-new";
          };
          programs.git.settings.url."git@github-nixos:Logik-Dev/nixos-config".insteadOf =
            "git@github.com:Logik-Dev/nixos-config";
        }
      ];
  };

  flake.homeConfigurations."logikdev@hyper" = host.homeConfig.config;
  flake.modules.nixos.hyper.imports = [ host.homeImport ];
in
{
  inherit flake;
}
