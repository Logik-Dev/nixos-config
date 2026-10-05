local M = {}

function M.run()
  local root = vim.fn.systemlist("cargo locate-project --workspace --message-format plain 2>/dev/null")[1]
  local cwd = root and vim.fn.fnamemodify(root, ":h") or vim.fn.getcwd()
  vim.notify("cargo fix: running…", vim.log.levels.INFO)
  vim.fn.jobstart({ "cargo", "fix", "--allow-dirty", "--allow-staged" }, {
    cwd = cwd,
    on_exit = function(_, code)
      if code == 0 then
        vim.schedule(function()
          vim.notify("cargo fix: unused imports removed", vim.log.levels.INFO)
          vim.cmd "checktime"
        end)
      else
        vim.schedule(function()
          vim.notify("cargo fix: failed (exit " .. code .. ")", vim.log.levels.ERROR)
        end)
      end
    end,
  })
end

return M
