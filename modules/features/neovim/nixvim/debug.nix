_:
let
  # Profil full uniquement (m4) : debug (dap + dap-lldb + dap-ui) et tests
  # (neotest + adaptateur rust). Les serveurs n'en ont pas besoin (lot E2).
  flake.modules.generic.nixvim-full.imports = [ debug ];

  debug =
    { pkgs, ... }:
    let
      codelldb = pkgs.vscode-extensions.vadimcn.vscode-lldb.adapter;

      # neotest 5.20 appelle `filter_dir` pendant la découverte, dans un
      # contexte fast-event (callback uv) où `vim.wait` est interdit ;
      # l'adaptateur y appelle `cargo metadata` via `plenary Job:sync()` →
      # E5560 « vim.wait must not be called in a fast event context » et
      # « No tests found ». On remplace ce seul appel par le test d'intention
      # (exclure le dossier `target/` du projet) — sans quoi rien ne
      # fonctionne, et l'amont n'a pas le fix.
      neotest-rust-patched = pkgs.vimPlugins.neotest-rust.overrideAttrs (old: {
        postPatch = (old.postPatch or "") + ''
          substituteInPlace lua/neotest-rust/init.lua \
            --replace-fail \
            'return root .. Path.path.sep .. rel_path ~= cargo_metadata(root).target_directory' \
            'return rel_path ~= "target"'
        '';
      });
    in
    {
      # `cargo`/`rustc` : neotest-rust et `list_targets()` de dap-lldb lancent
      # `cargo build`, et `config.cargo-fix` lance `cargo fix` — hors devshell
      # le PATH de l'éditeur ne les a pas. `cargo-nextest` : neotest-rust
      # exécute `cargo nextest run` (pas `cargo test`), sans lui « No tests
      # found » / le run échoue.
      extraPackages = [
        pkgs.cargo
        pkgs.cargo-nextest
        pkgs.rustc
      ];

      plugins = {
        dap.enable = true;
        dap-ui.enable = true;

        # L'extension pose `dap.adapters.lldb` elle-même (serveur, `--port`).
        dap-lldb = {
          enable = true;
          settings.codelldb_path = "${codelldb}/bin/codelldb";
        };

        neotest = {
          enable = true;
          adapters.rust = {
            enable = true;
            package = neotest-rust-patched;

            # La stratégie `integrated` lance la commande dans un pty 120x40
            # et enregistre *tout* le flux, barre de progression comprise :
            # le journal contient alors les redessins (`\r`, `ESC[2K`,
            # `ESC[9A`) et des lignes complétées à 120 colonnes. Rejoué plus
            # tard dans un buffer terminal d'une autre largeur, ça s'affiche
            # en bouillie. Sans la barre, nextest écrit un flux linéaire
            # (seulement des couleurs SGR, rendues correctement).
            settings.args = [
              "--show-progress"
              "none"
            ];
          };
        };
      };

      keymaps = [
        # Debug (préfixe `d`, réservé au lot E)
        {
          mode = "n";
          key = "<leader>db";
          action = "<Cmd>lua require('dap').toggle_breakpoint()<CR>";
          options.desc = "Toggle breakpoint";
        }
        {
          mode = "n";
          key = "<leader>dB";
          action = "<Cmd>lua require('dap').set_breakpoint(vim.fn.input('Breakpoint condition: '))<CR>";
          options.desc = "Conditional breakpoint";
        }
        {
          mode = "n";
          key = "<leader>dc";
          action = "<Cmd>lua require('dap').continue()<CR>";
          options.desc = "Continue / start";
        }
        {
          mode = "n";
          key = "<leader>di";
          action = "<Cmd>lua require('dap').step_into()<CR>";
          options.desc = "Step into";
        }
        {
          mode = "n";
          key = "<leader>do";
          action = "<Cmd>lua require('dap').step_over()<CR>";
          options.desc = "Step over";
        }
        {
          mode = "n";
          key = "<leader>dO";
          action = "<Cmd>lua require('dap').step_out()<CR>";
          options.desc = "Step out";
        }
        {
          mode = "n";
          key = "<leader>dT";
          action = "<Cmd>lua require('dap-lldb').debug_test()<CR>";
          options.desc = "Debug test (cursor)";
        }
        {
          mode = "n";
          key = "<leader>dl";
          action = "<Cmd>lua require('dap').run_last()<CR>";
          options.desc = "Run last debug session";
        }
        {
          mode = "n";
          key = "<leader>dr";
          action = "<Cmd>lua require('dap').repl.open()<CR>";
          options.desc = "Debug REPL";
        }
        {
          mode = "n";
          key = "<leader>du";
          action = "<Cmd>lua require('dapui').toggle()<CR>";
          options.desc = "Toggle debug UI";
        }

        # Tests (préfixe `t`, réservé au lot E)
        {
          mode = "n";
          key = "<leader>tt";
          action = "<Cmd>lua require('neotest').run.run()<CR>";
          options.desc = "Test nearest";
        }
        {
          mode = "n";
          key = "<leader>tT";
          action = "<Cmd>lua require('neotest').run.run(vim.fn.expand('%'))<CR>";
          options.desc = "Test file";
        }
        {
          mode = "n";
          key = "<leader>ta";
          action = "<Cmd>lua require('neotest').run.run(vim.fn.getcwd())<CR>";
          options.desc = "Test all";
        }
        {
          mode = "n";
          key = "<leader>ts";
          action = "<Cmd>lua require('neotest').summary.toggle()<CR>";
          options.desc = "Test summary";
        }
        # `short` = le message d'échec du test, extrait du XML junit par
        # l'adaptateur (texte nu, sans ANSI). Sans lui, neotest n'a pas de
        # sortie *par test* : le cœur retombe sur le journal du run entier
        # (`result.output`), le même pour tous les tests.
        {
          mode = "n";
          key = "<leader>to";
          action = "<Cmd>lua require('neotest').output.open({ enter = true, auto_close = true, short = true })<CR>";
          options.desc = "Test output (failure)";
        }
        {
          mode = "n";
          key = "<leader>tO";
          action = "<Cmd>lua require('neotest').output.open({ enter = true, auto_close = true })<CR>";
          options.desc = "Test output (full run)";
        }
        {
          mode = "n";
          key = "<leader>tS";
          action = "<Cmd>lua require('neotest').run.stop()<CR>";
          options.desc = "Stop test";
        }
      ];

      extraConfigLua = ''
        -- dap-ui suit la session de debug.
        local dap = require("dap")
        local dapui = require("dapui")
        dap.listeners.after.event_initialized["dapui"] = function() dapui.open() end
        dap.listeners.before.event_terminated["dapui"] = function() dapui.close() end
        dap.listeners.before.event_exited["dapui"] = function() dapui.close() end

        -- CLT-only : le wrapper codelldb de nixpkgs pose le chemin debugserver
        -- de Xcode.app par défaut (`--set-default`) ; s'il est absent, prendre
        -- celui des Command Line Tools (xcrun ne sait pas le trouver, on
        -- sonde les deux emplacements connus).
        for _, p in ipairs({
          "/Applications/Xcode.app/Contents/SharedFrameworks/LLDB.framework/Versions/A/Resources/debugserver",
          "/Library/Developer/CommandLineTools/Library/PrivateFrameworks/LLDB.framework/Versions/A/Resources/debugserver",
        }) do
          if vim.fn.executable(p) == 1 then
            vim.env.LLDB_DEBUGSERVER_PATH = p
            break
          end
        end
      '';
    };
in
{
  inherit flake;
}
