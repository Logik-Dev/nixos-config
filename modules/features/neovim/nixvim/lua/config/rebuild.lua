local M = {}

function M.run(command)
  vim.cmd("terminal " .. command)
end

return M
