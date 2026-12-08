-- A default sits beside named exports; they are separate names. The
-- declaration under `export default` binds here too, so the file uses
-- it like any other.
local __alloy = require("@alloy") local VERSION = 2

local Theme = {} Theme.__index = Theme export type Theme = typeof(setmetatable(({} :: any) :: {
    primary: string,
 }, Theme)) setmetatable(Theme, { __call = function(_, f: { primary: string }): Theme  return ((setmetatable(f, Theme) :: any) :: Theme) end }) function Theme.new(f: { primary: string }): Theme return Theme(f) end Theme.__tostring = function(s) return __alloy.show_struct("Theme", s, { "primary" }) end

local function name(): string
    return "theme"
end

local built = Theme.new({ primary = "blue" })

print(built, VERSION, name()) return { VERSION = VERSION, default = Theme, name = name }
