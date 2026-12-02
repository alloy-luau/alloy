--!nonstrict
-- `@alloy/std/types`: the mapped types. This file holds types alone. The
-- main module requires it and exports its names.

-- The mapped types of the language. A type function builds each shape,
-- so the analyzer sees a real table type, not an alias it cannot open.
-- The properties of a table type, or of every part of an intersection
-- merged, so a mapped type over `A & B` sees both.
type function __mapped_props(T)
	if T:is("intersection") then
		local all: { [any]: any } = {}
		for _, c in T:components() do
			for k, v in __mapped_props(c) do
				all[k] = v
			end
		end
		return all
	end
	return T:properties()
end

type function __mapped_optional(T)
	local props: { [any]: any } = {}
	for k, v in __mapped_props(T) do
		local value: any = types.unionof((v.read or v.write) :: any, types.singleton(nil))
		props[k] = { read = value, write = value }
	end
	return types.newtable(props)
end

type function __mapped_read(T)
	local props: { [any]: any } = {}
	for k, v in __mapped_props(T) do
		local value: any = (v.read or v.write) :: any
		props[k] = { read = value }
	end
	return types.newtable(props)
end

type function __mapped_write(T)
	local props: { [any]: any } = {}
	for k, v in __mapped_props(T) do
		local value: any = (v.read or v.write) :: any
		props[k] = { write = value }
	end
	return types.newtable(props)
end

--- Every field of `T`, optional: `{ [K in keyof T]: T[K]? }`.
export type Partial<T> = __mapped_optional<T>
--- Every field of `T`, read only: `{ [K in keyof T]: read T[K] }`.
export type Readonly<T> = __mapped_read<T>
--- Every field of `T`, write only: `{ [K in keyof T]: write T[K] }`.
export type Sink<T> = __mapped_write<T>

return table.freeze({})
