-- Evaluates a Hyprland Lua config against a recording `hl` and prints what it declares.
-- Usage: lua - <main config> <overlay path>   (this file is fed through stdin)
-- HYPRKCS_MAIN_SRC / HYPRKCS_OVERLAY_SRC replace the content of those two files when set,
-- so an edit can be checked before anything is written to disk.
-- Semantics follow Hyprland's src/config/lua: bad calls are reported and loading continues.

local main, overlay = arg[1], arg[2]
local root = main:match("^(.*)/[^/]*$") or "."

local debug, os_clock, os_exit, real_getenv = debug, os.clock, os.exit, os.getenv
local real_open, real_popen, stdout = io.open, io.popen, io.stdout
local getinfo, sethook = debug.getinfo, debug.sethook
local unpack = table.unpack or unpack

local virtual = { [main] = real_getenv("HYPRKCS_MAIN_SRC"), [overlay] = real_getenv("HYPRKCS_OVERLAY_SRC") }

---------------------------------------------------------------- output

local function emit(...)
  local out = { ... }
  for i = 1, #out do
    out[i] = tostring(out[i]):gsub("[\30\31]", " ")
  end
  stdout:write(table.concat(out, "\31"), "\30")
end

local function report(msg)
  emit("E", (tostring(msg):gsub("\nstack traceback:.*", "")))
end

local seen_files = {}
local function track(kind, path)
  if not seen_files[path] then
    seen_files[path] = true
    emit(kind, path)
  end
end

---------------------------------------------------------------- sandbox
-- The config already runs with full rights inside Hyprland. This only prevents
-- repeating its side effects (writes, spawned processes) every time we read it.

local null_file = {}
null_file.__index = function(_, k)
  if k == "read" then return function() return nil end end
  if k == "lines" then return function() return function() return nil end end end
  if k == "close" then return function() return true end end
  if k == "seek" then return function() return 0 end end
  return function(self) return self end
end
setmetatable(null_file, null_file)

io.open = function(path, mode)
  if mode and mode:find("[wa+]") then return null_file end
  return real_open(path, mode)
end
io.popen = function() return null_file end
io.output = function() return null_file end
io.tmpfile = io.output
io.write = io.output
io.stdout, io.stderr = null_file, null_file
os.execute = function() return nil end
os.remove = function() return true end
os.rename = os.remove
os.tmpname = function() return "/tmp/hyprkcs" end
os.exit = function() error("os.exit() called", 0) end
print = function() end

local env = {}
os.getenv = function(name) return env[name] or real_getenv(name) end

-- Endless loops: stop after 5 s of CPU time.
sethook(function()
  if os_clock() > 5 then
    report("config took longer than 5 seconds to evaluate")
    stdout:flush()
    os_exit(1)
  end
end, "", 1000000)
debug.sethook, debug.gethook = nil, nil

---------------------------------------------------------------- values

-- Stand-in for objects we cannot provide: any access, call or arithmetic yields itself.
local void = {}
do
  local function same() return void end
  local mt = { __call = same, __concat = function() return "" end, __len = function() return 0 end,
    __tostring = function() return "" end, __lt = function() return false end, __le = function() return false end }
  -- Integer lookups end, otherwise ipairs() would never stop.
  mt.__index = function(_, k) if type(k) == "number" then return nil end return void end
  mt.__newindex = function() end
  for _, op in ipairs({ "add", "sub", "mul", "div", "mod", "pow", "unm", "idiv" }) do mt["__" .. op] = same end
  setmetatable(void, mt)
end

local actions = setmetatable({}, { __mode = "k" }) -- action object -> { name, args, code, exact }

local ESCAPES = { ["\\"] = "\\\\", ['"'] = '\\"', ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
local function quote(s)
  return '"' .. s:gsub('[%c\\"]', function(c) return ESCAPES[c] or ("\\%03d"):format(c:byte()) end) .. '"'
end

local KEYWORDS = {}
for w in ([[and break do else elseif end false for function global goto if in local nil not or repeat return then
  true until while]]):gmatch("%a+") do KEYWORDS[w] = true end

-- Returns Lua source for `v` and whether that source reproduces it exactly.
local function serialize(v, depth)
  depth = depth or 0
  local t = type(v)
  if t == "string" then return quote(v), true end
  if t == "nil" or t == "boolean" then return tostring(v), true end
  if t == "number" then
    if v ~= v or v == math.huge or v == -math.huge then return tostring(v), false end
    local s = tostring(v)
    return tonumber(s) == v and s or ("%.17g"):format(v), true
  end
  if t ~= "table" or rawequal(v, void) or depth > 8 then return "<" .. t .. ">", false end
  if actions[v] then return actions[v].code, actions[v].exact end

  local out, exact, n = {}, true, 0
  for i, item in ipairs(v) do
    local s, ok = serialize(item, depth + 1)
    out[i], exact, n = s, exact and ok, i
  end
  local keys = {}
  for k in pairs(v) do
    if not (type(k) == "number" and k >= 1 and k <= n and k % 1 == 0) then keys[#keys + 1] = k end
  end
  table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
  for _, k in ipairs(keys) do
    local s, ok = serialize(v[k], depth + 1)
    local name = k
    if type(k) ~= "string" or not k:match("^[%a_][%w_]*$") or KEYWORDS[k] then
      local ks, kok = serialize(k, depth + 1)
      name, ok = "[" .. ks .. "]", ok and kok
    end
    out[#out + 1], exact = name .. " = " .. s, exact and ok
  end
  return #out == 0 and "{}" or "{ " .. table.concat(out, ", ") .. " }", exact
end

-- hl.dsp.* / hl.plugin.*: remembers the path it was reached through and the call arguments.
local function namespace(path)
  return setmetatable({}, {
    __index = function(_, k) return namespace(path .. "." .. tostring(k)) end,
    __call = function(_, ...)
      local args, exact = {}, true
      local n = select("#", ...)
      for i = 1, n do
        local s, ok = serialize((select(i, ...)))
        args[i], exact = s, exact and ok
      end
      local joined = table.concat(args, ", ")
      local act = setmetatable({}, getmetatable(void))
      local info = {
        name = path:gsub("^hl%.dsp%.", ""):gsub("^hl%.", ""),
        args = joined, code = path .. "(" .. joined .. ")", exact = exact,
      }
      if n == 1 and type((...)) == "string" then
        if path == "hl.dsp.exec_cmd" then info.name, info.args = "exec", (...) end
        if path == "hl.dsp.exec_raw" then info.name, info.args = "execr", (...) end
      end
      actions[act] = info
      return act
    end,
  })
end

---------------------------------------------------------------- hl

local binds, submap, submap_reset = {}, "", ""
local settings = {}

local function where(level)
  local i = getinfo(level + 1, "Sl")
  return i and (i.short_src .. ":" .. i.currentline .. ": ") or ""
end

-- Hyprland compares binds by their key string without spaces and case.
local function normalize(keys) return (keys:gsub("%s+", ""):lower()) end

-- The module-level statement a bind comes from, so wrappers and helpers point at their caller.
-- Stops at our own frames (submap callbacks, require) to stay inside the config's file.
local function call_site()
  local file, line, level = main, 1, 3
  while true do
    local i = getinfo(level, "Sl")
    if not i then break end
    if i.what ~= "C" then
      if i.source:sub(1, 1) ~= "@" then break end
      file, line = i.source:sub(2), i.currentline
      if i.what == "main" then break end
    end
    level = level + 1
  end
  return file, line
end

local FLAGS = {
  { "repeating", "e" }, { "non_consuming", "n" }, { "locked", "l" }, { "release", "r" }, { "transparent", "t" },
  { "mouse", "m" }, { "ignore_mods", "i" }, { "dont_inhibit", "p" }, { "long_press", "o" }, { "click", "c" },
  { "drag", "g" }, { "submap_universal", "u" }, { "auto_consuming", "a" }, { "allow_input_capture", "w" },
}

local sources = {}
local function source_lines(file)
  if not sources[file] then
    local text, lines = virtual[file], {}
    local f = not text and real_open(file, "r")
    if f then text = f:read("*a") f:close() end
    for line in ((text or "") .. "\n"):gmatch("(.-)\r?\n") do lines[#lines + 1] = line end
    sources[file] = lines
  end
  return sources[file]
end

-- Functions made by one helper all start on the same line. Name the helper and the values it was
-- called with, e.g. `wsaction("move", "", 1)`, so they can be told apart. Only used as a label.
-- shortcut: finds the helper by indentation, unusual formatting falls back to file:line.
local function function_label(fn, file, defined)
  local lines = source_lines(file)
  local line, at = lines[defined] or "", defined
  if line:match("^%s*return%s+function") then
    local indent = #line:match("^%s*")
    repeat
      at = at - 1
      line = lines[at] or ""
    until at < 1 or (line:match("%S") and #line:match("^%s*") < indent)
  end
  local name, params = line:match("function%s+([%w_.:]+)%s*(%b())")
  if not name then name, params = line:match("([%w_.]+)%s*=%s*function%s*(%b())") end
  if not name then return nil end

  local captured = {}
  for i = 1, 255 do
    local up, value = debug.getupvalue(fn, i)
    if not up then break end
    captured[up] = { value }
  end
  local values, any = {}, false
  for param in params:gmatch("[%w_.]+") do
    local s = "_"
    if captured[param] then
      local value = captured[param][1]
      any, s = true, type(value) == "table" and "{...}" or (serialize(value))
      if #s > 40 then s = "..." end
    end
    values[#values + 1] = s
  end
  return name .. "(" .. (any and table.concat(values, ", ") or "") .. ")"
end

-- A macro is a function written by hyprKCS that only dispatches; run it to list its actions.
local dispatched
local function describe_function(fn)
  local info = getinfo(fn, "S")
  local file = info.source:gsub("^@", "")
  if file == overlay then
    dispatched = {}
    local ok = pcall(fn)
    local list = dispatched
    dispatched = nil
    if ok and #list > 0 then
      local code, exact = {}, true
      for i, a in ipairs(list) do code[i], exact = a.code, exact and a.exact end
      local args = table.concat(code, ", ")
      return { name = "macro", args = args, exact = exact,
        code = "function() for _, d in ipairs({ " .. args .. " }) do hl.dispatch(d) end end" }
    end
  end
  local place = file:match("[^/]*$") .. ":" .. info.linedefined
  local call = function_label(fn, file, info.linedefined)
  return { name = "function", args = call and call .. " (" .. place .. ")" or place, code = "", exact = false }
end

local handle_mt = {}
handle_mt.__index = function(self, k)
  local b = rawget(self, "bind")
  if k == "remove" or k == "unbind" then
    return function()
      for i, other in ipairs(binds) do
        if other == b then table.remove(binds, i) break end
      end
    end
  end
  if k == "set_enabled" then return function(_, on) b.enabled = on end end
  if k == "is_enabled" then return function() return b.enabled end end
  if k == "has_description" then return b.description ~= nil end
  if k == "display_key" then return b.keys end
  return b[k]
end

hl = { dsp = namespace("hl.dsp"), plugin = namespace("hl.plugin") }

function hl.bind(keys, action, opts)
  if type(keys) == "number" then keys = tostring(keys) end
  if type(keys) ~= "string" then return report(where(2) .. "hl.bind: the key must be a string") end
  local seen = {}
  for raw in (keys .. "+"):gmatch("([^+]*)%+") do
    local part = normalize(raw)
    if part == "" then return report(where(2) .. "hl.bind: empty key in \"" .. keys .. "\"") end
    if seen[part] then return report(where(2) .. "hl.bind: repeated key in \"" .. keys .. "\"") end
    seen[part] = true
  end
  if keys == "catchall" and submap == "" then
    return report(where(2) .. "hl.bind: catchall is only allowed in submaps")
  end

  local info = type(action) == "table" and actions[action] or type(action) == "function" and describe_function(action)
  if not info then return report(where(2) .. "hl.bind: \"" .. keys .. "\" needs a dispatcher or a function") end

  if type(opts) ~= "table" then opts = {} end
  if opts.repeating and (opts.release or opts.click or opts.drag or opts.long_press) then
    return report(where(2) .. "hl.bind: long_press / release is incompatible with repeating")
  end
  if opts.mouse and (opts.repeating or opts.release or opts.click or opts.drag or opts.locked) then
    return report(where(2) .. "hl.bind: mouse is exclusive")
  end

  local flags, pairs_out, names, exact = "", {}, {}, info.exact
  for _, f in ipairs(FLAGS) do
    if opts[f[1]] then flags = flags .. f[2] end
  end
  for k in pairs(opts) do
    if type(k) == "string" and k:match("^[%a_][%w_]*$") then names[#names + 1] = k end
  end
  table.sort(names)
  for _, k in ipairs(names) do
    local s, ok = serialize(opts[k])
    pairs_out[#pairs_out + 1], exact = k .. "\29" .. s, exact and ok
  end

  local file, line = call_site()
  local b = {
    keys = keys, info = info, flags = flags, opts = table.concat(pairs_out, "\29"), exact = exact,
    description = opts.description or opts.desc, submap = submap, reset = submap_reset,
    file = file, line = line, enabled = true,
  }
  binds[#binds + 1] = b
  return setmetatable({ bind = b }, handle_mt)
end

function hl.unbind(keys)
  if keys == "all" then binds = {} return end
  if type(keys) ~= "string" then return report(where(2) .. "hl.unbind: the key must be a string") end
  local key = normalize(keys)
  for i = #binds, 1, -1 do
    if normalize(binds[i].keys) == key then table.remove(binds, i) end
  end
end

function hl.define_submap(name, reset, fn)
  if type(reset) == "function" then reset, fn = "", reset end
  local prev, prev_reset = submap, submap_reset
  submap, submap_reset = name, reset or ""
  local ok, err = pcall(fn)
  submap, submap_reset = prev, prev_reset
  if not ok then report("hl.define_submap(\"" .. tostring(name) .. "\"): " .. tostring(err)) end
end

function hl.dispatch(action)
  if dispatched and type(action) == "table" and actions[action] then
    dispatched[#dispatched + 1] = actions[action]
  end
  return void
end

local function flatten(prefix, t, depth)
  for k, v in pairs(t) do
    local key = prefix .. tostring(k):gsub(":", ".")
    settings[key] = v
    if type(v) == "table" and depth < 8 then flatten(key .. ".", v, depth + 1) end
  end
end
function hl.config(t) if type(t) == "table" then flatten("", t, 0) end end
function hl.get_config(key)
  local v = settings[(tostring(key):gsub(":", "."))]
  if v == nil then return void end
  return v
end

function hl.env(name, value) env[name] = tostring(value) end
function hl.get_current_submap() return "" end
function hl.get_cursor_pos() return nil end
function hl.is_key_down() return false end
-- shortcut: fixed version, query the running Hyprland if configs start branching on it.
function hl.version() return "0.57.2" end

-- shortcut: no live state, so binds created per monitor or window are not seen.
setmetatable(hl, { __index = function(_, k)
  if type(k) == "string" and k:find("^get_") then
    return function() if k:find("s$") then return {} end return nil end
  end
  return function() return void end
end })

---------------------------------------------------------------- modules

local function load_file(path)
  if virtual[path] then
    return (loadstring or load)(virtual[path], "@" .. path)
  end
  return loadfile(path)
end

local real_dofile, real_loadfile = dofile, loadfile
local function resolve(path)
  if path:sub(1, 2) == "~/" then return (real_getenv("HOME") or "") .. path:sub(2) end
  if path:sub(1, 2) == "./" then return root .. path:sub(2) end
  if path:sub(1, 3) == "../" then return (root:match("^(.*)/[^/]*$") or "") .. path:sub(3) end
  return path
end
dofile = function(path) if path then track("F", path) end return real_dofile(path) end
local plain_loadfile = real_loadfile
loadfile = function(path, ...) if path then track("F", path) end return plain_loadfile(path, ...) end

package.path = root .. "/?.lua;" .. root .. "/?/init.lua;" .. package.path

local function is_explicit(name) return name:find("^/") or name:find("^%.%.?/") or name:find("^~/") end

local searchers = package.searchers or package.loaders
local file_searcher = searchers[2]
searchers[2] = function(name)
  if is_explicit(name) then
    local base = resolve(name)
    for _, path in ipairs({ base, base .. ".lua", base .. "/init.lua" }) do
      -- Opening a directory succeeds, reading from it does not.
      local f = real_open(path, "r")
      local readable = f and f:read(0) ~= nil or f and f:seek("end") == 0
      if f then f:close() end
      if readable then
        track("F", path)
        local loader, err = plain_loadfile(path)
        if not loader then error(err, 0) end
        return loader, path
      end
    end
  end
  if name == "hyprkcs" and virtual[overlay] then
    track("F", overlay)
    local loader, err = load_file(overlay)
    if not loader then error(err, 0) end
    return loader, overlay
  end
  local loader, extra = file_searcher(name)
  if type(loader) == "function" then
    track("F", (getinfo(loader, "S").source:gsub("^@", "")))
  end
  return loader, extra
end

-- Hyprland's require() expands wildcards. Lua cannot list directories, so ask the shell.
local function glob(pattern)
  track("D", (pattern:match("^[^*?%[]*"):gsub("/[^/]*$", "")))
  local escaped = pattern:gsub("[^%w%*%?%[%]!%-/%._\128-\255]", "\\%0")
  local p = real_popen("for f in " .. escaped .. '; do [ -f "$f" ] && printf "%s\\n" "$f"; done')
  local paths = {}
  if p then
    for path in p:lines() do paths[#paths + 1] = path end
    p:close()
  end
  table.sort(paths)
  return paths
end

local real_require = require
require = function(name)
  if type(name) == "string" and is_explicit(name) and name:find("[*?%[]") then
    if package.loaded[name] then return package.loaded[name] end
    local result, paths = {}, glob(resolve(name))
    if #paths == 0 then error("module '" .. name .. "' not found: wildcard found no match", 2) end
    for i, path in ipairs(paths) do
      local ok, value = pcall(real_require, path)
      if not ok then report("require(\"" .. path .. "\"): " .. tostring(value)) end
      if not ok then value = {} end
      result[i] = value
    end
    package.loaded[name] = result
    return result
  end

  local out = { pcall(real_require, name) }
  if out[1] then return unpack(out, 2) end
  local err = tostring(out[2])
  if err:find("module '" .. tostring(name) .. "' not found", 1, true) then error(err, 2) end
  report("require(\"" .. tostring(name) .. "\"): " .. err)
  package.loaded[name] = {}
  return package.loaded[name]
end

---------------------------------------------------------------- run

track("F", main)
local chunk, err = load_file(main)
if chunk then
  local ok, run_err = pcall(chunk)
  if not ok then report(run_err) end
else
  report(err)
end

for key, value in pairs(settings) do
  if type(value) ~= "table" then emit("C", key, tostring(value)) end
end
for _, b in ipairs(binds) do
  emit("B", b.keys, b.info.name, b.info.args, b.info.code, b.flags, b.opts, b.description or "", b.submap, b.reset,
    b.file, b.line, b.exact and 1 or 0, b.enabled and 1 or 0)
end
emit("OK")
stdout:flush()
os_exit(0)
