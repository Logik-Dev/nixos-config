_:
let

  # Profil full uniquement (m4) : agents dans l'éditeur. `opencode` réutilise
  # le binaire `pkgs.opencode` via les `dependencies` du module nixvim
  # (overlay 1.18.32 sous `nixpkgs.useGlobalPackages`) ; `claudecode` de même
  # (`pkgs.claude-code`). Le serveur lancé par l'éditeur démarre sur l'agent
  # `editor` (lecture seule) ; `ar` passe en plus par le sous-agent `@reviewer`,
  # garanti sans écriture quel que soit le serveur découvert — la découverte
  # préfère un serveur déjà ouvert au `server.start` ci-dessous, donc
  # `--agent editor` ne couvre que les serveurs lancés par l'éditeur.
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
      {
        mode = [
          "n"
          "x"
        ];
        key = "<leader>ar";
        action = ''<Cmd>lua require("opencode").prompt("@reviewer Review @this for correctness and readability; cite file:line for each issue.")<CR>'';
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
        action.__raw = ''function() return require("opencode").operator("Explique @this") end'';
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
