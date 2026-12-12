{
  flake.modules.homeManager.agent-skills =
    { lib, pkgs, ... }:
    let
      # Trois skills de mattpocock/skills qui ne recoupent pas Superpowers et qui
      # correspondent au dépôt : `retro` (hygiène de l'environnement agent),
      # `handoff` (travail multi-sessions), `wizard` (étapes humaines : Yubikey,
      # app iPhone, EdgeOS). Le reste du dépôt Matt suppose un issue tracker et
      # doublonne brainstorm/TDD/debug/review → non importé.
      matt = pkgs.fetchFromGitHub {
        owner = "mattpocock";
        repo = "skills";
        rev = "main";
        hash = "sha256-bP71OFKDmF7CRKS2glHeLjGwFMB/+DvgpOgayekyYTA=";
      };

      selected = [
        "engineering/retro"
        "engineering/wizard"
        "productivity/handoff"
      ];

      # Un seul dossier source (chemins réels, pas de symlinks : le scanner
      # d'OpenCode ne suit pas forcément les liens).
      bundle = pkgs.runCommand "opencode-skills" { } ''
        mkdir -p $out
        cp -r ${./skills}/. $out/
        ${lib.concatMapStringsSep "\n" (p: "cp -r ${matt}/skills/${p} $out/${baseNameOf p}") selected}
      '';
    in
    {
      # Les entrées explicites de `skills` ont la précédence la plus haute :
      # `using-git-worktrees` (version jj) écrase bien l'ID des autres sources.
      programs.opencode.settings.skills = [ "${bundle}" ];
    };
}
