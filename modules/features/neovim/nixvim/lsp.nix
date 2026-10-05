_:
let
  flake.modules.generic.nixvim.imports = lsp;

  lsp = [
    #asm
    angular
    bash
    common
    css
    emmet
    eslint
    html
    json
    lua
    nix
    nushell
    rust
    tailwind
    ts
    yaml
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

  common = {
    lsp.inlayHints.enable = true;
    # Buffer-local, posé sur LspAttach : n'existent que quand un serveur
    # est attaché. Les grn/gra/gri/grt/gO sont natifs depuis Neovim 0.11.
    lsp.keymaps = [
      {
        key = "gd";
        mode = "n";
        lspBufAction = "definition";
        options.desc = "Go to definition";
      }
      {
        key = "gD";
        mode = "n";
        lspBufAction = "declaration";
        options.desc = "Go to declaration";
      }
      {
        key = "K";
        mode = "n";
        lspBufAction = "hover";
        options.desc = "Hover";
      }
      {
        key = "<leader>cr";
        mode = "n";
        lspBufAction = "rename";
        options.desc = "Rename symbol";
      }
    ];
  };

  bash = {
    lsp.servers.bashls.enable = true;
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

  nushell = {
    lsp.servers.nushell.enable = true;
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

  yaml = {
    lsp.servers.yamlls.enable = true;
  };

  # `nixosConfig`/`darwinConfig` sont passés par les wrappers nixvim (args
  # documentés) ; le bac à sable fournit un stub `darwinConfig` par
  # `extraSpecialArgs`.
  nix =
    {
      pkgs,
      nixosConfig ? null,
      darwinConfig ? null,
      ...
    }:
    let
      hostConfig = if pkgs.stdenv.hostPlatform.isDarwin then darwinConfig else nixosConfig;
      hostName = hostConfig.networking.hostName;
      flakePath = hostConfig.constants.users.logikdev.flakeDir;
      osConfigurations =
        if pkgs.stdenv.hostPlatform.isDarwin then "darwinConfigurations" else "nixosConfigurations";
      withHost = opts: ''(builtins.getFlake "${flakePath}").${opts}'';
      osConfig = "${osConfigurations}.${hostName}.options";
      homeManagerConfig = ''homeConfigurations."logikdev@${hostName}".options'';
    in
    {
      plugins.lspconfig.enable = true;
      lsp.servers = {
        nil_ls.enable = true;
        nixd = {
          enable = true;

          config.settings.nixd = {
            nixpkgs.expr = "import <nixpkgs> {}";
            options = {
              nixos.expr = withHost osConfig;
              homeManager.expr = withHost homeManagerConfig;
              nixvim.expr = withHost ''homeConfigurations."logikdev@${hostName}".options.programs.nixvim.type.getSubOptions []'';
              flakeParts.expr = withHost "debug.options";
            };
          };
        };
      };
    };

in
{
  inherit flake;
}
