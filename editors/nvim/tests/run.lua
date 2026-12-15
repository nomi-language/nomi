-- Headless checks of the plugin's test keys: `make test-nvim`, which builds
-- the parser first and runs
--   nvim --headless -u NONE -i NONE -l editors/nvim/tests/run.lua
-- neotest, lazy.nvim and snacks.nvim are stubs; nothing here runs `nomi`.
local plugin = vim.fs.dirname(vim.fs.dirname(vim.fs.normalize(debug.getinfo(1, 'S').source:sub(2))))
vim.opt.rtp:prepend(plugin)
vim.g.mapleader = ' '
vim.treesitter.language.register('nomi', 'nomi')
if not pcall(vim.treesitter.language.add, 'nomi') then
  io.stderr:write('no nomi parser under ' .. plugin .. '/parser; run `make build-nvim-parser`\n')
  os.exit(1)
end

local failures, current = 0, ''

local function check(cond, msg)
  if not cond then
    failures = failures + 1
    io.stderr:write(('FAIL %s: %s\n'):format(current, msg))
  end
end

local function eq(got, want, what)
  check(vim.deep_equal(got, want), ('%s = %s, want %s'):format(what, vim.inspect(got), vim.inspect(want)))
end

-- Every command the runner started, through a Snacks stub.
local ran = {}
_G.Snacks = {
  terminal = {
    open = function(cmd)
      table.insert(ran, cmd)
      return {
        buf_valid = function()
          return false
        end,
      }
    end,
  },
}

local notes = {}
vim.notify = function(msg)
  table.insert(notes, msg)
end

local function reset_modules()
  for name in pairs(package.loaded) do
    if name == 'neotest' or name:match('^neotest%.') or name:match('^nomi') or name:match('^lazy')
      or name == 'dap' or name == 'nio' then
      package.loaded[name] = nil
    end
  end
  package.preload.neotest = nil
  package.preload['neotest.config'] = nil
  -- An nvim-dap installed on this machine must not stand in for the stubs.
  package.preload.dap = function()
    error("module 'dap' not found")
  end
end

local dir = vim.fn.tempname()
vim.fn.mkdir(dir, 'p')
dir = vim.uv.fs_realpath(dir)
vim.fn.writefile({}, dir .. '/nomi.toml')

local function write(name, lines)
  local path = dir .. '/' .. name
  vim.fn.writefile(lines, path)
  return path
end

local function last_line()
  local cmd = ran[#ran]
  return cmd and tonumber(cmd[5])
end

local function test(name, fn)
  current = name
  ran, notes = {}, {}
  reset_modules()
  vim.cmd('silent! %bwipeout!')
  local ok, err = pcall(fn)
  check(ok, tostring(err))
end

local source = {
  'import std::io', --  1
  '', --  2
  '//! assert double(2) == 4', --  3
  'fn double(x: Int) -> Int', --  4
  '    x * 2', --  5
  'end', --  6
  '', --  7
  'test "a"', --  8
  '    assert True', --  9
  'end', -- 10
  '', -- 11
  'group "g"', -- 12
  '    test "b"', -- 13
  '        assert True', -- 14
  '    end', -- 15
  'end', -- 16
}

local function open(name)
  local path = write(name, source)
  vim.cmd('edit ' .. vim.fn.fnameescape(path))
  vim.bo.filetype = 'nomi'
  return path, vim.api.nvim_get_current_buf()
end

local function insert_above(buf, n)
  local lines = {}
  for i = 1, n do
    lines[i] = '// added ' .. i
  end
  vim.api.nvim_buf_set_lines(buf, 1, 1, false, lines)
end

test('rerun last finds a moved test by name', function()
  local runner = require('nomi.runner')
  local path, buf = open('moved_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 14, 8 })
  runner.nearest()
  eq(ran[1], { 'nomi', 'test', path, '--line', '13' }, 'nearest command')
  insert_above(buf, 3)
  runner.last()
  eq(last_line(), 16, 'rerun line after three lines were added above')
  runner.last()
  eq(last_line(), 16, 'second rerun line')
end)

test('rerun last finds an attached test after its prompt is edited', function()
  local runner = require('nomi.runner')
  local _, buf = open('attached_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 3, 5 })
  runner.nearest()
  eq(last_line(), 3, 'nearest line')
  insert_above(buf, 2)
  vim.api.nvim_buf_set_lines(buf, 4, 5, false, { '//! assert double(2) == 5' })
  runner.last()
  eq(last_line(), 5, 'rerun line of the edited, moved prompt')
end)

test('rerun last of a group header reruns the group', function()
  local runner = require('nomi.runner')
  local _, buf = open('group_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 12, 0 })
  runner.nearest()
  eq(last_line(), 12, 'nearest line')
  insert_above(buf, 1)
  runner.last()
  eq(last_line(), 13, 'rerun line')
end)

test('rerun last of a deleted test runs nothing', function()
  local runner = require('nomi.runner')
  local _, buf = open('deleted_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 9, 4 })
  runner.nearest()
  vim.api.nvim_buf_set_lines(buf, 7, 11, false, {})
  runner.last()
  eq(#ran, 1, 'commands run')
  check(notes[#notes] and notes[#notes]:find('"a"', 1, true) and notes[#notes]:find('no longer in', 1, true),
    'notification ' .. vim.inspect(notes))
end)

test('rerun last reads a file with no loaded buffer from disk', function()
  local runner = require('nomi.runner')
  local path = write('disk_test.nomi', source)
  runner.test_uri_line(vim.uri_from_fname(path), 8)
  eq(ran[1], { 'nomi', 'test', path, '--line', '8' }, 'code lens command')
  local moved = vim.list_extend({ '// one', '// two' }, source)
  vim.fn.writefile(moved, path)
  runner.last()
  eq(last_line(), 10, 'rerun line from disk')
end)

test('rerun last of a file run repeats it', function()
  local runner = require('nomi.runner')
  local path = open('file_test.nomi')
  runner.file()
  runner.last()
  eq(ran[2], { 'nomi', 'test', path }, 'rerun command')
end)

-- neotest detection. The stub `neotest` module stands for a lazy plugin:
-- requiring it runs the spec's `opts`, which may name the adapter.
local function stub_neotest(names_adapter)
  local calls = {}
  package.preload.neotest = function()
    local adapters = {}
    if names_adapter then
      table.insert(adapters, require('nomi.neotest'))
    end
    package.loaded['neotest.config'] = { adapters = adapters }
    local function record(name)
      return function(...)
        table.insert(calls, { name, ... })
      end
    end
    return { run = { run = record('run'), run_last = record('run_last') } }
  end
  return calls
end

local function press(lhs)
  local map = vim.fn.maparg(lhs, 'n', false, true)
  check(map.buffer == 1 and map.callback, lhs .. ' is not a buffer mapping with a callback')
  if map.callback then
    map.callback()
  end
end

local function open_with_ftplugin(name)
  local path, buf = open(name)
  vim.b.did_ftplugin = nil
  vim.cmd('runtime! ftplugin/nomi.lua')
  return path, buf
end

test('a lazy neotest that names the adapter gets the keys', function()
  package.loaded['lazy.core.config'] = { plugins = { neotest = {} } }
  local calls = stub_neotest(true)
  open_with_ftplugin('lazy_test.nomi')
  check(package.loaded.neotest == nil, 'opening a file loaded neotest')
  press('<leader>tl')
  eq(calls[1], { 'run_last' }, 'neotest call')
  eq(#ran, 0, 'terminal commands')
end)

test('a lazy neotest without the adapter leaves the keys to the runner', function()
  package.loaded['lazy.core.config'] = { plugins = { neotest = {} } }
  local calls = stub_neotest(false)
  open_with_ftplugin('no_adapter_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 9, 4 })
  press('<leader>tr')
  eq(#calls, 0, 'neotest calls')
  eq(last_line(), 8, 'runner line')
end)

test('without neotest installed it is never loaded', function()
  package.loaded['lazy.core.config'] = { plugins = {} }
  local required = false
  package.preload.neotest = function()
    required = true
    return {}
  end
  open_with_ftplugin('none_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 9, 4 })
  press('<leader>tr')
  check(not required, 'neotest was required')
  eq(last_line(), 8, 'runner line')
end)

-- The neotest adapter's ids: an attached test's id must survive lines added
-- above it, which its displayed name (with line numbers) does not.
test('neotest ids of attached tests ignore their lines', function()
  package.loaded['nio'] = { scheduler = function() end }
  package.loaded['neotest.lib'] = {
    files = {
      read = function(p)
        return table.concat(vim.fn.readfile(p), '\n')
      end,
    },
    positions = {
      parse_tree = function(positions, opts)
        local ids = {}
        for _, pos in ipairs(positions) do
          if pos.type == 'test' then
            table.insert(ids, opts.position_id(pos, {}))
          end
        end
        return ids
      end,
    },
  }
  local adapter = require('nomi.neotest')
  local path = write('ids_test.nomi', source)
  local before = adapter.discover_positions(path)
  vim.fn.writefile(vim.list_extend({ '// one' }, source), path)
  local after = adapter.discover_positions(path)
  eq(after, before, 'ids after a line is added')
  eq(before[1], path .. '::double //! test #1', 'attached id')
  eq(before[2], path .. '::a', 'test id')
end)

-- An attached test's owner is named as `nomi test` names it: a function of a
-- type, in its body or an impl block, as `Type.fn`, and an impl block itself
-- as `impl`.
test('attached owners name a type function Type.fn', function()
  local lines = {
    '//! assert sharks(2) == 4', --  1
    'fn sharks(n: Int) -> Int', --  2
    '    n * 2', --  3
    'end', --  4
    '', --  5
    'struct Place', --  6
    '    x: Int', --  7
    '', --  8
    '    //! assert Place.toward(Place{x: 1}, 3).x == 4', --  9
    '    fn toward(place: Place, by: Int) -> Place', -- 10
    '        {..place, x: place.x + by}', -- 11
    '    end', -- 12
    'end', -- 13
    '', -- 14
    '//! assert True', -- 15
    'impl Named for Place', -- 16
    '    //! assert Named.name(Place{x: 1}) == "place"', -- 17
    '    fn name(place: Place) -> String', -- 18
    '        "place"', -- 19
    '    end', -- 20
    'end', -- 21
  }
  local text = table.concat(lines, '\n')
  local root = vim.treesitter.get_string_parser(text, 'nomi'):parse()[1]:root()
  local owners = {}
  local function walk(node)
    if node:type() == 'attached_test_prompt' then
      table.insert(owners, require('nomi.runner').attached_owner(node, text))
      return
    end
    for child in node:iter_children() do
      if child:named() then
        walk(child)
      end
    end
  end
  walk(root)
  eq(owners, { 'sharks', 'Place.toward', 'impl', 'Place.name' }, 'owners')
end)

-- A neotest tree of one file holding two tests, with just the methods the
-- adapter's `results` calls.
local function stub_tree(path)
  local function node(data, children)
    local n = { _data = data, _children = children or {} }
    function n:data()
      return self._data
    end
    function n:children()
      return self._children
    end
    function n:iter_nodes()
      local all = {}
      local function walk(x)
        table.insert(all, x)
        for _, c in ipairs(x._children) do
          walk(c)
        end
      end
      walk(self)
      local i = 0
      return function()
        i = i + 1
        if all[i] then
          return i, all[i]
        end
      end
    end
    return n
  end
  local ok = node({ type = 'test', id = path .. '::ok', path = path, range = { 0, 0, 2, 1 } })
  local bad = node({ type = 'test', id = path .. '::bad', path = path, range = { 4, 0, 7, 1 } })
  return node({ type = 'file', id = path, path = path, range = { 0, 0, 8, 0 } }, { ok, bad })
end

local function stub_neotest_lib()
  package.loaded['nio'] = {
    scheduler = function() end,
    fn = { tempname = vim.fn.tempname },
  }
  package.loaded['neotest.lib'] = {
    files = {
      read = function(p)
        return table.concat(vim.fn.readfile(p, 'b'), '\n')
      end,
    },
  }
end

local function run_results(path, lines)
  local out = vim.fn.tempname()
  vim.fn.writefile(lines, out, 'b')
  local adapter = require('nomi.neotest')
  return adapter.results({}, { output = out, code = 1 }, stub_tree(path)), out
end

local function read_output(result)
  return table.concat(vim.fn.readfile(result.output, 'b'), '\n')
end

local esc = '\27'

-- A test record as `nomi test --format json` prints it: `type` first, which
-- is what the adapter looks for on each line.
local function record(fields)
  return '{"type":"test",' .. vim.json.encode(fields):sub(2)
end

test('neotest runs nomi with color forced', function()
  stub_neotest_lib()
  local path = write('spec_test.nomi', source)
  local tree = stub_tree(path)
  local spec = require('nomi.neotest').build_spec({ tree = tree })
  eq(spec.env, { NOMI_COLOR = 'always' }, 'env')
  eq(spec.command, { 'nomi', 'test', path, '--format', 'json' }, 'command')
end)

test('neotest output shows the colored report, diagnostics the plain message', function()
  stub_neotest_lib()
  local path = write('report_test.nomi', source)
  local red_fail = esc .. '[1m' .. esc .. '[31mFAIL' .. esc .. '[0m a :: bad\n  ' .. esc .. '[2mline 7: assertion failed' .. esc .. '[0m\n'
  local records = {
    record({
      file = path, line = 1, end_line = 3, name = 'a :: ok', status = 'passed',
      message = '', report = esc .. '[32mok' .. esc .. '[0m a :: ok\n',
    }),
    record({
      file = path, line = 5, end_line = 8, name = 'a :: bad', status = 'failed',
      message = '  line 7: assertion failed', error_line = 7, report = red_fail,
    }),
    '{"type":"summary","passed":1,"failed":1,"blocked":0}',
  }
  local results = run_results(path, records)
  local ok, bad = results[path .. '::ok'], results[path .. '::bad']
  eq(ok.status, 'passed', 'ok status')
  eq(read_output(ok), esc .. '[32mok' .. esc .. '[0m a :: ok\n', 'ok output')
  eq(bad.status, 'failed', 'bad status')
  eq(read_output(bad), red_fail, 'bad output')
  eq(bad.short, 'line 7: assertion failed', 'short')
  eq(bad.errors, { { message = 'line 7: assertion failed', line = 6 } }, 'errors')
  eq(results[path].status, 'failed', 'file status')
end)

-- A case `nomi test --timeout` stopped is a failed record at the line it was
-- running, its message the limit and then the stack.
test('neotest shows a timed-out test as failed at the line it was running', function()
  stub_neotest_lib()
  local path = write('timeout_test.nomi', source)
  local message = '  line 7: did not finish within 10s, so it was stopped\n'
    .. '  it was running:\n'
    .. '    timeout_test.nomi:7 in spin\n'
    .. '    timeout_test.nomi:6 in bad\n'
    .. '  help: `nomi test --timeout <duration>` sets how long a case may run (10s unless given), '
    .. 'and `--timeout 0` removes the limit'
  local records = {
    record({ file = path, line = 1, name = 'a :: ok', status = 'passed', message = '' }),
    record({ file = path, line = 5, name = 'a :: bad', status = 'failed', message = message, error_line = 7 }),
    '{"type":"summary","passed":1,"failed":1,"blocked":0}',
  }
  local results = run_results(path, records)
  local bad = results[path .. '::bad']
  eq(bad.status, 'failed', 'status')
  eq(bad.short, 'line 7: did not finish within 10s, so it was stopped', 'short')
  eq(bad.errors[1].line, 6, 'error line')
  check(bad.errors[1].message:find('timeout_test.nomi:7 in spin', 1, true) ~= nil,
    'the message carries the stack: ' .. bad.errors[1].message)
  eq(results[path].status, 'failed', 'file status')
end)

-- A test in a group's `subtests` block reports once per row, each record at
-- the test's line: the position fails when any row does, and shows each
-- row's report.
test('neotest folds the rows of a group subtests block into their test', function()
  stub_neotest_lib()
  local path = write('rows_test.nomi', source)
  local records = {
    record({
      file = path, line = 5, name = 'a [memory] :: bad', status = 'passed',
      message = '', report = 'ok a [memory] :: bad\n',
    }),
    record({
      file = path, line = 5, name = 'a [sqlite] :: bad', status = 'failed',
      message = '  line 7: assertion failed', error_line = 7,
      report = 'FAIL a [sqlite] :: bad\n  line 7: assertion failed\n',
    }),
    '{"type":"summary","passed":1,"failed":1,"blocked":0}',
  }
  local results = run_results(path, records)
  local bad = results[path .. '::bad']
  eq(bad.status, 'failed', 'status')
  eq(bad.short, 'a [sqlite] :: bad', 'short names the failed row')
  eq(bad.errors[1].line, 6, 'error line')
  eq(read_output(bad), 'ok a [memory] :: bad\nFAIL a [sqlite] :: bad\n  line 7: assertion failed\n', 'output')
end)

test('neotest output falls back to plain text without a report', function()
  stub_neotest_lib()
  local path = write('plain_test.nomi', source)
  local records = {
    record({ file = path, line = 1, name = 'a :: ok', status = 'passed', message = '' }),
    record({
      file = path, line = 5, name = 'a :: bad', status = 'failed',
      message = '  line 7: assertion failed', error_line = 7,
    }),
    '{"type":"summary","passed":1,"failed":1,"blocked":0}',
  }
  local results = run_results(path, records)
  eq(read_output(results[path .. '::ok']), 'ok a :: ok\n', 'ok output')
  eq(read_output(results[path .. '::bad']), 'FAIL a :: bad\nline 7: assertion failed\n', 'bad output')
end)

-- A test's own output (`dbg`, `io.print`) is in its record's `report`, under
-- the ok line, so a passing test's output file holds its `dbg` line.
test('neotest output of a passing test holds its dbg line', function()
  stub_neotest_lib()
  local path = write('dbg_test.nomi', source)
  local dbg = '  ' .. esc .. '[36mdbg' .. esc .. '[0m ' .. esc .. '[2mline 2:' .. esc .. '[0m '
    .. esc .. '[33m5' .. esc .. '[0m = ' .. esc .. '[33m5' .. esc .. '[0m\n'
  local report = esc .. '[32mok' .. esc .. '[0m a :: ok\n' .. dbg .. '  printed\n'
  local records = {
    record({
      file = path, line = 1, end_line = 3, name = 'a :: ok', status = 'passed',
      message = '', output = 'dbg line 2: 5 = 5\nprinted\n', report = report,
    }),
    '{"type":"summary","passed":1,"failed":0,"blocked":0}',
  }
  local results = run_results(path, records)
  local ok = results[path .. '::ok']
  eq(ok.status, 'passed', 'ok status')
  eq(read_output(ok), report, 'ok output')
end)

test('neotest with no JSON results reports plain text', function()
  stub_neotest_lib()
  local path = write('nojson_test.nomi', source)
  local results = run_results(path, { esc .. '[31mpanic: boom' .. esc .. '[0m' })
  local r = results[path .. '::bad']
  eq(r.status, 'failed', 'status')
  check(r.short:find('Output began: panic: boom', 1, true) ~= nil, 'short = ' .. r.short)
  check(not r.short:find(esc, 1, true), 'short carries escapes: ' .. vim.inspect(r.short))
end)

-- nvim-dap. The stub records each session it is asked to run.
local function stub_dap()
  local dap = {
    adapters = {},
    configurations = {},
    runs = {},
    travels = {},
    listeners = { before = {}, after = {} },
    requests = {},
  }
  function dap.run(config)
    table.insert(dap.runs, config)
  end
  function dap.step_back()
    table.insert(dap.travels, 'step_back')
  end
  function dap.reverse_continue()
    table.insert(dap.travels, 'reverse_continue')
  end
  function dap.step_into(opts)
    table.insert(dap.travels, { step_into = opts })
  end
  -- A running Nomi session that records its requests and answers
  -- setFunctionBreakpoints as `nomi dap` would, with no function named
  -- `nope`.
  dap.running = {
    config = { type = 'nomi' },
    capabilities = { supportsFunctionBreakpoints = true, supportsStepInTargetsRequest = true },
  }
  function dap.running:request(command, args, callback)
    table.insert(dap.requests, { command = command, args = args })
    local bps = {}
    for _, b in ipairs(args.breakpoints or {}) do
      table.insert(bps, b.name == 'nope' and { verified = false, message = 'no function named `nope`' } or { verified = true })
    end
    callback(nil, { breakpoints = bps })
  end
  function dap.session()
    return dap.current
  end
  package.preload.dap = function()
    return dap
  end
  return dap
end

local function source_plugin()
  vim.g.loaded_nomi = nil
  vim.g.nomi_lsp = false
  vim.cmd('runtime plugin/nomi.lua')
end

local nomi_adapter = { type = 'executable', command = 'nomi', args = { 'dap' } }

test('the plugin registers the dap adapter when lazy.nvim loads nvim-dap, never loading it', function()
  local dap = stub_dap()
  local required = false
  local preload = package.preload.dap
  package.preload.dap = function()
    required = true
    return preload()
  end
  source_plugin()
  open_with_ftplugin('dap_lazy_test.nomi')
  check(not required, 'loading the plugin and opening a file required nvim-dap')
  eq(dap.adapters.nomi, nil, 'adapter before nvim-dap loads')
  package.loaded.dap = dap
  vim.api.nvim_exec_autocmds('User', { pattern = 'LazyLoad', data = 'nvim-dap' })
  eq(dap.adapters.nomi, nomi_adapter, 'adapter after nvim-dap loads')
  eq(#dap.configurations.nomi, 3, 'configurations')
  eq(dap.configurations.nomi[1].mode, 'run', 'first configuration mode')
end)

test('an adapter the user defined is kept', function()
  local dap = stub_dap()
  dap.adapters.nomi = { type = 'executable', command = '/opt/nomi', args = { 'dap' } }
  dap.configurations.nomi = {}
  package.loaded.dap = dap
  source_plugin()
  eq(dap.adapters.nomi.command, '/opt/nomi', 'adapter command')
  eq(dap.configurations.nomi, {}, 'configurations')
end)

test('a Debug lens starts nvim-dap on its test, and on main', function()
  local dap = stub_dap()
  source_plugin()
  local path = write('lens_test.nomi', source)
  vim.lsp.commands['nomi.debugTest']({ arguments = { vim.uri_from_fname(path), 8 } })
  eq(dap.runs[1], {
    type = 'nomi', request = 'launch', name = 'Debug test at lens_test.nomi:8',
    mode = 'test', program = path, line = 8, cwd = dir,
  }, 'test session')
  eq(dap.adapters.nomi, nomi_adapter, 'adapter')
  vim.lsp.commands['nomi.debugMain']({ arguments = { vim.uri_from_fname(path) } })
  eq(dap.runs[2], {
    type = 'nomi', request = 'launch', name = 'Debug lens_test.nomi', mode = 'run', program = path, cwd = dir,
  }, 'main session')
end)

test('the debug key debugs the test under the cursor, else main, through nvim-dap', function()
  local dap = stub_dap()
  local path = open_with_ftplugin('key_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 9, 4 })
  press('<leader>td')
  eq(dap.runs[1] and dap.runs[1].line, 8, 'test line')
  eq(dap.runs[1] and dap.runs[1].program, path, 'program')
  vim.api.nvim_win_set_cursor(0, { 5, 4 })
  press('<leader>td')
  eq(dap.runs[2] and dap.runs[2].mode, 'run', 'mode outside a test')
end)

test('the step back keys and :NomiDebug back and reverse go back through nvim-dap', function()
  local dap = stub_dap()
  source_plugin()
  open_with_ftplugin('back_test.nomi')
  press('<leader>dh')
  press('<leader>dH')
  vim.cmd('NomiDebug back')
  vim.cmd('NomiDebug reverse')
  eq(dap.travels, { 'step_back', 'reverse_continue', 'step_back', 'reverse_continue' }, 'requests')
end)

test(':NomiDebug target asks nvim-dap which call to step into', function()
  local dap = stub_dap()
  source_plugin()
  vim.cmd('NomiDebug target')
  eq(dap.travels, { { step_into = { askForTargets = true } } }, 'requests')
end)

test(':NomiDebug break toggles function breakpoints, sent to the running session and to each new one', function()
  local dap = stub_dap()
  package.loaded.dap = dap
  source_plugin()
  local nomi_dap = require('nomi.dap')
  nomi_dap.function_breakpoints = {}
  vim.cmd('NomiDebug break Account.deposit')
  eq(dap.requests, {}, 'requests with no session')
  dap.current = dap.running
  vim.cmd('NomiDebug break nope')
  eq(dap.requests[1], {
    command = 'setFunctionBreakpoints',
    args = { breakpoints = { { name = 'Account.deposit' }, { name = 'nope' } } },
  }, 'request to the running session')
  check(notes[#notes] and notes[#notes]:find('no function named `nope`', 1, true), 'notification ' .. vim.inspect(notes))
  vim.cmd('NomiDebug break nope')
  eq(dap.requests[2].args, { breakpoints = { { name = 'Account.deposit' } } }, 'after removing nope')
  dap.current = nil
  local hook = dap.listeners.before.event_initialized['nomi.function_breakpoints']
  check(hook ~= nil, 'no listener on a session starting')
  hook(dap.running)
  eq(dap.requests[3].args, { breakpoints = { { name = 'Account.deposit' } } }, 'sent to a new session')
  package.loaded.dap = nil
  nomi_dap.function_breakpoints = {}
end)

test('without nvim-dap the debug key says so', function()
  open_with_ftplugin('nodap_test.nomi')
  vim.api.nvim_win_set_cursor(0, { 9, 4 })
  press('<leader>td')
  check(notes[#notes] and notes[#notes]:find('needs nvim-dap', 1, true), 'notification ' .. vim.inspect(notes))
end)

test("neotest's dap strategy debugs the test through nomi dap, reporting JSON", function()
  stub_neotest_lib()
  local dap = stub_dap()
  local path = write('strategy_test.nomi', source)
  local bad = stub_tree(path):children()[2]
  local spec = require('nomi.neotest').build_spec({ tree = bad, strategy = 'dap' })
  eq(spec.strategy, {
    type = 'nomi', request = 'launch', name = 'Debug test at strategy_test.nomi:5', mode = 'test',
    program = path, line = 5, cwd = dir, format = 'json', console = 'internalConsole',
  }, 'strategy')
  eq(dap.adapters.nomi, nomi_adapter, 'adapter')
  local plain = require('nomi.neotest').build_spec({ tree = bad })
  eq(plain.strategy, nil, 'strategy of a plain run')
end)

test("the debug key goes to neotest's dap strategy when neotest has the adapter", function()
  package.loaded['lazy.core.config'] = { plugins = { neotest = {} } }
  local calls = stub_neotest(true)
  open_with_ftplugin('nt_dap_test.nomi')
  press('<leader>td')
  eq(calls[1], { 'run', { strategy = 'dap' } }, 'neotest call')
end)

-- The highlight query, checked against the caret assertions in a fixture
-- under tree-sitter-nomi/test/highlight/, which `scripts/tree-sitter.sh test`
-- checks against the grammar's own first-wins query. Neovim's query is
-- generated from Zed's last-wins one, so this checks that ordering. Capture
-- names differ between the two, so an assertion here only says whether the
-- token reads as the one capture the fixture is about: `// ^ <capture>` must,
-- any other name must not.
local function check_highlight_fixture(name, capture, at_least)
  local fixture = vim.fs.joinpath(vim.fs.dirname(plugin), '..', 'tree-sitter-nomi', 'test', 'highlight', name)
  local lines = vim.fn.readfile(vim.fs.normalize(fixture))
  check(#lines > 0, 'fixture ' .. fixture .. ' is empty or missing')
  local buf = vim.api.nvim_create_buf(false, true)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  local root = vim.treesitter.get_parser(buf, 'nomi'):parse()[1]:root()
  local query = vim.treesitter.query.get('nomi', 'highlights')
  -- The capture the highlighter shows at a position: Neovim draws a later
  -- pattern's capture over an earlier one on the same node, and an inner
  -- node's over an outer one's, and iter_captures yields them in that order.
  local function capture_at(row, col)
    local got = 'none'
    for id, node in query:iter_captures(root, buf, row, row + 1) do
      local sr, sc, er, ec = node:range()
      if (sr < row or (sr == row and sc <= col)) and (er > row or (er == row and ec > col)) then
        got = query.captures[id]
      end
    end
    return got
  end
  local checked, target = 0, nil
  for i, line in ipairs(lines) do
    local col, want
    local arrow, arrow_want = line:match('^(%s*)//%s*<%-%s*(%S+)')
    local caret_at, caret_want = line:match('^%s*//%s*()%^%s*(%S+)')
    if arrow then
      col, want = #arrow, arrow_want
    elseif caret_at then
      col, want = caret_at - 1, caret_want
    else
      target = i - 1
    end
    if col and target then
      local got = capture_at(target, col)
      if want == capture then
        check(got == capture, ('%s line %d col %d: got @%s, want @%s'):format(name, target + 1, col, got, capture))
      else
        check(got ~= capture, ('%s line %d col %d: got @%s, want @%s'):format(name, target + 1, col, got, want))
      end
      checked = checked + 1
    end
  end
  check(checked >= at_least, ('%s: checked %d assertions; the fixture parse found too few'):format(name, checked))
end

test('discard names in patterns read as comments, and reads of them do not', function()
  check_highlight_fixture('discards.nomi', 'comment', 40)
end)

test('data-shape delimiters read as type, and block, call, grouping, type and interpolation ones do not', function()
  check_highlight_fixture('delimiters.nomi', 'type', 200)
end)

-- nvim-treesitter's html injections, in the shapes that matter: the lit-html
-- rules that test an attribute value's text for `${`, and a rule beside them
-- that must stay. They inject `lua` and `vim`, which Neovim bundles.
local html_injections = [[
; <a style="/* css */">
((attribute
  (attribute_name) @_attr
  (quoted_attribute_value
    (attribute_value) @injection.content))
  (#eq? @_attr "style")
  (#set! injection.language "vim"))

; lit-html style template interpolation
; <a @click=${e => console.log(e)}>
((attribute
  (quoted_attribute_value
    (attribute_value) @injection.content))
  (#lua-match? @injection.content "%${")
  (#offset! @injection.content 0 2 0 -1)
  (#set! injection.language "lua"))

((attribute
  (attribute_value) @injection.content)
  (#lua-match? @injection.content "%${")
  (#offset! @injection.content 0 2 0 -2)
  (#set! injection.language "lua"))
]]

test("an Html literal's html injections leave out the rules that test for ${", function()
  local injections = require('nomi.injections')
  local got = injections.without_slot_patterns(html_injections)
  check(got and got:find('"style"', 1, true) ~= nil, 'the style rule was dropped')
  check(got and not got:gsub(';[^\n]*', ''):find('%${', 1, true), 'a ${ rule was kept')
  eq(injections.without_slot_patterns('((comment) @injection.content (#set! injection.language "comment"))'), nil,
    'a query with no ${ rule')
end)

-- The whole path, when this machine has an html parser: a slot in an href
-- injects nothing into the attribute value, and style= still injects.
test('an attribute value holding a slot is not injected into', function()
  if not pcall(vim.treesitter.language.add, 'html') then
    io.stdout:write('skip: no html parser\n')
    return
  end
  local rtp = dir .. '/rtp'
  vim.fn.mkdir(rtp .. '/queries/html', 'p')
  vim.fn.writefile(vim.split(html_injections, '\n'), rtp .. '/queries/html/injections.scm')
  -- Only these html queries: none this machine has installed. The parsers
  -- are loaded first, while 'runtimepath' still finds them.
  vim.treesitter.language.add('lua')
  vim.treesitter.language.add('vim')
  local saved_rtp = vim.o.rtp
  vim.o.rtp = table.concat({ plugin, rtp, vim.env.VIMRUNTIME }, ',')
  local path = write('html_slot.nomi', {
    'fn row(id: Int) -> Html',
    '    Html"""',
    '        <a href="/admin/posts/${id}/edit" style="x">',
    '        """',
    'end',
  })
  vim.cmd('edit ' .. vim.fn.fnameescape(path))
  vim.b.did_ftplugin = nil
  vim.cmd('runtime! ftplugin/nomi.lua')
  local parser = vim.treesitter.get_parser(0, 'nomi')
  parser:parse(true)
  local html = parser:children().html
  check(html ~= nil, 'no html injection')
  local langs = html and vim.tbl_keys(html:children()) or {}
  table.sort(langs)
  eq(langs, { 'vim' }, 'languages injected into the html')
  vim.o.rtp = saved_rtp
end)

test('a module with locales has its catalogs under the directory [i18n] names', function()
  local catalogs = require('nomi.catalogs')
  eq(catalogs.dir('[package]\nname = "shop"\n\n[i18n]\nlocales = ["en", "pl"]\n'), 'locales', 'default directory')
  eq(catalogs.dir('[i18n]\nlocales = ["en"]\ncatalogs = "text/catalogs/" # moved\n'), 'text/catalogs', 'named directory')
  eq(catalogs.dir('[package]\nname = "app"\n'), nil, 'no [i18n]')
  eq(catalogs.dir('[i18n]\ncatalogs = "locales"\n'), nil, 'no locales')
end)

test('nomi lsp attaches to a module\'s nomi.toml and catalogs, a workspace\'s nomi-workspace.toml, and to no other TOML file', function()
  local shop = dir .. '/shop'
  vim.fn.mkdir(shop .. '/locales/pl', 'p')
  vim.fn.mkdir(shop .. '/config', 'p')
  local ws = dir .. '/ws'
  vim.fn.mkdir(ws, 'p')
  vim.fn.writefile({ 'members = ["shop"]' }, ws .. '/nomi-workspace.toml')
  vim.fn.writefile({ '[package]', 'name = "shop"', '', '[i18n]', 'locales = ["en", "pl"]' }, shop .. '/nomi.toml')
  local catalog = shop .. '/locales/pl/cart.toml'
  local other = shop .. '/config/settings.toml'
  vim.fn.writefile({ '[cart_items]' }, catalog)
  vim.fn.writefile({ 'a = 1' }, other)
  local config = dofile(plugin .. '/lsp/nomi.lua')
  eq(config.cmd, { 'nomi', 'lsp' }, 'the server command')
  check(vim.tbl_contains(config.filetypes, 'toml'), 'the config does not name toml')
  local function root_of(path, filetype)
    vim.cmd('edit ' .. vim.fn.fnameescape(path))
    local buf = vim.api.nvim_get_current_buf()
    vim.bo[buf].filetype = filetype
    local got = false
    config.root_dir(buf, function(root)
      got = root or vim.NIL
    end)
    return got
  end
  eq(root_of(catalog, 'toml'), shop, 'a catalog\'s root')
  eq(root_of(other, 'toml'), false, 'another TOML file attaches')
  eq(root_of(shop .. '/nomi.toml', 'toml'), shop, 'the manifest\'s root')
  eq(root_of(ws .. '/nomi-workspace.toml', 'toml'), ws, 'the workspace file\'s root')
  eq(root_of(shop .. '/cart.nomi', 'nomi'), shop, 'a Nomi file\'s root')
end)

test('the effect modifier is bold, and a user\'s own style wins', function()
  vim.g.nomi_lsp = false
  vim.g.loaded_nomi = nil
  dofile(plugin .. '/plugin/nomi.lua')
  local group = '@lsp.mod.effect.nomi'
  eq(vim.api.nvim_get_hl(0, { name = group }).bold, true, 'the plugin\'s ' .. group .. ' bold')
  vim.api.nvim_set_hl(0, group, { underline = true })
  vim.cmd('doautocmd ColorScheme')
  local own = vim.api.nvim_get_hl(0, { name = group })
  eq({ own.underline, own.bold }, { true, nil }, 'a user\'s ' .. group .. ' after a ColorScheme event')
end)

vim.fn.delete(dir, 'rf')
if failures > 0 then
  io.stderr:write(failures .. ' failed\n')
  os.exit(1)
end
io.stdout:write('nvim plugin checks passed\n')
os.exit(0)
