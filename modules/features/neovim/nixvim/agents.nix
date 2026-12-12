_:
let
  # Profil full uniquement (m4) : intégration Claude Code dans l'éditeur.
  # opencode.nvim a été retiré (plugin v1-only) ; le CLI OpenCode v2 vit
  # hors nvim (TUI ou app iPhone).
  flake.modules.generic.nixvim-full.imports = [ agents ];

  agents = _: {
    plugins = {
      # `claudecode` (coder) et non `claude-code` (greggh) : ce dernier ne crée
      # que trois commandes et n'a aucune notion de sélection ni de buffer
      # (vérifié : pas un `getpos` dans sa source), c'est un terminal en split.
      # Celui-ci parle le protocole IDE par WebSocket, le même que l'extension
      # VS Code : la sélection part en `@selection`, les éditions reviennent en
      # diff à accepter.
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
            # Le diff s'ouvre dans son propre onglet, pas dans la fenêtre
            # courante.
            open_in_new_tab = true;
          };
        };
      };
    };

    keymaps = [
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
