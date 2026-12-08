--!nonstrict
-- A remote outside Roblox. `game` is nil on this VM, so the module has
-- to load and the calls have to land somewhere.
local Lest = require("@lest")
local describe, it, expect = Lest.describe, Lest.it, Lest.expect
local alloy = require("../alloy")

local function ping()
	return alloy.remote({
		name = "Ping",
		kind = "event",
		from_client = true,
		from_server = false,
		params = { "n" },
		defaults = {},
		attrs = {},
	})
end

describe("remote", function()
	it("builds without a service", function()
		expect(ping().spec.name).toBe("Ping")
	end)

	it("records a call instead of sending it", function()
		local remote = ping()
		remote.fire(1)
		remote.fire(2)
		expect(#remote.calls).toBe(2)
		expect(remote.calls[1].name).toBe("fire")
		expect(remote.calls[2].args[1]).toBe(2)
	end)

	it("records a collect, whose drain stays empty outside Roblox", function()
		local remote = ping()
		local drain, connection = remote.collect()
		expect(remote.calls[1].name).toBe("collect")
		expect(drain()).toBe(nil)
		connection:Disconnect()
	end)

	it("a collect outside Roblox drains only its initial entries", function()
		local remote = ping()
		local drain = remote.collect({ 1, 2 })
		expect(remote.calls[1].args[1]).toEqual({ 1, 2 })
		expect(drain()).toBe(1)
		expect(drain()).toBe(2)
		expect(drain()).toBe(nil)
	end)

	it("raises at the fire when a value does not fit its width", function()
		local heal = alloy.remote({
			name = "Heal",
			kind = "event",
			from_client = true,
			from_server = false,
			params = { "amount" },
			defaults = {},
			attrs = {},
			wire = { "u8" },
		})
		expect(function()
			heal.fire(300)
		end).toThrow("Heal: argument 1: 300 does not fit @u8")
		heal.fire(3)
		expect(#heal.calls).toBe(1)

		-- The server's fire carries the player before the arguments.
		local down = alloy.remote({
			name = "Down",
			kind = "event",
			from_client = false,
			from_server = true,
			params = { "amount" },
			defaults = {},
			attrs = {},
			wire = { "u8" },
		})
		down.fire({ Name = "p" }, 3)
		expect(function()
			down.fire({ Name = "p" }, 300)
		end).toThrow("Down: argument 1: 300 does not fit @u8")
		expect(#down.calls).toBe(1)
	end)
end)

-- A server with just enough engine for a remote: the services the
-- runtime asks for, and a RemoteEvent whose `deliver` plays one client
-- fire to every connection, as the engine does.
local function server_world()
	local function new_instance(class)
		local self = { ClassName = class, kids = {} }
		function self:FindFirstChild(name)
			return self.kids[name]
		end
		local connections = {}
		self.OnServerEvent = {
			Connect = function(_, fn)
				table.insert(connections, fn)
				return {
					Disconnect = function()
						table.remove(connections, table.find(connections, fn))
					end,
				}
			end,
		}
		self.connections = connections
		function self.deliver(player, ...)
			for _, fn in table.clone(connections) do
				fn(player, ...)
			end
		end
		return setmetatable(self, {
			__newindex = function(t, k, v)
				rawset(t, k, v)
				if k == "Parent" and v ~= nil then
					v.kids[rawget(t, "Name")] = t
				end
			end,
		})
	end
	local leaving = {}
	local services = {
		RunService = {
			IsServer = function()
				return true
			end,
			IsRunning = function()
				return true
			end,
		},
		ReplicatedStorage = new_instance("ReplicatedStorage"),
		Players = {
			PlayerRemoving = {
				Connect = function(_, fn)
					table.insert(leaving, fn)
				end,
			},
		},
	}
	_G.game = {
		GetService = function(_, name)
			return services[name]
		end,
	}
	_G.Instance = { new = new_instance }
	return function(player)
		for _, fn in leaving do
			fn(player)
		end
	end
end

local function leave_world()
	_G.game = nil
	_G.Instance = nil
end

local function event(name, attrs, wire)
	return alloy.remote({
		name = name,
		kind = "event",
		from_client = true,
		from_server = false,
		params = { "n" },
		defaults = {},
		attrs = attrs,
		wire = wire,
	})
end

describe("remote on a server", function()
	it("drops a packed packet longer than its layout", function()
		server_world()
		local seen = {}
		local remote = event("Packed", {}, { "u8" })
		remote.on(function(_, n)
			table.insert(seen, n)
		end)
		local good = buffer.create(1)
		buffer.writeu8(good, 0, 5)
		local long = buffer.create(2)
		buffer.writeu8(long, 0, 6)
		remote.instance.deliver({}, good)
		remote.instance.deliver({}, long)
		leave_world()
		expect(#seen).toBe(1)
		expect(seen[1]).toBe(5)
	end)

	it("charges a message once, however many handlers listen", function()
		local leave = server_world()
		local remote = event("Limited", { ratelimit = { 3, 60 } })
		local first, second, limited = 0, 0, 0
		remote.on(function()
			first += 1
		end)
		remote.on(function()
			second += 1
		end)
		remote.on_ratelimited(function()
			limited += 1
		end)
		expect(#remote.instance.connections).toBe(1)
		local a, b = { Name = "a" }, { Name = "b" }
		for _ = 1, 4 do
			remote.instance.deliver(a, 1)
		end
		-- Three pass to both handlers; the fourth is over the limit.
		expect(first).toBe(3)
		expect(second).toBe(3)
		expect(limited).toBe(1)
		-- Another sender has a bucket of its own.
		remote.instance.deliver(b, 1)
		expect(first).toBe(4)
		-- A player who leaves takes the bucket along.
		leave(a)
		remote.instance.deliver(a, 1)
		leave_world()
		expect(first).toBe(5)
		expect(second).toBe(5)
	end)

	it("keeps the other handlers when one disconnects", function()
		server_world()
		local remote = event("Shared", {})
		local first, second = 0, 0
		local connection = remote.on(function()
			first += 1
		end)
		remote.on(function()
			second += 1
		end)
		remote.instance.deliver({}, 1)
		connection:Disconnect()
		remote.instance.deliver({}, 1)
		leave_world()
		expect(first).toBe(1)
		expect(second).toBe(2)
	end)

	it("collect drains the events in order, then stops at its disconnect", function()
		server_world()
		local remote = event("Collected", {})
		local drain, connection = remote.collect()
		local a, b = { Name = "a" }, { Name = "b" }
		remote.instance.deliver(a, 1)
		remote.instance.deliver(b, 2)
		local seen = {}
		for player, n in drain do
			table.insert(seen, `{player.Name}{n}`)
		end
		expect(table.concat(seen, " ")).toBe("a1 b2")
		-- A drained queue gives nothing until the next event.
		expect(drain()).toBe(nil)
		connection:Disconnect()
		remote.instance.deliver(a, 3)
		leave_world()
		expect(drain()).toBe(nil)
	end)

	it("collect drains the initial entries before the live events", function()
		server_world()
		local remote = event("Seeded", {})
		local a, b = { Name = "a" }, { Name = "b" }
		local drain, connection = remote.collect({ a })
		remote.instance.deliver(b, 2)
		local seen = {}
		for player, n in drain do
			table.insert(seen, `{player.Name}{n}`)
		end
		connection:Disconnect()
		leave_world()
		expect(table.concat(seen, " ")).toBe("anil b2")
	end)

	it("collect with an empty array drains only the live events", function()
		server_world()
		local remote = event("SeededEmpty", {})
		local drain, connection = remote.collect({})
		expect(drain()).toBe(nil)
		remote.instance.deliver({ Name = "a" }, 1)
		local player, n = drain()
		connection:Disconnect()
		leave_world()
		expect(player.Name).toBe("a")
		expect(n).toBe(1)
	end)

	it("collect refuses a remote function", function()
		server_world()
		local ask = alloy.remote({
			name = "Ask",
			kind = "function",
			from_client = true,
			from_server = false,
			params = {},
			defaults = {},
			attrs = {},
		})
		local ok, message = pcall(ask.collect)
		leave_world()
		expect(ok).toBe(false)
		expect(string.find(message, "no events to collect", 1, true) ~= nil).toBe(true)
	end)
end)

describe("remote on a running server", function()
	it("makes the instance when the module loads, before any read", function()
		server_world()
		event("Early", {})
		local folder = game:GetService("ReplicatedStorage"):FindFirstChild("AlloyRemotes")
		leave_world()
		expect(folder:FindFirstChild("Early").ClassName).toBe("RemoteEvent")
	end)

	it("makes nothing at load in edit mode", function()
		server_world()
		game:GetService("RunService").IsRunning = function()
			return false
		end
		event("Edit", {})
		local folder = game:GetService("ReplicatedStorage"):FindFirstChild("AlloyRemotes")
		leave_world()
		expect(folder).toBe(nil)
	end)
end)

-- A client whose remote instance replicates late. `WaitForChild` raises
-- in a thread that cannot yield, as Roblox does inside `__index`, and
-- else parks the thread until `appear` parents the child.
local function client_world()
	local parked = {}
	local function new_instance(class, name)
		local self = { ClassName = class, Name = name, kids = {}, sent = {} }
		function self:FindFirstChild(child)
			return self.kids[child]
		end
		function self:WaitForChild(child)
			if not coroutine.isyieldable() then
				error("WaitForChild in a thread that cannot yield")
			end
			if self.kids[child] == nil then
				table.insert(parked, { parent = self, name = child, thread = coroutine.running() })
				coroutine.yield()
			end
			return self.kids[child]
		end
		local connections = {}
		self.OnClientEvent = {
			Connect = function(_, fn)
				table.insert(connections, fn)
				return {
					Disconnect = function()
						table.remove(connections, table.find(connections, fn))
					end,
				}
			end,
		}
		self.connections = connections
		function self.deliver(...)
			for _, fn in table.clone(connections) do
				fn(...)
			end
		end
		function self:FireServer(...)
			table.insert(self.sent, (...))
		end
		function self:InvokeServer(n)
			return n * 2
		end
		return self
	end
	local storage = new_instance("ReplicatedStorage", "ReplicatedStorage")
	local services = {
		RunService = {
			IsServer = function()
				return false
			end,
			IsRunning = function()
				return true
			end,
		},
		ReplicatedStorage = storage,
	}
	_G.game = {
		GetService = function(_, name)
			return services[name]
		end,
	}
	-- What the server does: parents the instance, which wakes each thread
	-- that waits for it.
	local function parent(child, to)
		to.kids[child.Name] = child
		for i = #parked, 1, -1 do
			local p = parked[i]
			if p.parent == to and p.name == child.Name then
				table.remove(parked, i)
				coroutine.resume(p.thread)
			end
		end
	end
	return function(name, class)
		local folder = storage.kids.AlloyRemotes
		if folder == nil then
			folder = new_instance("Folder", "AlloyRemotes")
			parent(folder, storage)
		end
		local inst = new_instance(class or "RemoteEvent", name)
		parent(inst, folder)
		return inst
	end
end

local function down(name)
	return alloy.remote({
		name = name,
		kind = "event",
		from_client = false,
		from_server = true,
		params = { "n" },
		defaults = {},
		attrs = {},
	})
end

describe("remote on a client", function()
	it("binds in __index without a wait, and connects when the instance appears", function()
		local appear = client_world()
		local remote = down("Late")
		local seen = {}
		local connection = remote.on(function(n)
			table.insert(seen, n)
		end)
		expect(remote.instance).toBe(nil)
		local inst = appear("Late")
		expect(remote.instance).toBe(inst)
		inst.deliver(1)
		inst.deliver(2)
		connection:Disconnect()
		inst.deliver(3)
		leave_world()
		expect(table.concat(seen, " ")).toBe("1 2")
	end)

	it("sends the fires made before the instance appears, in order", function()
		local appear = client_world()
		local remote = event("Queued", {})
		remote.fire(1)
		remote.fire(2)
		local inst = appear("Queued")
		remote.fire(3)
		leave_world()
		expect(table.concat(inst.sent, " ")).toBe("1 2 3")
	end)

	it("does not connect a handler disconnected before the instance appears", function()
		local appear = client_world()
		local remote = down("Dropped")
		remote.on(function() end):Disconnect()
		local inst = appear("Dropped")
		leave_world()
		expect(#inst.connections).toBe(0)
	end)

	it("collect drains the events that come after the instance appears", function()
		local appear = client_world()
		local remote = down("ClientCollected")
		local drain = remote.collect()
		local inst = appear("ClientCollected")
		inst.deliver(1)
		inst.deliver(2)
		leave_world()
		expect(drain()).toBe(1)
		expect(drain()).toBe(2)
		expect(drain()).toBe(nil)
	end)

	it("a call waits for the instance, then settles with the answer", function()
		local appear = client_world()
		local double = alloy.remote({
			name = "Double",
			kind = "function",
			from_client = true,
			from_server = false,
			params = { "n" },
			defaults = {},
			attrs = {},
		})
		local answer = double.call(4)
		expect(answer.value).toBe(nil)
		appear("Double", "RemoteFunction")
		leave_world()
		expect(answer.value).toBe(8)
	end)

	it("binds at once when the instance is already there", function()
		local appear = client_world()
		local inst = appear("Present")
		local remote = event("Present", {})
		expect(remote.instance).toBe(inst)
		remote.fire(5)
		leave_world()
		expect(inst.sent[1]).toBe(5)
	end)
end)
