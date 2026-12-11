--!nonstrict
-- The calls of Lune under `host.luau`. On the `lune` platform the build
-- writes this file as `backend.luau`. A call raises when it fails, and
-- `host.luau` gives the caller an Err.
--
-- Written against Lune 0.10, where `process.exec` runs a program.

local fs = require("@lune/fs") :: any
local process = require("@lune/process") :: any
local stdio = require("@lune/stdio") :: any

local backend = {}

backend.name = "lune"
backend.os = process.os :: string
backend.arch = process.arch :: string

-- Lune raises a value that reads as the message and then a stack. A
-- print of the value puts a line `<LuaError(` ahead of them. The
-- message is the first line that is left.
function backend.message(problem: any): string
	local text = string.gsub(tostring(problem), "^<LuaError%(\n", "")
	return string.match(text, "^[^\n]*") or text
end

function backend.read_file(path: string): string
	return fs.readFile(path)
end

function backend.write_file(path: string, text: string)
	fs.writeFile(path, text)
end

-- ponytail: Lune has no append and no file handle, so the file is read
-- and written whole. Each call costs the size of the file. A handle in
-- `@lune/fs` removes the read.
function backend.append_file(path: string, text: string)
	local old = if fs.isFile(path) then fs.readFile(path) else ""
	fs.writeFile(path, old .. text)
end

function backend.kind(path: string): string?
	local found = fs.metadata(path)
	if not found.exists then
		return nil
	end
	return if found.kind == "file" or found.kind == "dir" then found.kind else "other"
end

function backend.list(path: string): { string }
	return fs.readDir(path)
end

function backend.make_dir(path: string)
	fs.writeDir(path)
end

function backend.remove(path: string)
	if fs.isDir(path) then
		fs.removeDir(path)
	else
		fs.removeFile(path)
	end
end

function backend.copy(from: string, to: string)
	fs.copy(from, to, true)
end

function backend.move(from: string, to: string)
	fs.move(from, to, true)
end

-- ponytail: the metadata of Lune 0.10 has no size, so the size of a
-- file is the length of its text. Read `size` off the metadata when a
-- release has it.
function backend.info(path: string): { kind: string, size: number, modified: number }
	local found = fs.metadata(path)
	if not found.exists then
		error(`{path}: no such file or directory`, 0)
	end
	local kind = if found.kind == "file" or found.kind == "dir" then found.kind else "other"
	return {
		kind = kind,
		size = if kind == "file" then #fs.readFile(path) else 0,
		modified = if found.modifiedAt then found.modifiedAt.unixTimestampMillis / 1000 else 0,
	}
end

function backend.args(): { string }
	return table.clone(process.args)
end

-- A process that Lune starts does not see a variable this one set, so
-- `run` hands each one over.
local set: { [string]: string } = {}

function backend.env(name: string): string?
	return process.env[name]
end

function backend.set_env(name: string, value: string?)
	process.env[name] = value
	set[name] = value :: any
end

function backend.cwd(): string
	local cwd: string = process.cwd
	-- Lune ends the path with a separator. `/` and `C:\` keep theirs:
	-- `C:` alone names the current folder of the drive.
	if #cwd == 1 or string.match(cwd, "^%a:[/\\]$") then
		return cwd
	end
	return (string.gsub(cwd, "[/\\]$", ""))
end

function backend.exit(code: number): never
	return process.exit(code)
end

function backend.run(program: string, args: { string }, options: { cwd: string?, env: { [string]: string }? })
	local env = table.clone(set)
	for name, value in options.env or {} do
		env[name] = value
	end
	local done = process.exec(program, args, { cwd = options.cwd, env = env })
	return { ok = done.ok, code = done.code, stdout = done.stdout, stderr = done.stderr }
end

function backend.write_out(text: string)
	stdio.write(text)
end

function backend.write_err(text: string)
	stdio.ewrite(text)
end

-- Lune gives a line with its line end, and an empty text at the end of
-- the input.
function backend.read_line(): string?
	local line: string = stdio.readLine()
	return if line == "" then nil else line
end

function backend.read_all(): string
	return stdio.readToEnd()
end

return table.freeze(backend)
