--!nonstrict
-- `@alloy/std/fs`, `@alloy/std/process`, `@alloy/std/io` and
-- `@alloy/std/system`: the files, the processes and the terminal of the
-- machine. Lune and Lute have them, so the build writes this module on
-- those two platforms alone. An import of one of the four requires it.
--
-- `backend.luau` holds the calls of the platform. Each one raises on a
-- failure. This module turns the raise into an Err, so no call here
-- raises for a file that is missing.

local core = require("./core")
local backend = require("./backend")
local Ok, Err = core.Ok, core.Err

type Result<T, E> = core.Result<T, E>

local host = {}

-- ---------------------------------------------------------------------------
-- IoError: what a call of the host gives when it fails.
-- ---------------------------------------------------------------------------

export type IoErrorKind = "NotFound" | "Exists" | "Denied" | "Closed" | "Unsupported" | "Other"

export type IoError = {
	read kind: IoErrorKind,
	read message: string,
	read path: string?,
}

local IoErrorMeta = {}

function IoErrorMeta.__tostring(self)
	return self.message
end

-- Lune and Lute word a failure as the system does. The table reads top
-- to bottom, and the first text the message holds names the kind.
local KINDS = {
	{ "unsupported:", "Unsupported" },
	{ "no such file", "NotFound" },
	{ "cannot find", "NotFound" },
	{ "not found", "NotFound" },
	{ "already exists", "Exists" },
	{ "file exists", "Exists" },
	{ "permission denied", "Denied" },
	{ "not permitted", "Denied" },
	{ "access is denied", "Denied" },
}

local function io_error(text: string, path: string?, kind: IoErrorKind?): IoError
	-- A backend marks a call its platform does not have.
	local message = string.gsub(text, "^unsupported: ", "")
	local found = kind
	if found == nil then
		local lower = string.lower(text)
		found = "Other"
		for _, entry in KINDS do
			if string.find(lower, entry[1], 1, true) then
				found = entry[2] :: any
				break
			end
		end
	end
	return (table.freeze(setmetatable({ kind = found, message = message, path = path }, IoErrorMeta)) :: any) :: IoError
end

-- Runs one call of the backend. A raise becomes an Err that holds the
-- path.
local function try(path: string?, call: (...any) -> ...any, ...: any): any
	local ok, value = pcall(call, ...)
	if ok then
		return Ok(value)
	end
	return Err(io_error(backend.message(value), path))
end

local function text_of(contents: string | buffer): string
	return if type(contents) == "buffer" then buffer.tostring(contents) else contents :: string
end

-- ---------------------------------------------------------------------------
-- File: a stream over one file.
--
-- Lune has no file handle, and the `fs.read` of Lute 1.0.0 reads a file
-- whole. So a stream that reads holds the text of the file from the
-- time it opens. A stream that writes keeps its text until a flush.
-- ---------------------------------------------------------------------------

export type FileMode = "r" | "w" | "a"

export type File = {
	read path: string,
	read mode: FileMode,
	read: (self: File, count: number?) -> string?,
	read_line: (self: File) -> string?,
	read_all: (self: File) -> string,
	lines: (self: File) -> core.Iter<string>,
	write: (self: File, contents: string | buffer) -> Result<nil, IoError>,
	flush: (self: File) -> Result<nil, IoError>,
	close: (self: File) -> Result<nil, IoError>,
}

-- The bytes a stream keeps before it writes them on its own.
local FLUSH_AT = 64 * 1024

local File = {}
File.__index = File

--- The next `count` bytes, or the rest of the file with no count. nil
--- at the end of the file, and on a stream that writes.
function File.read(self, count: number?): string?
	local text: string = self._text
	if self._at > #text then
		return nil
	end
	local last = if count == nil then #text else math.min(#text, self._at + math.max(count, 0) - 1)
	local out = string.sub(text, self._at, last)
	self._at = last + 1
	return out
end

--- The next line without its line end. nil at the end of the file.
function File.read_line(self): string?
	local text: string = self._text
	if self._at > #text then
		return nil
	end
	local stop = string.find(text, "\n", self._at, true)
	local line = string.sub(text, self._at, (stop or #text + 1) - 1)
	self._at = (stop or #text) + 1
	if string.sub(line, -1) == "\r" then
		line = string.sub(line, 1, -2)
	end
	return line
end

--- The rest of the file. Empty at the end of the file.
function File.read_all(self): string
	return File.read(self) or ""
end

--- Each line that is left, as `read_line` gives it.
function File.lines(self)
	return core.Iter.from(function()
		return File.read_line(self)
	end)
end

--- Adds text to the file. The stream writes it at a flush, at a close,
--- and each time it holds 64 KiB.
function File.write(self, contents: string | buffer)
	if self._closed then
		return Err(io_error(`{self.path} is closed`, self.path, "Closed"))
	end
	if self.mode == "r" then
		return Err(io_error(`{self.path} is open to read`, self.path, "Other"))
	end
	local text = text_of(contents)
	table.insert(self._pending, text)
	self._size += #text
	if self._size >= FLUSH_AT then
		return File.flush(self)
	end
	return Ok(nil)
end

--- Writes the text the stream holds.
function File.flush(self)
	if self._size == 0 then
		return Ok(nil)
	end
	local text = table.concat(self._pending)
	local done = try(self.path, backend.append_file, self.path, text)
	if done.tag == "Ok" then
		table.clear(self._pending)
		self._size = 0
	end
	return done
end

--- Writes what is left and closes the stream. A second close does
--- nothing, so a `using` binding and a call of `close` go together.
function File.close(self)
	if self._closed then
		return Ok(nil)
	end
	local done = File.flush(self)
	self._closed = true
	self._text = ""
	return done
end

-- ---------------------------------------------------------------------------
-- Fs: files and directories.
-- ---------------------------------------------------------------------------

export type FileKind = "file" | "dir" | "other"

export type FileInfo = {
	read kind: FileKind,
	read size: number,
	read modified: number,
}

local Fs = {}

--- The text of a file.
function Fs.read(path: string): Result<string, IoError>
	return try(path, backend.read_file, path)
end

--- The bytes of a file.
function Fs.read_buffer(path: string): Result<buffer, IoError>
	return try(path, function()
		return buffer.fromstring(backend.read_file(path))
	end)
end

--- Writes a file, in place of what it held.
function Fs.write(path: string, contents: string | buffer): Result<nil, IoError>
	return try(path, backend.write_file, path, text_of(contents))
end

--- Adds to the end of a file, and makes the file when there is none.
function Fs.append(path: string, contents: string | buffer): Result<nil, IoError>
	return try(path, backend.append_file, path, text_of(contents))
end

--- Whether the path names a file, a directory, or anything else.
function Fs.exists(path: string): boolean
	return backend.kind(path) ~= nil
end

function Fs.is_file(path: string): boolean
	return backend.kind(path) == "file"
end

function Fs.is_dir(path: string): boolean
	return backend.kind(path) == "dir"
end

--- The names in a directory, in order.
function Fs.list(path: string): Result<{ string }, IoError>
	return try(path, function()
		local names = backend.list(path)
		table.sort(names)
		return names
	end)
end

--- Makes a directory, and each directory above it that is missing. A
--- directory that is there already is Ok.
function Fs.make_dir(path: string): Result<nil, IoError>
	if backend.kind(path) == "dir" then
		return Ok(nil)
	end
	return try(path, backend.make_dir, path)
end

--- Removes a file, or a directory with all it holds.
function Fs.remove(path: string): Result<nil, IoError>
	return try(path, backend.remove, path)
end

--- Copies a file. A file at `to` is replaced.
function Fs.copy(from: string, to: string): Result<nil, IoError>
	if backend.kind(from) == "dir" then
		return Err(io_error(`{from} is a directory, and Fs.copy copies a file`, from, "Other"))
	end
	return try(from, backend.copy, from, to)
end

--- Moves a file or a directory. A file at `to` is replaced.
function Fs.move(from: string, to: string): Result<nil, IoError>
	return try(from, backend.move, from, to)
end

--- The kind of a path, its size in bytes, and the time of its last
--- change in seconds since 1970.
function Fs.info(path: string): Result<FileInfo, IoError>
	return try(path, function()
		return table.freeze(backend.info(path))
	end)
end

--- Opens a stream: `"r"` reads, `"w"` writes a new file or over an old
--- one, and `"a"` writes at the end. `"r"` is the default.
function Fs.open(path: string, mode: FileMode?): Result<File, IoError>
	local how: FileMode = mode or "r"
	local opened
	if how == "r" then
		opened = try(path, backend.read_file, path)
	elseif how == "w" then
		opened = try(path, backend.write_file, path, "")
	else
		opened = try(path, backend.append_file, path, "")
	end
	if opened.tag == "Err" then
		return opened
	end
	local file = {
		path = path,
		mode = how,
		_text = if how == "r" then opened._1 else "",
		_at = 1,
		_pending = {},
		_size = 0,
		_closed = false,
	}
	return Ok((setmetatable(file, File) :: any) :: File)
end

host.Fs = table.freeze(Fs)

-- ---------------------------------------------------------------------------
-- Process: this process, and the ones it starts.
-- ---------------------------------------------------------------------------

export type ProcessOptions = {
	cwd: string?,
	env: { [string]: string }?,
}

export type ProcessOutput = {
	read ok: boolean,
	read code: number,
	read stdout: string,
	read stderr: string,
}

local Process = {}

--- The arguments after the script.
Process.args = table.freeze(backend.args()) :: { string }

--- One variable of the environment, nil when it is not set.
function Process.env(name: string): string?
	return backend.env(name)
end

--- Sets one variable for this process and for each process it starts.
--- nil removes it.
function Process.set_env(name: string, value: string?)
	backend.set_env(name, value)
end

--- The directory the process runs in.
function Process.cwd(): string
	return backend.cwd()
end

--- Ends the process. The code is 0 when there is none.
function Process.exit(code: number?): never
	return backend.exit(code or 0)
end

--- Runs a program and waits for it. Ok holds its exit code and what it
--- wrote, for any code. Err means the program did not start.
function Process.run(program: string, args: { string }?, options: ProcessOptions?): Result<ProcessOutput, IoError>
	return try(nil, function()
		return table.freeze(backend.run(program, args or {}, options or {}))
	end)
end

host.Process = table.freeze(Process)

-- ---------------------------------------------------------------------------
-- Stdio: the terminal.
-- ---------------------------------------------------------------------------

local Stdio = {}

--- Writes to the standard output, with no line end of its own.
function Stdio.write(text: string): Result<nil, IoError>
	return try(nil, backend.write_out, text)
end

--- Writes to the standard error, with no line end of its own.
function Stdio.write_error(text: string): Result<nil, IoError>
	return try(nil, backend.write_err, text)
end

--- The next line of the standard input without its line end. nil at
--- the end of the input.
function Stdio.read_line(): string?
	local line: string? = backend.read_line()
	if line == nil then
		return nil
	end
	return (string.gsub(line, "\r?\n$", ""))
end

--- The rest of the standard input.
function Stdio.read_all(): string
	return backend.read_all()
end

host.Stdio = table.freeze(Stdio)

-- ---------------------------------------------------------------------------
-- System: the machine.
-- ---------------------------------------------------------------------------

--- `os` is `linux`, `macos` or `windows`. `arch` is `x86_64` or
--- `aarch64`. `host` is the runtime, `lune` or `lute`.
host.System = table.freeze({
	os = backend.os :: string,
	arch = backend.arch :: string,
	host = backend.name :: string,
})

return table.freeze(host)
