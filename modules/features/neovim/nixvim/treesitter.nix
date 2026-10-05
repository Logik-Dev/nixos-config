_:
let

  flake.modules.generic.nixvim.imports = [ treesitter ];

  # Grammaire absente de nvim-treesitter. Source tirée du nixpkgs épinglé
  # (`tree-sitter-grammars.tree-sitter-nu`) plutôt que du rev du doc nixvim,
  # dont les queries `let-env` sont incohérentes avec le parser.
  #
  # hmts.nvim 1.3.0 (upstream inactif depuis juin 2025) utilise l'ancienne API
  # des prédicats treesitter : Neovim 0.12 passe désormais `match[id]` comme
  # *liste* de nœuds. Patch local de 2 lignes en attendant un fix amont.
  treesitter =
    { config, pkgs, ... }:
    let
      treesitter-nu-grammar = pkgs.tree-sitter.buildGrammar {
        language = "nu";
        version = pkgs.tree-sitter-grammars.tree-sitter-nu.version;
        src = pkgs.tree-sitter-grammars.tree-sitter-nu.src;
        meta.homepage = "https://github.com/nushell/tree-sitter-nu";
      };

      hmts-patched = pkgs.vimPlugins.hmts-nvim.overrideAttrs (old: {
        postPatch = (old.postPatch or "") + ''
          substituteInPlace plugin/hmts.lua \
            --replace-fail 'match[predicate[2]]:parent()' 'match[predicate[2]][1]:parent()' \
            --replace-fail 'local path_node = match[predicate[2]]' 'local path_node = match[predicate[2]][1]'
        '';
      });
    in
    {
      plugins = {

        treesitter = {
          enable = true;
          nixvimInjections = true;
          grammarPackages = config.plugins.treesitter.package.allGrammars ++ [ treesitter-nu-grammar ];
          languageRegister.nu = "nu";
          settings.highlight.enable = true;
          settings.indent.enable = true;
        };

        treesitter-refactor = {
          enable = false;
          settings = {
            highlight_definitions = {
              enable = true;
              # Set to false if you have an `updatetime` of ~100.
              clear_on_cursor_move = false;
            };
          };
        };

        hmts = {
          enable = true;
          package = hmts-patched;
        };
      };

      extraPlugins = [ treesitter-nu-grammar ];
    };

in
{
  inherit flake;
}
