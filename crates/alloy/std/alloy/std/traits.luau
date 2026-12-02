--!nonstrict
-- `@alloy/std/traits`: the operator traits. This file holds types alone.
-- The main module requires it and exports its names.

-- Operator traits, as the shape a bound `T: Display` names.
export type Display = { read to_string: (self: any) -> string }
export type Debug = { read debug: (self: any) -> string }
export type Clone<T = any> = { read clone: (self: any) -> T }
export type Eq = { read eq: (self: any, other: any) -> boolean }
export type PartialEq = Eq
export type Ord = { read lt: (self: any, other: any) -> boolean, read le: (self: any, other: any) -> boolean }
export type Add<T = any> = { read add: (self: any, other: any) -> T }
export type Sub<T = any> = { read sub: (self: any, other: any) -> T }
export type Mul<T = any> = { read mul: (self: any, other: any) -> T }
export type Div<T = any> = { read div: (self: any, other: any) -> T }

return table.freeze({})
