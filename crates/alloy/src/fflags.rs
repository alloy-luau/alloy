//! The feature flags. A feature that is not final sits behind a flag,
//! off by default, so it can land on the development branch before it
//! is done. A project sets flags in `[fflags]` of alloy.toml or
//! `.config.aly`, and the editor has a list of its own.
//!
//! One list holds two kinds of flag, told apart by the name. A name
//! that starts with `Alloy` is a flag of this compiler. Any other name
//! is a Luau flag, and goes to luau-lsp as it is.
//!
//! A feature that adds syntax takes two flags. The `Syntax` flag turns
//! on the parse and the emit. The `Analysis` flag turns on the types
//! the check artifact carries for it, and what the editor says about
//! it. With `Syntax` alone the feature runs and the checker reads its
//! values as `any`, so a wrong report points at one layer. `Analysis`
//! alone does nothing. A feature with no syntax of its own takes one
//! flag.
//!
//! `OnByDefault = true` in the list turns on each `AlloyExperimental`
//! flag that has no entry of its own. luau-lsp turns on each Luau flag
//! with no help, so the one key gives a project every flag.
//!
//! An Alloy flag leaves `FLAGS` when its feature becomes the default. A
//! configuration that still names it gets a warning, not an error, so
//! an old file keeps loading.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What the name of every flag of this compiler starts with.
pub const PREFIX: &str = "Alloy";

/// The key that turns on each flag the list does not name. It is
/// neither a flag of Alloy nor one of Luau, so it never goes to luau-lsp.
pub const ON_BY_DEFAULT: &str = "OnByDefault";

/// What the name of a flag starts with when `OnByDefault` reaches it. An
/// `AlloyNative` flag changes the Luau of the ship artifact to syntax
/// that only some runtimes read, so a project names each one itself.
const EXPERIMENTAL: &str = "AlloyExperimental";

/// One flag of the compiler: its name, as the configuration writes it,
/// and what it turns on.
pub struct Flag {
    pub name: &'static str,
    pub doc: &'static str,
}

pub const NATIVE_IF_LOCAL: Flag = Flag {
    name: "AlloyNativeIfLocal",
    doc: "Keep `if local x = e then`, `elseif local`, and the `if` expression form as Luau's own syntax in the ship artifact. Luau reads the syntax only where its `if local` flag is on. A condition with `where`, `not`, a pattern, or more than one name still lowers, and so does every `while local`.",
};

pub const NATIVE_EXPORT: Flag = Flag {
    name: "AlloyNativeExport",
    doc: "Write the exports of a module as Luau's own `export const` statements in the ship artifact, in place of the returned table. Luau reads the syntax only where its export flag is on, and it freezes the table an importer gets. A module with `export default`, or with a `return` at its top level, keeps the returned table.",
};

pub const TABLE_STD_INHERITANCE: Flag = Flag {
    name: "AlloyExperimentalTableStdInheritance",
    doc: "A table has the functions of the `table` library as methods: `t:insert(v)` is `table.insert(t, v)`, and so on for `remove`, `find`, `sort`, `concat`, `clear`, `clone`, `freeze`, `isfrozen`, `unpack`, `move`, and `maxn`. A method the value has under the same name comes first, so an Array keeps its own `remove`, `find`, and `concat`.",
};

pub const STRING_METHODS: Flag = Flag {
    name: "AlloyExperimentalStringMethods",
    doc: "More methods on a string: `s:trim()`, `s:trim_start()`, `s:trim_end()`, `s:starts_with(prefix)`, `s:ends_with(suffix)`, `s:contains(part)`, `s:pad_start(width, fill)`, and `s:pad_end(width, fill)`. A method the value has under the same name comes first.",
};

pub const TABLE_SHUFFLE: Flag = Flag {
    name: "AlloyExperimentalTableShuffle",
    doc: "`table.shuffle(t)` puts the items of an array in a random order, in place. `table.shuffle(t, seed)` gives the same order for the same seed, on every platform. A local named `table` keeps its own `shuffle`. With `AlloyExperimentalTableStdInheritance` on, `t:shuffle()` is the method form.",
};

pub const CONDITIONAL_CONTRACTS_SYNTAX: Flag = Flag {
    name: "AlloyExperimentalConditionalContractsSyntax",
    doc: "A condition on a clause of an attribute contract. `requires private field test: number where dbgVal` asks for the member only at a use that turns `dbgVal` on. The condition reads the parameters of the attribute and literals. It is a boolean parameter, or a comparison of a parameter with a literal. `#list` is the count of a list parameter, and `not`, `and`, `or`, and parentheses join conditions. The compiler folds it from the arguments of each use, and no code runs. The RFC is `attributes-conditional-contracts` in alloy-luau/rfcs.",
};

pub const CONDITIONAL_CONTRACTS_ANALYSIS: Flag = Flag {
    name: "AlloyExperimentalConditionalContractsAnalysis",
    doc: "What the editor says about a contract condition. The hover of an attribute at a use lists the clauses that hold for the arguments of that use. With this flag off, the hover lists each clause with its `where`. It reads `AlloyExperimentalConditionalContractsSyntax`, and does nothing without it.",
};

pub const STATIC_MEMBERS_SYNTAX: Flag = Flag {
    name: "AlloyExperimentalStaticMembersSyntax",
    doc: "Members of a type, marked `static`. A struct body takes `static made: number = 0` and `static const MAX = 1000`, read as `Wallet.made` and `Wallet.MAX`. An `impl` takes `static function`, called as `Wallet.create()`. A function in an `impl` with no `self` and no `static` is an error, and `alloy flux --fix` writes the word. `function new` needs no word. The RFC is `syntax-static-members` in alloy-luau/rfcs.",
};

pub const STATIC_MEMBERS_ANALYSIS: Flag = Flag {
    name: "AlloyExperimentalStaticMembersAnalysis",
    doc: "The types of a `static` field and what the editor says about a static. The checker reads the declared type of the field and reports a value that does not fit it. The editor keeps the statics of a type apart from the members of a value in a completion list, and a hover shows the word. With this flag off, a `static` field reads as `any`. It reads `AlloyExperimentalStaticMembersSyntax`, and does nothing without it.",
};

pub const IMPORT_ATTRIBUTES_SYNTAX: Flag = Flag {
    name: "AlloyExperimentalImportAttributesSyntax",
    doc: "An import names how to read its file: `import notes from \"./notes.md\" with { type = \"text\" }`. The built-in types are `text`, `bytes`, `json`, and `toml`. `import()` and `import inline` take the clause too, and a `declare module` in a `.d.aly` adds a type that a decoder module reads. An import of a file that is no module reports, and names the type to write.",
};

pub const IMPORT_ATTRIBUTES_ANALYSIS: Flag = Flag {
    name: "AlloyExperimentalImportAttributesAnalysis",
    doc: "The types of an import with a `with` clause: `string` for `text`, `buffer` for `bytes`, the return type of `load` for a declared type, and the type a `declare module` body gives a `json` or `toml` file. The editor completes, hovers, and jumps on the clause. With this flag off, such an import reads as `any`. It does nothing without `AlloyExperimentalImportAttributesSyntax`.",
};

/// Every flag this version of the compiler reads.
pub const FLAGS: &[&Flag] = &[
    &NATIVE_IF_LOCAL,
    &NATIVE_EXPORT,
    &TABLE_STD_INHERITANCE,
    &STRING_METHODS,
    &TABLE_SHUFFLE,
    &CONDITIONAL_CONTRACTS_SYNTAX,
    &CONDITIONAL_CONTRACTS_ANALYSIS,
    &STATIC_MEMBERS_SYNTAX,
    &STATIC_MEMBERS_ANALYSIS,
    &IMPORT_ATTRIBUTES_SYNTAX,
    &IMPORT_ATTRIBUTES_ANALYSIS,
];

/// The value of one flag. An Alloy flag is `true` or `false`; a Luau
/// flag can be a number too. The editor sends each value as text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum FlagValue {
    Bool(bool),
    Int(i64),
    Text(String),
}

impl std::fmt::Display for FlagValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),

            Self::Int(i) => write!(f, "{i}"),

            Self::Text(s) => f.write_str(s),
        }
    }
}

/// The flags a compile runs under: name to value. A name with no entry
/// is off.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct FFlags(pub BTreeMap<String, FlagValue>);

impl FFlags {
    /// Whether a flag is on. An entry of the flag decides. With no
    /// entry, `OnByDefault = true` turns on each experimental flag.
    pub fn on(&self, flag: &Flag) -> bool {
        let is_true = |name: &str| self.0.get(name).is_some_and(|v| v.to_string() == "true");

        match self.0.contains_key(flag.name) {
            true => is_true(flag.name),

            false => flag.name.starts_with(EXPERIMENTAL) && is_true(ON_BY_DEFAULT),
        }
    }

    /// These flags with each entry of `over` on top. The editor's list
    /// goes over the project's this way.
    #[must_use]
    pub fn with(mut self, over: &Self) -> Self {
        self.0
            .extend(over.0.iter().map(|(k, v)| (k.clone(), v.clone())));

        self
    }

    /// The `Alloy` names no flag of this version has: a misspelt one,
    /// or one whose feature became the default.
    pub fn unknown(&self) -> Vec<&str> {
        self.0
            .keys()
            .map(String::as_str)
            .filter(|n| n.starts_with(PREFIX) && FLAGS.iter().all(|f| f.name != *n))
            .collect()
    }

    /// The Luau flags of the list, each as the `--flag:Name=value`
    /// luau-lsp takes.
    pub fn luau_args(&self) -> Vec<String> {
        self.0
            .iter()
            .filter(|(k, _)| !k.starts_with(PREFIX) && *k != ON_BY_DEFAULT)
            .map(|(k, v)| format!("--flag:{k}={v}"))
            .collect()
    }

    /// The editor's list, a JSON object of name to value. A value that
    /// is no boolean, whole number, or text is skipped.
    pub fn from_json(value: &serde_json::Value) -> Self {
        let entries = value.as_object().into_iter().flatten();

        Self(
            entries
                .filter_map(|(k, v)| {
                    serde_json::from_value(v.clone())
                        .ok()
                        .map(|v| (k.clone(), v))
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OnByDefault` reads the name, so it reaches a new experimental
    /// flag with no code. No flag of this version has the prefix.
    #[test]
    fn on_by_default_turns_on_each_experimental_flag_with_no_entry() {
        let next = Flag {
            name: "AlloyExperimentalNext",
            doc: "",
        };
        let project: FFlags = toml::from_str("OnByDefault = true\nLuauTypeLength = 200\n").unwrap();
        assert!(project.on(&next));
        // A native flag changes what ships, so it stays off.
        assert!(!project.on(&NATIVE_EXPORT));
        // The key is no flag of Luau and no unknown flag of Alloy.
        assert_eq!(project.luau_args(), ["--flag:LuauTypeLength=200"]);
        assert!(project.unknown().is_empty());

        // An entry of the flag wins.
        let entry: FFlags =
            toml::from_str("OnByDefault = true\nAlloyExperimentalNext = false\n").unwrap();
        assert!(!entry.on(&next));

        let off: FFlags = toml::from_str("OnByDefault = false\n").unwrap();
        assert!(!off.on(&next));
        assert!(off.luau_args().is_empty());
    }

    /// A feature that became final leaves `FLAGS`. Its old key warns as
    /// unknown and turns nothing on.
    #[test]
    fn a_final_feature_flag_is_unknown() {
        let project: FFlags = toml::from_str("AlloyExperimentalPipeOperator = true\n").unwrap();
        assert_eq!(project.unknown(), ["AlloyExperimentalPipeOperator"]);
        assert!(project.luau_args().is_empty());
    }

    #[test]
    fn one_list_holds_the_flags_of_alloy_and_of_luau() {
        let project: FFlags = toml::from_str(
            "AlloyNativeIfLocal = true\nAlloyOldFlag = true\nLuauSolverV2 = false\nLuauTypeLength = 200\n",
        )
        .unwrap();
        assert!(project.on(&NATIVE_IF_LOCAL));
        assert!(!project.on(&NATIVE_EXPORT));
        // A Luau name is never an unknown flag of Alloy.
        assert_eq!(project.unknown(), ["AlloyOldFlag"]);
        assert_eq!(
            project.luau_args(),
            ["--flag:LuauSolverV2=false", "--flag:LuauTypeLength=200"]
        );

        // The editor sends text, and its list wins.
        let editor = FFlags::from_json(&serde_json::json!({
            "AlloyNativeIfLocal": "false",
            "AlloyNativeExport": "true",
            "skipped": [1],
        }));
        let both = project.with(&editor);
        assert!(!both.on(&NATIVE_IF_LOCAL));
        assert!(both.on(&NATIVE_EXPORT));
    }
}
