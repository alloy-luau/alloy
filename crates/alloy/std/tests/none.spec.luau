--!nonstrict
local Lest = require("@lest")
local describe, it, expect = Lest.describe, Lest.it, Lest.expect
local alloy = require("../alloy")

describe("None", function()
	it("stays in a table where nil drops the key", function()
		local None = alloy.None
		local t = { a = None }
		expect(t.a).toBe(None)
		expect(t.a == nil).toBe(false)
		local xs = { 1, None, 3 }
		expect(#xs).toBe(3)
	end)

	it("is one string, so a copy over a remote stays equal", function()
		expect(type(alloy.None)).toBe("string")
		expect(alloy.None == "alloy.None").toBe(true)
	end)
end)

return nil
