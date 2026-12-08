--!nonstrict
-- `@alloy/std/signal`: Signal. The main module requires this file and
-- exports its names.

local core = require("./core")
local internal = core.__internal
local task_lib, settle, new_future, RESOLVED = internal.task_lib, internal.settle, internal.new_future, internal.RESOLVED
local Future = core.Future

type Future<T, R... = ()> = core.Future<T, R...>

local alloy = {}

-- ---------------------------------------------------------------------------
-- Signal: a typed signal with the shape of RBXScriptSignal, so code that
-- takes one takes the other. Handlers run in connection order, each on a
-- reused thread, and a handler may disconnect any connection during a fire.
-- ---------------------------------------------------------------------------

export type SignalConnection = {
	Connected: boolean,
	Disconnect: (self: SignalConnection) -> (),
	-- The snake_case twin the runtime writes beside every method, for
	-- code that keeps Alloy's own naming.
	disconnect: (self: SignalConnection) -> (),
}

export type Signal<T...> = {
	Connect: (self: Signal<T...>, handler: (T...) -> ()) -> SignalConnection,
	Once: (self: Signal<T...>, handler: (T...) -> ()) -> SignalConnection,
	Wait: (self: Signal<T...>, timeout: number?) -> T...,
	Fire: (self: Signal<T...>, T...) -> (),
	FireDeferred: (self: Signal<T...>, T...) -> (),
	DisconnectAll: (self: Signal<T...>) -> (),
	Destroy: (self: Signal<T...>) -> (),
	-- The snake_case twins the runtime writes beside the Roblox names.
	connect: (self: Signal<T...>, handler: (T...) -> ()) -> SignalConnection,
	once: (self: Signal<T...>, handler: (T...) -> ()) -> SignalConnection,
	wait: (self: Signal<T...>, timeout: number?) -> T...,
	fire: (self: Signal<T...>, T...) -> (),
	fire_deferred: (self: Signal<T...>, T...) -> (),
	disconnect_all: (self: Signal<T...>) -> (),
	destroy: (self: Signal<T...>) -> (),
}

--- Anything with `Connect` or `connect`: a Signal, an RBXScriptSignal, or a
--- third party signal.
export type Signalish<T...> = RBXScriptSignal<T...> | Signal<T...> | {
	Connect: (self: any, handler: (T...) -> ()) -> any,
} | {
	connect: (self: any, handler: (T...) -> ()) -> any,
}

local Connection = {}
Connection.__index = Connection

-- The list links both ways, so a disconnect unlinks in O(1). A walk to
-- the previous node made 10000 disconnects take 1.2 s. The node keeps
-- its `_next`, so a fire that stands on it walks on.
function Connection.Disconnect(self)
	if not self.Connected then
		return
	end
	self.Connected = false
	local signal = self._signal
	local before, after = self._prev, self._next
	if before ~= nil then
		before._next = after
	else
		signal._head = after
	end
	if after ~= nil then
		after._prev = before
	else
		signal._tail = before
	end
end

Connection.disconnect = Connection.Disconnect

local Signal = {}
Signal.__index = Signal

-- One idle thread runs every handler. A handler that yields keeps the
-- thread, and the next fire makes another. `task.spawn` reports a handler
-- error to the console; without a scheduler the error goes to `warn`.
local free_thread: thread? = nil

local function run_handler(handler, ...)
	local thread = free_thread
	free_thread = nil
	handler(...)
	free_thread = thread
end

local function runner(...)
	run_handler(...)
	while true do
		run_handler(coroutine.yield())
	end
end

local function spawn_handler(handler, ...)
	local thread = free_thread
	if thread == nil then
		thread = coroutine.create(runner)
	end
	if task_lib ~= nil then
		task_lib.spawn(thread :: thread, handler, ...)
	else
		local ok, err = coroutine.resume(thread :: thread, handler, ...)
		if not ok then
			(warn or print)(err)
		end
	end
end

function Signal.new<T...>(): Signal<T...>
	return (setmetatable({ _head = nil, _tail = nil, _source = nil }, Signal) :: any) :: Signal<T...>
end

--- True for a Signal from this module, not a Roblox signal.
function Signal.is(value: any): boolean
	return type(value) == "table" and getmetatable(value) == Signal
end

function Signal.Connect(self, handler)
	local connection = setmetatable({
		Connected = true,
		_signal = self,
		_handler = handler,
		_prev = self._tail,
		_next = nil,
	}, Connection)
	if self._tail ~= nil then
		self._tail._next = connection
	else
		self._head = connection
	end
	self._tail = connection
	return connection
end

function Signal.Once(self, handler)
	local connection
	connection = Signal.Connect(self, function(...)
		connection:Disconnect()
		handler(...)
	end)
	return connection
end

function Signal.Wait(self, timeout)
	local thread = coroutine.running()
	local settled = false
	local connection
	connection = Signal.Connect(self, function(...)
		if settled then
			return
		end
		settled = true
		connection:Disconnect()
		if task_lib ~= nil then
			task_lib.spawn(thread, ...)
		else
			coroutine.resume(thread, ...)
		end
	end)
	if timeout ~= nil and task_lib ~= nil then
		task_lib.delay(timeout, function()
			if settled then
				return
			end
			settled = true
			connection:Disconnect()
			task_lib.spawn(thread)
		end)
	end
	return coroutine.yield()
end

function Signal.Fire(self, ...)
	local item = self._head
	while item ~= nil do
		if item.Connected then
			spawn_handler(item._handler, ...)
		end
		item = item._next
	end
end

--- Fires on the next scheduler step, so every handler sees the state after
--- the caller finishes. Fires at once without a scheduler.
function Signal.FireDeferred(self, ...)
	if task_lib ~= nil then
		task_lib.defer(Signal.Fire, self, ...)
	else
		Signal.Fire(self, ...)
	end
end

function Signal.DisconnectAll(self)
	local item = self._head
	while item ~= nil do
		item.Connected = false
		item = item._next
	end
	self._head = nil
	self._tail = nil
end

function Signal.Destroy(self)
	Signal.DisconnectAll(self)
	if self._source ~= nil then
		self._source:Disconnect()
		self._source = nil
	end
end

Signal.connect = Signal.Connect
Signal.once = Signal.Once
Signal.wait = Signal.Wait
Signal.fire = Signal.Fire
Signal.fire_deferred = Signal.FireDeferred
Signal.disconnect_all = Signal.DisconnectAll
Signal.destroy = Signal.Destroy

local function connect_any(source, handler)
	local connect = source.Connect or source.connect
	if connect == nil then
		error("Signal: the source has no Connect or connect", 3)
	end
	return connect(source, handler)
end

--- A Signal that fires whenever the source fires. `Destroy` disconnects
--- from the source.
function Signal.wrap<T...>(source: Signalish<T...>): Signal<T...>
	local signal = Signal.new()
	;(signal :: any)._source = connect_any(source :: any, function(...)
		Signal.Fire(signal :: any, ...)
	end)
	return signal
end

--- An iterator over the events a source fired since the last drain, in
--- order, plus the connection that feeds it. A system reads them once per
--- step: `for id, value in Signal.collect(changed) do`. The loop stops at
--- an event whose first value is nil, as any iterator does.
---
--- The iterator takes `...any` and reads none of it. A generic `for`
--- calls its iterator with the state and the control value, so one that
--- took `()` would not fit the loop the line above writes.
---
--- `initial` seeds the queue. Each entry is one event, drained before
--- any live event, in order. An entry is the first value of its event,
--- so the other values of a multi-value event read nil. The queue fills
--- before the connect, and Luau does not yield between the two, so no
--- live event goes before the entries or between them.
---
--- Under deferred events, a player is in `Players:GetPlayers()` before
--- its `PlayerAdded` runs. A live event whose first value is a seeded
--- Instance is then a copy of its entry, and the queue drops it once.
--- An event queued before the connect runs before a later `task.defer`,
--- so the check stops there, and the set holds no player that leaves.
function Signal.collect<T, R...>(
	source: Signalish<(T, R...)>,
	initial: { T }?
): ((...any) -> (T, R...), SignalConnection)
	local queue: { any } = {}
	local head = 1
	local tail = 0
	local seeded: { [any]: true }? = nil
	for _, value in initial or {} do
		tail += 1
		queue[tail] = { n = 1, value }
		if typeof(value) == "Instance" then
			seeded = seeded or {}
			;(seeded :: any)[value] = true
		end
	end
	local connection = connect_any(source :: any, function(...)
		local first = ...
		if seeded and seeded[first] then
			seeded[first] = nil
			return
		end
		tail += 1
		queue[tail] = table.pack(...)
	end)
	if seeded then
		task_lib.defer(function()
			seeded = nil
		end)
	end
	local function next_event()
		if head > tail then
			return
		end
		local event = queue[head]
		queue[head] = nil
		head += 1
		return table.unpack(event, 1, event.n)
	end
	return (next_event :: any) :: (...any) -> (T, R...), (connection :: any) :: SignalConnection
end

alloy.Signal = Signal

-- These three sit on Future and are written here, below
-- `connect_any`, which `from_signal` calls.

--- A Future of the next event `signal` fires. It settles with every
--- value of the event, and it disconnects after that event.
function Future.from_signal<T, R...>(signal: Signalish<(T, R...)>): Future<T, R...>
	local out = new_future()
	local connection
	connection = connect_any(signal :: any, function(v, ...)
		-- A source that fires inside `Connect` has given no connection yet.
		if connection ~= nil then
			core.delete(connection)
		end
		settle(out, RESOLVED, v, nil, table.pack(v, ...))
	end)
	return (out :: any) :: Future<T, R...>
end

--- A function that calls `f` when `seconds` pass with no further call.
--- `f` gets the arguments of the last call.
function Future.debounce<A...>(f: (A...) -> ...any, seconds: number): (A...) -> ()
	local calls = 0
	return function(...)
		calls += 1
		local mine = calls
		task_lib.delay(seconds, function(...)
			if calls == mine then
				f(...)
			end
		end, ...)
	end
end

--- A function that calls `f` at most one time in `seconds`. The first
--- call runs at once, and a call inside the window does nothing.
function Future.throttle<A...>(f: (A...) -> ...any, seconds: number): (A...) -> ()
	local last = -math.huge
	return function(...)
		local now = os.clock()
		if now - last >= seconds then
			last = now
			f(...)
		end
	end
end

return table.freeze(alloy)
