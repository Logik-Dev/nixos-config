_:
let

  # Profil full uniquement (m4) : outline de symboles en colonnes (LSP).
  flake.modules.generic.nixvim-full.imports = [ navbuddy ];

  navbuddy = _: {
    plugins.navbuddy.enable = true;

    keymaps = [
      {
        mode = "n";
        key = "<leader>cs";
        action = ''<Cmd>lua require("nvim-navbuddy").open()<CR>'';
        options.desc = "Symbols outline (navbuddy)";
      }
    ];
  };

in
{
  inherit flake;
}
