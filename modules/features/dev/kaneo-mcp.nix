{ inputs, lib, ... }:
let
  # Serveur MCP officiel de Kaneo (@kaneo/mcp), paquet npm épinglé. Le
  # serveur HTTP intégré (`/api/mcp`) exige OAuth ; la clé API n'est acceptée
  # que par ce serveur stdio, qui appelle l'API REST avec un Bearer.
  version = "0.1.14";
  tarball = "https://registry.npmjs.org/@kaneo/mcp/-/mcp-${version}.tgz";
in
{
  perSystem =
    { pkgs, ... }:
    {
      packages.kaneo-mcp = pkgs.buildNpmPackage {
        pname = "kaneo-mcp";
        inherit version;

        # package.json (sans devDependencies/scripts) + package-lock.json
        # versionnés dans ./kaneo-mcp ; le dist préconstruit vient du tarball npm.
        src = ./kaneo-mcp;
        npmDepsHash = "sha256-CFtPbP3mQB6hld0rIvsCBs8kr3oW12MleHLOdwrSVO4=";
        dontNpmBuild = true;
        # Cible absolue : ne dépend pas du répertoire courant de postUnpack
        # ni du caractère relatif de `sourceRoot`.
        postUnpack = ''
          tar -xzf ${
            pkgs.fetchurl {
              url = tarball;
              hash = "sha256-gQFgGiZGPMFN/gNoe+501vAxgtsClrciJzdxxFtTk8I=";
            }
          } --strip-components=1 -C "$NIX_BUILD_TOP/$sourceRoot" package/dist package/LICENSE package/README.md
        '';

        meta = {
          description = "Official MCP server for Kaneo";
          homepage = "https://kaneo.app/docs/core/integrations/mcp";
          license = lib.licenses.mit;
          mainProgram = "kaneo-mcp";
        };
      };
    };

  # Accès MCP Kaneo pour les agents OpenCode (hyper et m4). La clé API est
  # lue depuis /run/agenix au démarrage des shells ; le serveur distant
  # `opencode-remote` la reçoit séparément par LoadCredential. Sur un hôte
  # sans secret, la variable reste vide (le serveur MCP ne se connecte pas).
  flake.modules.homeManager.kaneo-mcp =
    { pkgs, ... }:
    let
      kaneoMcp = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.kaneo-mcp;
    in
    {
      programs.fish.shellInit = ''
        if test -r /run/agenix/kaneo-api-key
          set -gx KANEO_API_KEY (cat /run/agenix/kaneo-api-key 2>/dev/null | string trim)
        else
          set -gx KANEO_API_KEY ""
        end
      '';

      programs.nushell.extraConfig = ''
        $env.KANEO_API_KEY = (try { open --raw "/run/agenix/kaneo-api-key" | str trim } catch { "" })
      '';

      # Serveur MCP stdio lancé par OpenCode. `{env:…}` évite d'écrire le
      # secret dans config.json ; le nom `kaneo` donne les actions de
      # permission `kaneo_<tool>`.
      programs.opencode.settings.mcp.servers.kaneo = {
        type = "local";
        command = [
          (lib.getExe kaneoMcp)
          "serve"
        ];
        environment = {
          KANEO_API_URL = "https://kaneo.hyper.logikdev.fr";
          KANEO_API_KEY = "{env:KANEO_API_KEY}";
        };
      };
    };
}
