local lest = require("@lest")
local describe, it, expect = lest.describe, lest.it, lest.expect
local alloy = require("../alloy")

local function sorted(t: { number }): { number }
	local copy = table.clone(t)
	table.sort(copy)
	return copy
end

describe("table.shuffle", function()
	it("keeps every item", function()
		local t = { 1, 2, 3, 4, 5, 6, 7, 8 }
		alloy.shuffle(t)
		expect(sorted(t)).toEqual({ 1, 2, 3, 4, 5, 6, 7, 8 })
		alloy.shuffle(t, 42)
		expect(sorted(t)).toEqual({ 1, 2, 3, 4, 5, 6, 7, 8 })
	end)

	it("gives one order for one seed", function()
		local a = { 1, 2, 3, 4, 5, 6, 7, 8 }
		local b = table.clone(a)
		alloy.shuffle(a, 42)
		alloy.shuffle(b, 42)
		expect(a).toEqual(b)
		-- The order is part of the contract: a seed gives it on every
		-- platform.
		expect(a).toEqual({ 3, 2, 4, 7, 1, 8, 5, 6 })
	end)

	it("gives another order for another seed", function()
		local a = { 1, 2, 3, 4, 5, 6, 7, 8 }
		local b = table.clone(a)
		alloy.shuffle(a, 1)
		alloy.shuffle(b, 2)
		expect(table.concat(a, ",") == table.concat(b, ",")).toBe(false)
	end)

	it("moves the items around", function()
		local moved = 0
		for seed = 1, 50 do
			local t = { 1, 2, 3, 4, 5, 6, 7, 8 }
			alloy.shuffle(t, seed)
			if t[1] ~= 1 then
				moved += 1
			end
		end
		-- One time in eight the first item stays.
		expect(moved > 35).toBe(true)
	end)

	it("takes an empty table and one item", function()
		local none = {}
		alloy.shuffle(none)
		expect(none).toEqual({})
		local one = { "a" }
		alloy.shuffle(one, 3)
		expect(one).toEqual({ "a" })
	end)
end)
