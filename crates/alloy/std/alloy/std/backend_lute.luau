--!nonstrict
-- The calls of Lute under `host.luau`. On the `lute` platform the build
-- writes this file as `backend.luau`. A call raises when it fails, and
-- `host.luau` gives the caller an Err.
--
-- Written against Lute 1.0.0. A later release adds `fs.move` and
-- `io.ewrite`, and the file calls each one where it is there.

local fs = require("@lute/fs") :: any
local io = require("@lute/io") :: any
local process = require("@lute/process") :: any
local system = require("@lute/system") :: any

local backend = {}

backend.name = "lute"

-- Lute names the system as `uname` does: `Linux`, `Darwin`,
-- `Windows_NT`, and `arm64` on a Mac.
local os_name = string.lower(system.os)
backend.os = if os_name == "darwin" then "macos" elseif string.find(os_name, "windows", 1, true) then "windows" else os_name

local arch = string.lower(system.arch)
backend.arch = if arch == "arm64" then "aarch64" elseif arch == "x64" or arch == "amd64" then "x86_64" else arch

-- Lute puts the file and the line of the call ahead of some messages.
function backend.message(problem: any): string
	return (string.gsub(tostring(problem), "^%S+%.luau:%d+: ", ""))
end

-- Opens a file, runs one call on the handle, and closes it on a raise
-- too.
local function with_file(path: string, mode: string, call: (any) -> any): any
	local handle = fs.open(path, mode)
	local ok, value = pcall(call, handle)
	fs.close(handle)
	if not ok then
		error(value, 0)
	end
	return value
end

function backend.read_file(path: string): string
	return with_file(path, "r", fs.read)
end

function backend.write_file(path: string, text: string)
	with_file(path, "w", function(handle)
		fs.write(handle, text)
	end)
end

function backend.append_file(path: string, text: string)
	with_file(path, "a", function(handle)
		fs.write(handle, text)
	end)
end

function backend.kind(path: string): string?
	if not fs.exists(path) then
		return nil
	end
	local kind: string = fs.type(path)
	return if kind == "file" or kind == "dir" then kind else "other"
end

function backend.list(path: string): { string }
	local names = {}
	for _, entry in fs.listdir(path) do
		table.insert(names, entry.name)
	end
	return names
end

-- `fs.mkdir` makes one directory, so each part of the path is made in
-- turn.
function backend.make_dir(path: string)
	local at = if string.match(path, "^[/\\]") then string.sub(path, 1, 1) else ""
	for part in string.gmatch(path, "[^/\\]+") do
		at = if at == "" or string.match(at, "[/\\]$") then at .. part else `{at}/{part}`
		if not fs.exists(at) then
			fs.mkdir(at)
		end
	end
end

function backend.remove(path: string)
	if fs.type(path) ~= "dir" then
		fs.remove(path)
		return
	end
	for _, entry in fs.listdir(path) do
		backend.remove(`{path}/{entry.name}`)
	end
	fs.rmdir(path)
end

function backend.copy(from: string, to: string)
	fs.copy(from, to)
end

function backend.move(from: string, to: string)
	if fs.move then
		fs.move(from, to)
	elseif fs.type(from) == "dir" then
		error(`unsupported: Lute 1.0.0 has no fs.move, so Fs.move cannot move the directory {from}`, 0)
	else
		fs.copy(from, to)
		fs.remove(from)
	end
end

function backend.info(path: string): { kind: string, size: number, modified: number }
	local found = fs.stat(path)
	local kind = if found.type == "file" or found.type == "dir" then found.type else "other"
	return { kind = kind, size = found.size, modified = found.modified:toSeconds() }
end

-- Lute puts the script first.
function backend.args(): { string }
	local args = table.clone(process.args)
	table.remove(args, 1)
	return args
end

function backend.env(name: string): string?
	return process.env[name]
end

function backend.set_env(name: string, value: string?)
	process.env[name] = value
end

function backend.cwd(): string
	return process.cwd()
end

function backend.exit(code: number): never
	return process.exit(code)
end

function backend.run(program: string, args: { string }, options: { cwd: string?, env: { [string]: string }? })
	local command = { program }
	table.move(args, 1, #args, 2, command)
	local done = process.run(command, { cwd = options.cwd, env = options.env })
	return { ok = done.ok, code = done.exitcode, stdout = done.stdout, stderr = done.stderr }
end

function backend.write_out(text: string)
	io.write(text)
end

-- Lute 1.0.0 has no call for the standard error. A system with
-- `/dev/stderr` takes the text through that file.
function backend.write_err(text: string)
	if io.ewrite then
		io.ewrite(text)
		return
	end
	local ok = pcall(backend.append_file, "/dev/stderr", text)
	if not ok then
		error("unsupported: Lute 1.0.0 has no io.ewrite, and this system has no /dev/stderr", 0)
	end
end

-- `io.read` gives what the input holds, a line at a terminal and more
-- from a pipe, and raises at the end. The text waits here until a
-- caller takes it.
local pending = ""
local ended = false

local function fill(): boolean
	if ended then
		return false
	end
	local ok, chunk = pcall(io.read)
	if not ok or chunk == nil then
		ended = true
		return false
	end
	pending ..= chunk
	return true
end

function backend.read_line(): string?
	local stop = string.find(pending, "\n", 1, true)
	while stop == nil and fill() do
		stop = string.find(pending, "\n", 1, true)
	end
	if stop == nil and pending == "" then
		return nil
	end
	local line = string.sub(pending, 1, stop or #pending)
	pending = string.sub(pending, #line + 1)
	return line
end

function backend.read_all(): string
	while fill() do
	end
	local text = pending
	pending = ""
	return text
end

return table.freeze(backend)
