{ inputs, ... }:
{

  imports = [ inputs.treefmt-nix.flakeModule ];

  perSystem =
    { pkgs, ... }:
    {
      treefmt = {
        projectRootFile = "flake.nix";
        programs.nixfmt.enable = true;
        programs.nixfmt.package = pkgs.nixfmt;
        programs.deadnix.enable = true;
        programs.statix.enable = true;
        programs.ruff.enable = true;
        programs.rustfmt.enable = true;
        programs.stylua.enable = true;
        # CSS/JS de lab-doc uniquement : les includes par défaut de prettier
        # toucheraient markdown/json/yaml (tout le dépôt).
        programs.prettier.enable = true;
        programs.prettier.includes = [
          "*.css"
          "*.js"
        ];
        # nufmt a été retiré de treefmt-nix en amont (absent du rev épinglé) :
        # on le câble à la main. Il formate en place, comme treefmt l'attend.
        settings.formatter.nufmt = {
          command = "${pkgs.nufmt}/bin/nufmt";
          includes = [ "*.nu" ];
        };
        # ruff 0.16 active 413 règles par défaut, dont DTZ/PLW/S qui échouent
        # sur des scripts préexistants ; on cible le jeu classique E4/E7/E9/F.
        settings.formatter.ruff-check.options = [ "--select=E4,E7,E9,F" ];
        # statix rewrites structure and nixfmt reindents; run nixfmt last so the
        # two formatters converge (otherwise the treefmt check oscillates).
        settings.formatter.nixfmt.priority = 10;
      };
    };

}
