_:
let

  flake.modules.generic.nixvim.imports = [ files ];

  # Lua non trivial dans de vrais fichiers (stylua + lua_ls les voient),
  # exposés dans le runtimepath sous `lua/config/*`.
  files = {
    extraFiles = {
      "lua/config/imports.lua".source = ./lua/config/imports.lua;
      "lua/config/cargo-fix.lua".source = ./lua/config/cargo-fix.lua;
      "lua/config/rebuild.lua".source = ./lua/config/rebuild.lua;
      "lua/config/format.lua".source = ./lua/config/format.lua;
    };
  };

in
{
  inherit flake;
}
