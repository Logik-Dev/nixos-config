_:
let

  flake.modules.generic.nixvim.imports = [ plugins ];

  plugins = _: {
    plugins = {
      emmet.enable = true;
      tiny-inline-diagnostic.enable = true;
      trouble.enable = true;
      nui.enable = true;
      web-devicons.enable = true;
      web-devicons.autoLoad = true;
      which-key.enable = true;
      neo-tree.enable = true;
      otter.enable = true;
      comment.enable = true;
      nvim-autopairs.enable = true;
      render-markdown.enable = true;
      gitsigns.enable = true;

      # Refactor : recherche-remplacement (ripgrep, diff de remplacement) et
      # renommage LSP avec aperçu direct (buffer de saisie snacks).
      grug-far = {
        enable = true;
        settings = {
          engine = "ripgrep";
          engines.ripgrep.showReplaceDiff = true;
        };
      };
      inc-rename = {
        enable = true;
        settings.input_buffer_type = "snacks";
      };

      # Jujutsu : describe en buffer (à côté du diff), log, squash, undo…
      # `codediff` est le backend de diff choisi ; `jujutsu` arrive par les
      # dépendances du module.
      jj = {
        enable = true;
        settings = {
          picker.snacks = { };
          diff.backend = "codediff";
          cmd.describe.editor.type = "buffer";
        };
      };
      codediff.enable = true;

      crates = {
        enable = true;
        settings = {
          lsp = {
            enabled = true;
            actions = true;
            completion = true;
            hover = true;
          };
        };
      };
      neo-tree.settings = {
        window.mappings = {
          l = "open";
          h = "close_node";
          "<space>" = "none";

        };
      };

    };
  };
in
{

  inherit flake;
}
