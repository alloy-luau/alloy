--!nonstrict
-- The Alloy runtime. Emitted code requires this module and reaches it as
-- `__alloy`, and vanilla Luau may require it too. Each part is a module of
-- its own under `std`; this file requires them all and exports each name,
-- so `require("@alloy").Net` and `require("@alloy/std/net").Net` are one
-- value.

local core = require("@self/std/core")
local net = require("@self/std/net")
local remote = require("@self/std/remote")
local roblox = require("@self/std/roblox")
local serde = require("@self/std/serde")
local signal = require("@self/std/signal")
local traits = require("@self/std/traits")
local types = require("@self/std/types")
local width = require("@self/std/width")

export type Struct<T> = core.Struct<T>
export type Enum = core.Enum
export type ResultMethods<T, E> = core.ResultMethods<T, E>
export type ResultOk<T, E> = core.ResultOk<T, E>
export type ResultErr<T, E> = core.ResultErr<T, E>
export type Result<T, E> = core.Result<T, E>
export type ResultMethods2<T, E> = core.ResultMethods2<T, E>
export type Result2<T, E> = core.Result2<T, E>
export type ResultMethods3<T, E> = core.ResultMethods3<T, E>
export type Result3<T, E> = core.Result3<T, E>
export type Future<T, R... = ()> = core.Future<T, R...>
export type Awaitable<T> = core.Awaitable<T>
export type Settled<T> = core.Settled<T>
export type Array<T> = core.Array<T>
export type Array2<T> = core.Array2<T>
export type Array3<T> = core.Array3<T>
export type ReadArray<T> = core.ReadArray<T>
export type WriteArray<T> = core.WriteArray<T>
export type HashMap<K, V> = core.HashMap<K, V>
export type Set<T> = core.Set<T>
export type BitSet = core.BitSet
export type Queue<T> = core.Queue<T>
export type Heap<T> = core.Heap<T>
export type Scope = core.Scope
export type Iter<T> = core.Iter<T>
export type None = core.None
export type Container = core.Container
export type Attribute<T = any> = core.Attribute<T>
export type Expectation<T> = core.Expectation<T>
export type Deletable = core.Deletable
export type Destroyable = core.Destroyable
export type NetErrorKind = net.NetErrorKind
export type NetResponse = net.NetResponse
export type NetError = net.NetError
export type NetFuture<T> = net.NetFuture<T>
export type NetRequest = net.NetRequest
export type NetOptions = net.NetOptions
export type NetClient = net.NetClient
export type RemoteSpec = remote.RemoteSpec
export type RemoteCalls = remote.RemoteCalls
export type Remote = remote.Remote
export type R15Character = roblox.R15Character
export type R6Character = roblox.R6Character
export type Serialize = serde.Serialize
export type SignalConnection = signal.SignalConnection
export type Signal<T...> = signal.Signal<T...>
export type Signalish<T...> = signal.Signalish<T...>
export type Display = traits.Display
export type Debug = traits.Debug
export type Clone<T = any> = traits.Clone<T>
export type Eq = traits.Eq
export type PartialEq = traits.PartialEq
export type Ord = traits.Ord
export type Add<T = any> = traits.Add<T>
export type Sub<T = any> = traits.Sub<T>
export type Mul<T = any> = traits.Mul<T>
export type Div<T = any> = traits.Div<T>
export type Partial<T> = types.Partial<T>
export type Readonly<T> = types.Readonly<T>
export type Sink<T> = types.Sink<T>
export type WidthName = width.WidthName

-- One flat table: emitted code reads `__alloy.Name` at every use, and a
-- lookup through a metatable would slow each one.
return table.freeze({
	prop = core.prop,
	coalesce = core.coalesce,
	show = core.show,
	show_struct = core.show_struct,
	map_values = core.map_values,
	serde_variant = core.serde_variant,
	deep_eq = core.deep_eq,
	kind = core.kind,
	show_variant = core.show_variant,
	Result = core.Result,
	Ok = core.Ok,
	Err = core.Err,
	try_block = core.try_block,
	future = core.future,
	await = core.await,
	try_await = core.try_await,
	try_await_result = core.try_await_result,
	Future = core.Future,
	Array = core.Array,
	HashMap = core.HashMap,
	Set = core.Set,
	BitSet = core.BitSet,
	Symbol = core.Symbol,
	None = core.None,
	Queue = core.Queue,
	Heap = core.Heap,
	Scope = core.Scope,
	Iter = core.Iter,
	generator = core.generator,
	generator_checked = core.generator_checked,
	contains = core.contains,
	spread = core.spread,
	bind = core.bind,
	ns_local = core.ns_local,
	dbg = core.dbg,
	assert_eq = core.assert_eq,
	init = core.init,
	construct = core.construct,
	impl_for = core.impl_for,
	call = core.call,
	static = core.static,
	append = core.append,
	append_checked = core.append_checked,
	append_to = core.append_to,
	table_call = core.table_call,
	shuffle = core.shuffle,
	from_base64 = core.from_base64,
	string_std = core.string_std,
	table_std = core.table_std,
	attribute = core.attribute,
	attrs = core.attrs,
	attach = core.attach,
	Attributes = core.Attributes,
	test = core.test,
	set_expect = core.set_expect,
	expect = core.expect,
	delete = core.delete,
	destroy = core.destroy,
	destroy_after = core.destroy_after,
	tests = core.tests,
	drop = core.drop,
	deferred = core.deferred,
	after = core.after,
	cfg = core.cfg,
	set_testing = core.set_testing,
	Net = net.Net,
	wire = remote.wire,
	message_once = remote.message_once,
	message = remote.message,
	message_respond = remote.message_respond,
	remote = remote.remote,
	Signal = signal.Signal,
	Width = width.Width,
})
