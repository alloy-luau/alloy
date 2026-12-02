--!nonstrict
-- `@alloy/std/serde`: the types of the serde derives. This file holds
-- types alone. The main module requires it and exports its names.

export type Serialize = { read serialize: (self: any) -> any }

return table.freeze({})
