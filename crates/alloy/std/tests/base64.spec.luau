local lest = require("@lest")
local describe, it, expect = lest.describe, lest.it, lest.expect
local alloy = require("../alloy")

describe("from_base64", function()
	it("decodes each length of the last group", function()
		for text, want in
			{
				[""] = "",
				["Zg=="] = "f",
				["Zm8="] = "fo",
				["Zm9v"] = "foo",
				["Zm9vYg=="] = "foob",
				["Zm9vYmFy"] = "foobar",
			}
		do
			expect(buffer.tostring(alloy.from_base64(text))).toBe(want)
		end
	end)

	it("keeps every byte value", function()
		-- 0, 255, 254, 1: the digits `+` and `/` and a zero byte.
		local bytes = alloy.from_base64("AP/+AQ==")
		expect(buffer.len(bytes)).toBe(4)
		expect(buffer.readu8(bytes, 0)).toBe(0)
		expect(buffer.readu8(bytes, 1)).toBe(255)
		expect(buffer.readu8(bytes, 2)).toBe(254)
		expect(buffer.readu8(bytes, 3)).toBe(1)
	end)

	it("reads the engine's decoder where there is one", function()
		local calls = 0
		local env = getfenv(alloy.from_base64) :: any
		env.game = {
			GetService = function(_self: any, name: string)
				expect(name).toBe("EncodingService")
				return {
					Base64Decode = function(_service: any, input: buffer)
						calls += 1
						return buffer.fromstring("engine:" .. buffer.tostring(input))
					end,
				}
			end,
		}
		expect(buffer.tostring(alloy.from_base64("Zg=="))).toBe("engine:Zg==")
		expect(calls).toBe(1)
		env.game = nil
	end)
end)
