_:
let

  # Profil full uniquement (m4) : tâches suivies (principe 4). `rr` passe par
  # overseer quand il est là — repli terminal dans `lua/config/rebuild.lua`
  # pour le profil lite (hyper/sonicmaster).
  flake.modules.generic.nixvim-full.imports = [ tasks ];

  tasks = _: {
    plugins.overseer.enable = true;

    keymaps = [
      {
        mode = "n";
        key = "<leader>rt";
        action = "<Cmd>OverseerRun<CR>";
        options.desc = "Run task";
      }
      {
        mode = "n";
        key = "<leader>ro";
        action = "<Cmd>OverseerToggle<CR>";
        options.desc = "Task list";
      }
      {
        mode = "n";
        key = "<leader>rl";
        action = "<Cmd>OverseerTaskAction<CR>";
        options.desc = "Task actions (recent)";
      }
    ];
  };

in
{
  inherit flake;
}
