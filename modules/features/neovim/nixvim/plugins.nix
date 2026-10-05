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
