--!nonstrict
-- `@alloy/std/width`: Width. The main module requires this file and
-- exports its names.

local remote = require("./remote")
local WIRE_RANGE, WIRE_SIZE = remote.__internal.WIRE_RANGE, remote.__internal.WIRE_SIZE

local alloy = {}

-- ---------------------------------------------------------------------------
-- Width: the range, the size, and the wrap of a wire width. A number is
-- a 64-bit float, so it holds each 32-bit value exactly. These bring a
-- result back into a width after the arithmetic.
-- ---------------------------------------------------------------------------

export type WidthName = "u8" | "u16" | "u32" | "i8" | "i16" | "i32" | "f32" | "f64"

local Width = {}
local F32_MAX = 3.4028234663852886e38
local f32_cell = buffer.create(4)

-- The value an f32 holds for `n`. Luau has no `fround`, so the buffer
-- does the rounding.
local function to_f32(n: number): number
	buffer.writef32(f32_cell, 0, n)
	return buffer.readf32(f32_cell, 0)
end

local function int_range(width: string): { number }?
	local range = WIRE_RANGE[width]
	if range == nil and width ~= "f32" and width ~= "f64" then
		error(`Width: "{width}" is no width; the widths are u8, u16, u32, i8, i16, i32, f32, f64`, 3)
	end
	return range
end

local function truncate(n: number): number
	return if n >= 0 then math.floor(n) else math.ceil(n)
end

--- The bytes a value of `width` takes in a buffer.
function Width.size(width: WidthName): number
	int_range(width)
	return WIRE_SIZE[width]
end

--- The least value `width` holds.
function Width.min(width: WidthName): number
	local range = int_range(width)
	return if range then range[1] elseif width == "f32" then -F32_MAX else -math.huge
end

--- The greatest value `width` holds.
function Width.max(width: WidthName): number
	local range = int_range(width)
	return if range then range[2] elseif width == "f32" then F32_MAX else math.huge
end

--- Whether `width` holds `n` as it is: a whole number in the range for
--- an integer width, a value with no rounding for `f32`.
function Width.fits(width: WidthName, n: number): boolean
	local range = int_range(width)
	if range then
		return n == math.floor(n) and n >= range[1] and n <= range[2]
	end
	return width == "f64" or n ~= n or to_f32(n) == n
end

--- `n` as `width` holds it after an overflow. An integer width drops
--- the fraction and wraps, as a write to a buffer does: `wrap("u8", 300)`
--- is 44. `f32` rounds to the nearest value an f32 holds.
function Width.wrap(width: WidthName, n: number): number
	local range = int_range(width)
	if range == nil then
		return if width == "f32" then to_f32(n) else n
	end
	if n ~= n or n == math.huge or n == -math.huge then
		return 0
	end
	local span = range[2] - range[1] + 1
	return (truncate(n) - range[1]) % span + range[1]
end

--- `n` held to the range of `width`: `saturate("u8", 300)` is 255. An
--- integer width drops the fraction.
function Width.saturate(width: WidthName, n: number): number
	local range = int_range(width)
	if range == nil then
		return if width == "f32" then to_f32(math.clamp(n, -F32_MAX, F32_MAX)) else n
	end
	if n ~= n then
		return 0
	end
	return truncate(math.clamp(n, range[1], range[2]))
end

alloy.Width = Width

return table.freeze(alloy)
