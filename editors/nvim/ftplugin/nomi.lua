if vim.b.did_ftplugin then
  return
end
vim.b.did_ftplugin = 1

local bo = vim.bo
bo.commentstring = '// %s'
bo.comments = ':///,://'
bo.expandtab = true
bo.shiftwidth = 4
bo.tabstop = 4
bo.softtabstop = 4
-- nomi fmt's line width. Comments wrap to it while typing ('formatoptions' c)
-- and with gw; code does not ('formatoptions' t is removed), since nomi fmt
-- owns code layout. gq goes through 'formatexpr' when a setup points it at
-- the formatter, which leaves comments alone.
bo.textwidth = 100
vim.opt_local.formatoptions:remove('t')
vim.opt_local.formatoptions:append('cq')
-- A function that returns Bool is named with a `?` (`empty?`), so `w`, `*`
-- and `ciw` take the `?` with the name. 'iskeyword' is a set of characters,
-- so a `found??` is one word too.
vim.opt_local.iskeyword:append('?')

local undo = {
  'setlocal commentstring< comments< expandtab< shiftwidth< tabstop< softtabstop< textwidth< formatoptions< iskeyword<',
}

-- Highlighting. Needs the `nomi` parser (parser/nomi.so on 'runtimepath');
-- `make install-nvim` builds it. The parser is made first, with the html
-- injection query an Html literal needs (nomi.injections).
pcall(vim.treesitter.get_parser, 0, 'nomi', require('nomi.injections').parser_opts())
local ok, err = pcall(vim.treesitter.start, 0, 'nomi')
if ok then
  local wo = vim.wo[0][0]
  wo.foldmethod = 'expr'
  wo.foldexpr = 'v:lua.vim.treesitter.foldexpr()'
  wo.foldlevel = 99
  table.insert(undo, 'setlocal foldmethod< foldexpr< foldlevel<')
  -- `call`, not `lua`: `:lua` takes the rest of the line, `|` included, so
  -- every undo command joined after it would be read as Lua.
  table.insert(undo, 'call v:lua.vim.treesitter.stop()')

  -- Draw `//!` attached tests dimmed, except the one under the cursor.
  -- `vim.g.nomi_dim_attached_tests = false` and
  -- `vim.g.nomi_reveal_attached_test = false` turn the two parts off.
  table.insert(undo, require('nomi.attached_tests').attach(vim.api.nvim_get_current_buf()))

  -- Tree-sitter indentation comes from nvim-treesitter, not Neovim itself.
  -- Use it when that plugin is present; otherwise keep 'autoindent'.
  local has_nts, nts = pcall(require, 'nvim-treesitter')
  if has_nts and type(nts.indentexpr) == 'function' then
    bo.indentexpr = "v:lua.require'nvim-treesitter'.indentexpr()"
    table.insert(undo, 'setlocal indentexpr<')
  elseif vim.fn.exists('*nvim_treesitter#indent') == 1 then
    bo.indentexpr = 'nvim_treesitter#indent()'
    table.insert(undo, 'setlocal indentexpr<')
  end
elseif not vim.g.nomi_parser_warned then
  vim.g.nomi_parser_warned = true
  vim.notify(
    'nomi: no tree-sitter parser for Nomi, so no highlighting (run `make install-nvim`): ' .. tostring(err),
    vim.log.levels.WARN
  )
end

-- Test and run keys, matching LazyVim's test-extra layout. Set
-- `vim.g.nomi_keymaps = false` to skip them; the :Nomi* commands stay.
--
-- The test keys go to neotest when the nomi adapter is configured, and to the
-- terminal runner otherwise. The check runs at keypress (`runner.neotest`). These
-- buffer keys hide a lazy-loading setup's global ones, which would have
-- loaded neotest, so an installed neotest is required here, and that loads
-- it and runs its spec's `opts`, where the adapter is named. A setup without
-- neotest installed never loads it.
if vim.g.nomi_keymaps ~= false then
  local runner = require('nomi.runner')
  local function test_key(with_neotest, fallback)
    return function()
      local nt = runner.neotest()
      if nt then
        with_neotest(nt)
      else
        fallback()
      end
    end
  end
  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = 0, desc = desc })
    -- `exe`: a mapping command reads `|` as part of its keys, so a bare
    -- `nunmap` would swallow every undo command joined after it.
    table.insert(undo, "exe 'silent! nunmap <buffer> " .. lhs .. "'")
  end
  map('<leader>tr', test_key(function(nt)
    nt.run.run()
  end, runner.nearest), 'Nomi: run test under cursor')
  map('<leader>tt', test_key(function(nt)
    nt.run.run(vim.fn.expand('%:p'))
  end, runner.file), 'Nomi: run tests in file')
  map('<leader>tT', test_key(function(nt)
    nt.run.run(runner.root(0))
  end, runner.all), 'Nomi: run all tests')
  map('<leader>tl', test_key(function(nt)
    nt.run.run_last()
  end, runner.last), 'Nomi: rerun last')
  -- Debug the nearest test: neotest's dap strategy, or nvim-dap directly.
  map('<leader>td', test_key(function(nt)
    nt.run.run({ strategy = 'dap' })
  end, function()
    require('nomi.dap').nearest()
  end), 'Nomi: debug test under cursor')
  -- Going back in a paused session, beside nvim-dap's own step keys.
  map('<leader>dh', function()
    require('nomi.dap').step_back()
  end, 'Nomi: step back')
  map('<leader>dH', function()
    require('nomi.dap').reverse_continue()
  end, 'Nomi: reverse continue')
  map('<leader>cx', runner.run, 'Nomi: run file')
end

-- nvim-dap loaded since the plugin started, by a manager other than
-- lazy.nvim: register the adapter now. Never loads it.
if package.loaded.dap then
  require('nomi.dap').register(package.loaded.dap)
end

vim.b.undo_ftplugin = table.concat(undo, ' | ')
