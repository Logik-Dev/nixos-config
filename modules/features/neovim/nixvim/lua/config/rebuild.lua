local M = {}

-- Principe 4 (`~/Homelab/corpus/archive/nixvim-sur-m4-plan.md` §03) : le déploiement devient une
-- tâche suivie par overseer — sortie dans un panneau, notification snacks à la
-- fin (`on_complete_notify` fait partie des composants `default`). Le profil
-- lite (hyper/sonicmaster) n'embarque pas overseer : repli sur un terminal.
function M.run(command)
  local ok, overseer = pcall(require, "overseer")
  if ok then
    overseer.new_task({ cmd = command, name = "Nix rebuild" }):start()
  else
    vim.cmd("terminal " .. command)
  end
end

return M
