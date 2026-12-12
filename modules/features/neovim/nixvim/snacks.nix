_:
let

  flake.modules.generic.nixvim.imports = [ snacks ];

  # La majorité des sous-modules snacks passe par le `settings` freeform
  # (seuls bigfile/notifier/quickfile/statuscolumn/words sont typés) : une
  # faute de frappe n'échoue qu'à l'exécution, d'où le bac à sable.
  snacks =
    { pkgs, ... }:
    let
      # Comme `keymaps.nix` : le déploiement du dashboard est class-aware.
      rebuildCommand =
        if pkgs.stdenv.hostPlatform.isDarwin then
          "sudo darwin-rebuild switch --flake .#m4"
        else
          "nh os switch";
    in
    {
      plugins.snacks = {
        enable = true;
        settings = {
          # Principe 4 : notifications pour les tâches longues (déploiement,
          # agents). Backend unique de `vim.notify` (noice cède la place).
          notifier = {
            enabled = true;
            timeout = 3000;
          };

          # Une seule colonne : replis ufo, signes git, diagnostics.
          # `folds.open` est à false par défaut dans snacks (seuls les plis
          # *fermés* portent une icône) : combiné à `foldcolumn = "0"`, rien
          # n'indiquerait qu'une région est pliable avant de l'avoir pliée.
          statuscolumn = {
            enabled = true;
            folds.open = true;
          };

          # Remplace dressing (prompts de pickers/select).
          input.enabled = true;

          # Principe 2 : le scope actif est mis en valeur, pas seulement les
          # guides verticaux.
          indent = {
            enabled = true;
            scope.enabled = true;
          };

          dashboard = {
            enabled = true;

            preset.keys = [
              {
                icon = " ";
                key = "f";
                desc = "Fichiers";
                action = ":lua Snacks.dashboard.pick('files')";
              }
              {
                icon = " ";
                key = "g";
                desc = "Rechercher";
                action = ":lua Snacks.dashboard.pick('live_grep')";
              }
              {
                icon = " ";
                key = "r";
                desc = "Récents";
                action = ":lua Snacks.dashboard.pick('oldfiles')";
              }
              {
                icon = " ";
                key = "n";
                desc = "Nouveau fichier";
                action = ":ene | startinsert";
              }
              {
                icon = " ";
                key = "c";
                desc = "nix flake check";
                action = ":lua Snacks.terminal.open('nix flake check')";
              }
              {
                icon = " ";
                key = "d";
                desc = "Déployer";
                action = ":lua require('config.rebuild').run('${rebuildCommand}')";
              }
              {
                icon = " ";
                key = "q";
                desc = "Quitter";
                action = ":qa";
              }
            ];

            sections = [
              { section = "header"; }
              {
                section = "keys";
                gap = 1;
                padding = 1;
              }
              {
                section = "recent_files";
                icon = "";
                title = "Récents";
                indent = 2;
                padding = 1;
                limit = 6;
              }
              # Pas de section `startup` : elle requiert `lazy.stats` et le
              # repo n'utilise pas lazy.nvim (erreur au rendu, vérifiée).
            ];
          };
        };
      };
    };

in
{
  inherit flake;
}
