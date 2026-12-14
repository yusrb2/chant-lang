-- Neovim native LSP setup for Chant (.chs)
-- Source this file or place it in ~/.config/nvim/after/ftplugin/chant.lua

vim.filetype.add({
  extension = {
    chs = "chant",
  },
})

vim.api.nvim_create_autocmd("FileType", {
  pattern = "chant",
  callback = function(ev)
    vim.bo[ev.buf].expandtab = true
    vim.bo[ev.buf].shiftwidth = 4
    vim.bo[ev.buf].tabstop = 4
    vim.bo[ev.buf].commentstring = "# %s"

    vim.lsp.start({
      name = "chant-lsp",
      cmd = { "chant", "lsp" },
      root_dir = vim.fs.dirname(vim.api.nvim_buf_get_name(ev.buf)),
    })
  end,
})
