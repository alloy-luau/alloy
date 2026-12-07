//! The members of the std types: `HashMap:get`, `Array:push`, and
//! the rest, one section per member.

use super::lookup;

/// What one member of a std type is: a function on the type table, a
/// function on a value, or a plain member.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemberKind {
    Static,
    Method,
    Field,
    Constant,
}

impl MemberKind {
    /// The word `alloy doc --json` writes.
    pub fn name(self) -> &'static str {
        match self {
            MemberKind::Static => "static",
            MemberKind::Method => "method",
            MemberKind::Field => "field",
            MemberKind::Constant => "constant",
        }
    }

    /// The heading a run of members of this kind sits under.
    pub fn heading(self) -> &'static str {
        match self {
            MemberKind::Static => "Statics",
            MemberKind::Method => "Methods",
            MemberKind::Field => "Fields",
            MemberKind::Constant => "Constants",
        }
    }
}

/// The order the headings print in.
pub const MEMBER_KINDS: [MemberKind; 4] = [
    MemberKind::Static,
    MemberKind::Method,
    MemberKind::Field,
    MemberKind::Constant,
];

/// One documented member of a std type. A reference page gives each one
/// a section: the signature, what it does, and an example.
pub struct Member {
    pub name: &'static str,
    pub kind: MemberKind,
    /// The signature as Alloy prints it: `HashMap:get(key: K): V?`.
    pub signature: &'static str,
    pub doc: &'static str,
    /// Alloy that `alloy check` accepts on its own. The test
    /// `every_member_example_compiles` holds that.
    pub example: &'static str,
}

/// The members of every std type, by the key of its entry in `TABLE`.
pub const MEMBERS: &[(&str, &[Member])] = &[
    (
        "HashMap",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "HashMap.new<K, V>(t: { [K]: V }?): HashMap<K, V>",
                doc: "An empty map, or with `t` the map `HashMap.from(t)` gives. The annotation on the binding fixes `K` and `V`, since an empty map infers neither.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices: HashMap<string, number> = new HashMap()\nprices:set(\"sword\", 10)",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "HashMap.from<K, V>(t: { [K]: V }): HashMap<K, V>",
                doc: "A new map with the pairs of a plain table. The table itself is left alone.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ sword = 10, pet = 25 })\nprint(prices:len())",
            },
            Member {
                name: "get",
                kind: MemberKind::Method,
                signature: "HashMap:get(key: K): V?",
                doc: "The value under `key`, or nil when the map has no such key. The result is optional, so guard it or end the chain with `??`.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ sword = 10 })\nlocal price = prices:get(\"sword\") ?? 0\nprint(price)",
            },
            Member {
                name: "set",
                kind: MemberKind::Method,
                signature: "HashMap:set(key: K, value: V): HashMap<K, V>",
                doc: "Stores `value` under `key` and returns the map, so calls chain. A `set` to nil removes the key and drops the count, so `len` stays true.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices: HashMap<string, number> = new HashMap()\nprices:set(\"gem\", 5):set(\"sword\", 10)\nprint(prices:len())",
            },
            Member {
                name: "has",
                kind: MemberKind::Method,
                signature: "HashMap:has(key: K): boolean",
                doc: "Whether the map holds `key`. A key whose value is nil is not held.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nif prices:has(\"gem\") then\n    print(\"in stock\")\nend",
            },
            Member {
                name: "remove",
                kind: MemberKind::Method,
                signature: "HashMap:remove(key: K): V?",
                doc: "Removes `key` and returns the value it held, or nil when there was none.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nlocal old = prices:remove(\"gem\")\nprint(old)",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "HashMap:len(): number",
                doc: "The number of keys. The map counts as keys come and go, so this costs the same at any size.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5, sword = 10 })\nprint(prices:len())",
            },
            Member {
                name: "keys",
                kind: MemberKind::Method,
                signature: "HashMap:keys(): K[]",
                doc: "The keys as an array, in no set order. The array carries the Array methods.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nprint(prices:keys():join(\", \"))",
            },
            Member {
                name: "values",
                kind: MemberKind::Method,
                signature: "HashMap:values(): V[]",
                doc: "The values as an array, in the order `keys` gives.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nprint(prices:values():len())",
            },
            Member {
                name: "entries",
                kind: MemberKind::Method,
                signature: "HashMap:entries(): () -> (K?, V)",
                doc: "An iterator over the pairs, for a `for` loop. The order is the table's own. `for key, value in map` walks the same pairs.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nfor key, value in prices:entries() do\n    print(key, value)\nend",
            },
            Member {
                name: "get_or_insert",
                kind: MemberKind::Method,
                signature: "HashMap:get_or_insert(key: K, default: V): V",
                doc: "The value under `key`. When there is none the map stores `default` first, so the result is never nil.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal counts: HashMap<string, number> = new HashMap()\nlocal n = counts:get_or_insert(\"hits\", 0)\nprint(n)",
            },
            Member {
                name: "clear",
                kind: MemberKind::Method,
                signature: "HashMap:clear()",
                doc: "Removes every key and sets the count to zero. The map itself stays, so every reference to it sees the empty map.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nprices:clear()",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "HashMap:to_table(): { [K]: V }",
                doc: "The map's own table, not a copy: a write through it changes the map. Such a write skips the count, so use `set` when `len` must stay true.",
                example: "import { HashMap } from \"@alloy/std/collections\"\n\nlocal prices = HashMap.from({ gem = 5 })\nlocal t = prices:to_table()\nprint(t.gem)",
            },
        ],
    ),
    (
        "Set",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Set.new<T>(items: { T }?): Set<T>",
                doc: "An empty set, or with `items` the set `Set.from(items)` gives. The annotation on the binding fixes `T` of an empty set.",
                example: "import { Set } from \"@alloy/std/collections\"\n\nlocal seen: Set<string> = new Set()\nseen:add(\"a\")",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "Set.from<T>(items: { T }): Set<T>",
                doc: "A new set with the items of an array. A repeated item joins once.",
                example: "import { Set } from \"@alloy/std/collections\"\n\nlocal seen = Set.from({ 1, 2, 2, 3 })\nprint(seen:len())",
            },
            Member {
                name: "add",
                kind: MemberKind::Method,
                signature: "Set:add(value: T): Set<T>",
                doc: "Adds `value` and returns the set, so calls chain. Adding a member again changes nothing.",
                example: "import { Set } from \"@alloy/std/collections\"\n\nlocal seen: Set<string> = new Set()\nif seen:add(\"a\"):has(\"a\") then\n    print(\"added\")\nend",
            },
            Member {
                name: "has",
                kind: MemberKind::Method,
                signature: "Set:has(value: T): boolean",
                doc: "Whether `value` is a member.",
                example: "local seen = $set[1, 2, 3]\nprint(seen:has(2))",
            },
            Member {
                name: "remove",
                kind: MemberKind::Method,
                signature: "Set:remove(value: T): boolean",
                doc: "Removes `value` and says whether it was there.",
                example: "local seen = $set[1, 2]\nprint(seen:remove(1))",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "Set:len(): number",
                doc: "The number of members. The set counts as members come and go.",
                example: "local seen = $set[1, 2, 3]\nprint(seen:len())",
            },
            Member {
                name: "union",
                kind: MemberKind::Method,
                signature: "Set:union(other: Set<T>): Set<T>",
                doc: "A new set of the members of both. Neither input changes.",
                example: "local a = $set[1, 2]\nlocal b = $set[2, 3]\nprint(a:union(b):len())",
            },
            Member {
                name: "intersection",
                kind: MemberKind::Method,
                signature: "Set:intersection(other: Set<T>): Set<T>",
                doc: "A new set of the members that both hold.",
                example: "local a = $set[1, 2]\nlocal b = $set[2, 3]\nprint(a:intersection(b):len())",
            },
            Member {
                name: "difference",
                kind: MemberKind::Method,
                signature: "Set:difference(other: Set<T>): Set<T>",
                doc: "A new set of this set's members that `other` does not hold.",
                example: "local a = $set[1, 2]\nlocal b = $set[2, 3]\nprint(a:difference(b):len())",
            },
            Member {
                name: "clear",
                kind: MemberKind::Method,
                signature: "Set:clear()",
                doc: "Removes every member and sets the count to zero. The set itself stays, so every reference to it sees the empty set.",
                example: "local seen = $set[1, 2, 3]\nseen:clear()\nprint(seen:len())",
            },
            Member {
                name: "to_array",
                kind: MemberKind::Method,
                signature: "Set:to_array(): T[]",
                doc: "The members as an array, in no set order.",
                example: "local seen = $set[1, 2, 3]\nprint(seen:to_array():len())",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "Set:to_table(): { [T]: boolean }",
                doc: "The set's own table, not a copy: each member is a key with the value true. A write through it changes the set and skips the count, so use `add` when `len` must stay true.",
                example: "local seen = $set[1, 2]\nlocal t = seen:to_table()\nprint(t[1])",
            },
        ],
    ),
    (
        "BitSet",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "BitSet.new(size: number?): BitSet",
                doc: "An empty set with room for the numbers below `size`, or below 256 without it. A larger number grows the buffer, so `size` only saves the copies.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal visited = new BitSet(1024)\nvisited:add(7)",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "BitSet.from(indices: { number }): BitSet",
                doc: "A new set of the numbers in an array. A repeated number joins once.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 1, 2, 2, 9 })\nprint(bits:len())",
            },
            Member {
                name: "add",
                kind: MemberKind::Method,
                signature: "BitSet:add(index: number): BitSet",
                doc: "Adds `index` and returns the set, so calls chain. The number must be whole and 0 or more, or the call raises.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = new BitSet()\nbits:add(3):add(5)\nprint(bits:has(5))",
            },
            Member {
                name: "has",
                kind: MemberKind::Method,
                signature: "BitSet:has(index: number): boolean",
                doc: "Whether `index` is a member. A number below 0, past the buffer, or with a fraction is not one.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 4 })\nprint(bits:has(4))",
            },
            Member {
                name: "remove",
                kind: MemberKind::Method,
                signature: "BitSet:remove(index: number): boolean",
                doc: "Removes `index` and says whether it was there.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 4 })\nprint(bits:remove(4))",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "BitSet:len(): number",
                doc: "The number of members. The set counts as members come and go, so this costs the same at any size.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 1, 2, 3 })\nprint(bits:len())",
            },
            Member {
                name: "is_empty",
                kind: MemberKind::Method,
                signature: "BitSet:is_empty(): boolean",
                doc: "Whether the set holds no members.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = new BitSet()\nprint(bits:is_empty())",
            },
            Member {
                name: "clear",
                kind: MemberKind::Method,
                signature: "BitSet:clear()",
                doc: "Removes every member. The buffer keeps its size.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 1, 2 })\nbits:clear()",
            },
            Member {
                name: "union",
                kind: MemberKind::Method,
                signature: "BitSet:union(other: BitSet): BitSet",
                doc: "A new set of the members of both, built 32 bits at a time. Neither input changes.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal a = BitSet.from({ 1, 2 })\nlocal b = BitSet.from({ 2, 3 })\nprint(a:union(b):len())",
            },
            Member {
                name: "intersection",
                kind: MemberKind::Method,
                signature: "BitSet:intersection(other: BitSet): BitSet",
                doc: "A new set of the members that both hold.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal a = BitSet.from({ 1, 2 })\nlocal b = BitSet.from({ 2, 3 })\nprint(a:intersection(b):len())",
            },
            Member {
                name: "difference",
                kind: MemberKind::Method,
                signature: "BitSet:difference(other: BitSet): BitSet",
                doc: "A new set of this set's members that `other` does not hold.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal a = BitSet.from({ 1, 2 })\nlocal b = BitSet.from({ 2, 3 })\nprint(a:difference(b):len())",
            },
            Member {
                name: "to_array",
                kind: MemberKind::Method,
                signature: "BitSet:to_array(): number[]",
                doc: "The members as an array, in rising order.",
                example: "import { BitSet } from \"@alloy/std/collections\"\n\nlocal bits = BitSet.from({ 9, 2 })\nprint(bits:to_array():join(\", \"))",
            },
        ],
    ),
    (
        "Array",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Array.new<T>(t: { T }?): T[]",
                doc: "An empty array with the Array metatable, or with `t` the array `Array.from(t)` gives. `[ ]` is the literal for one.",
                example: "local xs: number[] = new Array()\nxs:push(1)",
            },
            Member {
                name: "with_capacity",
                kind: MemberKind::Static,
                signature: "Array.with_capacity<T>(n: number): T[]",
                doc: "An empty array with room for `n` items already allocated. Use it before a loop that pushes a known count.",
                example: "local xs: number[] = Array.with_capacity(3)\nxs:push(1, 2, 3)",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "Array.from<T>(t: { T }): T[]",
                doc: "The table `t` as an array: it gains the metatable and stays the same table, so no copy happens.",
                example: "local raw = { 1, 2, 3 }\nlocal xs = Array.from(raw)\nprint(xs:len())",
            },
            Member {
                name: "range",
                kind: MemberKind::Static,
                signature: "Array.range(from: number, to: number, step: number?): number[]",
                doc: "The numbers from `from` to `to` in steps of `step`, which defaults to 1. Both ends are in the array, as in `Iter.range`. A negative `step` counts down. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local xs = Array.range(1, 5)\nprint(xs:sum())",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "Array:len(): number",
                doc: "The number of items, the `#` of the table.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:len())",
            },
            Member {
                name: "is_empty",
                kind: MemberKind::Method,
                signature: "Array:is_empty(): boolean",
                doc: "Whether the array holds no items.",
                example: "local xs: number[] = [ ]\nprint(xs:is_empty())",
            },
            Member {
                name: "push",
                kind: MemberKind::Method,
                signature: "Array:push(...: T): Array<T>",
                doc: "Appends the values in the order given. It writes into the array and returns it, so calls chain.",
                example: "local xs = [ 1 ]\nxs:push(2, 3):push(4)\nprint(xs:len())",
            },
            Member {
                name: "pop",
                kind: MemberKind::Method,
                signature: "Array:pop(): T?",
                doc: "Removes the last item and returns it, or nil when the array is empty.",
                example: "local xs = [ 1, 2 ]\nprint(xs:pop())",
            },
            Member {
                name: "remove",
                kind: MemberKind::Method,
                signature: "Array:remove(index: number): T?",
                doc: "Removes the item at `index` and returns it. The items after it move down one, so the order stays and the cost grows with the length. `swap_remove` costs the same at any length.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:remove(1))\nprint(xs:join(\", \"))",
            },
            Member {
                name: "swap_remove",
                kind: MemberKind::Method,
                signature: "Array:swap_remove(index: number): T?",
                doc: "Removes the item at `index` and returns it. The last item moves into its place, so the call costs the same at any length and the order changes. An index outside the array removes nothing and returns nil.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:swap_remove(1))\nprint(xs:join(\", \"))",
            },
            Member {
                name: "first",
                kind: MemberKind::Method,
                signature: "Array:first(): T?",
                doc: "The first item, or nil when the array is empty.",
                example: "local xs = [ 1, 2 ]\nprint(xs:first())",
            },
            Member {
                name: "last",
                kind: MemberKind::Method,
                signature: "Array:last(): T?",
                doc: "The last item, or nil when the array is empty.",
                example: "local xs = [ 1, 2 ]\nprint(xs:last())",
            },
            Member {
                name: "map",
                kind: MemberKind::Method,
                signature: "Array:map<U>(f: (T, number) -> U): U[]",
                doc: "A new array of `f(item, index)` for each item. The result names a second alias of the same shape, so the third `map` in one chain types as `any`.",
                example: "local xs = [ 1, 2, 3 ]\nlocal doubled = xs:map(function(x) return x * 2 end)\nprint(doubled:join(\", \"))",
            },
            Member {
                name: "filter",
                kind: MemberKind::Method,
                signature: "Array:filter(f: (T, number) -> boolean): T[]",
                doc: "A new array of the items where `f(item, index)` holds.",
                example: "local xs = [ 1, 2, 3, 4 ]\nlocal even = xs:filter(function(x) return x % 2 == 0 end)\nprint(even:len())",
            },
            Member {
                name: "find",
                kind: MemberKind::Method,
                signature: "Array:find(f: (T, number) -> boolean): T?",
                doc: "The first item where `f(item, index)` holds, or nil.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:find(function(x) return x > 1 end))",
            },
            Member {
                name: "find_index",
                kind: MemberKind::Method,
                signature: "Array:find_index(f: (T, number) -> boolean): number?",
                doc: "The index of the first item where `f(item, index)` holds, or nil.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:find_index(function(x) return x > 1 end))",
            },
            Member {
                name: "contains",
                kind: MemberKind::Method,
                signature: "Array:contains(value: T): boolean",
                doc: "Whether an item equals `value`. `value in xs` is the same test.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:contains(2))",
            },
            Member {
                name: "index_of",
                kind: MemberKind::Method,
                signature: "Array:index_of(value: T): number?",
                doc: "The index of the first item that equals `value`, or nil.",
                example: "local xs = [ \"a\", \"b\" ]\nprint(xs:index_of(\"b\"))",
            },
            Member {
                name: "for_each",
                kind: MemberKind::Method,
                signature: "Array:for_each(f: (T, number) -> ())",
                doc: "Calls `f(item, index)` for each item, in order, and returns nothing.",
                example: "local xs = [ 1, 2 ]\nxs:for_each(function(x, i) print(i, x) end)",
            },
            Member {
                name: "reduce",
                kind: MemberKind::Method,
                signature: "Array:reduce<U>(f: (U, T, number) -> U, init: U): U",
                doc: "Folds the array: `acc = f(acc, item, index)` from `init`, and the last `acc` is the result. Annotate the accumulator when its body needs the type.",
                example: "local xs = [ 1, 2, 3 ]\nlocal sum = xs:reduce(function(acc: number, x) return acc + x end, 0)\nprint(sum)",
            },
            Member {
                name: "slice",
                kind: MemberKind::Method,
                signature: "Array:slice(from: number, to: number?): T[]",
                doc: "A new array of the items from index `from` to index `to`, both inclusive. `to` defaults to the last index.",
                example: "local xs = [ 1, 2, 3, 4 ]\nprint(xs:slice(2, 3):join(\", \"))",
            },
            Member {
                name: "concat",
                kind: MemberKind::Method,
                signature: "Array:concat(other: T[]): T[]",
                doc: "A new array of this one's items followed by `other`'s. Neither input changes.",
                example: "local xs = [ 1, 2 ]\nprint(xs:concat([ 3 ]):len())",
            },
            Member {
                name: "reverse",
                kind: MemberKind::Method,
                signature: "Array:reverse(): T[]",
                doc: "A new array with the items in the other order. This one is left as it was.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:reverse():first())",
            },
            Member {
                name: "sort_by",
                kind: MemberKind::Method,
                signature: "Array:sort_by(less: (T, T) -> boolean): T[]",
                doc: "Sorts in place with `less(a, b)` and returns the same array, so a chain reads on. The sort is not stable.",
                example: "local xs = [ 3, 1, 2 ]\nxs:sort_by(function(a, b) return a < b end)\nprint(xs:join(\", \"))",
            },
            Member {
                name: "any",
                kind: MemberKind::Method,
                signature: "Array:any(f: (T, number) -> boolean): boolean",
                doc: "Whether `f(item, index)` holds for one item or more. An empty array gives false.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:any(function(x) return x > 2 end))",
            },
            Member {
                name: "all",
                kind: MemberKind::Method,
                signature: "Array:all(f: (T, number) -> boolean): boolean",
                doc: "Whether `f(item, index)` holds for every item. An empty array gives true.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:all(function(x) return x > 0 end))",
            },
            Member {
                name: "sum",
                kind: MemberKind::Method,
                signature: "Array:sum(): number",
                doc: "The total of the items, or 0 for an empty array. The checker accepts the call on an array of numbers only.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:sum())",
            },
            Member {
                name: "min_by",
                kind: MemberKind::Method,
                signature: "Array:min_by<K>(key: (T) -> K): T?",
                doc: "The item with the least `key(item)`, or nil for an empty array. The keys compare with `<`, and the first item wins a tie.",
                example: "local xs = [ 3, 1, 2 ]\nprint(xs:min_by(function(x) return x end))",
            },
            Member {
                name: "max_by",
                kind: MemberKind::Method,
                signature: "Array:max_by<K>(key: (T) -> K): T?",
                doc: "The item with the greatest `key(item)`, or nil for an empty array. The keys compare with `<`, and the first item wins a tie.",
                example: "local xs = [ 3, 1, 2 ]\nprint(xs:max_by(function(x) return x end))",
            },
            Member {
                name: "flat_map",
                kind: MemberKind::Method,
                signature: "Array:flat_map<U>(f: (T, number) -> { U }): U[]",
                doc: "A new array of the items of every `f(item, index)`, in order. It is `map` then `flatten` in one pass. After a `map` in the same chain the result types as `any`; `Array.flat_map(xs, f)` keeps the type there.",
                example: "local xs = [ 1, 2 ]\nlocal out = xs:flat_map(function(x) return [ x, x * 10 ] end)\nprint(out[4])",
            },
            Member {
                name: "flatten",
                kind: MemberKind::Method,
                signature: "Array:flatten(): U[]",
                doc: "A new array of the items of every inner array, one level deep. The array must hold arrays, `{ U }[]`. The checker names the item type for a literal and for inner plain tables. For a parameter that is annotated as an array of Arrays, `number[][]`, it reads the items as `unknown`. After a `map` in the same chain the result types as `any`; `Array.flatten(xs)` keeps the type there.",
                example: "local xs = [ [ 1 ], [ 2, 3 ] ]\nlocal flat = xs:flatten()\nprint(flat:sum())",
            },
            Member {
                name: "group_by",
                kind: MemberKind::Method,
                signature: "Array:group_by<K>(key: (T, number) -> K): { read [K]: T[] }",
                doc: "A table from each `key(item, index)` to the array of the items with that key. Each group keeps the order of the array. The result is a plain table, so a `for` loop reads it. The checker lets no code write to it.",
                example: "local xs = [ 1, 2, 3, 4 ]\nlocal groups = xs:group_by(function(x) return x % 2 == 0 end)\nprint(groups[true]:len())",
            },
            Member {
                name: "chunk",
                kind: MemberKind::Method,
                signature: "Array:chunk(size: number): { read T[] }",
                doc: "A list of arrays of `size` items each. The last one holds the rest. A `size` below 1 raises. The checker reads the outer list as a plain table that no code writes to. It is an Array at run time, and `Array.chunk(xs, size)` types it as one.",
                example: "local xs = [ 1, 2, 3, 4, 5 ]\nlocal parts = xs:chunk(2)\nprint(parts[3]:len())",
            },
            Member {
                name: "zip",
                kind: MemberKind::Method,
                signature: "Array:zip<U>(other: { U }): { { first: T, second: U } }",
                doc: "A new array of pairs: item `i` of this array as `first` and item `i` of `other` as `second`. The result has the length of the shorter input. The checker reads the list as a plain table. It is an Array at run time, and `Array.zip(xs, other)` types it as one.",
                example: "local xs = [ 1, 2 ]\nlocal pairs = xs:zip([ \"a\", \"b\" ])\nprint(pairs[1].second)",
            },
            Member {
                name: "unique",
                kind: MemberKind::Method,
                signature: "Array:unique(): T[]",
                doc: "A new array without the repeats. The first of each value stays, so the order holds.",
                example: "local xs = [ 1, 2, 1, 3 ]\nprint(xs:unique():len())",
            },
            Member {
                name: "take",
                kind: MemberKind::Method,
                signature: "Array:take(n: number): T[]",
                doc: "A new array of the first `n` items, or of every item when the array is shorter.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:take(2):len())",
            },
            Member {
                name: "skip",
                kind: MemberKind::Method,
                signature: "Array:skip(n: number): T[]",
                doc: "A new array without the first `n` items. It is empty when the array has `n` items or fewer.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:skip(2):len())",
            },
            Member {
                name: "insert_at",
                kind: MemberKind::Method,
                signature: "Array:insert_at(index: number, value: T): Array<T>",
                doc: "Puts `value` at `index`. The items from there move up one, so the cost grows with the length. It writes into the array and returns it, as `push` does. `remove` is the opposite call.",
                example: "local xs = [ 1, 3 ]\nxs:insert_at(2, 2)\nprint(xs:join(\", \"))",
            },
            Member {
                name: "binary_search",
                kind: MemberKind::Method,
                signature: "Array:binary_search(value: T, less: ((T, T) -> boolean)?): number?",
                doc: "The index of an item equal to `value` in a sorted array, or nil. The array must be sorted by `less`, which defaults to `<`. The search takes log n steps where `index_of` takes n.",
                example: "local xs = [ 1, 3, 5, 7 ]\nprint(xs:binary_search(5))",
            },
            Member {
                name: "join",
                kind: MemberKind::Method,
                signature: "Array:join(sep: string?): string",
                doc: "Every item through `tostring`, joined by `sep`. Without `sep` the parts run together.",
                example: "local xs = [ 1, 2, 3 ]\nprint(xs:join(\", \"))",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "Array:to_table(): { T }",
                doc: "The array's own table, not a copy: a write through it changes the array. An array is its own table, so the result is the same value under the plain table type.",
                example: "local xs: number[] = [ 1, 2 ]\nlocal t: { number } = xs:to_table()\nprint(#t)",
            },
        ],
    ),
    (
        "ReadArray",
        &[
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "ReadArray:len(): number",
                doc: "The number of items.",
                example: "local xs: read number[] = [ 1, 2, 3 ]\nprint(xs:len())",
            },
            Member {
                name: "is_empty",
                kind: MemberKind::Method,
                signature: "ReadArray:is_empty(): boolean",
                doc: "Whether the array holds no items.",
                example: "local xs: read number[] = [ ]\nprint(xs:is_empty())",
            },
            Member {
                name: "first",
                kind: MemberKind::Method,
                signature: "ReadArray:first(): T?",
                doc: "The first item, or nil when the array is empty.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:first())",
            },
            Member {
                name: "last",
                kind: MemberKind::Method,
                signature: "ReadArray:last(): T?",
                doc: "The last item, or nil when the array is empty.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:last())",
            },
            Member {
                name: "map",
                kind: MemberKind::Method,
                signature: "ReadArray:map<U>(f: (T, number) -> U): U[]",
                doc: "A new array of `f(item, index)` for each item. The result is a writable `Array<U>`.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:map(function(x) return x * 2 end):len())",
            },
            Member {
                name: "filter",
                kind: MemberKind::Method,
                signature: "ReadArray:filter(f: (T, number) -> boolean): T[]",
                doc: "A new array of the items where `f(item, index)` holds.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:filter(function(x) return x > 1 end):len())",
            },
            Member {
                name: "find",
                kind: MemberKind::Method,
                signature: "ReadArray:find(f: (T, number) -> boolean): T?",
                doc: "The first item where `f(item, index)` holds, or nil.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:find(function(x) return x > 1 end))",
            },
            Member {
                name: "find_index",
                kind: MemberKind::Method,
                signature: "ReadArray:find_index(f: (T, number) -> boolean): number?",
                doc: "The index of the first item where `f(item, index)` holds, or nil.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:find_index(function(x) return x > 1 end))",
            },
            Member {
                name: "contains",
                kind: MemberKind::Method,
                signature: "ReadArray:contains(value: T): boolean",
                doc: "Whether an item equals `value`.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:contains(2))",
            },
            Member {
                name: "index_of",
                kind: MemberKind::Method,
                signature: "ReadArray:index_of(value: T): number?",
                doc: "The index of the first item that equals `value`, or nil.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:index_of(2))",
            },
            Member {
                name: "for_each",
                kind: MemberKind::Method,
                signature: "ReadArray:for_each(f: (T, number) -> ())",
                doc: "Calls `f(item, index)` for each item, in order.",
                example: "local xs: read number[] = [ 1, 2 ]\nxs:for_each(function(x) print(x) end)",
            },
            Member {
                name: "reduce",
                kind: MemberKind::Method,
                signature: "ReadArray:reduce<U>(f: (U, T, number) -> U, init: U): U",
                doc: "Folds the array from `init`. This is how a function that takes a `read T[]` sums it.",
                example: "local function total(xs: read number[]): number\n    return xs:reduce(function(acc: number, x) return acc + x end, 0)\nend\nprint(total([ 1, 2 ]))",
            },
            Member {
                name: "slice",
                kind: MemberKind::Method,
                signature: "ReadArray:slice(from: number, to: number?): T[]",
                doc: "A new array of the items from `from` to `to`, both inclusive. The result is writable.",
                example: "local xs: read number[] = [ 1, 2, 3 ]\nprint(xs:slice(2):len())",
            },
            Member {
                name: "concat",
                kind: MemberKind::Method,
                signature: "ReadArray:concat(other: T[]): T[]",
                doc: "A new array of this one's items followed by `other`'s.",
                example: "local xs: read number[] = [ 1 ]\nprint(xs:concat([ 2 ]):len())",
            },
            Member {
                name: "any",
                kind: MemberKind::Method,
                signature: "ReadArray:any(f: (T, number) -> boolean): boolean",
                doc: "Whether `f(item, index)` holds for one item or more. An empty array gives false.",
                example: "local function show(xs: read number[])\n    print(xs:any(function(x) return x > 2 end))\nend\nshow([ 1, 2, 3 ])",
            },
            Member {
                name: "all",
                kind: MemberKind::Method,
                signature: "ReadArray:all(f: (T, number) -> boolean): boolean",
                doc: "Whether `f(item, index)` holds for every item. An empty array gives true.",
                example: "local function show(xs: read number[])\n    print(xs:all(function(x) return x > 0 end))\nend\nshow([ 1, 2, 3 ])",
            },
            Member {
                name: "sum",
                kind: MemberKind::Method,
                signature: "ReadArray:sum(): number",
                doc: "The total of the items, or 0 for an empty array. The checker accepts the call on an array of numbers only.",
                example: "local function show(xs: read number[])\n    print(xs:sum())\nend\nshow([ 1, 2, 3 ])",
            },
            Member {
                name: "min_by",
                kind: MemberKind::Method,
                signature: "ReadArray:min_by<K>(key: (T) -> K): T?",
                doc: "The item with the least `key(item)`, or nil for an empty array. The keys compare with `<`, and the first item wins a tie.",
                example: "local function show(xs: read number[])\n    print(xs:min_by(function(x) return x end))\nend\nshow([ 3, 1, 2 ])",
            },
            Member {
                name: "max_by",
                kind: MemberKind::Method,
                signature: "ReadArray:max_by<K>(key: (T) -> K): T?",
                doc: "The item with the greatest `key(item)`, or nil for an empty array. The keys compare with `<`, and the first item wins a tie.",
                example: "local function show(xs: read number[])\n    print(xs:max_by(function(x) return x end))\nend\nshow([ 3, 1, 2 ])",
            },
            Member {
                name: "flat_map",
                kind: MemberKind::Method,
                signature: "ReadArray:flat_map<U>(f: (T, number) -> { U }): U[]",
                doc: "A new array of the items of every `f(item, index)`, in order. It is `map` then `flatten` in one pass. After a `map` in the same chain the result types as `any`; `Array.flat_map(xs, f)` keeps the type there.",
                example: "local function show(xs: read number[])\n    local out = xs:flat_map(function(x) return [ x, x * 10 ] end)\n    print(out[4])\nend\nshow([ 1, 2 ])",
            },
            Member {
                name: "flatten",
                kind: MemberKind::Method,
                signature: "ReadArray:flatten(): U[]",
                doc: "A new array of the items of every inner array, one level deep. The array must hold arrays, `{ U }[]`. The checker names the item type for a literal and for inner plain tables. For a parameter that is annotated as an array of Arrays, `number[][]`, it reads the items as `unknown`. After a `map` in the same chain the result types as `any`; `Array.flatten(xs)` keeps the type there.",
                example: "type Row = { number }\n\nlocal function show(xs: read Row[])\n    local flat = xs:flatten()\n    print(flat:sum())\nend\nshow([ { 1 }, { 2, 3 } ])",
            },
            Member {
                name: "group_by",
                kind: MemberKind::Method,
                signature: "ReadArray:group_by<K>(key: (T, number) -> K): { read [K]: T[] }",
                doc: "A table from each `key(item, index)` to the array of the items with that key. Each group keeps the order of the array. The result is a plain table, so a `for` loop reads it. The checker lets no code write to it.",
                example: "local function show(xs: read number[])\n    local groups = xs:group_by(function(x) return x % 2 == 0 end)\n    print(groups[true]:len())\nend\nshow([ 1, 2, 3, 4 ])",
            },
            Member {
                name: "chunk",
                kind: MemberKind::Method,
                signature: "ReadArray:chunk(size: number): { read T[] }",
                doc: "A list of arrays of `size` items each. The last one holds the rest. A `size` below 1 raises. The checker reads the outer list as a plain table that no code writes to. It is an Array at run time, and `Array.chunk(xs, size)` types it as one.",
                example: "local function show(xs: read number[])\n    local parts = xs:chunk(2)\n    print(parts[3]:len())\nend\nshow([ 1, 2, 3, 4, 5 ])",
            },
            Member {
                name: "zip",
                kind: MemberKind::Method,
                signature: "ReadArray:zip<U>(other: { U }): { { first: T, second: U } }",
                doc: "A new array of pairs: item `i` of this array as `first` and item `i` of `other` as `second`. The result has the length of the shorter input. The checker reads the list as a plain table. It is an Array at run time, and `Array.zip(xs, other)` types it as one.",
                example: "local function show(xs: read number[])\n    local pairs = xs:zip([ \"a\", \"b\" ])\n    print(pairs[1].second)\nend\nshow([ 1, 2 ])",
            },
            Member {
                name: "unique",
                kind: MemberKind::Method,
                signature: "ReadArray:unique(): T[]",
                doc: "A new array without the repeats. The first of each value stays, so the order holds.",
                example: "local function show(xs: read number[])\n    print(xs:unique():len())\nend\nshow([ 1, 2, 1, 3 ])",
            },
            Member {
                name: "take",
                kind: MemberKind::Method,
                signature: "ReadArray:take(n: number): T[]",
                doc: "A new array of the first `n` items, or of every item when the array is shorter.",
                example: "local function show(xs: read number[])\n    print(xs:take(2):len())\nend\nshow([ 1, 2, 3 ])",
            },
            Member {
                name: "skip",
                kind: MemberKind::Method,
                signature: "ReadArray:skip(n: number): T[]",
                doc: "A new array without the first `n` items. It is empty when the array has `n` items or fewer.",
                example: "local function show(xs: read number[])\n    print(xs:skip(2):len())\nend\nshow([ 1, 2, 3 ])",
            },
            Member {
                name: "binary_search",
                kind: MemberKind::Method,
                signature: "ReadArray:binary_search(value: T, less: ((T, T) -> boolean)?): number?",
                doc: "The index of an item equal to `value` in a sorted array, or nil. The array must be sorted by `less`, which defaults to `<`. The search takes log n steps where `index_of` takes n.",
                example: "local function show(xs: read number[])\n    print(xs:binary_search(5))\nend\nshow([ 1, 3, 5, 7 ])",
            },
            Member {
                name: "join",
                kind: MemberKind::Method,
                signature: "ReadArray:join(sep: string?): string",
                doc: "Every item through `tostring`, joined by `sep`.",
                example: "local xs: read number[] = [ 1, 2 ]\nprint(xs:join(\", \"))",
            },
        ],
    ),
    (
        "WriteArray",
        &[Member {
            name: "push",
            kind: MemberKind::Method,
            signature: "WriteArray:push(...: T): WriteArray<T>",
            doc: "Appends the values in the order given and returns the sink, so calls chain. It is the one method a `write T[]` has: a sink takes items and never reads them back.",
            example: "local function log_to(sink: write string[])\n    sink:push(\"line\")\nend\nlog_to([ ])",
        }],
    ),
    (
        "Future",
        &[
            Member {
                name: "resolve",
                kind: MemberKind::Static,
                signature: "Future.resolve<T>(value: T): Future<T>",
                doc: "A Future that has already settled with `value`. Every `await` on it returns at once.",
                example: "local ready = Future.resolve(42)\nasync do print(await ready) end",
            },
            Member {
                name: "reject",
                kind: MemberKind::Static,
                signature: "Future.reject(error: any): Future<any>",
                doc: "A Future that has already failed with `error`. An `await` on it rethrows, and `try await` returns that `Err` from the function. The payload reads `any`: a rejected Future never settles with one, so it stands where a `Future<T>` is asked for.",
                example: "local bad = Future.reject(\"no disk\")\nbad:andThen(nil, function(e) print(e) end)",
            },
            Member {
                name: "delay",
                kind: MemberKind::Static,
                signature: "Future.delay(seconds: number): Future<()>",
                doc: "A Future that settles after the wait, with no value. It is the async form of `task.wait`.",
                example: "async do\n    await Future.delay(0.5)\n    print(\"later\")\nend",
            },
            Member {
                name: "all",
                kind: MemberKind::Static,
                signature: "Future.all<T>(futures: Future<T>[]): Future<T[]>",
                doc: "One Future of every value, in the order of the list. The first failure fails the whole thing, and the rest keep running. Every Future in the list carries one type here; `race` and `any` are the ones that take a mixed list.",
                example: "async do\n    local both = await Future.all([Future.resolve(1), Future.resolve(2)])\n    print(both:len())\nend",
            },
            Member {
                name: "race",
                kind: MemberKind::Static,
                signature: "Future.race<T>(futures: Future<T>[]): Future<T>",
                doc: "The first Future to settle, whether it succeeds or fails. Use it for a timeout beside real work. The futures in the list need not carry one type: the result is the union of their value types, so a value beside a `Future.delay` is optional.",
                example: "async do\n    local first = await Future.race([Future.resolve(1), Future.resolve(2)])\n    print(first)\nend",
            },
            Member {
                name: "any",
                kind: MemberKind::Static,
                signature: "Future.any<T>(futures: Future<T>[]): Future<T>",
                doc: "The first Future to succeed. It fails only when every one of them fails. As with `race`, a list whose futures carry different types gives the union of them.",
                example: "async do\n    local ok = await Future.any([Future.reject(\"a\"), Future.resolve(2)])\n    print(ok)\nend",
            },
            Member {
                name: "all_settled",
                kind: MemberKind::Static,
                signature: "Future.all_settled(futures: Future<any>[]): Future<any[]>",
                doc: "One Result per Future, in order. No failure fails it. The checker reads each Result as `any`, since a list of Results under a Future reaches its limit. Annotate the local to type them: `local f: Future<Result<number, any>[]> = Future.all_settled(xs)`. The error side is `any`, since a rejection carries whatever it was rejected with.",
                example: "async do\n    local rs = await Future.all_settled([Future.resolve(1), Future.reject(\"no\")])\n    print(rs:len())\nend",
            },
            Member {
                name: "timeout",
                kind: MemberKind::Static,
                signature: "Future.timeout<T>(future: Future<T>, seconds: number): Future<T>",
                doc: "A Future that settles as `future` does, or fails with `\"timeout\"` when `seconds` pass first. The work behind `future` keeps running after a timeout. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local slow = Future.timeout(Future.delay(10), 1)\nslow:andThen(nil, function(e) print(e) end)",
            },
            Member {
                name: "retry",
                kind: MemberKind::Static,
                signature: "Future.retry<T>(f: () -> T, times: number, backoff: number?): Future<T>",
                doc: "Calls `f` until it returns without an error, `times` calls at most. The Future settles with the value, or fails with the last error. `backoff` is the wait in seconds after the first failure, and each later wait is twice the one before it. Without `backoff` the next call comes at once. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local function load(): number\n    return 1\nend\nasync do\n    print(await Future.retry(load, 3, 0.5))\nend",
            },
            Member {
                name: "from_signal",
                kind: MemberKind::Static,
                signature: "Future.from_signal<T...>(signal: Signalish<T...>): Future<T...>",
                doc: "A Future of the next event the signal fires. It settles with every value of the event and disconnects after it. The source is a `Signal`, a Roblox signal, or anything with `Connect` or `connect`. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal changed: Signal<string> = new Signal()\nlocal next = Future.from_signal(changed)\nchanged:Fire(\"name\")\nasync do print(await next) end",
            },
            Member {
                name: "debounce",
                kind: MemberKind::Static,
                signature: "Future.debounce<A...>(f: (A...) -> ...any, seconds: number): (A...) -> ()",
                doc: "A function that calls `f` when `seconds` pass with no further call. `f` gets the arguments of the last call. Use it for work that must wait until the input is quiet, such as a save after a run of edits. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local save = Future.debounce(function(text: string) print(text) end, 0.5)\nsave(\"a\")\nsave(\"ab\")",
            },
            Member {
                name: "throttle",
                kind: MemberKind::Static,
                signature: "Future.throttle<A...>(f: (A...) -> ...any, seconds: number): (A...) -> ()",
                doc: "A function that calls `f` at most one time in `seconds`. The first call runs at once, and a call inside the window does nothing. Use it for work that must not run on every event, such as a network send. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local send = Future.throttle(function(x: number) print(x) end, 0.1)\nsend(1)\nsend(2)",
            },
            Member {
                name: "andThen",
                kind: MemberKind::Method,
                signature: "Future:andThen(on_resolve: ((T) -> ...any)?, on_reject: ((any) -> ...any)?): Future<T>",
                doc: "Runs a callback when the Future settles and returns the same Future, so calls chain. What the callback returns is dropped: the Future keeps its own value.",
                example: "local f = Future.resolve(1):andThen(function(n) print(n) end)\nasync do print(await f) end",
            },
            Member {
                name: "and_then",
                kind: MemberKind::Method,
                signature: "Future:and_then(on_resolve: ((T) -> ...any)?, on_reject: ((any) -> ...any)?): Future<T>",
                doc: "The same function under a snake_case name. `andThen` is the one camelCase name the std carries, so a file that keeps to one spelling writes this.",
                example: "local f = Future.resolve(1):and_then(function(n) print(n) end)\nasync do print(await f) end",
            },
            Member {
                name: "finally",
                kind: MemberKind::Method,
                signature: "Future:finally(f: () -> ...any): Future<T>",
                doc: "Runs `f` when the Future settles: on a value, on a failure, and on a cancel. It returns the same Future, so calls chain. Use it for cleanup that must run on each path.",
                example: "local f = Future.resolve(1):finally(function() print(\"done\") end)\nasync do print(await f) end",
            },
            Member {
                name: "cancel",
                kind: MemberKind::Method,
                signature: "Future:cancel()",
                doc: "Closes the task behind the Future. An `await` on a cancelled Future raises.",
                example: "local slow = Future.delay(10)\nslow:cancel()",
            },
            Member {
                name: "is_settled",
                kind: MemberKind::Method,
                signature: "Future:is_settled(): boolean",
                doc: "Whether the Future has a value or a failure. A cancelled Future is not settled.",
                example: "local ready = Future.resolve(1)\nprint(ready:is_settled())",
            },
        ],
    ),
    (
        "Result",
        &[
            Member {
                name: "pcall",
                kind: MemberKind::Static,
                signature: "Result.pcall<T>(f: (...any) -> T, ...: any): Result<T, string>",
                doc: "Calls `f` with the arguments after it: `Ok` of what it returns, or `Err` of what it threw. The value type follows `f`, and the `Err` carries the traceback in `trace`. A function that returns nothing gives `Result<nil, string>`.",
                example: "local r = Result.pcall(string.rep, \"a\", 3)\nprint(r:unwrap_or(\"\"))",
            },
            Member {
                name: "all",
                kind: MemberKind::Static,
                signature: "Result.all<T, E>(results: Result<T, E>[]): Result<{ T }, E>",
                doc: "One Result of every value, in the order of the list, or the first `Err` in the list. An empty list gives an `Ok` of an empty list. The checker reads the list as a plain `{ T }`. It is an Array at run time, and `Array.from` gives it that type at no cost. Not final: the `AlloyExperimentalStdAdditions` flag under `[fflags]` in alloy.toml turns it on.",
                example: "local rs: Result<number, string>[] = [ Ok(1), Ok(2) ]\nlocal every = Result.all(rs)\nprint(every:is_ok())",
            },
            Member {
                name: "unwrap",
                kind: MemberKind::Method,
                signature: "Result:unwrap(): T",
                doc: "The value of an `Ok`. An `Err` raises, with the error and its trace in the message. Reach for it when an `Err` is a bug, not a case.",
                example: "local r: Result<number, string> = Ok(1)\nprint(r:unwrap())",
            },
            Member {
                name: "expect",
                kind: MemberKind::Method,
                signature: "Result:expect(message: string): T",
                doc: "The value of an `Ok`. An `Err` raises with `message`, which says what the caller expected.",
                example: "local r: Result<number, string> = Ok(1)\nprint(r:expect(\"the config sets a width\"))",
            },
            Member {
                name: "unwrap_or",
                kind: MemberKind::Method,
                signature: "Result:unwrap_or<D>(default: D): T | D",
                doc: "The value of an `Ok`, or `default`. The result type is `T | D`, so `r:unwrap_or(nil)` is `T?`.",
                example: "local r: Result<number, string> = Err(\"no\")\nprint(r:unwrap_or(0))",
            },
            Member {
                name: "map",
                kind: MemberKind::Method,
                signature: "Result:map<U>(f: (T) -> U): Result<U, E>",
                doc: "`Ok(f(value))`, or the same `Err` untouched. The mapped Result names a second alias, so a third `map` in one chain types as `any`.",
                example: "local r: Result<number, string> = Ok(2)\nprint(r:map(function(n) return n * 2 end):unwrap())",
            },
            Member {
                name: "map_err",
                kind: MemberKind::Method,
                signature: "Result:map_err<F>(f: (E) -> F): Result<T, F>",
                doc: "`Err(f(error))`, or the same `Ok` untouched. Use it to turn a low level error into one the caller names.",
                example: "local r: Result<number, string> = Err(\"io\")\nprint(r:map_err(function(e) return `read: {e}` end):is_err())",
            },
            Member {
                name: "is_ok",
                kind: MemberKind::Method,
                signature: "Result:is_ok(): boolean",
                doc: "Whether the Result is an `Ok`. It narrows nothing; a `match` or `if local Ok(v) = r` binds the value.",
                example: "local r: Result<number, string> = Ok(1)\nprint(r:is_ok())",
            },
            Member {
                name: "is_err",
                kind: MemberKind::Method,
                signature: "Result:is_err(): boolean",
                doc: "Whether the Result is an `Err`.",
                example: "local r: Result<number, string> = Err(\"no\")\nprint(r:is_err())",
            },
            Member {
                name: "ok",
                kind: MemberKind::Method,
                signature: "Result:ok(): T?",
                doc: "The value of an `Ok`, or nil for an `Err`. It drops the error, which is what `??` wants on the other side.",
                example: "local r: Result<number, string> = Ok(1)\nprint(r:ok() ?? 0)",
            },
            Member {
                name: "map_or",
                kind: MemberKind::Method,
                signature: "Result:map_or<U>(default: U, f: (T) -> U): U",
                doc: "`f(value)` for an `Ok`, or `default` for an `Err`. It is `map` then `unwrap_or` in one call.",
                example: "local r: Result<number, string> = Ok(2)\nprint(r:map_or(0, function(n) return n * 2 end))",
            },
            Member {
                name: "flatten",
                kind: MemberKind::Method,
                signature: "Result:flatten(): T",
                doc: "The inner Result of an `Ok` that holds a Result, or the same `Err`. It removes one level. A Result whose value is no Result comes back as it is, and the checker still reads the answer as `T`.",
                example: "local inner: Result<number, string> = Ok(1)\nlocal outer: Result<Result<number, string>, string> = Ok(inner)\nprint(outer:flatten():unwrap())",
            },
            Member {
                name: "tag",
                kind: MemberKind::Field,
                signature: "Result.tag: \"Ok\" | \"Err\"",
                doc: "Which case the Result is, as a string. A `match` reads it for you; the field is there for code that stores or sends the tag.",
                example: "local r: Result<number, string> = Ok(1)\nprint(r.tag)",
            },
            Member {
                name: "trace",
                kind: MemberKind::Field,
                signature: "Result.trace: string?",
                doc: "The traceback of an `Err`. `try` and `Result.pcall` fill it in, `Err(e, trace)` sets it by hand, and `unwrap` prints it under the error.",
                example: "local r = Result.pcall(error, \"boom\")\nprint(r.trace ?? \"no trace\")",
            },
        ],
    ),
    (
        "Queue",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Queue.new<T>(items: { T }?): Queue<T>",
                doc: "An empty queue, or with `items` the queue `Queue.from(items)` gives. The annotation on the binding fixes `T` of an empty queue.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs: Queue<string> = new Queue()\njobs:push(\"build\")",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "Queue.from<T>(items: { T }): Queue<T>",
                doc: "A queue filled from an array, front to back in the array's order.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\", \"test\" })\nprint(jobs:pop())",
            },
            Member {
                name: "push",
                kind: MemberKind::Method,
                signature: "Queue:push(value: T)",
                doc: "Appends `value` at the back. The ring of indices makes this cost the same at any size.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs: Queue<string> = new Queue()\njobs:push(\"build\")",
            },
            Member {
                name: "pop",
                kind: MemberKind::Method,
                signature: "Queue:pop(): T?",
                doc: "Removes the front item and returns it, or nil when the queue is empty. An emptied queue starts its indices over, so they never run away.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\" })\nwhile local job = jobs:pop() do\n    print(job)\nend",
            },
            Member {
                name: "peek",
                kind: MemberKind::Method,
                signature: "Queue:peek(): T?",
                doc: "The front item without removing it, or nil when the queue is empty.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\" })\nprint(jobs:peek())",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "Queue:len(): number",
                doc: "The number of items waiting.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\", \"test\" })\nprint(jobs:len())",
            },
            Member {
                name: "is_empty",
                kind: MemberKind::Method,
                signature: "Queue:is_empty(): boolean",
                doc: "Whether the queue holds nothing.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs: Queue<string> = new Queue()\nprint(jobs:is_empty())",
            },
            Member {
                name: "clear",
                kind: MemberKind::Method,
                signature: "Queue:clear()",
                doc: "Drops every item and resets the indices.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\" })\njobs:clear()",
            },
            Member {
                name: "to_array",
                kind: MemberKind::Method,
                signature: "Queue:to_array(): T[]",
                doc: "The items front to back, as a new array. The queue keeps them; a `for` loop over the queue reads the same order without a pop.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\", \"test\" })\nprint(jobs:to_array():join(\", \"))",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "Queue:to_table(): { T }",
                doc: "The queue's own table, not a copy: a write through it changes the queue. The keys start at the front, which a pop moves up, so read `to_array` for a list that starts at 1.",
                example: "import { Queue } from \"@alloy/std/collections\"\n\nlocal jobs = Queue.from({ \"build\", \"test\" })\nlocal t = jobs:to_table()\nprint(t[1])",
            },
        ],
    ),
    (
        "Heap",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Heap.new<T>(less: ((T, T) -> boolean)?): Heap<T>",
                doc: "An empty heap. `less` decides which value is least and defaults to `<`, so numbers and strings need none and tables take one.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal open = new Heap(function(a: number, b: number) return a < b end)\nopen:push(3)",
            },
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "Heap.from<T>(items: { T }, less: ((T, T) -> boolean)?): Heap<T>",
                doc: "A heap built from an array, pushed item by item.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1, 2 })\nprint(costs:pop())",
            },
            Member {
                name: "push",
                kind: MemberKind::Method,
                signature: "Heap:push(value: T)",
                doc: "Adds a value and sifts it up. The cost grows with the log of the size.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs: Heap<number> = new Heap()\ncosts:push(3)",
            },
            Member {
                name: "pop",
                kind: MemberKind::Method,
                signature: "Heap:pop(): T?",
                doc: "Removes the least value under `less` and returns it, or nil when the heap is empty.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1, 2 })\nprint(costs:pop())",
            },
            Member {
                name: "peek",
                kind: MemberKind::Method,
                signature: "Heap:peek(): T?",
                doc: "The least value without removing it, or nil when the heap is empty.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1 })\nprint(costs:peek())",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "Heap:len(): number",
                doc: "The number of values held.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1 })\nprint(costs:len())",
            },
            Member {
                name: "is_empty",
                kind: MemberKind::Method,
                signature: "Heap:is_empty(): boolean",
                doc: "Whether the heap holds nothing.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs: Heap<number> = new Heap()\nprint(costs:is_empty())",
            },
            Member {
                name: "clear",
                kind: MemberKind::Method,
                signature: "Heap:clear()",
                doc: "Drops every value.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1 })\ncosts:clear()",
            },
            Member {
                name: "to_array",
                kind: MemberKind::Method,
                signature: "Heap:to_array(): T[]",
                doc: "The values sorted under `less`, as a new array. The heap keeps its own; a `for` loop over the heap reads the same order without a pop.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1, 2 })\nprint(costs:to_array():first())",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "Heap:to_table(): { T }",
                doc: "The heap's own table, not a copy: a write through it changes the heap. The order is heap order, not sorted order, and a write breaks what `pop` needs; `to_array` sorts a copy.",
                example: "import { Heap } from \"@alloy/std/collections\"\n\nlocal costs = Heap.from({ 3, 1, 2 })\nlocal t = costs:to_table()\nprint(#t)",
            },
        ],
    ),
    (
        "Scope",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Scope.new(): Scope",
                doc: "An empty cleanup bag.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nprint(scope:len())",
            },
            Member {
                name: "add",
                kind: MemberKind::Method,
                signature: "Scope:add<T>(item: T, owner: Instance?): T",
                doc: "Adds a cleanup and gives `item` straight back, so a binding reads as it did before. It takes anything `delete` accepts, or a function. `owner` names the Instance the item belongs to: `delete` on that Instance cleans the item before the Destroy.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nlocal stop = scope:add(function() print(\"bye\") end)\nprint(stop ~= nil)",
            },
            Member {
                name: "remove",
                kind: MemberKind::Method,
                signature: "Scope:remove(item: any): boolean",
                doc: "Takes a cleanup out without running it, and says whether it was there.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nlocal f = scope:add(function() end)\nprint(scope:remove(f))",
            },
            Member {
                name: "clean",
                kind: MemberKind::Method,
                signature: "Scope:clean()",
                doc: "Runs every cleanup, newest first, and empties the bag. A function is called; anything else goes through `delete`.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nscope:add(function() print(\"bye\") end)\nscope:clean()",
            },
            Member {
                name: "extend",
                kind: MemberKind::Method,
                signature: "Scope:extend(): Scope",
                doc: "A child scope, already added to this one, so cleaning the parent cleans the child.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nlocal child = scope:extend()\nchild:add(function() end)",
            },
            Member {
                name: "len",
                kind: MemberKind::Method,
                signature: "Scope:len(): number",
                doc: "The number of cleanups the bag holds.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nscope:add(function() end)\nprint(scope:len())",
            },
            Member {
                name: "Destroy",
                kind: MemberKind::Method,
                signature: "Scope:Destroy()",
                doc: "The same function as `clean`, under the name `delete` calls. `delete scope` is the form to write.",
                example: "import { Scope } from \"@alloy/std/async\"\n\nlocal scope = new Scope()\nscope:add(function() end)\ndelete scope",
            },
        ],
    ),
    (
        "Iter",
        &[
            Member {
                name: "from",
                kind: MemberKind::Static,
                signature: "Iter.from<T>(source: T[] | (() -> T?) | Set<T> | Queue<T> | Heap<T> | HashMap<any, T>): Iter<T>",
                doc: "A lazy iterator over an array, a function that returns the next value or nil, or a std collection. It keeps the element type, so `Iter.from(number[])` collects back to `number[]`.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal xs = Iter.from([ 1, 2, 3 ]):collect()\nprint(xs:len())",
            },
            Member {
                name: "range",
                kind: MemberKind::Static,
                signature: "Iter.range(from: number, to: number, step: number?): Iter<number>",
                doc: "The numbers from `from` to `to`, both inclusive, by `step`. `step` defaults to 1.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nfor i in Iter.range(1, 10, 2) do\n    print(i)\nend",
            },
            Member {
                name: "next",
                kind: MemberKind::Method,
                signature: "Iter:next(): T?",
                doc: "Pulls one value, or nil at the end. Every other reader is built on it.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal it = Iter.from([ 1, 2 ])\nprint(it:next())",
            },
            Member {
                name: "map",
                kind: MemberKind::Method,
                signature: "Iter:map<U>(f: (T) -> U): Iter<U>",
                doc: "Each value as `f(value)`, still lazily. The result keeps the new element type, however long the chain.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal names = Iter.from([ 1, 2 ]):map(function(n) return `#{n}` end)\nprint(names:collect():join(\", \"))",
            },
            Member {
                name: "filter",
                kind: MemberKind::Method,
                signature: "Iter:filter(f: (T) -> boolean): Iter<T>",
                doc: "The values where `f(value)` holds. Nothing runs until something pulls.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal big = Iter.from([ 1, 5 ]):filter(function(n) return n > 2 end)\nprint(big:count())",
            },
            Member {
                name: "take",
                kind: MemberKind::Method,
                signature: "Iter:take(n: number): Iter<T>",
                doc: "The first `n` values, then the end. The source is never pulled past them.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.range(1, 100):take(3):count())",
            },
            Member {
                name: "skip",
                kind: MemberKind::Method,
                signature: "Iter:skip(n: number): Iter<T>",
                doc: "Everything after the first `n` values.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.range(1, 5):skip(3):count())",
            },
            Member {
                name: "take_while",
                kind: MemberKind::Method,
                signature: "Iter:take_while(f: (T) -> boolean): Iter<T>",
                doc: "Values until `f(value)` first fails; that value and the rest are dropped.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal it = Iter.range(1, 10):take_while(function(n) return n < 4 end)\nprint(it:count())",
            },
            Member {
                name: "chain",
                kind: MemberKind::Method,
                signature: "Iter:chain(other: Iter<T>): Iter<T>",
                doc: "This iterator, then `other`, as one run.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal both = Iter.from([ 1 ]):chain(Iter.from([ 2 ]))\nprint(both:count())",
            },
            Member {
                name: "collect",
                kind: MemberKind::Method,
                signature: "Iter:collect(): T[]",
                doc: "Pulls every value into an array. This is what ends a chain.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal xs = Iter.range(1, 3):collect()\nprint(xs:join(\", \"))",
            },
            Member {
                name: "to_table",
                kind: MemberKind::Method,
                signature: "Iter:to_table(): { T }",
                doc: "The rest of the run, drained into a new table. An Iter holds no table of its own, so this one is a copy, and the pull spends the iterator: a second call gives an empty table.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal t = Iter.range(1, 3):to_table()\nprint(#t)",
            },
            Member {
                name: "for_each",
                kind: MemberKind::Method,
                signature: "Iter:for_each(f: (T) -> ())",
                doc: "Pulls every value and calls `f` on it.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nIter.from([ 1, 2 ]):for_each(function(n) print(n) end)",
            },
            Member {
                name: "count",
                kind: MemberKind::Method,
                signature: "Iter:count(): number",
                doc: "Pulls every value and returns how many there were. It consumes the iterator.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.range(1, 5):count())",
            },
            Member {
                name: "any",
                kind: MemberKind::Method,
                signature: "Iter:any(f: (T) -> boolean): boolean",
                doc: "Whether `f` holds for some value. It stops at the first hit.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.from([ 1, 5 ]):any(function(n) return n > 3 end))",
            },
            Member {
                name: "all",
                kind: MemberKind::Method,
                signature: "Iter:all(f: (T) -> boolean): boolean",
                doc: "Whether `f` holds for every value. It stops at the first miss.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.from([ 1, 5 ]):all(function(n) return n > 0 end))",
            },
            Member {
                name: "find",
                kind: MemberKind::Method,
                signature: "Iter:find(f: (T) -> boolean): T?",
                doc: "The first value where `f` holds, or nil. It stops there, so the rest is never pulled.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.range(1, 10):find(function(n) return n % 4 == 0 end))",
            },
            Member {
                name: "reduce",
                kind: MemberKind::Method,
                signature: "Iter:reduce<U>(f: (U, T) -> U, init: U): U",
                doc: "Folds the run: `acc = f(acc, value)` from `init`, and the last `acc` is the result.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nlocal sum = Iter.range(1, 4):reduce(function(acc: number, n) return acc + n end, 0)\nprint(sum)",
            },
            Member {
                name: "first",
                kind: MemberKind::Method,
                signature: "Iter:first(): T?",
                doc: "The first value, or nil for an empty run. It pulls once.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.from([ 1, 2 ]):first())",
            },
            Member {
                name: "last",
                kind: MemberKind::Method,
                signature: "Iter:last(): T?",
                doc: "The last value, or nil for an empty run. It pulls the whole run.",
                example: "import { Iter } from \"@alloy/std/iter\"\n\nprint(Iter.from([ 1, 2 ]):last())",
            },
        ],
    ),
    (
        "Symbol",
        &[Member {
            name: "new",
            kind: MemberKind::Static,
            signature: "Symbol.new(name: string)",
            doc: "A unique frozen table that no string can collide with. It prints as `Symbol(name)`, and `name` is a label alone: two symbols of one name are still two keys.",
            example: "import { Symbol } from \"@alloy/std/collections\"\n\nlocal key = new Symbol(\"slot\")\nlocal t = { [key] = 1 }\nprint(t[key])",
        }],
    ),
    (
        "Signal",
        &[
            Member {
                name: "new",
                kind: MemberKind::Static,
                signature: "Signal.new<T...>(): Signal<T...>",
                doc: "A signal that fires `T...`. The pack takes no explicit type arguments at the call, so write them with `<<...>>` or on the binding.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:Fire(10)",
            },
            Member {
                name: "is",
                kind: MemberKind::Static,
                signature: "Signal.is(value: any): boolean",
                doc: "Whether `value` is one of the std's signals. An `RBXScriptSignal` is not.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\nprint(Signal.is(damaged))",
            },
            Member {
                name: "wrap",
                kind: MemberKind::Static,
                signature: "Signal.wrap<T...>(source: Signalish<T...>): Signal<T...>",
                doc: "A std Signal that fires whenever `source` does. `source` is anything with `Connect` or `connect`, a Roblox signal included.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal source = new Signal<<number>>()\nlocal mine = Signal.wrap(source)\nprint(Signal.is(mine))",
            },
            Member {
                name: "collect",
                kind: MemberKind::Static,
                signature: "Signal.collect<T...>(source: Signalish<T...>): ((...any) -> T..., SignalConnection)",
                doc: "An iterator that drains the queued events of `source` in order, and the connection that feeds it. Disconnect it when the loop ends.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal changed = new Signal<<number>>()\nlocal events, conn = Signal.collect(changed)\nchanged:Fire(1)\nprint(events(), conn.Connected)",
            },
            Member {
                name: "Connect",
                kind: MemberKind::Method,
                signature: "Signal:Connect(handler: (T...) -> ()): SignalConnection",
                doc: "Runs `handler` on every fire and returns the connection. Handlers run in connection order, each on a reused thread.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\nlocal conn = damaged:Connect(function(amount) print(amount) end)\nconn:Disconnect()",
            },
            Member {
                name: "Once",
                kind: MemberKind::Method,
                signature: "Signal:Once(handler: (T...) -> ()): SignalConnection",
                doc: "Runs `handler` on the next fire alone, then disconnects itself.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal ready = new Signal<<>>()\nready:Once(function() print(\"go\") end)",
            },
            Member {
                name: "Wait",
                kind: MemberKind::Method,
                signature: "Signal:Wait(timeout: number?): T...",
                doc: "Yields until the next fire and returns its values. With a timeout it returns nothing when the time runs out.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\nlocal amount = damaged:Wait(5)\nprint(amount)",
            },
            Member {
                name: "Fire",
                kind: MemberKind::Method,
                signature: "Signal:Fire(...: T...)",
                doc: "Runs every handler now, in connection order. A handler may disconnect any connection during the fire.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:Fire(10)",
            },
            Member {
                name: "FireDeferred",
                kind: MemberKind::Method,
                signature: "Signal:FireDeferred(...: T...)",
                doc: "Runs the handlers at the next resumption point, through `task.defer`, so the caller returns first.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:FireDeferred(10)",
            },
            Member {
                name: "DisconnectAll",
                kind: MemberKind::Method,
                signature: "Signal:DisconnectAll()",
                doc: "Drops every connection. The signal stays usable.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:DisconnectAll()",
            },
            Member {
                name: "Destroy",
                kind: MemberKind::Method,
                signature: "Signal:Destroy()",
                doc: "Disconnects everything and marks the signal dead, which is what `delete` calls.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndelete damaged",
            },
            Member {
                name: "connect",
                kind: MemberKind::Method,
                signature: "Signal:connect(handler: (T...) -> ()): SignalConnection",
                doc: "The snake_case twin of `Connect`. Both name one function, for a file that keeps to Alloy's own naming.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\nlocal conn = damaged:connect(function(amount) print(amount) end)\nconn:disconnect()",
            },
            Member {
                name: "once",
                kind: MemberKind::Method,
                signature: "Signal:once(handler: (T...) -> ()): SignalConnection",
                doc: "The snake_case twin of `Once`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal ready = new Signal<<>>()\nready:once(function() print(\"go\") end)",
            },
            Member {
                name: "wait",
                kind: MemberKind::Method,
                signature: "Signal:wait(timeout: number?): T...",
                doc: "The snake_case twin of `Wait`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\nprint(damaged:wait(5))",
            },
            Member {
                name: "fire",
                kind: MemberKind::Method,
                signature: "Signal:fire(...: T...)",
                doc: "The snake_case twin of `Fire`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:fire(10)",
            },
            Member {
                name: "fire_deferred",
                kind: MemberKind::Method,
                signature: "Signal:fire_deferred(...: T...)",
                doc: "The snake_case twin of `FireDeferred`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:fire_deferred(10)",
            },
            Member {
                name: "disconnect_all",
                kind: MemberKind::Method,
                signature: "Signal:disconnect_all()",
                doc: "The snake_case twin of `DisconnectAll`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:disconnect_all()",
            },
            Member {
                name: "destroy",
                kind: MemberKind::Method,
                signature: "Signal:destroy()",
                doc: "The snake_case twin of `Destroy`.",
                example: "import { Signal } from \"@alloy/std/signal\"\n\nlocal damaged = new Signal<<number>>()\ndamaged:destroy()",
            },
        ],
    ),
    (
        "Attributes",
        &[
            Member {
                name: "get",
                kind: MemberKind::Static,
                signature: "Attributes.get<T>(target: any, attr: Attribute<T>): T?",
                doc: "The value an attribute carries on a function, a struct, or an enum, or nil when it carries none. `attr` is the declared name, not a string.",
                example: "import { Attributes } from \"@alloy/std/roblox\"\n\nattribute icon(asset: string) on struct\n@icon(\"rbxassetid://1\")\nstruct Sword as damage: number end\nprint(Attributes.get(Sword, icon))",
            },
            Member {
                name: "field",
                kind: MemberKind::Static,
                signature: "Attributes.field<T>(struct: any, field: string, attr: Attribute<T>): T?",
                doc: "The attribute's value on one field of a struct, by the field's name.",
                example: "import { Attributes } from \"@alloy/std/roblox\"\n\nattribute label(text: string) on field\nstruct Sword\n    @label(\"Damage\") damage: number\nend\nprint(Attributes.field(Sword, \"damage\", label))",
            },
            Member {
                name: "variant",
                kind: MemberKind::Static,
                signature: "Attributes.variant<T>(enum: any, variant: string, attr: Attribute<T>): T?",
                doc: "The attribute's value on one variant of an enum, by the variant's name.",
                example: "import { Attributes } from \"@alloy/std/roblox\"\n\nattribute weight(n: number) on variant\nenum Drop\n    @weight(3) Coin\nend\nprint(Attributes.variant(Drop, \"Coin\", weight))",
            },
            Member {
                name: "fields",
                kind: MemberKind::Static,
                signature: "Attributes.fields<T>(struct: any, attr: Attribute<T>): { [string]: T }",
                doc: "Every field of a struct that carries the attribute, as a table of field name to value.",
                example: "import { Attributes } from \"@alloy/std/roblox\"\n\nattribute label(text: string) on field\nstruct Sword\n    @label(\"Damage\") damage: number\nend\nprint(Attributes.fields(Sword, label).damage)",
            },
            Member {
                name: "of",
                kind: MemberKind::Static,
                signature: "Attributes.of(target: any): any",
                doc: "Everything declared on the target, as the compiler wrote it. Use it to walk attributes no name is known for.",
                example: "import { Attributes } from \"@alloy/std/roblox\"\n\nattribute icon(asset: string) on struct\n@icon(\"rbxassetid://1\")\nstruct Sword as damage: number end\nprint(Attributes.of(Sword) ~= nil)",
            },
        ],
    ),
    (
        "Traits",
        &[
            Member {
                name: "Display",
                kind: MemberKind::Field,
                signature: "Display = { to_string(self): string }",
                doc: "How a value prints. An `impl Display` writes `to_string` and the emit sets `__tostring`, so `print(v)` and an interpolation use it.",
                example: "function show<T: Display>(v: T): string\n    return v:to_string()\nend",
            },
            Member {
                name: "Debug",
                kind: MemberKind::Field,
                signature: "Debug = { debug(self): string }",
                doc: "The developer view of a value, what `@derive(Debug)` writes and `$dbg` prints.",
                example: "function trace<T: Debug>(v: T): string\n    return v:debug()\nend",
            },
            Member {
                name: "Clone",
                kind: MemberKind::Field,
                signature: "Clone<T> = { clone(self): T }",
                doc: "A copy of a value, what `@derive(Clone)` writes.",
                example: "function twice<T: Clone>(v: T)\n    return v:clone()\nend",
            },
            Member {
                name: "Eq",
                kind: MemberKind::Field,
                signature: "Eq = { eq(self, other): boolean }",
                doc: "Equality. An `impl Eq` sets `__eq`, so `a == b` runs it.",
                example: "function same<T: Eq>(a: T, b: T): boolean\n    return a:eq(b)\nend",
            },
            Member {
                name: "PartialEq",
                kind: MemberKind::Field,
                signature: "PartialEq = { eq(self, other): boolean }",
                doc: "The same shape as `Eq`, under the name Rust uses for equality that is not total.",
                example: "function same<T: PartialEq>(a: T, b: T): boolean\n    return a:eq(b)\nend",
            },
            Member {
                name: "Ord",
                kind: MemberKind::Field,
                signature: "Ord = { lt(self, other): boolean, le(self, other): boolean }",
                doc: "Ordering. An `impl Ord` sets `__lt` and `__le`, so `a < b` runs it, and `@derive(Ord)` writes both.",
                example: "function smallest<T: Ord>(a: T, b: T): T\n    return a:lt(b) ? a : b\nend",
            },
            Member {
                name: "Add",
                kind: MemberKind::Field,
                signature: "Add<T> = { add(self, other): T }",
                doc: "Addition. An `impl Add` sets `__add`, so `a + b` runs it.",
                example: "function sum<T: Add>(a: T, b: T)\n    return a:add(b)\nend",
            },
            Member {
                name: "Sub",
                kind: MemberKind::Field,
                signature: "Sub<T> = { sub(self, other): T }",
                doc: "Subtraction, through `__sub`.",
                example: "function diff<T: Sub>(a: T, b: T)\n    return a:sub(b)\nend",
            },
            Member {
                name: "Mul",
                kind: MemberKind::Field,
                signature: "Mul<T> = { mul(self, other): T }",
                doc: "Multiplication, through `__mul`.",
                example: "function scale<T: Mul>(a: T, b: T)\n    return a:mul(b)\nend",
            },
            Member {
                name: "Div",
                kind: MemberKind::Field,
                signature: "Div<T> = { div(self, other): T }",
                doc: "Division, through `__div`.",
                example: "function ratio<T: Div>(a: T, b: T)\n    return a:div(b)\nend",
            },
            Member {
                name: "Serialize",
                kind: MemberKind::Field,
                signature: "Serialize = { serialize(self): any }",
                doc: "A value as plain data. The bound asks for `serialize`, which `@derive(Serialize)` writes beside `to_table` and `from_table`, so a derived struct meets the bound.",
                example: "import { Serialize } from \"@alloy/std/serde\"\n\nfunction to_data<T: Serialize>(v: T): any\n    return v:serialize()\nend",
            },
        ],
    ),
    (
        "Net",
        &[
            Member {
                name: "client",
                kind: MemberKind::Static,
                signature: "Net.client(options: NetOptions?): NetClient",
                doc: "A client: what each of its requests starts with. `base` is the URL a path joins. `headers` go on each request. `timeout` is the seconds one attempt may take. `retries` is the attempts after the first, and `backoff` the wait in seconds after the first failure, 0.5 when left out; each later wait is twice the one before. `fallbacks` are more base URLs: a request moves to the next one when a host does not answer or when the server of the place does not trust its certificate. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({\n    base = \"https://api.example.com/v1\",\n    fallbacks = [\"https://backup.example.com/v1\"],\n    headers = { Authorization = \"Bearer key\" },\n    timeout = 10,\n    retries = 2,\n})\nprint(api)",
            },
            Member {
                name: "get",
                kind: MemberKind::Static,
                signature: "Net.get(url: string): NetRequest",
                doc: "A GET request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "post",
                kind: MemberKind::Static,
                signature: "Net.post(url: string): NetRequest",
                doc: "A POST request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.post(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "put",
                kind: MemberKind::Static,
                signature: "Net.put(url: string): NetRequest",
                doc: "A PUT request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.put(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "patch",
                kind: MemberKind::Static,
                signature: "Net.patch(url: string): NetRequest",
                doc: "A PATCH request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.patch(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "delete",
                kind: MemberKind::Static,
                signature: "Net.delete(url: string): NetRequest",
                doc: "A DELETE request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.delete(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "head",
                kind: MemberKind::Static,
                signature: "Net.head(url: string): NetRequest",
                doc: "A HEAD request to a whole URL, with no client. The request does nothing until `send` or `send_json`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.head(\"https://example.com/items\"):send()\n    print(sent:is_ok())\nend",
            },
            Member {
                name: "request",
                kind: MemberKind::Static,
                signature: "Net.request(method: string, url: string): NetRequest",
                doc: "A request of any method. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal probe = Net.request(\"OPTIONS\", \"https://example.com/items\")\nprint(probe)",
            },
            Member {
                name: "to_json",
                kind: MemberKind::Static,
                signature: "Net.to_json(value: any): Result<any, NetError>",
                doc: "The value as JSON text, or an `Err` of kind `Encode`. The `Ok` side holds a string, typed `any`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal text = Net.to_json({ name = \"sword\", level = 3 })\nprint(text:unwrap_or(\"{}\"))",
            },
            Member {
                name: "from_json",
                kind: MemberKind::Static,
                signature: "Net.from_json(text: string): Result<any, NetError>",
                doc: "JSON text as a value, or an `Err` of kind `Decode`. Not final: the `AlloyExperimentalNetLibrary` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal item = Net.from_json(\"{\\\"name\\\":\\\"sword\\\"}\")\nprint(item:is_ok())",
            },
        ],
    ),
    (
        "NetClient",
        &[
            Member {
                name: "get",
                kind: MemberKind::Method,
                signature: "NetClient:get(url: string): NetRequest",
                doc: "A GET request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:get(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "post",
                kind: MemberKind::Method,
                signature: "NetClient:post(url: string): NetRequest",
                doc: "A POST request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:post(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "put",
                kind: MemberKind::Method,
                signature: "NetClient:put(url: string): NetRequest",
                doc: "A PUT request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:put(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "patch",
                kind: MemberKind::Method,
                signature: "NetClient:patch(url: string): NetRequest",
                doc: "A PATCH request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:patch(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "delete",
                kind: MemberKind::Method,
                signature: "NetClient:delete(url: string): NetRequest",
                doc: "A DELETE request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:delete(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "head",
                kind: MemberKind::Method,
                signature: "NetClient:head(url: string): NetRequest",
                doc: "A HEAD request. A path joins the base of the client, and a whole URL stands as it is.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nlocal request = api:head(\"/items/7\")\nprint(request)",
            },
            Member {
                name: "request",
                kind: MemberKind::Method,
                signature: "NetClient:request(method: string, url: string): NetRequest",
                doc: "A request of any method.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal api = Net.client({ base = \"https://api.example.com\" })\nprint(api:request(\"OPTIONS\", \"/items\"))",
            },
        ],
    ),
    (
        "NetRequest",
        &[
            Member {
                name: "header",
                kind: MemberKind::Method,
                signature: "NetRequest:header(name: string, value: string): NetRequest",
                doc: "Sets one header and returns the request. A name compares without case, so a second write replaces the first.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:header(\"X-Trace\", \"abc\")",
            },
            Member {
                name: "headers",
                kind: MemberKind::Method,
                signature: "NetRequest:headers(headers: { [string]: string }): NetRequest",
                doc: "Sets each header of the table.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:headers({ [\"X-Trace\"] = \"abc\", Accept = \"text/plain\" })",
            },
            Member {
                name: "bearer",
                kind: MemberKind::Method,
                signature: "NetRequest:bearer(token: string): NetRequest",
                doc: "Sets `Authorization: Bearer <token>`.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:bearer(\"secret\")",
            },
            Member {
                name: "query",
                kind: MemberKind::Method,
                signature: "NetRequest:query(fields: { [string]: any }): NetRequest",
                doc: "Adds fields to the query of the URL, with each key and value percent-encoded. The keys go in sorted order. A list value writes its key one time for each item.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:query({ page = 2, tag = [\"new\", \"rare\"] })",
            },
            Member {
                name: "json",
                kind: MemberKind::Method,
                signature: "NetRequest:json(value: any): NetRequest",
                doc: "Sends the value as a JSON body, with `Content-Type: application/json`. A value that is no JSON makes the send an `Err` of kind `Encode`.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:json({ name = \"sword\", level = 3 })",
            },
            Member {
                name: "form",
                kind: MemberKind::Method,
                signature: "NetRequest:form(fields: { [string]: any }): NetRequest",
                doc: "Sends the fields as a URL-encoded form.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:form({ user = \"ada\", code = 1234 })",
            },
            Member {
                name: "body",
                kind: MemberKind::Method,
                signature: "NetRequest:body(text: string, content_type: string?): NetRequest",
                doc: "Sends the text as the body. `content_type` is `text/plain` when left out.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:body(\"<ping/>\", \"application/xml\")",
            },
            Member {
                name: "timeout",
                kind: MemberKind::Method,
                signature: "NetRequest:timeout(seconds: number): NetRequest",
                doc: "The seconds one attempt may take. Past them the attempt is an `Err` of kind `Timeout`. The engine does not stop the request it started.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:timeout(5)",
            },
            Member {
                name: "retries",
                kind: MemberKind::Method,
                signature: "NetRequest:retries(times: number, backoff: number?): NetRequest",
                doc: "The attempts after the first one, and the wait in seconds after the first failure. A retry follows a host that does not answer, the request limit of the engine, and, for a GET, HEAD, PUT, or DELETE, a timeout or a 429, 502, 503, or 504. A `Retry-After` header sets the wait, up to 30 seconds. A certificate failure takes no retry.",
                example: "import { Net } from \"@alloy/std/net\"\n\nlocal request = Net.post(\"https://example.com/items\")\nrequest:retries(3, 0.25)",
            },
            Member {
                name: "send",
                kind: MemberKind::Method,
                signature: "NetRequest:send(): Future<Result<NetResponse, NetError>>",
                doc: "Sends the request. The Future never fails: it holds `Ok` with the response for any status, 404 and 500 too, or an `Err` when no response came.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    match await Net.get(\"https://example.com/items\"):send() with\n        case Ok(response) then print(response.status, response.body)\n        case Err(e) then print(e.kind, e.message)\n    end\nend",
            },
            Member {
                name: "send_json",
                kind: MemberKind::Method,
                signature: "NetRequest:send_json(): Future<Result<any, NetError>>",
                doc: "Sends the request, asks for JSON, and reads the body of a 2xx response as JSON. Any other status is an `Err` of kind `Status`, which holds the response.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local item = await Net.get(\"https://example.com/items/7\"):send_json()\n    print(item:unwrap_or({}))\nend",
            },
        ],
    ),
    (
        "NetResponse",
        &[
            Member {
                name: "status",
                kind: MemberKind::Field,
                signature: "NetResponse.status: number",
                doc: "The status code. `status_text` is its message, `ok` is true for a 2xx status, `headers` are the response headers, `body` is the body as text, and `url` is the URL that answered.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_ok() then\n        local response = sent:unwrap()\n        print(response.status, response.ok, response.url)\n    end\nend",
            },
            Member {
                name: "header",
                kind: MemberKind::Method,
                signature: "NetResponse:header(name: string): string?",
                doc: "The value of a header, read without case.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_ok() then\n        local response = sent:unwrap()\n        print(response:header(\"content-type\"))\n    end\nend",
            },
            Member {
                name: "text",
                kind: MemberKind::Method,
                signature: "NetResponse:text(): string",
                doc: "The body as text.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_ok() then\n        local response = sent:unwrap()\n        print(response:text())\n    end\nend",
            },
            Member {
                name: "json",
                kind: MemberKind::Method,
                signature: "NetResponse:json(): Result<any, NetError>",
                doc: "The body read as JSON, or an `Err` of kind `Decode`.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_ok() then\n        local response = sent:unwrap()\n        print(response:json():is_ok())\n    end\nend",
            },
            Member {
                name: "error_for_status",
                kind: MemberKind::Method,
                signature: "NetResponse:error_for_status(): Result<NetResponse, NetError>",
                doc: "`Ok` with the response when the status is 2xx, else an `Err` of kind `Status` that holds the response.",
                example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_ok() then\n        local response = sent:unwrap()\n        print(response:error_for_status():is_err())\n    end\nend",
            },
        ],
    ),
    (
        "NetError",
        &[Member {
            name: "kind",
            kind: MemberKind::Field,
            signature: "NetError.kind: \"Tls\" | \"Connect\" | \"Timeout\" | \"Limit\" | \"Disabled\" | \"Blocked\" | \"Status\" | \"Encode\" | \"Decode\" | \"Other\"",
            doc: "What failed. `Tls`: the server of the place does not trust the certificate of the host. `Connect`: the host did not answer. `Timeout`: no answer in time. `Limit`: the place is over the request limit of the engine. `Disabled`: HTTP requests are off for the place, or the code runs on a client. `Blocked`: the engine does not allow the URL. `Status`: a status that is not 2xx. `Encode` and `Decode`: the JSON did not convert. The other members are `message`, `method`, `url`, `status`, `retryable`, `attempts`, and `response`.",
            example: "import { Net } from \"@alloy/std/net\"\n\nasync do\n    local sent = await Net.get(\"https://example.com/items\"):send()\n    if sent:is_err() then\n        local e = sent:unwrap_err()\n        if e.kind == \"Tls\" then\n            print(\"certificate refused\", e.url)\n        elseif e.retryable then\n            print(\"try again later\", e.attempts)\n        end\n    end\nend",
        }],
    ),
    (
        "Width",
        &[
            Member {
                name: "wrap",
                kind: MemberKind::Static,
                signature: "Width.wrap(width: string, n: number): number",
                doc: "`n` as the width holds it after an overflow. An integer width drops the fraction and wraps, as a write to a buffer does: `Width.wrap(\"u8\", 300)` is 44. `f32` rounds to the nearest value an f32 holds. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nlocal hash = Width.wrap(\"u32\", 2654435761 * 40503)\nprint(hash)",
            },
            Member {
                name: "saturate",
                kind: MemberKind::Static,
                signature: "Width.saturate(width: string, n: number): number",
                doc: "`n` held to the range of the width: `Width.saturate(\"u8\", 300)` is 255. An integer width drops the fraction. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nlocal health = Width.saturate(\"u8\", 240 + 50)\nprint(health)",
            },
            Member {
                name: "fits",
                kind: MemberKind::Static,
                signature: "Width.fits(width: string, n: number): boolean",
                doc: "Whether the width holds `n` as it is: a whole number in the range for an integer width, a value that takes no rounding for `f32`. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nprint(Width.fits(\"i16\", 40000))",
            },
            Member {
                name: "size",
                kind: MemberKind::Static,
                signature: "Width.size(width: string): number",
                doc: "The bytes a value of the width takes in a buffer. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nlocal offset = 0\noffset += Width.size(\"u16\")\noffset += Width.size(\"f32\")\nprint(offset)",
            },
            Member {
                name: "min",
                kind: MemberKind::Static,
                signature: "Width.min(width: string): number",
                doc: "The least value the width holds. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nprint(Width.min(\"i8\"))",
            },
            Member {
                name: "max",
                kind: MemberKind::Static,
                signature: "Width.max(width: string): number",
                doc: "The greatest value the width holds. Not final: the `AlloyExperimentalWidthTypes` flag under `[fflags]` in alloy.toml turns it on.",
                example: "import { Width } from \"@alloy/std/width\"\n\nprint(Width.max(\"u32\"))",
            },
        ],
    ),
];

/// The signature of each std type, as Alloy writes it. A reference page
/// heads the type's section with it.
pub const TYPE_SIGNATURES: &[(&str, &str)] = &[
    ("HashMap", "HashMap<K, V>"),
    ("Set", "Set<T>"),
    ("BitSet", "BitSet"),
    ("Array", "Array<T>"),
    ("ReadArray", "ReadArray<T>"),
    ("WriteArray", "WriteArray<T>"),
    ("Future", "Future<T>"),
    ("Result", "Result<T, E>"),
    ("Ok", "Ok<T>(value: T): Result<T, any>"),
    ("Err", "Err<E>(error: E, trace: string?): Result<any, E>"),
    ("Queue", "Queue<T>"),
    ("Heap", "Heap<T>"),
    ("Scope", "Scope"),
    ("Iter", "Iter<T>"),
    ("R15Character", "R15Character"),
    ("R6Character", "R6Character"),
    ("Symbol", "Symbol"),
    ("None", "None"),
    ("Signal", "Signal<T...>"),
    ("Partial", "Partial<T>"),
    ("Readonly", "Readonly<T>"),
    ("Sink", "Sink<T>"),
    ("Attributes", "Attributes"),
    ("Net", "Net"),
    ("NetClient", "NetClient"),
    ("NetRequest", "NetRequest"),
    ("NetResponse", "NetResponse"),
    ("NetError", "NetError"),
    ("Width", "Width"),
];

/// The signature of one std type, or nothing when the entry names no
/// type of its own.
pub fn type_signature(key: &str) -> Option<&'static str> {
    TYPE_SIGNATURES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, s)| *s)
}

/// The members of one entry, or nothing when the entry has none.
pub fn members(key: &str) -> &'static [Member] {
    MEMBERS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, m)| *m)
        .unwrap_or(&[])
}

/// One member of one entry, by name.
pub fn member(key: &str, name: &str) -> Option<&'static Member> {
    members(key).iter().find(|m| m.name == name)
}

/// The std type of that name, when it documents members.
pub fn member_owner(name: &str) -> Option<&'static str> {
    MEMBERS.iter().find(|(k, _)| *k == name).map(|(k, _)| *k)
}

/// `HashMap.get` or `HashMap:get` split into the type and the member.
/// None when the text names no member of a std type.
pub fn split_member(topic: &str) -> Option<(&'static str, &'static Member)> {
    let (owner, name) = topic.split_once(['.', ':'])?;
    let (key, _) = MEMBERS.iter().find(|(k, _)| *k == owner)?;

    member(key, name).map(|m| (*key, m))
}

/// The names of an entry's members, in the order they are documented.
pub fn member_names(key: &str) -> Vec<&'static str> {
    members(key).iter().map(|m| m.name).collect()
}

/// One member as Markdown: the signature, the doc, and the example.
/// This is what a hover on the member shows.
pub fn member_markdown(m: &Member) -> String {
    format!(
        "```alloy\n{}\n```\n{}\n\n```alloy\n{}\n```",
        m.signature, m.doc, m.example
    )
}

/// The member spot at `offset`: the word under it, the byte of the `.`
/// or the `:` before it, and the receiver word before that. None when
/// the byte is not a member read.
pub fn member_spot(source: &str, offset: usize) -> Option<(&str, usize, &str)> {
    let bytes = source.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';

    if !bytes.get(offset).is_some_and(|b| word(*b)) {
        return None;
    }

    let mut start = offset;
    let mut end = offset;

    while start > 0 && word(bytes[start - 1]) {
        start -= 1;
    }

    while end < bytes.len() && word(bytes[end]) {
        end += 1;
    }

    if start == 0 || !matches!(bytes[start - 1], b'.' | b':') {
        return None;
    }

    let sigil = start - 1;
    let head = &source[..sigil];
    let from = head
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(|i| i + 1)
        .unwrap_or(0);

    Some((&source[start..end], sigil, &head[from..]))
}

/// The std type an annotation names: `HashMap<string, number>` is a
/// HashMap, `read number[]` a ReadArray, `Job[]` an Array.
pub fn type_head(annotation: &str) -> Option<String> {
    let t = annotation.trim().trim_end_matches('?').trim();

    if let Some(rest) = t.strip_prefix("read ") {
        return rest.trim().ends_with("[]").then(|| "ReadArray".to_string());
    }

    if let Some(rest) = t.strip_prefix("write ") {
        return rest
            .trim()
            .ends_with("[]")
            .then(|| "WriteArray".to_string());
    }

    if t.ends_with("[]") {
        return Some("Array".to_string());
    }

    let name = t.split('<').next().unwrap_or(t).trim();

    (!name.is_empty()).then(|| name.to_string())
}

/// The std type an initializer starts from: `HashMap.new()` is a
/// HashMap, `[ 1, 2 ]` an Array, `$set[ ]` a Set, `$map[ ]` a HashMap.
pub fn value_head(init: &str) -> Option<String> {
    let v = init.trim();

    if v.starts_with('[') {
        return Some("Array".to_string());
    }

    if v.starts_with("$set[") {
        return Some("Set".to_string());
    }

    if v.starts_with("$map[") {
        return Some("HashMap".to_string());
    }

    let name = v.split(['.', ':', '(']).next()?.trim();

    (!name.is_empty()).then(|| name.to_string())
}

/// Whether a member of that kind hangs off the type itself. A static
/// does; a method hangs off a value; a plain member reads on either.
pub fn member_fits(kind: MemberKind, on_type: bool) -> bool {
    match kind {
        MemberKind::Static => on_type,
        MemberKind::Method => !on_type,
        _ => true,
    }
}

/// A member as a hover shows it under the type the checker printed:
/// the name, what it does, and an example. The signature is the line
/// the checker prints above it.
pub fn member_hover(owner: &str, m: &Member) -> String {
    let sigil = match m.kind {
        MemberKind::Method => ":",
        _ => ".",
    };

    format!(
        "**{owner}{sigil}{}**\n\n{}\n\n```alloy\n{}\n```",
        m.name, m.doc, m.example
    )
}

/// A std type's overview with a line that names its members, which is
/// what a hover on the type name shows.
pub fn type_markdown(key: &str) -> Option<String> {
    let text = lookup(key)?;
    let names = member_names(key);

    if names.is_empty() {
        return Some(text.to_string());
    }

    let list: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();

    Some(format!("{text}\n\nMembers: {}", list.join(", ")))
}
