--!nonstrict
-- Remotes, `@cfg` and the wire: what a `remote` declaration runs on. The
-- language owns these names, so no import spec leads here. The main module
-- requires this file and exports its names.

local core = require("./core")
local Signal = require("./signal").Signal
local task_lib = core.__internal.task_lib
local Future, Array = core.Future, core.Array

type Future<T, R... = ()> = core.Future<T, R...>
type Array<T> = core.Array<T>

local alloy = {}

-- ---------------------------------------------------------------------------
-- Remotes: one RemoteEvent or RemoteFunction per declaration. This is the
-- plain transport; the buffered, batched one replaces it later behind the
-- same surface.
-- ---------------------------------------------------------------------------

-- The services resolve on first use, so the module loads where `game`
-- does not exist, such as the std tests under the plain luau binary.
local function run_service()
	return game:GetService("RunService")
end

local function replicated_storage()
	return game:GetService("ReplicatedStorage")
end

-- ---------------------------------------------------------------------------
-- `@cfg`: the conditions a build cannot decide, read when the code runs.
-- ---------------------------------------------------------------------------

local testing = false

--- `@cfg(server)` and the rest. Each asks RunService when it runs, so
--- the module loads where `game` does not exist.
alloy.cfg = {
	server = function(): boolean
		return run_service():IsServer()
	end,
	client = function(): boolean
		return run_service():IsClient()
	end,
	studio = function(): boolean
		return run_service():IsStudio()
	end,
	edit = function(): boolean
		return run_service():IsEdit()
	end,
	running = function(): boolean
		return run_service():IsRunning()
	end,
	test = function(): boolean
		return testing
	end,
}

--- `alloy test` marks the run, so `@cfg(test)` holds in a spec.
function alloy.set_testing(value: boolean)
	testing = value
end

-- The server's instance of a remote: found, or made when it is missing.
-- Nothing here yields, so `bind` can run it inside `__index`.
local function server_instance(name: string, class: string)
	local folder = replicated_storage():FindFirstChild("AlloyRemotes")
	if not folder then
		folder = Instance.new("Folder")
		folder.Name = "AlloyRemotes"
		folder.Parent = replicated_storage()
	end
	local inst = folder:FindFirstChild(name)
	if not inst then
		inst = Instance.new(class)
		inst.Name = name
		inst.Parent = folder
	end
	return inst
end

--- The object a `remote` declaration binds. `fire` and `call` take the
--- player first on the server; `on` takes the handler; `wait` yields
--- for the next event's payload.
--- The declaration the compiler writes for a remote: what it is called,
--- which side may fire it, the parameter names, the defaults, the
--- attributes, those of each parameter by its name, and the wire layout
--- when the payload packs.
export type RemoteSpec = {
	name: string,
	kind: string,
	from_client: boolean,
	from_server: boolean,
	params: { string },
	defaults: { [string]: any },
	attrs: { [string]: { any } },
	param_attrs: { [string]: { [string]: { any } } }?,
	wire: { any }?,
}

--- What a remote records outside Roblox: one entry per call, with the
--- verb's name and the arguments as `table.pack` holds them.
export type RemoteCalls = { { name: string, args: { n: number, [number]: any } } }

export type Remote = {
	spec: RemoteSpec,
	instance: (RemoteEvent | UnreliableRemoteEvent | RemoteFunction)?,
	calls: RemoteCalls,
	fire: (...any) -> (),
	fire_all: (...any) -> (),
	fire_except: (...any) -> (),
	call: (...any) -> Future<any, ...any>,
	on: (handler: (...any) -> ...any) -> any,
	once: (handler: (...any) -> ...any) -> any,
	on_ratelimited: (handler: (...any) -> ...any) -> any,
	wait: () -> Future<any, ...any>,
	collect: (initial: { any }?) -> ((...any) -> ...any, any),
}

-- ---------------------------------------------------------------------------
-- The wire: a remote packs its numbers, booleans, and strings into one
-- buffer, at the width each parameter declares. What the packer cannot
-- pack, a table or an Instance, travels beside the buffer as it is.
-- ---------------------------------------------------------------------------

local WIRE_SIZE = { u8 = 1, u16 = 2, u32 = 4, i8 = 1, i16 = 2, i32 = 4, f32 = 4, f64 = 8, bool = 1 }
local WIRE_RANGE = {
	u8 = { 0, 255 },
	u16 = { 0, 65535 },
	u32 = { 0, 4294967295 },
	i8 = { -128, 127 },
	i16 = { -32768, 32767 },
	i32 = { -2147483648, 2147483647 },
}

-- A kind in a layout is a string, `u8`, `str?`, `any`, `inst:Player`, or a
-- table: `{ fields = { { name, kind }, ... }, struct = Metatable? }` for a
-- record, `{ item = kind }` for an array, `{ enum = Enum, tags = { A = 0,
-- B = 1 }, slots = { B = { kind } } }` for an enum with each variant's
-- payload count and the kind of each payload value, each with
-- `optional = true` when nil is fine. A `struct` or an `enum` can be a key
-- of `wire.types` in place of the table. The codec reads each layout once into nodes, so a fire
-- parses no string.
type WireNode = {
	base: string,
	opt: boolean,
	fields: { any }?,
	item: any?,
	struct: any?,
	array: boolean?,
	class: string?,
	choices: { [string]: boolean }?,
	enum: any?,
	tags: { [string]: number }?,
	slots: { [string]: { WireNode } }?,
}

local function wire_node(kind: any): WireNode
	if type(kind) == "string" then
		local opt = string.sub(kind, -1) == "?"
		local base = if opt then string.sub(kind, 1, -2) else kind
		if string.sub(base, 1, 5) == "inst:" then
			return { base = "inst", opt = opt, class = string.sub(base, 6) }
		end
		if string.sub(base, 1, 4) == "val:" then
			return { base = "val", opt = opt, class = string.sub(base, 5) }
		end
		-- `one:Red,Blue`: a unit enum, a string that names a variant.
		if string.sub(base, 1, 4) == "one:" then
			local choices = {}
			for name in string.gmatch(string.sub(base, 5), "[^,]+") do
				choices[name] = true
			end
			return { base = "str", opt = opt, choices = choices }
		end
		return { base = base, opt = opt }
	end
	if kind.enum ~= nil then
		local slots = nil
		if kind.slots ~= nil then
			slots = {}
			for tag, list in kind.slots do
				local nodes = {}
				for i, k in list do
					nodes[i] = wire_node(k)
				end
				slots[tag] = nodes
			end
		end
		return { base = "enum", opt = kind.optional == true, enum = kind.enum, tags = kind.tags, slots = slots }
	end
	local node: WireNode = {
		base = if kind.fields ~= nil then "record" else "array",
		opt = kind.optional == true,
		struct = kind.struct,
		array = kind.array,
	}
	if kind.fields ~= nil then
		local fields = {}
		for i, f in kind.fields do
			fields[i] = { f[1], wire_node(f[2]) }
		end
		node.fields = fields
	else
		node.item = wire_node(kind.item)
	end
	return node
end

local wire_nodes: { [any]: { WireNode } } = setmetatable({}, { __mode = "k" }) :: any

local function wire_compile(layout: { any }): { WireNode }
	local nodes = wire_nodes[layout]
	if nodes == nil then
		nodes = {}
		for i, kind in layout do
			nodes[i] = wire_node(kind)
		end
		wire_nodes[layout] = nodes
	end
	return nodes
end

-- A length or a count takes one byte under 128, as LEB128 writes it.
local function varint_size(n: number): number
	if n < 0x80 then
		return 1
	elseif n < 0x4000 then
		return 2
	elseif n < 0x200000 then
		return 3
	elseif n < 0x10000000 then
		return 4
	end
	return 5
end

local function write_varint(buf: buffer, at: number, n: number): number
	while n >= 0x80 do
		buffer.writeu8(buf, at, n % 0x80 + 0x80)
		n = n // 0x80
		at += 1
	end
	buffer.writeu8(buf, at, n)
	return at + 1
end

local function read_varint(buf: buffer, at: number): (number, number)
	local n, scale = 0, 1
	for _ = 1, 5 do
		local b = buffer.readu8(buf, at)
		at += 1
		n += (b % 0x80) * scale
		if b < 0x80 then
			return n, at
		end
		scale *= 0x80
	end
	error("wire: a length runs past five bytes", 0)
end

-- The bytes one value packs to, or nil and why it does not fit. The why
-- starts with the path under the value, `.hp` or `[3]`, so the report
-- names the part; nothing is built for a value that fits.
local function wire_measure(node: WireNode, v: any): (number?, string?)
	local base = node.base
	if base == "any" or base == "inst" or base == "val" or base == "enum" then
		return 0
	end
	local size = 0
	if node.opt then
		size = 1
		if v == nil then
			return size
		end
	elseif v == nil then
		return nil, ": is nil"
	end
	if base == "record" then
		if type(v) ~= "table" then
			return nil, `: {tostring(v)} is not a table`
		end
		for _, f in node.fields :: { any } do
			local s, why = wire_measure(f[2], v[f[1]])
			if s == nil then
				return nil, `.{f[1]}{why}`
			end
			size += s
		end
		return size
	elseif base == "array" then
		if type(v) ~= "table" then
			return nil, `: {tostring(v)} is not a table`
		end
		local n = #v
		size += varint_size(n)
		local item = node.item :: WireNode
		for i = 1, n do
			local s, why = wire_measure(item, v[i])
			if s == nil then
				return nil, `[{i}]{why}`
			end
			size += s
		end
		return size
	elseif base == "str" then
		if type(v) ~= "string" then
			return nil, `: {tostring(v)} is not a string`
		end
		if node.choices ~= nil and not node.choices[v] then
			return nil, `: {v} is no variant of the enum`
		end
		return size + varint_size(#v) + #v
	elseif base == "bool" then
		if type(v) ~= "boolean" then
			return nil, `: {tostring(v)} is not a boolean`
		end
		return size + 1
	end
	if type(v) ~= "number" then
		return nil, `: {tostring(v)} is not a number`
	end
	local range = WIRE_RANGE[base]
	if range ~= nil and (v % 1 ~= 0 or v < range[1] or v > range[2]) then
		return nil, `: {tostring(v)} does not fit @{base}`
	end
	return size + WIRE_SIZE[base]
end

local function wire_write(node: WireNode, v: any, buf: buffer, at: number, rest: { any }): number
	local base = node.base
	if base == "any" or base == "inst" or base == "val" or base == "enum" then
		rest.n += 1
		rest[rest.n] = v
		return at
	end
	if node.opt then
		buffer.writeu8(buf, at, if v == nil then 0 else 1)
		at += 1
		if v == nil then
			return at
		end
	end
	if base == "record" then
		for _, f in node.fields :: { any } do
			at = wire_write(f[2], v[f[1]], buf, at, rest)
		end
		return at
	elseif base == "array" then
		local n = #v
		at = write_varint(buf, at, n)
		local item = node.item :: WireNode
		for i = 1, n do
			at = wire_write(item, v[i], buf, at, rest)
		end
		return at
	elseif base == "str" then
		at = write_varint(buf, at, #v)
		buffer.writestring(buf, at, v)
		return at + #v
	elseif base == "bool" then
		buffer.writeu8(buf, at, if v then 1 else 0)
		return at + 1
	elseif base == "f64" then
		buffer.writef64(buf, at, v)
	elseif base == "f32" then
		buffer.writef32(buf, at, v)
	elseif base == "u8" then
		buffer.writeu8(buf, at, v)
	elseif base == "u16" then
		buffer.writeu16(buf, at, v)
	elseif base == "u32" then
		buffer.writeu32(buf, at, v)
	elseif base == "i8" then
		buffer.writei8(buf, at, v)
	elseif base == "i16" then
		buffer.writei16(buf, at, v)
	elseif base == "i32" then
		buffer.writei32(buf, at, v)
	end
	return at + WIRE_SIZE[base]
end

-- An Instance crosses as the engine's reference. The sender is not
-- trusted, so the reader checks the class the layout names.
local function wire_instance(node: WireNode, v: any): any
	if v == nil then
		if not node.opt then
			error(`wire: a {node.class} is missing`, 0)
		end
	elseif node.base == "val" then
		if typeof(v) ~= node.class then
			error(`wire: {typeof(v)} is not a {node.class}`, 0)
		end
	elseif typeof(v) ~= "Instance" or not (v :: Instance):IsA(node.class :: string) then
		error(`wire: {typeof(v)} is not a {node.class}`, 0)
	end
	return v
end

-- The struct and enum tables a layout names by key, `"types.aly:Stats"`.
-- A field of an imported struct can name a table the importer cannot
-- reach, so the declaring module registers it here when it loads. The
-- key comes from the source path, so it is the same on both sides.
local wire_types: { [string]: any } = {}

-- A struct comes back through its constructor, so a field the wire
-- skipped takes its default; a plain metatable takes the table as it is.
-- A key names a registered table; with none, the table stays plain.
local function wire_struct(struct: any, t: any): any
	if type(struct) == "string" then
		struct = wire_types[struct]
		if struct == nil then
			return t
		end
	end
	local meta = getmetatable(struct)
	if type(meta) == "table" and meta.__call ~= nil then
		return struct(t)
	end
	return setmetatable(t, struct)
end

-- A payload value of an enum crosses inside the variant's table, so the
-- reader of the variant restores it; the function comes below.
local wire_restore: (node: WireNode, v: any) -> any

-- An enum value crosses as Roblox copies a table, which drops the
-- metatable. A unit variant is its name, and a payload variant is a
-- table whose tag the layout lists with a payload; anything else is
-- forged. The table gets the enum's metatable back, and each payload
-- value the layout names is checked and restored by its own kind.
local function wire_variant(node: WireNode, v: any): any
	if v == nil then
		if node.opt then
			return nil
		end
		error("wire: a value is missing", 0)
	end
	local tags = node.tags :: { [string]: number }
	if type(v) == "string" then
		if tags[v] ~= 0 then
			error(`wire: {v} is no variant of the enum`, 0)
		end
		return v
	end
	if type(v) ~= "table" or type(v.tag) ~= "string" or (tags[v.tag] or 0) == 0 then
		error(`wire: {typeof(v)} is no variant of the enum`, 0)
	end
	local slots = node.slots and node.slots[v.tag]
	if slots ~= nil then
		for i, slot in slots do
			local key = `_{i}`
			v[key] = wire_restore(slot, v[key])
		end
	end
	local enum = node.enum
	if type(enum) == "string" then
		enum = wire_types[enum]
	end
	return if enum ~= nil then setmetatable(v, enum) else v
end

local function wire_read(node: WireNode, buf: buffer, at: number, rest: { any }, ri: number): (any, number, number)
	local base = node.base
	if base == "any" then
		return rest[ri], at, ri + 1
	elseif base == "enum" then
		return wire_variant(node, rest[ri]), at, ri + 1
	elseif base == "inst" or base == "val" then
		return wire_instance(node, rest[ri]), at, ri + 1
	end
	if node.opt then
		local present = buffer.readu8(buf, at)
		at += 1
		if present == 0 then
			return nil, at, ri
		end
	end
	if base == "record" then
		local t = {}
		for _, f in node.fields :: { any } do
			t[f[1]], at, ri = wire_read(f[2], buf, at, rest, ri)
		end
		if node.struct ~= nil then
			t = wire_struct(node.struct, t)
		end
		return t, at, ri
	elseif base == "array" then
		local count
		count, at = read_varint(buf, at)
		-- Every item takes a byte or a value beside the buffer, so a
		-- count past both is forged; reading it would hang the server.
		if count > buffer.len(buf) - at + rest.n - ri + 1 then
			error("wire: a count runs past the packet", 0)
		end
		local t = table.create(count)
		local item = node.item :: WireNode
		for i = 1, count do
			t[i], at, ri = wire_read(item, buf, at, rest, ri)
		end
		if node.array then
			setmetatable(t, Array)
		end
		return t, at, ri
	elseif base == "str" then
		local len
		len, at = read_varint(buf, at)
		if len > buffer.len(buf) - at then
			error("wire: a string runs past the packet", 0)
		end
		local s = buffer.readstring(buf, at, len)
		if node.choices ~= nil and not node.choices[s] then
			error(`wire: {s} is no variant of the enum`, 0)
		end
		return s, at + len, ri
	elseif base == "bool" then
		return buffer.readu8(buf, at) == 1, at + 1, ri
	end
	local v
	if base == "f64" then
		v = buffer.readf64(buf, at)
	elseif base == "f32" then
		v = buffer.readf32(buf, at)
	elseif base == "u8" then
		v = buffer.readu8(buf, at)
	elseif base == "u16" then
		v = buffer.readu16(buf, at)
	elseif base == "u32" then
		v = buffer.readu32(buf, at)
	elseif base == "i8" then
		v = buffer.readi8(buf, at)
	elseif base == "i16" then
		v = buffer.readi16(buf, at)
	elseif base == "i32" then
		v = buffer.readi32(buf, at)
	end
	return v, at + WIRE_SIZE[base], ri
end

-- A value that crossed as Roblox encodes a table, checked against its
-- node the way the reader checks a buffer. A record comes back with the
-- keys its layout names alone, and with its metatable.
function wire_restore(node: WireNode, v: any): any
	local base = node.base
	if base == "any" then
		return v
	elseif base == "enum" then
		return wire_variant(node, v)
	elseif base == "inst" or base == "val" then
		return wire_instance(node, v)
	end
	if v == nil then
		if node.opt then
			return nil
		end
		error("wire: a value is missing", 0)
	end
	if base == "record" then
		if type(v) ~= "table" then
			error(`wire: {typeof(v)} is not a table`, 0)
		end
		local t = {}
		for _, f in node.fields :: { any } do
			t[f[1]] = wire_restore(f[2], v[f[1]])
		end
		if node.struct ~= nil then
			t = wire_struct(node.struct, t)
		end
		return t
	elseif base == "array" then
		if type(v) ~= "table" then
			error(`wire: {typeof(v)} is not a table`, 0)
		end
		local n = #v
		local t = table.create(n)
		local item = node.item :: WireNode
		for i = 1, n do
			t[i] = wire_restore(item, v[i])
		end
		if node.array then
			setmetatable(t, Array)
		end
		return t
	end
	local s, why = wire_measure(node, v)
	if s == nil then
		error(`wire{why}`, 0)
	end
	return v
end

local wire = {}

--- The tables a layout names by key. A module registers a struct or
--- an enum here when a field of another struct names it.
wire.types = wire_types

--- Packs the arguments of one fire by the layout: the buffer, then the
--- values the layout marks `any`, in the order the packer met them.
function wire.pack(layout: { any }, args: { any }, name: string?): (buffer, { any })
	local nodes = wire_compile(layout)
	local size = 0
	for i, node in nodes do
		local s, why = wire_measure(node, args[i])
		if s == nil then
			error(`{name or "remote"}: argument {i}{why}`, 0)
		end
		size += s
	end
	local buf = buffer.create(size)
	local at = 0
	local rest = { n = 0 }
	for i, node in nodes do
		at = wire_write(node, args[i], buf, at, rest)
	end
	return buf, rest
end

--- Reads the arguments back: the buffer and the `any` values beside it,
--- as the packer laid them out. A packet that does not fit raises.
function wire.unpack(layout: { any }, buf: buffer, rest: { any }): { any }
	local nodes = wire_compile(layout)
	if rest.n == nil then
		rest.n = #rest
	end
	local args = { n = #nodes }
	local at = 0
	local ri = 1
	for i, node in nodes do
		args[i], at, ri = wire_read(node, buf, at, rest, ri)
	end
	-- The packer writes the layout and nothing more, so bytes or values
	-- past it mark a forged packet. A short packet already raises in the
	-- reads above. Fewer values is no error: a trailing nil can drop.
	if at ~= buffer.len(buf) then
		error("wire: the packet runs past its layout", 0)
	end
	if ri <= rest.n then
		error("wire: values run past the layout", 0)
	end
	return args
end

--- Checks arguments that crossed as tables against the layout and puts
--- their metatables back. A value that does not fit raises.
function wire.restore(layout: { any }, args: { any }): { any }
	local nodes = wire_compile(layout)
	local out = { n = math.max(args.n or #args, #nodes) }
	for i = 1, out.n do
		local node = nodes[i]
		out[i] = if node ~= nil then wire_restore(node, args[i]) else args[i]
	end
	return out
end

--- Checks arguments against the layout before a send, as the packer
--- does; the report names the part that does not fit.
function wire.check(layout: { any }, args: { any }, name: string?)
	for i, node in wire_compile(layout) do
		local s, why = wire_measure(node, args[i])
		if s == nil then
			error(`{name or "remote"}: argument {i}{why}`, 0)
		end
	end
end

alloy.wire = wire

--- `Step.once(handler)` of a message. The engine has no one-shot bind,
--- so the first message disconnects the binding, then runs the handler.
function alloy.message_once(actor: Actor, topic: string, parallel: boolean, handler: (...any) -> ()): RBXScriptConnection
	local connection: RBXScriptConnection
	local function first(...)
		connection:Disconnect()
		handler(...)
	end
	connection = if parallel then actor:BindToMessageParallel(topic, first) else actor:BindToMessage(topic, first)
	return connection
end

--- The table of a message with a `reply`. Each Luau VM holds its own
--- copy, and `replied` makes the BindableEvent of that VM on its first
--- call. `fire` sends the event after the `count` arguments. Before any
--- `replied`, no script of the VM listens, so `fire` sends nil and the
--- worker's `respond` does nothing.
function alloy.message(topic: string, count: number): any
	local event: BindableEvent? = nil
	local message = { topic = topic }

	function message.fire(actor: Actor, ...: any)
		local args = table.pack(...)
		args[count + 1] = event
		actor:SendMessage(topic, table.unpack(args, 1, count + 1))
	end

	function message.replied(handler: (...any) -> ()): RBXScriptConnection
		if event == nil then
			event = Instance.new("BindableEvent")
		end

		return (event :: BindableEvent).Event:Connect(handler)
	end

	return message
end

--- The handler of a message with a `reply`. The engine passes the
--- event after the `count` arguments, and the handler takes `respond`
--- in its place. A BindableEvent fires only in the serial phase, so the
--- `respond` of a parallel handler synchronizes first.
function alloy.message_respond(handler: (...any) -> (), count: number, parallel: boolean): (...any) -> ()
	return function(...: any)
		local args = table.pack(...)
		local event = args[count + 1] :: BindableEvent?
		args[count + 1] = function(...: any)
			if event == nil then
				return
			end

			if parallel then
				task.synchronize()
			end

			event:Fire(...)
		end
		handler(table.unpack(args, 1, count + 1))
	end
end

function alloy.remote(spec: any): Remote
	local is_function = spec.kind == "function"
	local attrs = spec.attrs or {}
	-- `@unreliable` picks the event class that may drop or reorder.
	local class = if is_function then "RemoteFunction" elseif attrs.unreliable then "UnreliableRemoteEvent" else "RemoteEvent"
	local inst: any = nil
	-- `__attrs` is where `Attributes.get` reads a value's own attributes.
	local remote = { spec = spec, __attrs = { own = attrs } }
	local limiter = attrs.ratelimit
	-- `@validate(fn)`: the server runs it on the sender and the
	-- arguments; a false drops the event, or answers a call with nil.
	local validate = attrs.validate and attrs.validate[1]
	-- `@timeout(seconds)`: a call that gets no answer in time rejects.
	local timeout = attrs.timeout and attrs.timeout[1]
	-- One bucket per player, dropped when the player leaves (see `bind`).
	-- The keys are strong: a weak key drops when the engine collects the
	-- Player's Lua object, and a player could then start a new bucket.
	-- Both bindings open before `allowed`, which reads them: declared
	-- after it, they would be two names and `allowed` would index nil.
	local buckets = {}
	local on_limited = nil

	local function allowed(player)
		if not limiter then
			return true
		end
		local count, seconds = limiter[1], limiter[2]
		local now = os.clock()
		local b = buckets[player]
		if not b or now - b.start >= seconds then
			b = { start = now, used = 0 }
			buckets[player] = b
		end
		b.used += 1
		if b.used > count then
			if on_limited then
				on_limited(player)
			end
			return false
		end
		return true
	end

	-- Each default by the position of its parameter, read once.
	local default_at = {}
	for name, value in pairs(spec.defaults or {}) do
		for i, pname in ipairs(spec.params) do
			if pname == name then
				default_at[i] = value
			end
		end
	end

	local function fill_defaults(args)
		for i, value in default_at do
			if args[i] == nil then
				args[i] = value
			end
		end
		return args
	end

	-- The arguments as they cross: packed into a buffer by the layout,
	-- sent as Roblox encodes them and checked on arrival (`pack =
	-- false`), or, with no layout, as given.
	local layout = spec.wire
	local packs = layout ~= nil and spec.pack ~= false

	local function outgoing(...)
		local args = fill_defaults(table.pack(...))
		if layout == nil then
			return args
		end
		if not packs then
			wire.check(layout, args, spec.name)
			return args
		end
		local buf, rest = wire.pack(layout, args, spec.name)
		local out = { n = 1 + rest.n, buf }
		for i = 1, rest.n do
			out[i + 1] = rest[i]
		end
		return out
	end

	-- The arguments of one packet, or nil when the packet does not fit
	-- the layout. The other side may be anyone, so a forged packet drops
	-- here instead of raising in the handler.
	local function incoming(...)
		if layout == nil then
			return fill_defaults(table.pack(...))
		end
		local ok, args
		if packs then
			local buf = ...
			if type(buf) ~= "buffer" then
				return nil
			end
			ok, args = pcall(wire.unpack, layout, buf, table.pack(select(2, ...)))
		else
			ok, args = pcall(wire.restore, layout, table.pack(...))
		end
		if not ok then
			return nil
		end
		return fill_defaults(args)
	end

	-- `@validate`, on arguments that decoded. The rate limit runs before
	-- the decode, so a flood costs no reading.
	local function valid(player, args)
		return validate == nil or validate(player, table.unpack(args, 1, args.n))
	end

	local function timed(f)
		if timeout == nil then
			return core.future(f)
		end
		return Future.race({
			core.future(f),
			core.future(function()
				task_lib.wait(timeout)
				error(`{spec.name}: no answer in {timeout}s`)
			end),
		})
	end

	-- Outside a running engine, nothing the engine owns is touched until
	-- the first read, so a module that declares a remote loads there.
	local bound = false

	local function bind()
		if bound then
			return
		end
		bound = true

		-- Outside Roblox a remote has nothing to send on. Each call goes
		-- on `remote.calls` instead, so a test that fires one still runs.
		if testing or game == nil then
			local calls = {}
			remote.calls = calls
			local function record(name: string)
				return function(...)
					table.insert(calls, { name = name, args = table.pack(...) })
					return nil
				end
			end
			-- A send packs its arguments first, as it does under
			-- Roblox, so a value that does not fit its width raises
			-- here too. The server's send carries the player first.
			local function sent(name: string, lead: number)
				local send = record(name)
				return function(...)
					outgoing(select(lead + 1, ...))
					return send(...)
				end
			end
			local lead = if spec.from_server and not spec.from_client then 1 else 0
			remote.fire = sent("fire", lead)
			remote.fire_all = sent("fire_all", 0)
			remote.fire_except = sent("fire_except", 1)
			remote.on = record("on")
			remote.once = record("once")
			remote.on_ratelimited = record("on_ratelimited")
			local call = sent("call", lead)
			local answer = function(...)
				call(...)
				return core.future(function()
					return nil
				end)
			end
			remote.call = answer
			remote.wait = answer
			-- No event arrives outside Roblox, so the drain holds only
			-- the initial entries.
			local collected = record("collect")
			remote.collect = function(...)
				collected(...)
				return Signal.collect({
					Connect = function()
						return { Connected = false, Disconnect = function() end }
					end,
				}, (...))
			end

			return
		end

		if run_service():IsServer() then
			inst = server_instance(spec.name, class)
			remote.instance = inst
			if limiter then
				game:GetService("Players").PlayerRemoving:Connect(function(player)
					buckets[player] = nil
				end)
			end
			-- The `on` handlers of an event share one engine connection, so
			-- a message charges the sender's bucket once, not once a handler.
			local listeners = {}
			local listening = nil
			function remote.fire(player, ...)
				local out = outgoing(...)
				inst:FireClient(player, table.unpack(out, 1, out.n))
			end
			function remote.fire_all(...)
				local out = outgoing(...)
				inst:FireAllClients(table.unpack(out, 1, out.n))
			end
			function remote.fire_except(except, ...)
				local out = outgoing(...)
				for _, p in game:GetService("Players"):GetPlayers() do
					if p ~= except then
						inst:FireClient(p, table.unpack(out, 1, out.n))
					end
				end
			end
			function remote.on(handler)
				if is_function then
					inst.OnServerInvoke = function(player, ...)
						if not allowed(player) then
							return nil
						end
						local args = incoming(...)
						if args == nil or not valid(player, args) then
							return nil
						end
						local result = handler(player, table.unpack(args, 1, args.n))
						if type(result) == "table" and getmetatable(result) == Future then
							return core.await(result)
						end
						return result
					end
					return
				end
				table.insert(listeners, handler)
				if listening == nil then
					listening = inst.OnServerEvent:Connect(function(player, ...)
						if not allowed(player) then
							return
						end
						-- Each handler decodes its own copy, as it did with a
						-- connection of its own, and runs in its own thread, so
						-- an error in one does not stop the next.
						for _, listener in table.clone(listeners) do
							local args = incoming(...)
							if args ~= nil and valid(player, args) then
								task_lib.spawn(listener, player, table.unpack(args, 1, args.n))
							end
						end
					end)
				end
				local connection = { Connected = true }
				function connection.Disconnect()
					if not connection.Connected then
						return
					end
					connection.Connected = false
					local at = table.find(listeners, handler)
					if at then
						table.remove(listeners, at)
					end
					if #listeners == 0 and listening ~= nil then
						listening:Disconnect()
						listening = nil
					end
				end
				return connection
			end
			function remote.on_ratelimited(handler)
				on_limited = handler
			end
			function remote.call(player, ...)
				local out = outgoing(...)
				return timed(function()
					return inst:InvokeClient(player, table.unpack(out, 1, out.n))
				end)
			end
		else
			-- `bind` runs inside `__index`, and Roblox cannot yield there,
			-- so the client only looks for the instance here. When it is
			-- not there yet, a thread of its own waits for it, and each
			-- send or connect waits in `queue`. The queue runs in order,
			-- so the fires reach the server in the order the code made them.
			local queue = {}
			local function when_ready(fn)
				if queue then
					table.insert(queue, fn)
				else
					fn()
				end
			end
			local function arrived(found)
				inst = found
				remote.instance = found
				-- A queued call resumes its own thread, which can queue
				-- more work. The index loop runs that work too, in order.
				local i = 1
				while i <= #queue do
					queue[i]()
					i += 1
				end
				queue = nil
			end
			local folder = replicated_storage():FindFirstChild("AlloyRemotes")
			local found = folder and folder:FindFirstChild(spec.name)
			if found then
				arrived(found)
			else
				task_lib.spawn(function()
					arrived(replicated_storage():WaitForChild("AlloyRemotes"):WaitForChild(spec.name))
				end)
			end

			function remote.fire(...)
				-- The pack runs now, so a value that does not fit raises
				-- at the fire and not in the queue.
				local out = outgoing(...)
				when_ready(function()
					inst:FireServer(table.unpack(out, 1, out.n))
				end)
			end
			function remote.on(handler)
				if is_function then
					when_ready(function()
						inst.OnClientInvoke = function(...)
							local args = incoming(...)
							if args == nil then
								return nil
							end
							return handler(table.unpack(args, 1, args.n))
						end
					end)
					return
				end
				-- The engine connection can come later than this call, so
				-- the handler gets a connection of the runtime's own.
				local connection = { Connected = true }
				local engine = nil
				when_ready(function()
					if not connection.Connected then
						return
					end
					engine = inst.OnClientEvent:Connect(function(...)
						local args = incoming(...)
						if args ~= nil then
							handler(table.unpack(args, 1, args.n))
						end
					end)
				end)
				function connection.Disconnect()
					connection.Connected = false
					if engine ~= nil then
						engine:Disconnect()
						engine = nil
					end
				end
				return connection
			end
			function remote.call(...)
				local out = outgoing(...)
				return timed(function()
					-- The Future's body runs in a thread of its own, so it
					-- can wait here for the instance.
					if queue then
						local thread = coroutine.running()
						when_ready(function()
							task_lib.spawn(thread)
						end)
						coroutine.yield()
					end
					return inst:InvokeServer(table.unpack(out, 1, out.n))
				end)
			end
		end

		function remote.once(handler)
			local conn
			conn = remote.on(function(...)
				if conn then
					conn:Disconnect()
				end
				handler(...)
			end)
			return conn
		end

		function remote.wait()
			return core.future(function()
				local thread = coroutine.running()
				local packed
				remote.once(function(...)
					packed = table.pack(...)
					task_lib.spawn(thread)
				end)
				coroutine.yield()
				return table.unpack(packed, 1, packed.n)
			end)
		end

		--- The events since the last drain, in order, as `Signal.collect`
		--- gives them, plus the connection that feeds the queue.
		--- `initial` seeds the queue as it does for `Signal.collect`.
		function remote.collect(initial)
			if is_function then
				error(`{spec.name}: a remote function has no events to collect`, 2)
			end
			return Signal.collect({
				Connect = function(_, handler)
					return remote.on(handler)
				end,
			}, initial)
		end
	end

	-- A read of any method binds the remote, so the first call is where
	-- the engine, or the record of the call, comes in.
	setmetatable(remote, {
		__index = function(t, key)
			bind()

			return rawget(t, key)
		end,
	})

	-- A running server makes the instance now, when the declaring module
	-- loads. A client then finds every remote the server declares, also
	-- one the server only fires. In edit mode nothing is made, so a
	-- plugin or a story that loads the module does not change the place.
	if not testing and game ~= nil and run_service():IsServer() and run_service():IsRunning() then
		bind()
	end

	return (remote :: any) :: Remote
end

-- What `width.luau` reads. The main module leaves it out.
alloy.__internal = table.freeze({ WIRE_RANGE = WIRE_RANGE, WIRE_SIZE = WIRE_SIZE })

return table.freeze(alloy)
