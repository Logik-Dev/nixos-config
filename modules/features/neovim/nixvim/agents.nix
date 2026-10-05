_:
let

  # Profil full uniquement (m4) : agents dans l'éditeur. `opencode` réutilise
  # le binaire `pkgs.opencode` via les `dependencies` du module nixvim
  # (overlay 1.18.32 sous `nixpkgs.useGlobalPackages`) ; `claude-code` de même
  # (`pkgs.claude-code`). Le serveur lancé par l'éditeur démarre sur l'agent
  # `editor` (lecture seule) ; `ar` passe en plus par le sous-agent `@reviewer`,
  # garanti sans écriture quel que soit le serveur découvert.
  flake.modules.generic.nixvim-full.imports = [ agents ];

  agents = _: {
    plugins = {
      opencode = {
        enable = true;
        # API opencode-nvim 1.0.0 : `events.reload.enabled` (ex-`auto_reload`)
        # et `select.prompts` (ex-`prompts`) ; l'exemple du module nixvim est
        # périmé. Le reload pose `autoread` si l'utilisateur ne l'a pas fixé.
        settings = {
          events.reload.enabled = true;
          server.start.__raw = ''
            function()
              require("snacks.terminal").open("opencode --port --agent editor", {
                win = { position = "right", enter = false },
              })
            end
          '';
        };
      };

      claude-code = {
        enable = true;
        settings = {
          window = {
            position = "vertical";
            split_ratio = 0.4;
          };
          # Les variantes par défaut `<leader>cC`/`<leader>cV` polluent le
          # groupe `c` de la taxonomie ; le toggle `<C-,>` reste.
          keymaps.toggle.variants = {
            continue = false;
            verbose = false;
          };
        };
      };
    };

    keymaps = [
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>aa";
        action = ''<Cmd>lua require("opencode").ask("@this: ")<CR>'';
        options.desc = "Ask opencode";
      }
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>ap";
        action = ''<Cmd>lua require("opencode").select()<CR>'';
        options.desc = "opencode prompts/commands";
      }
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>ar";
        action = ''<Cmd>lua require("opencode").prompt("@reviewer Review @this for correctness and readability; cite file:line for each issue.")<CR>'';
        options.desc = "Review (read-only)";
      }
      {
        mode = "n";
        key = "<leader>ac";
        action = "<Cmd>ClaudeCode<CR>";
        options.desc = "Claude Code";
      }
    ];
  };

in
{
  inherit flake;
}
