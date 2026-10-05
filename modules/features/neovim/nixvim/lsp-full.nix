_:
let
  # Profil « full » (poste de travail, m4) : web/TS (angular, css, emmet,
  # eslint, html, json, tailwind, ts) + `lua_ls` (config nixvim) +
  # `rust_analyzer` (homelab-tools). Importé *en plus* du socle
  # (`generic.nixvim`) par le wrapper `darwin.neovim-full` — lot D.
  flake.modules.generic.nixvim-full.imports = lsp-full;

  lsp-full = [
    angular
    css
    emmet
    eslint
    html
    json
    lua
    rust
    tailwind
    ts
  ];

  angular = {
    lsp.servers.angularls = {
      enable = true;
      config.root_markers = [
        "angular.json"
        "nx.json"
      ];
    };
  };

  css = {
    lsp.servers.cssls.enable = true;
  };

  emmet = {
    lsp.servers.emmet_language_server = {
      enable = true;
      config.filetypes = [
        "html"
        "css"
        "scss"
        "sass"
        "less"
        "javascriptreact"
        "typescriptreact"
      ];
    };
  };

  eslint = {
    lsp.servers.eslint.enable = true;
  };

  html = {
    lsp.servers.html.enable = true;
  };

  json = {
    lsp.servers.jsonls.enable = true;
  };

  lua =
    { lib, ... }:
    {
      lsp.servers.lua_ls = {
        enable = true;
        config.settings.Lua = {
          runtime.version = "LuaJIT";
          workspace.library = [ (lib.nixvim.mkRaw "vim.env.VIMRUNTIME") ];
        };
      };
    };

  rust = {
    lsp.servers.rust_analyzer = {
      enable = true;
      config.settings."rust-analyzer".check.command = "clippy";
    };
  };

  tailwind = {
    lsp.servers.tailwindcss = {
      enable = true;
      config.filetypes = [
        "html"
        "css"
        "scss"
        "javascript"
        "javascriptreact"
        "typescript"
        "typescriptreact"
        "vue"
        "svelte"
      ];
    };
  };

  ts = {
    lsp.servers.ts_ls = {
      enable = true;
      config.settings = {
        typescript = {
          suggest.autoImports = true;
          preferences = {
            preferTypeOnlyAutoImports = true;
            includeCompletionsForModuleExports = true;
          };
          inlayHints = {
            includeInlayParameterNameHints = "all";
            includeInlayFunctionLikeReturnTypeHints = true;
            includeInlayVariableTypeHints = true;
          };
        };
        javascript = {
          suggest.autoImports = true;
          preferences = {
            preferTypeOnlyAutoImports = true;
            includeCompletionsForModuleExports = true;
          };
          inlayHints = {
            includeInlayParameterNameHints = "all";
            includeInlayFunctionLikeReturnTypeHints = true;
          };
        };
      };
    };
  };

in
{
  inherit flake;
}
