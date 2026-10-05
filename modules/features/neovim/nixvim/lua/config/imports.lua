local M = {}

-- Paramètres d'une code action « source » pour un buffer.
-- Les actions `source.*` ne dépendent pas du curseur : une plage 0,0 suffit,
-- ce qui évite `vim.lsp.util.make_range_params` — qui attend un *window id*,
-- pas un numéro de buffer (les handles de fenêtre commencent à 1000, donc
-- l'appeler avec un bufnr lève « Invalid window id: N » à l'écriture).
local function source_params(bufnr, kind)
  return {
    textDocument = vim.lsp.util.make_text_document_params(bufnr),
    range = {
      start = { line = 0, character = 0 },
      ["end"] = { line = 0, character = 0 },
    },
    context = { only = { kind }, diagnostics = {} },
  }
end

local function apply_action(action, client, bufnr)
  -- resolve the edit lazily if the server didn't send it inline
  if not action.edit and action.data and client then
    local resolved = client:request_sync("codeAction/resolve", action, 1000, bufnr)
    if resolved and resolved.result then
      action = resolved.result
    end
  end
  if action.edit then
    vim.lsp.util.apply_workspace_edit(action.edit, client and client.offset_encoding or "utf-16")
  end
end

-- Demande une code action `source.*` et applique les edits renvoyés.
local function run_source_action(bufnr, kind, opts)
  opts = opts or {}
  local clients = vim.lsp.get_clients { bufnr = bufnr, name = opts.name }
  if #clients == 0 then
    return
  end

  local params = source_params(bufnr, kind)
  local results = vim.lsp.buf_request_sync(bufnr, "textDocument/codeAction", params, opts.timeout_ms or 1000)
  for client_id, res in pairs(results or {}) do
    local client = vim.lsp.get_client_by_id(client_id)
    for _, action in pairs(res.result or {}) do
      apply_action(action, client, bufnr)
    end
  end
end

-- Ajoute les imports manquants (ts_ls) sur les fichiers JS/TS à l'écriture.
function M.add_missing_imports(bufnr)
  run_source_action(bufnr, "source.addMissingImports.ts", { name = "ts_ls", timeout_ms = 1000 })
end

-- Retire les imports inutilisés (rust-analyzer) sur les fichiers Rust.
function M.remove_unused_imports(bufnr)
  run_source_action(bufnr, "source.removeUnusedImports", { timeout_ms = 3000 })
end

return M
