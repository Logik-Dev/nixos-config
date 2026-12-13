{
  flake.modules.homeManager.agent-skills =
    { lib, pkgs, ... }:
    let
      # Trois skills de mattpocock/skills qui ne recoupent pas Superpowers et qui
      # correspondent au dépôt : `retro` (hygiène de l'environnement agent),
      # `handoff` (travail multi-sessions), `wizard` (étapes humaines : Yubikey,
      # app iPhone, EdgeOS). Le reste du dépôt Matt suppose un issue tracker et
      # doublonne brainstorm/TDD/debug/review → non importé.
      # `rev` DOIT être un sha de commit, jamais une branche : avec `rev = "main"`
      # le hash de contenu casse à chaque push amont, et tout le rebuild de m4
      # échoue en `hash mismatch` sur une dérivation fixed-output (vécu le
      # 2026-12-13). Bumper rev + hash explicitement (cf. docs/opencode-skills.md).
      matt = pkgs.fetchFromGitHub {
        owner = "mattpocock";
        repo = "skills";
        rev = "7dd7987c1ed67ba8703b93955830fc755546ec21";
        hash = "sha256-XdcE8AtB1Dfo+TeKo3cHxEHLbrZ8tkifE7/4ZStBIWo=";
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
