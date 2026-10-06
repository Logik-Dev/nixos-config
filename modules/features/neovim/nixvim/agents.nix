{ inputs, ... }:
let
  p = inputs.self.lib.prompts;

  # Profil full uniquement (m4) : agents dans l'éditeur. `opencode` réutilise
  # le binaire `pkgs.opencode` via les `dependencies` du module nixvim
  # (overlay 1.18.32 sous `nixpkgs.useGlobalPackages`) ; `claudecode` de même
  # (`pkgs.claude-code`). Le serveur lancé par l'éditeur démarre sur l'agent
  # `editor` (lecture seule), mais la découverte préfère un serveur DÉJÀ ouvert
  # au `server.start` ci-dessous : un opencode lancé dans un terminal est joint
  # tel quel, avec son agent et son `permission.edit = "allow"`. D'où la mention
  # `@agent` en tête de chaque prompt du corpus — seul garde-fou qui tienne quel
  # que soit le serveur découvert.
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

          # Contexte maison : `vim.g` accepte les fonctions lua sur Neovim 0.12
          # (vérifié, aller-retour compris), donc un placeholder se déclare en
          # nix. Rendre `nil` suffit à être omis du prompt rendu.
          contexts."@jj".__raw = ''
            function()
              local out = vim.system({ "jj", "diff", "--git" }, { text = true }):wait()
              if out.code ~= 0 or out.stdout == nil or out.stdout == "" then
                return nil
              end
              -- Borné comme `tool_output.max_bytes` de dev/opencode.nix : un
              -- diff entier part en input FRAIS, facturé 50x le cache-hit.
              local max = 16384
              if #out.stdout <= max then
                return out.stdout
              end
              return out.stdout:sub(1, max) .. "\n\n[diff tronqué à " .. max .. " octets sur " .. #out.stdout .. "]"
            end
          '';

          # Corpus partagé avec les commandes claude-code : seul l'en-tête de
          # contexte change, le corps vient de `dev/prompts/bodies/`.
          select.prompts = {
            explain = p.forOpencode {
              name = "explain";
              ctx = "Explique @this.";
              agent = "editor";
            };
            review = p.forOpencode {
              name = "review";
              ctx = "Relis @this.";
              agent = "reviewer";
            };
            fix = p.forOpencode {
              name = "fix";
              ctx = "Corrige @diagnostics.";
              agent = "editor";
            };
            # `...` ouvre `ask()` pré-rempli : on précise la cible avant envoi.
            test = p.forOpencode {
              name = "test";
              ctx = "Ajoute des tests pour @this.";
              agent = "editor";
              suffix = "...";
            };
            commit = p.forOpencode {
              name = "commit";
              ctx = "Diff courant :\n\n@jj";
              agent = "editor";
            };
          };

          server.start.__raw = ''
            function()
              require("snacks.terminal").open("opencode --port --agent editor", {
                win = { position = "right", enter = false },
              })
            end
          '';
        };
      };

      # `claudecode` (coder) et non `claude-code` (greggh) : ce dernier ne crée
      # que trois commandes et n'a aucune notion de sélection ni de buffer
      # (vérifié : pas un `getpos` dans sa source), c'est un terminal en split.
      # Celui-ci parle le protocole IDE par WebSocket, le même que l'extension
      # VS Code : la sélection part en `@selection`, les éditions reviennent en
      # diff à accepter — la même mécanique que le diff d'opencode, donc un seul
      # modèle mental des deux côtés.
      #
      # `settings` est freeform côté nixvim : chaque clé ci-dessous est relue
      # dans la source du plugin, une faute de frappe serait silencieuse.
      claudecode = {
        enable = true;
        settings = {
          terminal = {
            # Défaut 0.30 ; on garde la largeur de l'ancien `split_ratio`.
            split_width_percentage = 0.4;
            # Le terminal s'ouvre à la racine git plutôt que dans le dossier du
            # fichier : un seul cwd pour `nix flake check` et les tests.
            git_repo_cwd = true;
            # `provider` reste "auto", qui essaie snacks puis retombe sur le
            # terminal natif — snacks est là depuis le lot B.
          };
          # Rendre le focus au terminal après un envoi : on enchaîne en écrivant.
          focus_after_send = true;
          diff_opts = {
            # Comme opencode : le diff dans son propre onglet, pas dans la
            # fenêtre courante.
            open_in_new_tab = true;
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
        action = ''<Cmd>lua require("opencode").ask("@this ")<CR>'';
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
      # `ar` et `ao` relisent le corpus dans `vim.g` au lieu de redire le prompt
      # en dur : une seule formulation, celle de `dev/prompts/bodies/`.
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>ar";
        action = ''<Cmd>lua require("opencode").prompt(vim.g.opencode_opts.select.prompts.review)<CR>'';
        options.desc = "Review (read-only)";
      }
      # Opérateur : seul mode qui donne les motions et le `.` de répétition
      # (`<leader>aoip` sur un paragraphe, puis `.` sur le suivant).
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>ao";
        action.__raw = ''
          function()
            return require("opencode").operator(vim.g.opencode_opts.select.prompts.explain)
          end
        '';
        options = {
          desc = "Explain (operator)";
          expr = true;
        };
      }

      {
        mode = "n";
        key = "<leader>ac";
        action = "<Cmd>ClaudeCode<CR>";
        options.desc = "Claude Code (toggle)";
      }
      # Un seul keymap couvre les trois cas : `handle_send_normal` classe le
      # buffer par filetype et extrait les fichiers sélectionnés dans neo-tree,
      # oil et le picker snacks ; en visuel, la sélection part en `@selection`.
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>as";
        action = "<Cmd>ClaudeCodeSend<CR>";
        options.desc = "Send selection / tree files to Claude";
      }
      {
        mode = "n";
        key = "<leader>ad";
        action = "<Cmd>ClaudeCodeDiffAccept<CR>";
        options.desc = "Accept Claude diff";
      }
      {
        mode = "n";
        key = "<leader>aD";
        action = "<Cmd>ClaudeCodeDiffDeny<CR>";
        options.desc = "Deny Claude diff";
      }
      {
        mode = "n";
        key = "<leader>am";
        action = "<Cmd>ClaudeCodeSelectModel<CR>";
        options.desc = "Select Claude model";
      }
    ];
  };

in
{
  inherit flake;
}
