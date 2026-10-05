local M = {}

-- Ajoute les imports manquants (ts_ls) sur les fichiers JS/TS à l'écriture.
function M.add_missing_imports(bufnr)
  local clients = vim.lsp.get_clients { bufnr = bufnr, name = "ts_ls" }
  if #clients == 0 then
    return
  end

  local params = vim.lsp.util.make_range_params(bufnr, "utf-16")
  params.context = { only = { "source.addMissingImports.ts" }, diagnostics = {} }

  local results = vim.lsp.buf_request_sync(bufnr, "textDocument/codeAction", params, 1000)
  for client_id, res in pairs(results or {}) do
    for _, action in pairs(res.result or {}) do
      -- resolve the edit lazily if the server didn't send it inline
      if not action.edit and action.data then
        local client = vim.lsp.get_client_by_id(client_id)
        local resolved = client and client:request_sync("codeAction/resolve", action, 1000, bufnr)
        if resolved and resolved.result then
          action = resolved.result
        end
      end
      if action.edit then
        vim.lsp.util.apply_workspace_edit(action.edit, "utf-16")
      end
    end
  end
end

-- Retire les imports inutilisés (rust-analyzer) sur les fichiers Rust.
function M.remove_unused_imports(bufnr)
  local clients = vim.lsp.get_clients { bufnr = bufnr }
  if #clients == 0 then
    return
  end

  local params = vim.lsp.util.make_range_params(bufnr)
  params.context = { only = { "source.removeUnusedImports" }, diagnostics = {} }

  local result = vim.lsp.buf_request_sync(bufnr, "textDocument/codeAction", params, 3000)
  for _, res in pairs(result or {}) do
    for _, action in ipairs(res.result or {}) do
      if action.edit then
        vim.lsp.util.apply_workspace_edit(action.edit, "utf-8")
      end
    end
  end
end

return M
