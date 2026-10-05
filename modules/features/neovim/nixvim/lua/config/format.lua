local M = {}

function M.toggle()
  vim.g.disable_autoformat = not vim.g.disable_autoformat
  local state = vim.g.disable_autoformat and "off" or "on"
  vim.notify("format on save: " .. state, vim.log.levels.INFO)
end

return M
