//! Enum lowering, match/pattern compiling, and if-let/while-let sugar.

use std::collections::HashMap;
use std::collections::HashSet;

use alloy_syntax::ast::{
    Cond, CondBinding, EnumDecl, Expr, FieldPattern, If, MatchExpr, MatchStmt, Pattern,
    PatternLocal, Stmt, TokSpan, While,
};

use super::types::{split_generics, strip_bounds};
use super::*;

/// What a pattern compiles to against one access path.
#[derive(Default)]
pub(crate) struct Compiled {
    /// The tests, joined with `and`. Empty means the pattern always matches.
    tests: Vec<String>,
    /// The bindings. The name's span lets a declaration copy the name,
    /// so the editor maps it back to the pattern site.
    binds: Vec<Bind>,
}

/// One name a pattern binds: its source span, the access path it
/// reads, and the annotation an `if local v: T` wrote on it.
type Bind = (TokSpan, String, Option<TokSpan>);

pub(crate) fn join_tests(tests: &[String]) -> String {
    if tests.is_empty() {
        "true".to_string()
    } else {
        tests.join(" and ")
    }
}

/// The sides of `a or b or c`, in order; any other pattern is its own
/// one side.
fn or_sides(p: &Pattern) -> Vec<&Pattern> {
    match p {
        Pattern::Or(a, b, _) => {
            let mut sides = or_sides(a);
            sides.extend(or_sides(b));

            sides
        }

        other => vec![other],
    }
}

/// The test that a value is one variant: `type(v) == "table" and
/// v.tag == "Sword"`.
fn variant_test(at: &str, variant: &str) -> String {
    format!("type({at}) == \"table\" and {at}.tag == \"{variant}\"")
}

/// Two type spellings that name one type. The comparison drops the
/// spacing, which the author is free to write either way.
pub(crate) fn same_type_text(a: &str, b: &str) -> bool {
    let strip = |t: &str| -> String { t.chars().filter(|c| !c.is_whitespace()).collect() };

    strip(a) == strip(b)
}

/// Whether a bare pattern name reads as a variant: it starts with a
/// capital. A binding the author meant starts lowercase.
/// A constructor's generic list and the arguments of the enum it
/// returns. A parameter the payload names stays a parameter; one it
/// does not name takes its default, or `any`: `Either.Left(4)` is an
/// `Either<number, string>`, and `Opt.Nil` an `Opt<any>`.
fn variant_arguments(alias_generics: &str, payload: &[String]) -> (String, String) {
    let mut names = Vec::new();
    let mut args = Vec::new();

    for item in split_generics(alias_generics) {
        let (name, default) = match item.split_once('=') {
            Some((n, d)) => (n.trim(), d.trim()),

            None => (item.as_str(), "any"),
        };

        if payload.iter().any(|t| names_word(t, name)) {
            names.push(name.to_string());
            args.push(name.to_string());
        } else {
            args.push(default.to_string());
        }
    }

    let generics = if names.is_empty() {
        String::new()
    } else {
        format!("<{}>", names.join(", "))
    };

    (generics, format!("<{}>", args.join(", ")))
}

/// True when the type text writes `name` as a whole word.
fn names_word(text: &str, name: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back().is_none_or(|c| !is_word(c));
        let after = text[at + name.len()..]
            .chars()
            .next()
            .is_none_or(|c| !is_word(c));

        before && after
    })
}

pub(crate) fn is_variant_name(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// `MAX` and `MAX_HP`: a constant's name, never a variant's or a binding's.
/// The report for a match that leaves members of `owner` with no arm.
/// The language server reads the names between the backticks to write
/// the missing arms.
fn no_arm_message(owner: &str, missing: &[String]) -> String {
    let missing: Vec<&str> = missing.iter().map(|v| v.as_str()).collect();

    format!(
        "this match is not exhaustive: `{owner}` has no arm for {}; add {} or a `default` arm",
        list_names(&missing),
        if missing.len() == 1 { "it" } else { "them" }
    )
}

fn is_screaming(name: &str) -> bool {
    name.len() > 1
        && name.chars().any(char::is_uppercase)
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The body of one arm the statement chain writes.
pub(crate) enum ArmBody<'a> {
    /// A statement match's block.
    Block(&'a Block),
    /// A value arm of a hoisted match: one expression, or a block that
    /// ends in its value.
    Value(&'a Expr),
}

/// One arm of the chain, from either form of `match`.
pub(crate) struct ChainArm<'a> {
    patterns: &'a [Pattern],
    guard: Option<&'a Expr>,
    span: TokSpan,
    body: ArmBody<'a>,
}

impl<'s> Desugar<'s> {
    /*
    A payload variant is a constructor that returns a tagged table with the
    enum as its metatable. A unit variant is its own name as a string. The
    type is the union of both, and `is` tests membership. Everything sits
    on the lines the declaration used.
    */
    pub(crate) fn enum_decl(&mut self, e: &EnumDecl) {
        self.reject_type_bounds(e.generics, "an enum");
        let name = self.decl_name(e.name);
        // The header ends at the name, or at the parameter list, or at
        // the `as` after them. A header that ends its line needs no `as`,
        // and the next token is then the first variant.
        let head = e.generics.unwrap_or(e.name).end as usize;
        let header_end = match self.toks.get(head).map(|t| t.text(self.src)) {
            Some("as") => self.toks[head].end,

            _ => self.toks[head - 1].end,
        };
        let start = self.byte_start(e.span);
        // `enum Opt<T>`: the alias keeps the list with its defaults, a
        // constructor takes the names its payload writes, and the
        // enum it returns fills the rest with a default or `any`.
        let alias_generics = e
            .generics
            .map(|g| strip_bounds(self.text_of(g)))
            .unwrap_or_default();
        let fn_generics = if alias_generics.is_empty() {
            String::new()
        } else {
            super::modules::type_arguments(&alias_generics)
        };

        if self.options.definitions {
            self.enum_type_only(e, &name, &alias_generics);

            return;
        }
        // The check artifact types a generic enum as a plain union of
        // `read` tables, one per variant, that list the methods its
        // impls write. The solver finds no `T` through a metatable
        // alias whose payload names the enum, `Node(Tree<T>, Tree<T>)`,
        // and a metatable alias prints no argument, so `Opt.Some(1)`
        // hovered `Opt`. The unit variant is a tagged table too: a
        // method call on a union with a string in it fails.
        let plain = self.options.check && !alias_generics.is_empty();
        let methods = if plain {
            let derived: Vec<String> = e
                .attributes
                .iter()
                .filter(|a| a.name.is_some_and(|n| self.text_of(n) == "derive"))
                .flat_map(|a| a.args.iter())
                .filter_map(|arg| match self.derive_name(arg).as_str() {
                    "Clone" => Some("clone".to_string()),

                    "Debug" => Some("debug".to_string()),

                    _ => None,
                })
                .collect();

            self.enum_alias_methods(&name, derived)
        } else {
            String::new()
        };

        // Header line. An attribute line above `enum` keeps its newline.
        let head = self.decl_head(&name);
        self.generate(start, &format!("{head}{name}.__index = {name}"));
        self.blank_lines(start, header_end);
        let mut cursor = header_end;
        let mut types = Vec::new();
        let mut unit_tests = Vec::new();

        for v in &e.variants {
            let vs = self.byte_start(v.span);
            let ve = self.byte_end(v.span);
            self.copy_gap_without_commas(cursor, vs);
            let vname = self.text_of(v.name).to_string();

            if let Some(value) = &v.value {
                let val = self.render_to_string(value);
                self.generate(vs, &format!("{name}.{vname} = {val}"));
                types.push(format!("typeof({name}.{vname})"));
                unit_tests.push(format!("v == {name}.{vname}"));
            } else if v.payload.is_empty() {
                // The checker widens a string field to `string`; the cast
                // to the enum keeps `Ok(Zone.Spawn)` a `Result<Zone, _>`.
                let (_, args) = variant_arguments(&alias_generics, &[]);
                // The ship artifact casts too: a Luau project that
                // installs the package reads `Color.Red` as a `Color`.
                let value = if plain {
                    format!("((\"{vname}\" :: any) :: {name}{args})")
                } else if alias_generics.is_empty() {
                    format!("(\"{vname}\" :: {name})")
                } else {
                    format!("(\"{vname}\" :: {name}{args})")
                };
                self.generate(vs, &format!("{name}.{vname} = {value}"));
                types.push(if plain {
                    format!("{{ read tag: \"{vname}\"{methods} }}")
                } else {
                    format!("\"{vname}\"")
                });
                unit_tests.push(format!("v == \"{vname}\""));
            } else {
                let fields: Vec<String> = (1..=v.payload.len())
                    .map(|i| format!("_{i} = _{i}"))
                    .collect();
                let field_types: Vec<String> = v
                    .payload
                    .iter()
                    .enumerate()
                    .map(|(i, t)| format!("_{}: {}", i + 1, self.copy_type_to_string(*t)))
                    .collect();
                // The alias carries the metatable, so a method an `impl`
                // writes on the enum resolves on a payload value. A
                // generic enum lists the methods instead.
                let variant_type = if plain {
                    let fields: Vec<String> =
                        field_types.iter().map(|f| format!("read {f}")).collect();

                    format!(
                        "{{ read tag: \"{vname}\", {}{methods} }}",
                        fields.join(", ")
                    )
                } else {
                    format!(
                        "typeof(setmetatable(({{}} :: any) :: {{ tag: \"{vname}\", {} }}, {name}))",
                        field_types.join(", ")
                    )
                };
                // The check artifact types a plain constructor as this
                // one variant, not as the whole enum: a mixed enum's
                // union holds strings, and a method call on it would
                // read one. The variant is a subtype, so a `{name}`
                // annotation still takes the value. A generic enum's
                // constructor returns the enum, so `Opt.Some(1)` is an
                // `Opt<number>`.
                let (fn_generics, plist, ret) = if plain {
                    let (generics, args) = variant_arguments(&alias_generics, &field_types);

                    (generics, field_types.join(", "), format!(": {name}{args}"))
                } else {
                    // A generic enum's slot that names the enum stays
                    // untyped here: the solver finds no `T` through the
                    // metatable alias, so `Tree.Node(a, b)` would fail.
                    // The result still types the slot.
                    let own = self.text_of(e.name);
                    let generic = !alias_generics.is_empty();
                    let params: Vec<String> = field_types
                        .iter()
                        .enumerate()
                        .map(|(i, f)| match generic && names_word(f, own) {
                            true => format!("_{}", i + 1),

                            false => f.clone(),
                        })
                        .collect();

                    (
                        fn_generics.clone(),
                        params.join(", "),
                        format!(": {variant_type}"),
                    )
                };
                // The ship artifact types the constructor as well, for a
                // Luau project that installs the package. The cast keeps
                // the tag a literal: the checker widens it to `string`.
                let value = format!(
                    "(setmetatable({{ tag = \"{vname}\", {} }}, {name}) :: any)",
                    fields.join(", ")
                );
                self.generate(
                    vs,
                    &format!(
                        "function {name}.{vname}{fn_generics}({plist}){ret} return {value} end"
                    ),
                );
                types.push(variant_type);
            }

            // An attribute line above the variant keeps its newline.
            self.blank_lines(vs, self.byte_start(v.name));
            cursor = ve;
        }

        let end_tok = self.toks[e.span.end as usize - 1];
        self.copy_gap_without_commas(cursor, end_tok.start);

        let mut test = format!("(type(v) == \"table\" and getmetatable(v) == {name})");

        for t in unit_tests {
            test.push_str(&format!(" or {t}"));
        }

        let export = if e.exported || self.ns_export || self.export_listed_types.contains(&name) {
            "export "
        } else {
            ""
        };
        // A variant with a payload prints as `Msg.Move(1, 2)`; a unit
        // variant is a string and prints as its name already. A slot
        // whose type is an enum with a unit variant names that enum, so
        // the payload prints `Tool(Kind.Axe)` and not `Tool("Axe")`.
        let mut printer = if self.options.definitions {
            String::new()
        } else {
            let std = self.std();
            let slots: Vec<String> = e
                .variants
                .iter()
                .filter_map(|v| {
                    let named: Vec<String> = v
                        .payload
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| {
                            let e = self.unit_enum_named(self.text_of(*t))?;

                            Some(format!("[{}] = {}", i + 1, luau_string(&e)))
                        })
                        .collect();

                    (!named.is_empty())
                        .then(|| format!("{} = {{ {} }}", self.text_of(v.name), named.join(", ")))
                })
                .collect();
            let slots = match slots.is_empty() {
                true => String::new(),

                false => format!(", {{ {} }}", slots.join(", ")),
            };

            format!(
                " {name}.__tostring = function(v) return {std}.show_variant({}, v{slots}) end",
                luau_string(&self.display_name(&name))
            )
        };

        // `@derive(Eq)` compares the tag and the payload slots; a unit
        // variant is a string and compares on its own. `Clone` copies a
        // payload variant with its metatable; `Debug` writes `debug`.
        let max_arity = e
            .variants
            .iter()
            .map(|v| v.payload.len())
            .max()
            .unwrap_or(0);
        let mut derived: HashSet<String> = HashSet::new();

        for a in &e.attributes {
            let Some(aname) = a.name else { continue };

            if self.text_of(aname) != "derive" {
                continue;
            }

            for arg in &a.args {
                let which = self.derive_name(arg);

                if self.text_of(arg.span()) == which {
                    self.check_std_name(arg.span(), &which);
                }

                // `Eq` and `PartialEq` write the same `__eq`.
                let key = if which == "PartialEq" { "Eq" } else { &which };

                if !derived.insert(key.to_string()) {
                    continue;
                }

                match which.as_str() {
                    "Eq" | "PartialEq" => {
                        let std = self.std();
                        let slots: Vec<String> = (1..=max_arity)
                            .map(|i| format!(" and {std}.deep_eq(a._{i}, b._{i})"))
                            .collect();
                        printer.push_str(&format!(
                            " {name}.__eq = function(a: any, b: any): boolean return a.tag == b.tag{} end",
                            slots.join("")
                        ));
                    }

                    "Clone" => {
                        printer.push_str(&format!(
                            " function {name}.clone(v: any): any return if type(v) == \"table\" then setmetatable(table.clone(v), {name}) else v end"
                        ));
                    }

                    // The printer above is every enum's `__tostring`;
                    // `Debug` adds the `debug` a derived struct has. A
                    // unit variant is a string, which has no metatable,
                    // so `debug` adds the enum's name to it: `Event.Quit`
                    // reads the way `Event.Scored(3)` does.
                    "Debug" => {
                        let head = luau_string(&format!("{}.", self.display_name(&name)));
                        printer.push_str(&format!(
                            " function {name}.debug(v: any): string return if type(v) == \"string\" then {head} .. v else tostring(v) end"
                        ));
                    }

                    // A derive that writes nothing must not pass in silence:
                    // a unit variant is a string, and a payload variant a
                    // plain tagged table.
                    other => {
                        let message = match other {
                            "Ord" => "`@derive(Ord)` has no meaning on an enum: a unit variant is a string, which compares by its text; compare the variants' order yourself".to_string(),

                            "Default" => "`@derive(Default)` has no meaning on an enum; name the variant a value starts as where you build it".to_string(),

                            "Serialize" | "Deserialize" => format!(
                                "`@derive({other})` has nothing to write on an enum: a unit variant is already a string, and a payload variant a plain table"
                            ),

                            _ => format!("unknown derive `{other}`"),
                        };
                        self.diagnose(arg.span(), &message);
                    }
                }
            }
        }

        // The attributes on the enum and on its variants, for
        // `Attributes.get(Enum, attr)` and `Attributes.variant`.
        let own = self.attr_table(&e.attributes);
        let variant_attrs: Vec<String> = e
            .variants
            .iter()
            .filter_map(|v| {
                let table = self.attr_table(&v.attributes);

                (table != "{}").then(|| format!("{} = {table}", self.text_of(v.name)))
            })
            .collect();

        if !self.options.definitions && (own != "{}" || !variant_attrs.is_empty()) {
            let std = self.std();
            let held = self.attrs_target(&name);
            printer.push_str(&format!(
                " {std}.attrs({held}, {{ own = {own}, variants = {{ {} }} }})",
                variant_attrs.join(", ")
            ));
        }

        printer.push_str(&self.wire_registration(&name));

        // An enum with no variant has no type to write: `type E = `
        // is not Luau, so the artifact says `never` and the report
        // names what the body wants.
        if e.variants.is_empty() {
            self.diagnose(e.name, "an `enum` needs at least one variant");
        }

        // `E.is` is the enum's type test, and a second variant of one
        // name would overwrite the first constructor.
        let mut seen: Vec<&str> = Vec::new();

        for v in &e.variants {
            let variant = self.text_of(v.name);

            if variant == "is" {
                self.diagnose(
                    v.name,
                    "a variant cannot be named `is`; the enum's type test `E.is(v)` takes that name",
                );
            } else if seen.contains(&variant) {
                let message = format!("`{variant}` is already a variant of this enum");
                self.diagnose(v.name, &message);
            }

            seen.push(variant);
        }

        let union = match types.is_empty() {
            true => "never".to_string(),

            false => types.join(" | "),
        };
        // The methods another file's `impl` writes, declared on the
        // class table so that file's `function {name}.m` adds no key.
        let foreign = self.foreign_impl_lines(&name);
        self.generate(
            end_tok.start,
            &format!(
                "function {name}.is(v) return {test} end{printer} {export}type {name}{alias_generics} = {union}{foreign}"
            ),
        );

        if e.exported {
            self.exports.push((name.clone(), name));
        }
    }

    /// An enum in a definitions file: the global type alone. The file
    /// runs nowhere, so no constructor table stands behind the type.
    fn enum_type_only(&mut self, e: &EnumDecl, name: &str, alias_generics: &str) {
        let mut types = Vec::new();

        for v in &e.variants {
            let vname = self.text_of(v.name).to_string();

            types.push(match &v.value {
                Some(value) => format!("typeof({})", self.render_to_string(value)),

                None if v.payload.is_empty() => format!("\"{vname}\""),

                None => {
                    let fields: Vec<String> = v
                        .payload
                        .iter()
                        .enumerate()
                        .map(|(i, t)| format!("_{}: {}", i + 1, self.copy_type_to_string(*t)))
                        .collect();

                    format!("{{ tag: \"{vname}\", {} }}", fields.join(", "))
                }
            });
        }

        if types.is_empty() {
            self.diagnose(e.name, "an `enum` needs at least one variant");
            types.push("never".to_string());
        }

        let start = self.byte_start(e.span);
        self.generate(
            start,
            &format!("export type {name}{alias_generics} = {}", types.join(" | ")),
        );
        self.blank_lines(start, self.byte_end(e.span));
    }

    /// The methods a generic enum's alias lists, `read m: typeof(Opt.m)`
    /// each: the impls of this file, the impls of other files, and the
    /// derived methods. `typeof` keeps the method's own generic list;
    /// a spelled `self: Opt<T>` names the alias inside itself, and the
    /// solver then finds no `T` for a call that takes an `Opt<T>`.
    fn enum_alias_methods(&self, name: &str, derived: Vec<String>) -> String {
        let mut names: Vec<String> = self
            .type_members
            .get(name)
            .into_iter()
            .flatten()
            .filter(|m| m.kind == "function" && m.shape.starts_with("(self"))
            .map(|m| m.name.clone())
            .collect();

        for e in &self.options.foreign_impls {
            if e.head().0 == name && !e.is_static {
                names.push(e.name.clone());
            }
        }

        names.extend(derived);
        names.sort();
        names.dedup();

        names
            .iter()
            .map(|m| format!(", read {m}: typeof({name}.{m})"))
            .collect()
    }

    pub(crate) fn renamed(&self, name: &str) -> Option<String> {
        self.renames
            .iter()
            .rev()
            .find_map(|m| m.get(name).cloned())
            .or_else(|| self.ns_member_name(name))
            .or_else(|| self.table_export(name))
    }

    /// `__exports.X` for an export that lives on the exports table, where
    /// no local of an inner scope shadows it.
    fn table_export(&self, name: &str) -> Option<String> {
        (self.table_exports.contains(name) && !self.is_local_since(self.top_scope + 1, name))
            .then(|| format!("{}.{name}", super::EXPORTS_TABLE))
    }

    /// The name a printer puts before a unit variant of type `ty`: the
    /// enum the type names, when that enum has a unit variant.
    pub(crate) fn unit_enum_named(&self, ty: &str) -> Option<String> {
        let e = self.enum_named(ty)?;

        self.enums
            .get(&e)?
            .iter()
            .any(|(_, n)| *n == 0)
            .then(|| self.display_name(&e))
    }

    /// Reports if a bare name is a unit variant of a known enum.
    /// Whether a bare pattern name is `None` of the std: no enum in
    /// scope owns a unit variant of that name, and no local holds it.
    pub(crate) fn std_none(&self, name: &str) -> bool {
        name == "None" && self.unit_variant_of(name).is_none() && !self.is_local(name)
    }

    pub(crate) fn unit_variant_of(&self, name: &str) -> Option<String> {
        self.enums
            .iter()
            .find(|(_, vs)| vs.iter().any(|(v, n)| v == name && *n == 0))
            .map(|(e, _)| e.clone())
    }

    /// The variant a pattern name spells, with the enum when a dotted
    /// path names one: `Kind.Big` answers `("Big", Some("Kind"))`, and
    /// the bare `Big` answers `("Big", None)` for the caller to find the
    /// enum by its variant.
    pub(crate) fn pattern_variant(&self, name: TokSpan) -> (String, Option<String>) {
        // A macro body travels as tokens joined by spaces, so a path
        // reaches here as `Choice . Yes`. No name holds a space, so the
        // join drops out again.
        let text: String = self.text_of(name).split_whitespace().collect();

        if !text.contains('.') {
            return (text, None);
        }

        match self.enum_of_path(&text) {
            Some((e, v)) => (v, Some(e)),

            None => {
                let last = text.rsplit('.').next().unwrap_or(&text);

                (last.to_string(), None)
            }
        }
    }

    /// The enum a scrutinee column names, when this file declares it.
    /// A variant pattern or a unit variant in any arm answers.
    pub(crate) fn column_enum(&self, arms: &[&[Pattern]], col: usize) -> Option<String> {
        for pats in arms {
            let Some(top) = pats.get(col) else { continue };
            let mut stack = vec![top];

            while let Some(p) = stack.pop() {
                // A bare name is a variant only when it carries nothing;
                // otherwise it binds the value under its own name.
                let (name, unit) = match p {
                    Pattern::Or(a, b, _) => {
                        stack.push(a);
                        stack.push(b);
                        continue;
                    }

                    // A dotted path names the enum itself, so no search
                    // over the variant names has to guess it.
                    Pattern::Variant { name, .. } => match self.pattern_variant(*name) {
                        (_, Some(e)) => return self.castable_enum(&e),

                        (v, None) => (v, false),
                    },

                    Pattern::Bind(name) => (self.text_of(*name).to_string(), true),

                    _ => continue,
                };
                let found = self
                    .enum_decls
                    .iter()
                    .find(|(_, vs)| vs.iter().any(|(v, n)| *v == name && (!unit || *n == 0)));

                if let Some((e, _)) = found {
                    return self.castable_enum(e);
                }
            }
        }

        None
    }

    /// The type name a scrutinee casts to. A generic enum's alias asks
    /// for arguments the arms do not spell, so the scrutinee keeps the
    /// type it has.
    pub(crate) fn castable_enum(&self, e: &str) -> Option<String> {
        let name = self.enum_type_name(e);
        // `Result` is the runtime's generic enum. The file binds no
        // table of that name, so it has no constructor to read.
        let generic =
            e == "Result" || self.generic_types.contains(e) || self.generic_types.contains(&name);

        (!generic).then_some(name)
    }

    /// The type name an enum writes. `enum_decls` keys an enum inside a
    /// namespace by its written path, `A.Kind`, but the emit renders the
    /// member under one flat name, `A_Kind`, and that is the only name
    /// Luau knows.
    pub(crate) fn enum_type_name(&self, name: &str) -> String {
        if !name.contains('.') {
            return name.to_string();
        }

        // `import * as Sh` binds the module, and `Sh.Shape` is a type
        // path Luau reads through it.
        if let Some((head, rest)) = name.split_once('.')
            && self.star_modules.contains(head)
        {
            return format!("{head}.{}", rest.replace('.', "_"));
        }

        self.ns_path_name(name)
            .unwrap_or_else(|| name.replace('.', "_"))
    }

    /// A fresh local for a match scrutinee in the check artifact, cast
    /// to the enum its arms name. `type(x) == "table"` reads a lone
    /// variant type wrong, and a value the code just built has one; read
    /// through the enum it narrows right. The ship artifact keeps the
    /// scrutinee as it is.
    ///
    /// A head with an alias takes no hoist: its locals live inside the
    /// closure `match_expr` writes, see `head_locals`.
    pub(crate) fn scrutinee_local(
        &mut self,
        value: Renderer<'s>,
        ename: &str,
        anchor: u32,
    ) -> String {
        self.bump_temp();
        let name = format!("_v{}", self.temp_next);
        let cast = self.render_side(|d| {
            d.generate(anchor, "(");
            d.r.append(value);
            d.generate(anchor, &format!(") :: {ename}"));
        });
        self.hoists.push(Hoist::Fresh {
            name: name.clone(),
            value: HoistValue::Rendered(cast),
            anchor,
        });

        name
    }

    /// The path each scrutinee reads through: a name or a temp, and in
    /// the check artifact a local typed as the enum the arms name.
    pub(crate) fn scrutinee_paths(
        &mut self,
        scrutinees: &[Expr],
        arms: &[&[Pattern]],
    ) -> Vec<String> {
        let mut paths = Vec::new();

        for (col, sc) in scrutinees.iter().enumerate() {
            let ename = if self.options.check {
                self.column_enum(arms, col)
            } else {
                None
            };

            match ename {
                Some(e) => {
                    let anchor = self.byte_start(sc.span());
                    let value = self.render_hoisted(|d| d.render_to_side(sc));
                    let path = self.scrutinee_local(value, &e, anchor);
                    paths.push(path);
                }

                None => {
                    let path = self.reusable(sc);
                    paths.push(path);
                }
            }
        }

        paths
    }

    /// `local a = x local b = y` for a match head, one local per
    /// scrutinee: the alias the head wrote, or a temp. The check
    /// artifact casts each value to the enum the arms name, the way
    /// `scrutinee_local` does. The caller opens the block that holds
    /// them, so an alias lives and dies with the match.
    fn head_locals(
        &mut self,
        anchor: u32,
        scrutinees: &[Expr],
        aliases: &[Option<TokSpan>],
        arms: &[&[Pattern]],
    ) -> Vec<String> {
        let mut paths = Vec::new();

        for (col, sc) in scrutinees.iter().enumerate() {
            let value = self.render_to_side(sc);
            let cast = self
                .options
                .check
                .then(|| self.column_enum(arms, col))
                .flatten();
            self.generate(anchor, " local ");

            // `match e as n with` names the local `n`. The name copies
            // from the source, so the editor maps it to the alias.
            match aliases.get(col).copied().flatten() {
                Some(alias) => {
                    self.copy_on_line(anchor, alias);
                    paths.push(self.text_of(alias).to_string());
                }

                None => {
                    self.bump_temp();
                    let index = self.temp_next;
                    self.generate(anchor, &format!("_m{index}"));
                    paths.push(format!("_m{index}"));
                }
            }

            self.generate(anchor, " = ");

            match cast {
                Some(e) => {
                    self.generate(anchor, "(");
                    self.r.append(value);
                    self.generate(anchor, &format!(") :: {e}"));
                }

                None => self.r.append(value),
            }
        }

        paths
    }

    /// The names a bind list declares, in order.
    fn bind_names(&self, binds: &[Bind]) -> Vec<String> {
        binds
            .iter()
            .map(|(n, ..)| self.text_of(*n).to_string())
            .collect()
    }

    /// Each bound name and the path it reads, for a rename pass.
    fn bind_map(&self, binds: &[Bind]) -> HashMap<String, String> {
        binds
            .iter()
            .map(|(n, p, _)| (self.text_of(*n).to_string(), p.clone()))
            .collect()
    }

    /// Writes `<keyword> a: T, b = x, y` at `anchor`; `keyword` carries
    /// the space the caller wants in front of it. A name on the
    /// anchor's line copies from the source, so the editor maps it to
    /// the pattern site. A name on another line, as in a let-else whose
    /// declaration follows the `end`, stays generated: a copied byte
    /// keeps its line. Nothing for an empty list.
    fn write_binds(&mut self, anchor: u32, keyword: &str, binds: &[Bind]) {
        if binds.is_empty() {
            return;
        }

        self.generate(anchor, &format!("{keyword} "));

        for (i, (name, _, ty)) in binds.iter().enumerate() {
            if i > 0 {
                self.generate(anchor, ", ");
            }

            self.copy_on_line(anchor, *name);

            if let Some(ty) = ty {
                self.generate(anchor, ": ");
                self.copy_on_line(anchor, *ty);
            }
        }

        let values: Vec<&str> = binds.iter().map(|(_, v, _)| v.as_str()).collect();
        self.generate(anchor, &format!(" = {}", values.join(", ")));
        self.r.end_stmt();
    }

    /// Copies a span when it sits on the anchor's line, and generates
    /// its text otherwise.
    pub(crate) fn copy_on_line(&mut self, anchor: u32, span: TokSpan) {
        if self.line_of(self.byte_start(span)) == self.line_of(anchor) {
            self.copy_span(span);
        } else {
            let text = self.text_of(span);
            self.generate(anchor, text);
        }
    }

    /// Compiles a pattern against an access path.
    pub(crate) fn compile_pattern(&mut self, p: &Pattern, path: &str, out: &mut Compiled) {
        self.compile_at(p, path, None, out);
    }

    /*
    A pattern under another one, in the check artifact.

    The checker reads a test on a nested path wrong. `v._1.tag == "Sword"`
    or `type(v._1) == "table"`, where the slot holds an enum, narrows `v`
    itself to `never`, and with it every name the arm binds. A cast of
    the path, `(v :: any)._1`, still narrows `v`. So a test below the top
    stands inside `(test :: boolean)`, which narrows nothing. It reads its
    path through `(v :: any)`, since nothing narrowed the levels above
    it. The test of the top narrows `v`, and a name one level down reads
    its path under that.

    A name further down takes `ty`, the type of the value at its path.
    Each level works it out from the level above: the constructor of an
    enum that is not generic gives it, and for anything else a function
    narrows a parameter of the parent's type. The checker narrows a
    parameter right, since it is a local.
    */
    fn compile_at(&mut self, p: &Pattern, path: &str, ty: Option<&str>, out: &mut Compiled) {
        let nested = self.options.check && path.contains(['.', '[']);
        let mute = |test: String| match nested {
            true => format!("(({test}) :: boolean)"),

            false => test,
        };
        let at = self.cast_root(path);

        match p {
            Pattern::Wildcard(_) => {}

            Pattern::Bind(name) if self.std_none(self.text_of(*name)) => {
                self.check_std_name(*name, "None");
                let std = self.std();
                out.tests.push(mute(format!("{at} == {std}.None")));
            }

            Pattern::Bind(name) => {
                let n = self.text_of(*name).to_string();

                match self.unit_variant_of(&n) {
                    // The check artifact reads a generic enum's unit
                    // variant as a tagged table; the tag test narrows
                    // the union the way a payload test does.
                    Some(e) if self.options.check && self.castable_enum(&e).is_none() => {
                        out.tests.push(mute(variant_test(&at, &n)));
                    }

                    Some(_) => out.tests.push(mute(format!("{at} == \"{n}\""))),

                    None => {
                        let value = match ty {
                            Some(t) => format!("({at} :: {t})"),

                            None => path.to_string(),
                        };
                        out.binds.push((*name, value, None));
                    }
                }
            }

            // `1..10` and `1..=10`: the parser hands a range over as a
            // literal of the two numbers under the operator.
            Pattern::Literal(e) if matches!(&**e, Expr::Binary { op, .. } if matches!(self.text_of(*op), ".." | "..=")) =>
            {
                let Expr::Binary { op, lhs, rhs, .. } = &**e else {
                    unreachable!("matched above");
                };

                if !self.options.fflags.on(&crate::fflags::RANGE_PATTERN_SYNTAX) {
                    let report = format!(
                        "a range pattern is not final; set `{} = true` under `[fflags]` in alloy.toml to use it",
                        crate::fflags::RANGE_PATTERN_SYNTAX.name
                    );
                    let known = self
                        .diagnostics
                        .iter()
                        .any(|d| d.start == self.byte_start(*op) && d.message == report);

                    if !known {
                        self.diagnose(*op, &report);
                    }
                }

                let below = match self.text_of(*op) {
                    "..=" => "<=",

                    _ => "<",
                };
                let (low, high) = (self.render_to_string(lhs), self.render_to_string(rhs));
                out.tests.push(mute(format!(
                    "(type({at}) == \"number\" and {at} >= {low} and {at} {below} {high})"
                )));
            }

            Pattern::Literal(e) => {
                let lit = self.render_to_string(e);
                out.tests.push(mute(format!("{at} == {lit}")));
            }

            Pattern::Path(span) => {
                // `Kind.A` inside the namespace that declares `Kind`
                // renders under the namespace's name, `Geo_Kind.A`.
                let written: String = self.text_of(*span).split_whitespace().collect();
                let text = match written
                    .split_once('.')
                    .and_then(|(head, v)| Some((self.ns_member_name(head)?, v)))
                {
                    Some((e, v)) => format!("{e}.{v}"),

                    None => written.clone(),
                };
                out.tests.push(mute(format!("{at} == {text}")));
            }

            Pattern::Variant { name, args, .. } => {
                let (vname, _) = self.pattern_variant(*name);
                out.tests.push(mute(variant_test(&at, &vname)));
                let own = variant_test("_x", &vname);

                for (i, a) in args.iter().enumerate() {
                    let seg = format!("._{}", i + 1);
                    let known = self.payload_type(*name, args.len(), i + 1);
                    let sub_ty = self.child_type(path, ty, &own, &seg, known);
                    self.compile_at(a, &format!("{path}{seg}"), sub_ty.as_deref(), out);
                }
            }

            Pattern::Struct { name, fields, .. } => {
                let test = |d: &Self, at: &str| match name {
                    Some(n) => format!(
                        "getmetatable({}) == {}",
                        d.any_cast(at),
                        d.struct_pattern_name(*n)
                    ),

                    None => format!("type({at}) == \"table\""),
                };
                out.tests.push(mute(test(self, &at)));
                let own = test(self, "_x");

                for FieldPattern { field, pattern } in fields {
                    let seg = format!(".{}", self.text_of(*field));
                    let sub = format!("{path}{seg}");
                    let sub_ty = self.child_type(path, ty, &own, &seg, None);

                    match pattern {
                        Some(sub_pat) => self.compile_at(sub_pat, &sub, sub_ty.as_deref(), out),

                        None => {
                            let value = match &sub_ty {
                                Some(t) => format!("({} :: {t})", self.cast_root(&sub)),

                                None => sub,
                            };
                            out.binds.push((*field, value, None));
                        }
                    }
                }
            }

            Pattern::Array { items, rest, .. } => {
                let op = if rest.is_some() { ">=" } else { "==" };
                let n = items.len();
                let test = |at: &str| format!("type({at}) == \"table\" and #{at} {op} {n}");
                out.tests.push(mute(test(&at)));
                let own = test("_x");

                for (i, item) in items.iter().enumerate() {
                    let seg = format!("[{}]", i + 1);
                    let sub_ty = self.child_type(path, ty, &own, &seg, None);
                    self.compile_at(item, &format!("{path}{seg}"), sub_ty.as_deref(), out);
                }

                if let Some(r) = rest {
                    let std = self.std();
                    let list = match self.child_type(path, ty, &own, "", None) {
                        Some(t) => format!("({at} :: {t})"),

                        None => path.to_string(),
                    };
                    out.binds
                        .push((*r, format!("{std}.Array.slice({list}, {})", n + 1), None));
                }
            }

            Pattern::Or(a, b, span) => {
                let mut ca = Compiled::default();
                let mut cb = Compiled::default();
                self.compile_at(a, path, ty, &mut ca);
                self.compile_at(b, path, ty, &mut cb);
                let ta = self.cast_tests(&join_tests(&ca.tests), path);
                let tb = self.cast_tests(&join_tests(&cb.tests), path);
                out.tests.push(format!("(({ta}) or ({tb}))"));

                if self.bind_names(&ca.binds) != self.bind_names(&cb.binds) {
                    self.diagnose(
                        *span,
                        "both sides of an `or` pattern must bind the same names",
                    );
                }

                for (n, pa, _) in &ca.binds {
                    let pb = cb
                        .binds
                        .iter()
                        .find(|(m, ..)| self.text_of(*m) == self.text_of(*n))
                        .map(|(_, p, _)| p.clone())
                        .unwrap_or_else(|| pa.clone());
                    // The checker refines each side by its own tag and
                    // cannot pick one across the `or`; the check artifact
                    // reads the payload untyped. A value that carries a
                    // cast of its own keeps it.
                    let cast = |v: &str| match v.starts_with('(') {
                        true => v.to_string(),

                        false => self.cast_root(v),
                    };
                    let (pa, pb) = (cast(pa), cast(&pb));
                    out.binds
                        .push((*n, format!("(if {ta} then {pa} else {pb})"), None));
                }
            }
        }
    }

    /// The type of the value at `path{seg}` in the check artifact, for a
    /// pattern under the one at `path`. `None` when `path` is the top:
    /// its own test narrows it, so a child reads its path as it is.
    /// `known` is the type a constructor gives. Without one, a function
    /// narrows a parameter `_x` of the parent's type by `test`.
    fn child_type(
        &self,
        path: &str,
        ty: Option<&str>,
        test: &str,
        seg: &str,
        known: Option<String>,
    ) -> Option<String> {
        if !self.options.check || !path.contains(['.', '[']) {
            return None;
        }

        Some(known.unwrap_or_else(|| {
            let parent = ty.map_or_else(|| format!("typeof({path})"), str::to_string);

            format!(
                "typeof((function(_x: {parent}) if {test} then return _x{seg} end return error(\"\") end)(nil :: any))"
            )
        }))
    }

    /// Whether a name stands for something here: a local, an import, a
    /// namespace, or an enum.
    fn names_a_value(&self, name: &str) -> bool {
        self.is_local(name)
            || self.imported_names.contains(name)
            || self.star_modules.contains(name)
            || self.std_namespaces.contains_key(name)
            || self.namespaces.contains_key(name)
            || self.enums.contains_key(name)
    }

    /// The enum that payload slot `slot` of a variant pattern holds, by
    /// the type the declaration writes there: `Tool(Kind, number)` holds
    /// `Kind` at slot 0. `within` is the enum of the pattern's own place,
    /// when that is known. `None` when no one enum owns the variant, or
    /// the slot's type is no enum here.
    pub(crate) fn slot_enum(
        &self,
        name: TokSpan,
        within: Option<&str>,
        slot: usize,
    ) -> Option<String> {
        let (vname, path_enum) = self.pattern_variant(name);
        let owner = match path_enum {
            Some(e) => e,

            None => {
                let mut owners = self.enums.iter().filter(|(e, vs)| {
                    within.is_none_or(|w| w == e.as_str()) && vs.iter().any(|(v, _)| *v == vname)
                });
                let (e, _) = owners.next()?;

                if owners.next().is_some() {
                    return None;
                }

                e.clone()
            }
        };
        let payloads = match self.enum_payloads.get(&owner) {
            Some(vs) => vs,

            None => &self.imported_type(&owner)?.variants,
        };
        let (_, types) = payloads.iter().find(|(v, _)| *v == vname)?;

        self.enum_named(types.get(slot)?)
    }

    /// The enum a match head's type names, when the file says: a name
    /// with an annotation, or `self` in an enum's impl.
    fn scrutinee_enum(&self, head: &Expr) -> Option<String> {
        match head {
            Expr::Paren { inner, .. } => self.scrutinee_enum(inner),

            Expr::Name(n) if self.text_of(*n) == "self" => {
                self.enum_named(self.impl_target.as_deref()?)
            }

            Expr::Name(n) => self.enum_named(self.binding_types.get(self.text_of(*n))?),

            _ => None,
        }
    }

    /// The type of one payload slot of a variant pattern, read off the
    /// constructor: `typeof(Item.Sword(nil :: any)._1)`. `None` when no
    /// one enum owns the variant, or the enum is generic.
    fn payload_type(&self, name: TokSpan, arity: usize, slot: usize) -> Option<String> {
        let (vname, path_enum) = self.pattern_variant(name);
        let mut owners = self.enums.iter().filter(|(e, vs)| {
            path_enum.as_ref().is_none_or(|p| p == *e)
                && vs.iter().any(|(v, n)| *v == vname && *n == arity)
        });
        let (e, _) = owners.next()?;

        if owners.next().is_some() {
            return None;
        }

        let ty = self.castable_enum(e)?;
        // An `import type` binds no table to call the constructor on.
        let head = ty.split('.').next().unwrap_or(&ty);

        if self.imported_types.get(head) == Some(&false) {
            return None;
        }

        let args = vec!["nil :: any"; arity].join(", ");

        Some(format!("typeof({ty}.{vname}({args})._{slot})"))
    }

    /// The test text for several patterns against several paths, plus a
    /// guard rendered with the bindings substituted.
    pub(crate) fn arm_test(
        &mut self,
        patterns: &[Pattern],
        paths: &[String],
        guard: Option<&Expr>,
    ) -> (String, Compiled) {
        let mut c = Compiled::default();

        for (p, path) in patterns.iter().zip(paths) {
            self.compile_pattern(p, path, &mut c);
        }

        let mut test = join_tests(&c.tests);

        if let Some(g) = guard {
            let map = self.bind_map(&c.binds);
            self.renames.push(map);
            // The guard runs only when the patterns match.
            let text = self.render_lazy(g);
            self.renames.pop();
            test = if test == "true" {
                format!("({text})")
            } else {
                format!("{test} and ({text})")
            };
        }

        (test, c)
    }

    /// Checks the variant patterns of a match against the enum they name.
    ///
    /// A pattern whose variant belongs to a known enum must bind the
    /// payload the variant carries. A name no enum owns is a missing
    /// variant of the enum its place holds: the payload type of a slot,
    /// or at the top the enum the other arms name or the head's type.
    ///
    /// `if local`, `while local`, and `local P = e` check one pattern the
    /// same way, with `in_match` false. Their advice names no `case`.
    pub(crate) fn check_variant_patterns(
        &mut self,
        arms: &[&[Pattern]],
        scrutinees: &[Expr],
        in_match: bool,
    ) -> bool {
        let mut reported = false;
        // Each variant name, with the payload count the pattern binds,
        // the column of a name at the top, and the enum of a payload slot.
        let mut flat: Vec<(TokSpan, usize, Option<usize>, Option<String>)> = Vec::new();
        let mut paths: Vec<TokSpan> = Vec::new();

        for pats in arms {
            let mut stack: Vec<(&Pattern, Option<usize>, Option<String>)> = pats
                .iter()
                .enumerate()
                .map(|(col, p)| (p, Some(col), None))
                .collect();

            while let Some((p, col, slot)) = stack.pop() {
                match p {
                    Pattern::Or(a, b, _) => {
                        stack.push((a, col, slot.clone()));
                        stack.push((b, col, slot));
                    }

                    Pattern::Variant { name, args, .. } => {
                        for (i, a) in args.iter().enumerate() {
                            let inner = self.slot_enum(*name, slot.as_deref(), i);
                            stack.push((a, None, inner));
                        }

                        flat.push((*name, args.len(), col, slot));
                    }

                    Pattern::Path(span) => paths.push(*span),

                    // `case Lobby then` writes a unit variant as a bare
                    // name, which the parser reads as a binding. A
                    // capital says the author meant a variant, so a name
                    // no enum owns is a typo, not a catch-all.
                    Pattern::Bind(name)
                        if is_variant_name(self.text_of(*name))
                            && !self.std_none(self.text_of(*name)) =>
                    {
                        flat.push((*name, 0, col, slot));
                    }

                    // `case target then` with `target` in scope binds a
                    // new name over it, and the arm takes every value.
                    // `if local Some(v) = v` rebinds on purpose.
                    Pattern::Bind(name) if in_match && self.is_local(self.text_of(*name)) => {
                        let text = self.text_of(*name).to_string();
                        let tok = self.toks[name.start as usize];
                        self.lints.push(Lint {
                            name: "pattern_shadows_local",
                            start: tok.start,
                            end: tok.end,
                            message: format!(
                                "`{text}` is a local in scope, and this pattern binds a new `{text}` that takes every value; to compare, write `case v where v == {text}`, and to bind, pick another name"
                            ),
                            fix: None,
                        });
                    }

                    _ => {}
                }
            }
        }

        // `case R.Aa`: a dotted path into a declared enum that names no
        // variant compares with a nil field and never holds.
        for span in paths {
            let text = self.text_of(span).to_string();

            if let Some((e, v)) = self.enum_of_path(&text)
                && let Some(vs) = self.enums.get(&e)
                && !vs.iter().any(|(n, _)| *n == v)
            {
                let names: Vec<&str> = vs.iter().map(|(n, _)| n.as_str()).collect();
                let message = format!(
                    "`{}` has no variant `{v}`; its variants are {}",
                    self.display_name(&e),
                    list_names(&names)
                );
                self.diagnose(span, &message);
                reported = true;
            }
        }

        // The enum of each column: the first variant name at the top that
        // a declared enum owns, or else the enum the head's type names. A
        // name none owns is then a variant that enum lacks. A name in a
        // payload slot answers to the slot's type instead.
        let owners: Vec<Option<String>> = (0..scrutinees.len().max(1))
            .map(|c| {
                flat.iter()
                    .filter(|(_, _, col, _)| *col == Some(c))
                    .find_map(|(name, ..)| {
                        let (vname, path_enum) = self.pattern_variant(*name);

                        path_enum.or_else(|| {
                            self.enums
                                .iter()
                                .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                                .map(|(e, _)| e.clone())
                        })
                    })
                    .or_else(|| scrutinees.get(c).and_then(|s| self.scrutinee_enum(s)))
            })
            .collect();

        for (name, binds, col, slot) in flat {
            let owner = match col {
                Some(c) => owners.get(c).cloned().flatten(),

                None => slot,
            };
            let (vname, path_enum) = self.pattern_variant(name);

            // `Itme.Sword(d)`: the head of the path names nothing in
            // scope. The report names the head, not the enum of the match.
            let text: String = self.text_of(name).split_whitespace().collect();

            if path_enum.is_none()
                && let Some((head, _)) = text.rsplit_once('.')
                && !self.names_a_value(head.split('.').next().unwrap_or(head))
            {
                let owners: Vec<&String> = self
                    .enums
                    .iter()
                    .filter(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                    .map(|(e, _)| e)
                    .collect();
                let owner = match owners.as_slice() {
                    [e] => format!("; `{}` has the variant `{vname}`", self.display_name(e)),

                    _ => String::new(),
                };
                let message = format!("`{head}` is not an enum in scope{owner}");
                self.diagnose(name, &message);
                reported = true;

                continue;
            }

            let found = self
                .enums
                .iter()
                .filter(|(e, _)| path_enum.as_ref().is_none_or(|p| p == *e))
                .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                .map(|(e, vs)| {
                    (
                        e.clone(),
                        vs.iter()
                            .find(|(v, _)| *v == vname)
                            .map(|(_, n)| *n)
                            .unwrap_or(0),
                    )
                });

            match found {
                Some((_, arity)) if arity != binds => {
                    let message = format!(
                        "the variant `{vname}` carries {}, the arm binds {binds}",
                        if arity == 1 {
                            "1 value".to_string()
                        } else {
                            format!("{arity} values")
                        }
                    );
                    self.diagnose(name, &message);
                    reported = true;
                }

                Some(_) => {}

                None => {
                    if let Some(e) = &owner
                        && let Some(vs) = self.enum_decls.get(e)
                    {
                        let names: Vec<&str> = vs.iter().map(|(v, _)| v.as_str()).collect();
                        let message = format!(
                            "`{}` has no variant `{vname}`; its variants are {}",
                            self.display_name(e),
                            list_names(&names)
                        );
                        self.diagnose(name, &message);
                        reported = true;
                    } else if binds == 0 {
                        // `case MAX then` reads as a comparison and binds a
                        // new `MAX` that takes every value, so a `default`
                        // below it never runs and nothing says so. A
                        // binding starts lowercase or with `_`, so any
                        // other capital is a variant this file cannot see.
                        let guard = match in_match {
                            true => format!(", or compare in a guard: `case n where n == {vname}`"),

                            false => String::new(),
                        };
                        let message = if self.is_local(&vname) && in_match {
                            format!(
                                "`{vname}` names a value, and a bare name in a pattern binds a new one, so this arm takes every value; compare in a guard: `case n where n == {vname}`"
                            )
                        } else if self.is_local(&vname) {
                            format!(
                                "`{vname}` names a value, and a bare name in a pattern binds a new one that takes every value; bind a lowercase name"
                            )
                        } else if is_screaming(&vname) {
                            format!(
                                "`{vname}` is written as a constant's name, and a bare name in a pattern binds a new one that takes every value; bind a lowercase name{guard}"
                            )
                        } else {
                            format!(
                                "`{vname}` is no variant of an enum in scope, and a bare name in a pattern binds a new one that takes every value; import the enum that declares it, or bind a name that starts lowercase"
                            )
                        };
                        self.diagnose(name, &message);
                        reported = true;
                    }
                }
            }
        }

        reported
    }

    /// Whether the arms cover every member of the head's string union.
    /// The union comes from annotation text, so the value can be wider
    /// at run time. The emit for a covered match raises on such a
    /// value, and `unreachable_default` does not read this answer.
    pub(crate) fn covers_union(gaps: &Option<(String, Vec<String>)>) -> bool {
        gaps.as_ref().is_some_and(|(_, left)| left.is_empty())
    }

    /// Checks single-level exhaustiveness over a known enum.
    pub(crate) fn match_is_exhaustive(&self, arms: &[&[Pattern]], guards: &[bool]) -> bool {
        // One scrutinee; a guarded arm proves nothing.
        let mut column: Vec<&Pattern> = Vec::new();

        for (pats, guarded) in arms.iter().zip(guards) {
            let [p] = pats else {
                return false;
            };

            if !*guarded {
                column.push(p);
            }
        }

        self.column_covers(&column)
    }

    /// The lints on a `default` arm: one that cannot run, and one with
    /// nothing in it. The arm is the `default` token after the arms.
    pub(crate) fn default_lints(
        &mut self,
        span: TokSpan,
        arms_end: u32,
        exhaustive: bool,
        empty: bool,
    ) {
        let at = (arms_end as usize..span.end as usize)
            .find(|&i| self.text_of(TokSpan::new(i, i + 1)) == "default")
            .map(|i| self.toks[i])
            .unwrap_or(self.toks[span.start as usize]);

        if exhaustive {
            self.lints.push(Lint {
                name: "unreachable_default",
                start: at.start,
                end: at.end,
                message: "this `default` never runs: the arms cover every variant; delete it so a new variant is a missing arm, not a silent fallback".to_string(),
                fix: None,
            });
        }

        if empty {
            self.lints.push(Lint {
                name: "empty_default",
                start: at.start,
                end: at.end,
                message: "this `default` is empty and swallows every variant without an arm; name them, or write the fallback".to_string(),
                fix: None,
            });
        }
    }

    /// Reports a guard written with `and`; the fix writes `where`.
    fn guard_lints<'e>(&mut self, guards: impl Iterator<Item = &'e Expr>) {
        for g in guards {
            let Some(k) = (g.span().start as usize).checked_sub(1) else {
                continue;
            };
            let tok = self.toks[k];

            if self.text_of(TokSpan::new(k, k + 1)) == "and" {
                self.lints.push(Lint {
                    name: "match_guard_and",
                    start: tok.start,
                    end: tok.end,
                    message:
                        "a match guard takes `where`, as a `for` filter does: `case n where n > 5`"
                            .to_string(),
                    fix: Some(crate::lint::Fix::new(self.src, tok.start, tok.end, "where")),
                });
            }
        }
    }

    /// Reports a head alias that no arm, guard, or `default` reads, as
    /// `unused_variable`. The fix drops the ` as name` from the head.
    fn alias_lints(&mut self, span: TokSpan, aliases: &[Option<TokSpan>]) {
        for alias in aliases.iter().flatten() {
            let name = self.text_of(*alias);

            let read =
                (alias.end as usize..span.end as usize).any(|k| self.reads_name(k, name, false));

            if name.starts_with('_') || read {
                continue;
            }

            // The scrutinee ends right before `as`, so the fix takes
            // the space, the keyword, and the name with it.
            let from = self.toks[alias.start as usize - 2].end;
            let to = self.byte_end(*alias);
            self.lints.push(Lint {
                name: "unused_variable",
                start: self.byte_start(*alias),
                end: to,
                message: format!(
                    "`{name}` is never read; prefix it with `_` or drop the `as {name}`"
                ),
                fix: Some(crate::lint::Fix::new(self.src, from, to, "")),
            });
        }
    }

    /// The diagnostic for a match that is not exhaustive: the members
    /// of the head's string union with no arm, or else the enum report.
    fn gaps_message(&self, gaps: &Option<(String, Vec<String>)>, arms: &[&[Pattern]]) -> String {
        match gaps {
            Some((ty, left)) => no_arm_message(ty, left),

            None => self.not_exhaustive_message(arms),
        }
    }

    /// The diagnostic for a match with no `default` that leaves values
    /// out. When the arms name variants of one enum, the message lists the
    /// variants with no arm.
    pub(crate) fn not_exhaustive_message(&self, arms: &[&[Pattern]]) -> String {
        let generic = "this match is not exhaustive; add a `default` arm".to_string();
        let mut named: Vec<String> = Vec::new();
        let mut enum_name: Option<String> = None;

        for pats in arms {
            let mut stack: Vec<&Pattern> = pats.iter().collect();

            while let Some(p) = stack.pop() {
                match p {
                    Pattern::Or(a, b, _) => {
                        stack.push(a);
                        stack.push(b);
                    }

                    Pattern::Bind(n) => {
                        let name = self.text_of(*n).to_string();

                        if let Some(e) = self.unit_variant_of(&name) {
                            enum_name.get_or_insert(e);
                            named.push(name);
                        }
                    }

                    Pattern::Path(span) => {
                        let text = self.text_of(*span).to_string();

                        if let Some((e, v)) = self.enum_of_path(&text) {
                            enum_name.get_or_insert(e);
                            named.push(v);
                        }
                    }

                    // `case "Red"` matches a unit variant: the emit
                    // compares the same string.
                    Pattern::Literal(v) => {
                        if let Expr::String(span) = v.as_ref() {
                            let text = self.text_of(*span);
                            let name = text.trim_matches(|c| c == '"' || c == '\'').to_string();

                            if let Some(e) = self.unit_variant_of(&name) {
                                enum_name.get_or_insert(e);
                                named.push(name);
                            }
                        }
                    }

                    Pattern::Variant { name, .. } => {
                        let (vname, path_enum) = self.pattern_variant(*name);
                        let owner = path_enum.or_else(|| {
                            self.enums
                                .iter()
                                .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                                .map(|(e, _)| e.clone())
                        });

                        if let Some(e) = owner {
                            enum_name.get_or_insert(e);
                            named.push(vname);
                        }
                    }

                    _ => {}
                }
            }
        }

        let Some(e) = enum_name else {
            return generic;
        };
        let mut missing: Vec<String> = self.enums[&e]
            .iter()
            .filter(|(v, _)| !named.contains(v))
            .map(|(v, _)| v.clone())
            .collect();

        // Every variant has an arm, so what is left out sits in a
        // payload: `Some(Err(_))`. The path names it.
        if missing.is_empty() {
            let column: Vec<&Pattern> = arms
                .iter()
                .filter_map(|pats| match pats {
                    [p] => Some(p),

                    _ => None,
                })
                .collect();

            if column.len() != arms.len() {
                return generic;
            }

            match self.uncovered_case(&column) {
                Some(path) => missing.push(path),

                None => return generic,
            }
        }

        // The reader knows `Geo_Kind` as `Geo.Kind`.
        no_arm_message(&self.display_name(&e), &missing)
    }

    /// The string union that the type of a match head names, as the
    /// annotation writes the type, with each member: `"idle"` for a
    /// literal and `nil` for an optional type. `None` when the head is
    /// not a plain name, or when the text of this file does not give
    /// the name one annotation that is such a union.
    fn scrutinee_union(&self, head: &Expr) -> Option<(String, Vec<String>)> {
        if !self.options.fflags.on(&crate::fflags::STRING_UNION_MATCH) {
            return None;
        }

        match head {
            Expr::Paren { inner, .. } => self.scrutinee_union(inner),

            Expr::Name(n) => {
                let name = self.text_of(*n);

                // A match expression substitutes its bindings and adds
                // none to the scopes, so `renames` holds them.
                if !self.is_local(name)
                    || self.untyped_names.contains(name)
                    || self.renames.iter().any(|m| m.contains_key(name))
                {
                    return None;
                }

                let ty = self.binding_types.get(name)?;
                let toks = alloy_syntax::lexer::lex(ty).ok()?.toks;
                let (members, end) = self.string_union(ty, &toks, 0, 0)?;

                (end == toks.len()).then(|| (ty.clone(), members))
            }

            _ => None,
        }
    }

    /// The members of the string union that starts at token `from`,
    /// and the token after it. A name in the union is a `type` alias
    /// of this file, and its members take its place.
    fn string_union(
        &self,
        src: &str,
        toks: &[Tok],
        from: usize,
        depth: u8,
    ) -> Option<(Vec<String>, usize)> {
        let text = |i: usize| toks.get(i).map(|t| t.text(src));
        let mut members: Vec<String> = Vec::new();
        // Luau accepts a `|` before the first member.
        let mut at = from + usize::from(text(from) == Some("|"));

        loop {
            let tok = toks.get(at)?;

            match tok.kind {
                TokKind::Str {
                    inner_start,
                    inner_end,
                } => members.push(format!(
                    "\"{}\"",
                    &src[inner_start as usize..inner_end as usize]
                )),

                TokKind::Ident if tok.text(src) == "nil" => members.push("nil".to_string()),

                TokKind::Ident => members.extend(self.alias_union(tok.text(src), depth)?),

                _ => return None,
            }

            at += 1;

            if text(at) == Some("?") {
                members.push("nil".to_string());
                at += 1;
            }

            if text(at) != Some("|") {
                return Some((members, at));
            }

            at += 1;
        }
    }

    /// The members of a `type` alias of this file whose body is a
    /// string union. `None` for an alias that the file does not declare
    /// one time, that takes type parameters, or that has another body.
    fn alias_union(&self, name: &str, depth: u8) -> Option<Vec<String>> {
        // An alias that names itself has no end.
        if depth > 8 {
            return None;
        }

        let text = |i: usize| self.toks.get(i).map(|t| t.text(self.src));
        let mut heads = (0..self.toks.len()).filter(|&i| {
            text(i) == Some("type") && text(i + 1) == Some(name) && text(i + 2) == Some("=")
        });
        let head = heads.next()?;

        if heads.next().is_some() {
            return None;
        }

        let (members, end) = self.string_union(self.src, self.toks, head + 3, depth + 1)?;

        // These tokens continue the type: `"a" & T`, `M.T`, `T<U>`, `T[]`.
        (!matches!(text(end), Some("&" | "." | "<" | "["))).then_some(members)
    }

    /// The members of the head's string union that no arm covers, with
    /// the type as the annotation writes it. An arm covers a member
    /// when it has no guard and compares with that literal. `None` when
    /// the head has no such type, or an arm holds another pattern.
    pub(crate) fn union_gaps(
        &self,
        scrutinees: &[Expr],
        arms: &[&[Pattern]],
        guards: &[bool],
    ) -> Option<(String, Vec<String>)> {
        let [head] = scrutinees else {
            return None;
        };
        let (ty, mut left) = self.scrutinee_union(head)?;

        for (pats, guarded) in arms.iter().zip(guards) {
            if *guarded {
                continue;
            }

            let [p] = pats else {
                return None;
            };

            for q in or_sides(p) {
                let covered = match q {
                    Pattern::Literal(v) => match v.as_ref() {
                        Expr::String(s) => match self.toks[s.start as usize].kind {
                            TokKind::Str {
                                inner_start,
                                inner_end,
                            } => format!(
                                "\"{}\"",
                                &self.src[inner_start as usize..inner_end as usize]
                            ),

                            _ => continue,
                        },

                        Expr::Nil(_) => "nil".to_string(),

                        _ => continue,
                    },

                    _ => return None,
                };

                left.retain(|m| *m != covered);
            }
        }

        // `"a" | "a"` and `T? | nil` write one member two times.
        let mut seen = HashSet::new();
        left.retain(|m| seen.insert(m.clone()));

        Some((ty, left))
    }

    /// The path of one case the arms leave out, `Some(Err(_))`, read
    /// off a column of patterns over one value. `None` when the column
    /// covers, or when no path names what is left.
    fn uncovered_case(&self, column: &[&Pattern]) -> Option<String> {
        let mut flat: Vec<&Pattern> = Vec::new();
        let mut stack: Vec<&Pattern> = column.to_vec();

        while let Some(q) = stack.pop() {
            match q {
                Pattern::Or(a, b, _) => {
                    stack.push(a);
                    stack.push(b);
                }

                other => flat.push(other),
            }
        }

        let mut enum_name: Option<String> = None;
        // Variant name -> the payload rows seen for it.
        let mut rows: Vec<(String, Vec<&Pattern>)> = Vec::new();

        for p in flat {
            match p {
                Pattern::Wildcard(_) => return None,

                Pattern::Bind(n) => {
                    let name = self.text_of(*n).to_string();
                    let e = self.unit_variant_of(&name)?;
                    enum_name.get_or_insert(e);
                    rows.push((name, Vec::new()));
                }

                Pattern::Path(span) => {
                    let text = self.text_of(*span).to_string();
                    let (e, v) = self.enum_of_path(&text)?;
                    enum_name.get_or_insert(e);
                    rows.push((v, Vec::new()));
                }

                Pattern::Variant { name, args, .. } => {
                    let (vname, path_enum) = self.pattern_variant(*name);
                    let owner = path_enum.or_else(|| {
                        self.enums
                            .iter()
                            .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                            .map(|(e, _)| e.clone())
                    })?;
                    enum_name.get_or_insert(owner);
                    rows.push((vname, args.iter().collect()));
                }

                _ => return None,
            }
        }

        let e = enum_name?;

        for (v, arity) in self.enums.get(&e)? {
            let payloads: Vec<&Vec<&Pattern>> = rows
                .iter()
                .filter(|(n, _)| n == v)
                .map(|(_, args)| args)
                .collect();

            if payloads.is_empty() {
                return Some(match arity {
                    0 => v.clone(),

                    n => format!("{v}({})", vec!["_"; *n].join(", ")),
                });
            }

            if *arity == 0 || self.payloads_cover(&payloads, *arity) {
                continue;
            }

            // The field that refutes: every other one binds in each row,
            // so its own column says what is left out.
            for j in 0..*arity {
                let others_bind = payloads.iter().all(|r| {
                    r.iter()
                        .enumerate()
                        .all(|(i, p)| i == j || self.irrefutable(p))
                });

                if !others_bind {
                    continue;
                }

                let inner: Vec<&Pattern> =
                    payloads.iter().filter_map(|r| r.get(j).copied()).collect();

                if let Some(path) = self.uncovered_case(&inner) {
                    let args: Vec<String> = (0..*arity)
                        .map(|i| match i == j {
                            true => path.clone(),

                            false => "_".to_string(),
                        })
                        .collect();

                    return Some(format!("{v}({})", args.join(", ")));
                }
            }

            return None;
        }

        None
    }

    /// Reports if a set of patterns over one value leaves no value out.
    ///
    /// An irrefutable pattern covers everything. Enum variants cover their
    /// enum when every variant appears with covering payloads. Array
    /// patterns cover when an open pattern at length k comes with every
    /// exact length below k.
    pub(crate) fn column_covers(&self, column: &[&Pattern]) -> bool {
        // Flatten `a or b` into two rows.
        let mut flat: Vec<&Pattern> = Vec::new();

        for p in column {
            let mut stack: Vec<&Pattern> = vec![p];

            while let Some(q) = stack.pop() {
                match q {
                    Pattern::Or(a, b, _) => {
                        stack.push(a.as_ref());
                        stack.push(b.as_ref());
                    }

                    other => flat.push(other),
                }
            }
        }

        let mut enum_name: Option<String> = None;
        // Variant name -> the payload rows seen for it.
        let mut rows: Vec<(String, Vec<&Pattern>)> = Vec::new();
        let mut exact_lengths: HashSet<usize> = HashSet::new();
        let mut open_from: Option<usize> = None;

        for p in flat {
            match p {
                Pattern::Wildcard(_) => return true,

                Pattern::Bind(n) => {
                    let name = self.text_of(*n).to_string();

                    match self.unit_variant_of(&name) {
                        Some(e) => {
                            enum_name.get_or_insert(e);
                            rows.push((name, Vec::new()));
                        }

                        // A capitalised name no enum owns is a misspelt
                        // variant, not a catch-all. Counting it as one
                        // would let `unreachable_default` claim the arms
                        // cover the enum.
                        None if is_variant_name(&name) => return false,

                        None => return true,
                    }
                }

                Pattern::Array { items, rest, .. } => {
                    let all_bind = items.iter().all(|i| self.irrefutable(i));

                    if !all_bind {
                        continue;
                    }

                    match rest {
                        Some(_) => {
                            open_from = Some(open_from.map_or(items.len(), |o| o.min(items.len())));
                        }

                        None => {
                            exact_lengths.insert(items.len());
                        }
                    }
                }

                Pattern::Path(span) => {
                    // `Color.Red` covers the unit variant `Red` of `Color`.
                    let text = self.text_of(*span).to_string();
                    let Some((e, v)) = self.enum_of_path(&text) else {
                        continue;
                    };

                    match self.enums.get(&e) {
                        Some(vs) if vs.iter().any(|(n, c)| *n == v && *c == 0) => {
                            enum_name.get_or_insert(e);
                            rows.push((v, Vec::new()));
                        }

                        _ => continue,
                    }
                }

                Pattern::Variant { name, args, .. } => {
                    let (vname, path_enum) = self.pattern_variant(*name);
                    let owner = path_enum.or_else(|| {
                        self.enums
                            .iter()
                            .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                            .map(|(e, _)| e.clone())
                    });

                    let Some(e) = owner else {
                        continue;
                    };

                    enum_name.get_or_insert(e);
                    rows.push((vname, args.iter().collect()));
                }

                // A struct has one shape, so a pattern that names one
                // covers it when each field it names binds. A bare
                // table pattern tests fields on a value of any shape
                // and covers nothing. One arm that tests a literal
                // field covers nothing on its own, so the scan reads
                // the next arm instead of answering for the column.
                Pattern::Struct { .. } if self.struct_pattern_covers(p) => return true,

                // A refutable row covers part of the value, so the scan
                // reads on: a later `case _` or binding still covers.
                _ => {}
            }
        }

        if let Some(k) = open_from
            && enum_name.is_none()
            && (0..k).all(|n| exact_lengths.contains(&n))
        {
            return true;
        }

        let Some(e) = enum_name else {
            return false;
        };

        let variants = self.enums[&e].clone();

        variants.iter().all(|(v, arity)| {
            let payloads: Vec<&Vec<&Pattern>> = rows
                .iter()
                .filter(|(n, _)| n == v)
                .map(|(_, args)| args)
                .collect();

            if payloads.is_empty() {
                return false;
            }

            if *arity == 0 {
                return true;
            }

            self.payloads_cover(&payloads, *arity)
        })
    }

    /// The name a struct pattern's test compares the metatable with. A
    /// namespace member renders under one flat name, `N_P`, both by its
    /// path and by its own name inside the namespace.
    fn struct_pattern_name(&self, n: TokSpan) -> String {
        // A macro body joins its tokens with spaces; see `enum_of_path`.
        let text: String = self.text_of(n).split_whitespace().collect();

        self.namespace_path_name(&text)
            .or_else(|| self.ns_member_name(&text))
            .unwrap_or(text)
    }

    /// Whether a struct pattern covers the shape it names: the name is
    /// a struct this file declares or imports, and every field it names
    /// binds.
    fn struct_pattern_covers(&self, p: &Pattern) -> bool {
        let Pattern::Struct { name, fields, .. } = p else {
            return self.irrefutable(p);
        };
        let Some(n) = name else {
            return false;
        };
        // The import index keys a struct by the name the source writes,
        // `Gem`, `B.Gem` or `Zoo.Box`.
        let written: String = self.text_of(*n).split_whitespace().collect();
        let known = self.structs.contains(&self.struct_pattern_name(*n))
            || self.declared_fields(&written).is_some();

        known
            && fields.iter().all(|f| match &f.pattern {
                None => true,

                Some(inner) => self.struct_pattern_covers(inner),
            })
    }

    /// Whether a pattern matches every value: a wildcard, or a name that
    /// binds. A bare name that spells a unit variant tests for it (see
    /// `compile_pattern`), so it refutes.
    pub(crate) fn irrefutable(&self, p: &Pattern) -> bool {
        match p {
            Pattern::Wildcard(_) => true,

            Pattern::Bind(n) => {
                let name = self.text_of(*n);

                self.unit_variant_of(name).is_none() && !self.std_none(name)
            }

            _ => false,
        }
    }

    /// Reports if the payload rows of one variant cover every payload.
    /// The arity check reports a row with the wrong count of payloads.
    /// Here a missing payload reads as `_`, and an extra one drops.
    pub(crate) fn payloads_cover(&self, rows: &[&Vec<&Pattern>], arity: usize) -> bool {
        let rows = rows
            .iter()
            .map(|r| (0..arity).map(|i| r.get(i).copied()).collect())
            .collect();

        self.matrix_covers(rows, arity)
    }

    /*
    The payload slots of a variant form a product, so the rows are a
    pattern matrix with one column per slot. `None` in a row is `_`.

    A row that covers in every slot covers the matrix. Otherwise the
    first column that names an enum splits the rows by variant: a row
    that names the variant gives its payloads in place of the slot, and
    a row that covers the slot gives one `_` per payload. Each variant's
    rows must then cover what is left. `Pair(Landed(n), Landed(l))`,
    `Pair(Landed(n), Missed)` and `Pair(Missed, _)` cover `Pair` that
    way, and no slot covers on its own.

    With no enum column, one slot must be the only refutable slot in
    every row, and its column must cover on its own: array lengths, a
    struct pattern.
    */
    fn matrix_covers<'p>(&self, rows: Vec<Vec<Option<&'p Pattern>>>, width: usize) -> bool {
        let covers = |p: &Option<&Pattern>| p.is_none_or(|p| self.struct_pattern_covers(p));

        if rows.iter().any(|r| r.iter().all(covers)) {
            return true;
        }

        let split = (0..width).find_map(|j| {
            rows.iter()
                .filter_map(|r| r[j])
                .flat_map(or_sides)
                .find_map(|p| self.variant_of_pattern(p))
                .map(|(e, ..)| (j, e))
        });

        let Some((j, e)) = split else {
            return (0..width).any(|j| {
                let others_cover = rows
                    .iter()
                    .all(|r| r.iter().enumerate().all(|(i, p)| i == j || covers(p)));
                let column: Vec<&Pattern> = rows.iter().filter_map(|r| r[j]).collect();

                others_cover && self.column_covers(&column)
            });
        };

        self.enums[&e].iter().all(|(v, arity)| {
            let mut split_rows = Vec::new();

            for r in &rows {
                let sides =
                    r[j].map_or(vec![None], |p| or_sides(p).into_iter().map(Some).collect());

                for side in sides {
                    let mut head: Vec<Option<&'p Pattern>> = match side {
                        Some(p) if !self.struct_pattern_covers(p) => {
                            match self.variant_of_pattern(p) {
                                Some((pe, pv, args)) if pe == e && pv == *v => {
                                    (0..*arity).map(|i| args.get(i)).collect()
                                }

                                _ => continue,
                            }
                        }

                        _ => vec![None; *arity],
                    };
                    head.extend(r[..j].iter().chain(&r[j + 1..]).copied());
                    split_rows.push(head);
                }
            }

            self.matrix_covers(split_rows, width - 1 + arity)
        })
    }

    /// The enum and the variant a pattern names, with its payload
    /// patterns: `Missed`, `Outcome.Missed`, or `Landed(n)`. `None` for
    /// any other pattern.
    fn variant_of_pattern<'p>(&self, p: &'p Pattern) -> Option<(String, String, &'p [Pattern])> {
        match p {
            Pattern::Bind(n) => {
                let name = self.text_of(*n).to_string();

                Some((self.unit_variant_of(&name)?, name, &[]))
            }

            // A path compares by value, so it matches a unit variant only.
            Pattern::Path(span) => {
                let (e, v) = self.enum_of_path(self.text_of(*span))?;
                let unit = self.enums.get(&e)?.iter().any(|(n, c)| *n == v && *c == 0);

                unit.then_some((e, v, &[]))
            }

            Pattern::Variant { name, args, .. } => {
                let (vname, path_enum) = self.pattern_variant(*name);
                let owner = path_enum.or_else(|| {
                    self.enums
                        .iter()
                        .find(|(_, vs)| vs.iter().any(|(v, _)| *v == vname))
                        .map(|(e, _)| e.clone())
                })?;

                Some((owner, vname, args))
            }

            _ => None,
        }
    }

    /// `match` as a statement: an if-chain on temps, one arm per line.
    pub(crate) fn match_stmt(&mut self, m: &MatchStmt) {
        let arms: Vec<ChainArm<'_>> = m
            .arms
            .iter()
            .map(|a| ChainArm {
                patterns: &a.patterns,
                guard: a.guard.as_ref(),
                span: a.span,
                body: ArmBody::Block(&a.block),
            })
            .collect();
        let default = m.default.as_ref().map(ArmBody::Block);

        self.match_chain(
            m.span,
            &m.scrutinees,
            &m.aliases,
            &arms,
            default,
            None,
            "",
            m.recovered,
        );
    }

    /// `local s = match ...` whose arms run statements: the statement
    /// chain, each arm ending by writing its value after `sink`, `s = `
    /// or `return `. `lead` goes before the chain's `do`.
    pub(crate) fn match_hoisted(&mut self, m: &MatchExpr, sink: &str, lead: &str) {
        let arms: Vec<ChainArm<'_>> = m
            .arms
            .iter()
            .map(|a| ChainArm {
                patterns: &a.patterns,
                guard: a.guard.as_ref(),
                span: a.span,
                body: ArmBody::Value(&a.value),
            })
            .collect();
        let default = m.default.as_deref().map(ArmBody::Value);

        self.match_chain(
            m.span,
            &m.scrutinees,
            &m.aliases,
            &arms,
            default,
            Some(sink),
            lead,
            m.recovered,
        );
    }

    /// One arm's body in the chain; returns the byte the next copy starts
    /// at. A value goes after the sink; a block of an arm that gives a
    /// value writes its last line into the sink.
    fn chain_body(&mut self, body: &ArmBody<'_>, cursor: u32, sink: Option<&str>) -> u32 {
        let block = match body {
            ArmBody::Block(b) => Some(*b),

            ArmBody::Value(Expr::Block { block, .. }) => Some(block),

            ArmBody::Value(_) => None,
        };

        match (block, body) {
            (Some(b), _) => {
                let body_start = self.block_start_or(b, cursor);
                self.copy(cursor, body_start);
                let saved = std::mem::replace(&mut self.value_sink, sink.map(str::to_string));
                self.block(b);
                self.value_sink = saved;

                self.block_end_or(b, body_start)
            }

            (None, ArmBody::Value(e)) => {
                let at = self.byte_start(e.span());
                self.copy(cursor, at);
                self.generate(at, sink.unwrap_or("return "));
                self.expr(e);

                self.byte_end(e.span())
            }

            (None, ArmBody::Block(_)) => cursor,
        }
    }

    /// The statement match: `do local _m1 = x` and an if-chain on it,
    /// one arm per line group.
    #[allow(clippy::too_many_arguments)]
    fn match_chain(
        &mut self,
        span: TokSpan,
        scrutinees: &[Expr],
        aliases: &[Option<TokSpan>],
        arms: &[ChainArm<'_>],
        default: Option<ArmBody<'_>>,
        sink: Option<&str>,
        lead: &str,
        recovered: bool,
    ) {
        let start = self.byte_start(span);
        let with_end =
            self.toks[arms.first().map(|a| a.span.start).unwrap_or(span.end - 1) as usize - 1].end;

        let pats: Vec<&[Pattern]> = arms.iter().map(|a| a.patterns).collect();

        // `match a, b with` becomes `do local _1 = a local _2 = b`. Each
        // scrutinee keeps its chunks, so the editor maps its names.
        self.generate(start, &format!("{lead}do"));
        let paths = self.head_locals(start, scrutinees, aliases, &pats);
        self.alias_lints(span, aliases);
        self.guard_lints(arms.iter().filter_map(|a| a.guard));

        let mut cursor = with_end;
        let guards: Vec<bool> = arms.iter().map(|a| a.guard.is_some()).collect();

        let exhaustive = self.match_is_exhaustive(&pats, &guards);
        let gaps = self.union_gaps(scrutinees, &pats, &guards);
        let total = exhaustive || Self::covers_union(&gaps);
        // A rejected pattern makes the arm list unreliable, so the
        // exhaustiveness message would name the wrong variant.
        let bad_arm = self.check_variant_patterns(&pats, scrutinees, true);

        // A match the parse recovered in lost the arm it could not
        // read, so what is left proves nothing about coverage.
        if default.is_none() && !total && !bad_arm && !recovered {
            let msg = self.gaps_message(&gaps, &pats);
            self.diagnose(span, &msg);
        }

        // `case n` or `case _` last, after another arm, writes `else`: an
        // `elseif true` reads to the checker as a path that falls through.
        let catch_all = arms.len() > 1
            && default.is_none()
            && arms.last().is_some_and(|a| {
                a.guard.is_none() && matches!(a.patterns, [p] if self.irrefutable(p))
            });

        if let Some(d) = &default {
            let arms_end = arms.last().map_or(span.start, |a| a.span.end);
            let empty = matches!(d, ArmBody::Block(b) if b.stmts.is_empty());
            self.default_lints(span, arms_end, exhaustive, empty);
        }

        for (i, arm) in arms.iter().enumerate() {
            let arm_start = self.byte_start(arm.span);
            self.copy(cursor, arm_start);
            let (test, c) = self.arm_test(arm.patterns, &paths, arm.guard);
            let keyword = if i == 0 { "if" } else { "elseif" };
            let text = if catch_all && i + 1 == arms.len() {
                "else".to_string()
            } else {
                format!("{keyword} {test} then")
            };

            // The arm head runs to `then`; the body follows.
            let then_tok = self.find_tok_after(
                arm.patterns
                    .last()
                    .map(|p| p.span().end)
                    .unwrap_or(arm.span.start),
                "then",
            );
            let then_end = self.toks[then_tok as usize].end;
            self.generate(arm_start, &text);
            self.write_binds(arm_start, " local", &c.binds);
            cursor = then_end;

            self.scopes.push(HashSet::new());

            for name in self.bind_names(&c.binds) {
                self.untyped_names.insert(name.clone());

                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name);
                }
            }

            cursor = self.chain_body(&arm.body, cursor, sink);
            self.scopes.pop();
        }

        if let Some(d) = &default {
            // The `default` token sits before the body.
            let default_tok = match d {
                ArmBody::Block(b) if b.span.is_empty() => self.toks[span.end as usize - 2],

                ArmBody::Block(b) => self.toks[b.span.start as usize - 1],

                ArmBody::Value(e) => self.toks[e.span().start as usize - 1],
            };
            self.copy(cursor, default_tok.start);
            self.generate(default_tok.start, "else");
            cursor = default_tok.end;
            cursor = self.chain_body(d, cursor, sink);
        }

        let end_tok = self.toks[span.end as usize - 1];
        self.copy(cursor, end_tok.start);

        // Every variant has an arm, so the chain has no `else` and the
        // checker reads a path that falls through. The raise closes it,
        // and an exhaustive match whose arms all return counts as one. A
        // last arm that takes every value is the `else` already.
        if default.is_none() && total && !arms.is_empty() && !catch_all {
            self.generate(
                end_tok.start,
                "else error(\"match: no arm covers this value\", 2) ",
            );
        }

        self.copy(end_tok.start, end_tok.end);
        self.generate(end_tok.end, " end");
    }

    /// `match` as an expression: nested if-expressions with bindings
    /// substituted, arms staying on their lines.
    pub(crate) fn match_expr(&mut self, m: &MatchExpr) {
        let start = self.byte_start(m.span);
        let pats: Vec<&[Pattern]> = m.arms.iter().map(|a| a.patterns.as_slice()).collect();
        // A Luau if-expression holds no local, so a head with an alias
        // becomes a closure: the name lives and dies inside it, the way
        // the `do` block of the statement form holds one.
        let aliased = m.aliases.iter().any(Option::is_some);
        let mut paths = if aliased {
            Vec::new()
        } else {
            self.scrutinee_paths(&m.scrutinees, &pats)
        };
        self.alias_lints(m.span, &m.aliases);
        self.guard_lints(m.arms.iter().filter_map(|a| a.guard.as_ref()));
        let guards: Vec<bool> = m.arms.iter().map(|a| a.guard.is_some()).collect();
        let exhaustive = self.match_is_exhaustive(&pats, &guards);
        let gaps = self.union_gaps(&m.scrutinees, &pats, &guards);
        let total = exhaustive || Self::covers_union(&gaps);
        // A rejected pattern makes the arm list unreliable, so the
        // exhaustiveness message would name the wrong variant.
        let bad_arm = self.check_variant_patterns(&pats, &m.scrutinees, true);

        if m.default.is_none() && !total && !bad_arm && !m.recovered {
            let msg = self.gaps_message(&gaps, &pats);
            self.diagnose(m.span, &msg);
        }

        if m.default.is_some() {
            let arms_end = m.arms.last().map_or(m.span.start, |a| a.span.end);
            // A match expression has no empty default: the parser needs
            // a value after `default`. `default nil` is the fallback the
            // source wrote, and the only spelling for "no value here",
            // so it is not the empty body the lint looks for.
            self.default_lints(m.span, arms_end, exhaustive, false);
        }

        let with_end = self.toks[m
            .arms
            .first()
            .map(|a| a.span.start)
            .unwrap_or(m.span.end - 1) as usize
            - 1]
        .end;
        // The closure an alias needs holds no `...` of its own, so the
        // function's arguments pass through it, as `expr_in_place` does.
        let vararg = |e: &Expr| super::any_part(e, &|x| matches!(x, Expr::Vararg(_)));
        let forwards = aliased
            && (m.scrutinees.iter().any(vararg)
                || m.arms
                    .iter()
                    .any(|a| vararg(&a.value) || a.guard.as_ref().is_some_and(vararg))
                || m.default.as_deref().is_some_and(vararg));

        if aliased {
            self.generate(
                start,
                if forwards {
                    "(function(...)"
                } else {
                    "(function()"
                },
            );
            paths = self.head_locals(start, &m.scrutinees, &m.aliases, &pats);
            self.generate(start, " return (");
        } else {
            self.generate(start, "(");
        }

        let mut cursor = with_end;
        let last_index = m.arms.len().saturating_sub(1);
        let mut raise = false;

        for (i, arm) in m.arms.iter().enumerate() {
            let arm_start = self.byte_start(arm.span);
            self.copy(cursor, arm_start);
            let (test, c) = self.arm_test(&arm.patterns, &paths, arm.guard.as_ref());
            let mut is_last_without_default = m.default.is_none() && i == last_index && total;

            // The ship tests the last arm of an exhaustive match too, and
            // a value no arm names raises. An `else` there gave an old
            // save's "Uncommon" the value of the last variant. The check
            // artifact keeps the `else`, which the checker reads as total.
            if is_last_without_default
                && !self.options.check
                && !(arm.guard.is_none() && matches!(&arm.patterns[..], [p] if self.irrefutable(p)))
            {
                is_last_without_default = false;
                raise = true;
            }

            // One arm that covers every value has nothing to branch on.
            // `(else v)` is not Luau, so the value stands alone.
            let keyword = if is_last_without_default && i == 0 {
                String::new()
            } else if is_last_without_default {
                "else".to_string()
            } else if i == 0 {
                format!("if {test} then")
            } else {
                format!("elseif {test} then")
            };

            if !keyword.is_empty() {
                self.generate(arm_start, &keyword);
            }
            let then_tok = self.find_tok_after(
                arm.patterns
                    .last()
                    .map(|p| p.span().end)
                    .unwrap_or(arm.span.start),
                "then",
            );
            let then_end = self.toks[then_tok as usize].end;
            cursor = then_end;
            let vs = self.byte_start(arm.value.span());
            self.copy(cursor, vs);
            let map = self.bind_map(&c.binds);
            self.renames.push(map);
            self.expr_lazy(true, &arm.value);
            self.renames.pop();
            cursor = self.byte_end(arm.value.span());
        }

        if let Some(d) = &m.default {
            let default_tok = self.toks[d.span().start as usize - 1];
            self.copy(cursor, default_tok.start);
            self.generate(default_tok.start, "else");
            cursor = default_tok.end;
            let vs = self.byte_start(d.span());
            self.copy(cursor, vs);
            self.expr_lazy(true, d);
            cursor = self.byte_end(d.span());
        } else if raise {
            self.generate(
                cursor,
                " else error(\"match: no arm covers this value\", 2)",
            );
        } else if !total {
            self.generate(cursor, " else nil");
        }

        let end_tok = self.toks[m.span.end as usize - 1];
        self.copy(cursor, end_tok.start);
        let close = match (aliased, forwards) {
            (true, true) => ") end)(...)",

            (true, false) => ") end)()",

            _ => ")",
        };
        self.generate(end_tok.start, close);
    }

    /// `local Ok(v) = e` and let-else.
    pub(crate) fn pattern_local(&mut self, p: &PatternLocal) {
        self.check_variant_patterns(
            &[std::slice::from_ref(&p.pattern)],
            std::slice::from_ref(&p.value),
            false,
        );
        let anchor = self.byte_start(p.span);
        let value = self.render_to_string(&p.value);
        // The check artifact gives each pattern a local of its own. Two
        // patterns that share a temp give it the union of both values,
        // and a struct test does not narrow a union.
        let temp = match self.options.check {
            true => {
                self.bump_temp();
                let name = format!("_v{}", self.temp_next);
                self.hoists.push(Hoist::Fresh {
                    name: name.clone(),
                    value: HoistValue::Text(value),
                    anchor,
                });

                name
            }

            false => self.hoist_text(value, anchor),
        };
        let mut c = Compiled::default();
        self.compile_pattern(&p.pattern, &temp, &mut c);
        let test = join_tests(&c.tests);
        // Luau has `const` of its own, so the keyword passes through and
        // a reassignment is Luau's compile error.
        let keyword = self.text_of(p.keyword).to_string();

        match &p.else_block {
            None => {
                let pat = self.text_of(p.pattern.span()).to_string();
                self.hoist_stmt(
                    format!(
                        "if not ({test}) then error({} .. tostring(if type({temp}) == \"table\" then {temp}.tag else {temp})) end",
                        luau_string(&format!("pattern `{pat}` did not match, got "))
                    ),
                    anchor,
                    false,
                );
                self.write_binds(anchor, &keyword, &c.binds);
            }

            Some(block) => {
                // The names hold after the `else` only when it leaves.
                // A block that falls through runs the code below with
                // no match, and the names read the wrong payload.
                if !self.block_leaves(block) {
                    let at = if block.span.is_empty() {
                        p.span.end - 2
                    } else {
                        block.span.start - 1
                    };
                    self.diagnose(
                        TokSpan { start: at, end: at + 1 },
                        "the `else` of a pattern `local` must leave the block: end it with `return`, `break`, `continue`, or `error(...)`, because the names hold no value after it",
                    );
                }
                self.generate(anchor, &format!("if not ({test}) then"));
                let else_tok = self.toks[block.span.start as usize - 1];
                let else_tok = if block.span.is_empty() {
                    self.toks[p.span.end as usize - 2]
                } else {
                    else_tok
                };
                let body_start = self.block_start_or(block, else_tok.end);
                self.copy(else_tok.end, body_start);
                self.block(block);
                let after = self.block_end_or(block, body_start);
                let end_tok = self.toks[p.span.end as usize - 1];
                self.copy(after, end_tok.start);
                self.copy(end_tok.start, end_tok.end);

                self.write_binds(end_tok.end, &format!(" {keyword}"), &c.binds);
            }
        }
    }

    // --- conditions with bindings -------------------------------------------

    /// The one binding of a condition that Luau's own `if local` takes:
    /// one plain name, a truthy test, no `where`, no `not`. `None` when
    /// the `AlloyNativeIfLocal` flag is off, in the check artifact, since
    /// the analyzer the editor runs may not parse the syntax, and for
    /// every other shape, which lowers to a temp and a test.
    pub(crate) fn native_binding<'c>(&self, cond: &'c Cond) -> Option<&'c CondBinding> {
        if !self.options.fflags.on(&crate::fflags::NATIVE_IF_LOCAL) || self.options.check {
            return None;
        }

        let Cond::Local {
            negated: false,
            bindings,
            filter: None,
            ..
        } = cond
        else {
            return None;
        };
        let [b] = &bindings[..] else {
            return None;
        };
        let Pattern::Bind(n) = &b.pattern else {
            return None;
        };
        let plain = b.rest.is_empty()
            && b.filter.is_none()
            && self.unit_variant_of(self.text_of(*n)).is_none();

        plain.then_some(b)
    }

    /// `local x: T = value` of a native binding, with no keyword before
    /// it. A binding past the first branch runs on some paths only.
    fn native_binding_text(&mut self, b: &CondBinding, lazy: bool) -> String {
        let Pattern::Bind(n) = &b.pattern else {
            unreachable!("a native binding is one plain name");
        };
        self.misspelt_variant(*n, b);
        let value = if lazy {
            self.render_lazy(&b.value)
        } else {
            self.render_to_string(&b.value)
        };
        let ty =
            b.ty.map(|t| format!(": {}", self.text_of(t)))
                .unwrap_or_default();

        format!("local {}{ty} = {value}", self.text_of(*n))
    }

    /// `if local Idel = job` with `job: Job`: the value is never nil, so
    /// a capital name there is a misspelt variant. `job: Job?` keeps the
    /// plain binding.
    fn misspelt_variant(&mut self, n: TokSpan, b: &CondBinding) {
        if is_variant_name(self.text_of(n))
            && let Expr::Name(v) = &b.value
            && self
                .binding_types
                .get(self.text_of(*v))
                .is_some_and(|t| !t.contains('?') && !names_word(t, "nil"))
            && self.scrutinee_enum(&b.value).is_some()
        {
            self.check_variant_patterns(
                &[std::slice::from_ref(&b.pattern)],
                std::slice::from_ref(&b.value),
                false,
            );
        }
    }

    /// The declarations and test for a `Cond::Local`, for a block context
    /// where temps and bindings can be locals. Each declaration keeps
    /// the chunks of its value, so a name in the value maps to its own
    /// source text and the editor finds references through it.
    pub(crate) fn cond_local_parts(
        &mut self,
        cond: &Cond,
        anchor: u32,
    ) -> (Vec<Renderer<'s>>, String, Vec<Bind>) {
        let Cond::Local {
            negated,
            bindings,
            filter,
            ..
        } = cond
        else {
            unreachable!("only local conditions have parts");
        };

        let mut decls = Vec::new();
        let mut tests = Vec::new();
        let mut binds: Vec<Bind> = Vec::new();
        let mut prior: Vec<String> = Vec::new();

        for b in bindings {
            // An earlier name in this condition is its temp by now.
            let map = self.bind_map(&binds);
            self.renames.push(map);
            let value = self.render_to_side(&b.value);
            self.renames.pop();
            let ty =
                b.ty.map(|t| format!(": {}", self.text_of(t)))
                    .unwrap_or_default();

            // The name each declaration binds, its type, and the
            // source span of the name when the declaration is the
            // reader's own binding.
            let (head, ty, span) = match &b.pattern {
                // The branch declares the name from a temp the test refined,
                // so the name is `T`, not `T?`, in the branch and in any
                // closure there. The annotation goes on the name there
                // too: the temp holds the `T?` the value has, and the
                // reader's `v: T` is the narrowed one. A negated
                // condition keeps the name, since it must stay in scope
                // after a guard clause.
                Pattern::Bind(n) if self.unit_variant_of(self.text_of(*n)).is_none() => {
                    let name = self.text_of(*n).to_string();
                    self.misspelt_variant(*n, b);

                    if *negated {
                        tests.push(name.clone());
                        prior.push(name.clone());
                        // The name holds the `T?` the value has until
                        // the guard returns; the checker narrows it to
                        // `T` after that. A wrong `T` still reports.
                        let ty = if ty.is_empty() {
                            ty
                        } else {
                            super::types::optional_type(&ty)
                        };

                        (name, ty, Some(*n))
                    } else {
                        self.bump_temp();
                        let temp = format!("_c{}", self.temp_next);
                        tests.push(temp.clone());
                        prior.push(temp.clone());
                        binds.push((*n, temp.clone(), b.ty));

                        (temp, String::new(), None)
                    }
                }

                pat => {
                    self.check_variant_patterns(
                        &[std::slice::from_ref(pat)],
                        std::slice::from_ref(&b.value),
                        false,
                    );
                    self.bump_temp();
                    let temp = format!("_c{}", self.temp_next);
                    let mut c = Compiled::default();
                    self.compile_pattern(pat, &temp, &mut c);
                    let test = join_tests(&c.tests);
                    tests.push(format!("({test})"));
                    prior.push(format!("({test})"));
                    binds.extend(c.binds);

                    (temp, String::new(), None)
                }
            };

            // `if const a, b = f()`: each name after the first takes the
            // next value, as `local a, b = f()` does. The test reads the
            // first alone.
            let mut rest_names = String::new();
            let mut rest_decl = String::new();

            for (n, t) in &b.rest {
                let name = match *negated {
                    true => self.text_of(*n).to_string(),

                    false => {
                        self.bump_temp();
                        let temp = format!("_c{}", self.temp_next);
                        binds.push((*n, temp.clone(), *t));

                        temp
                    }
                };
                let t = match (*negated, t) {
                    (true, Some(t)) => format!(": {}", self.text_of(*t)),

                    _ => String::new(),
                };
                rest_names.push_str(&format!(", {name}"));
                rest_decl.push_str(&format!(", {name}{t}"));
            }

            // A later binding runs only when the earlier ones are truthy.
            // The test this binding adds is the last one in `prior`.
            let earlier = &prior[..prior.len() - 1];
            let guard = (!earlier.is_empty()).then(|| earlier.join(" and "));
            let decl = self.render_side(|d| {
                d.generate(anchor, "local ");

                // The negated form declares the reader's name, so the
                // name copies from the source and the editor maps it
                // back to the condition.
                match span {
                    Some(n) => d.copy_on_line(anchor, n),

                    None => d.generate(anchor, &head),
                }

                match (guard, rest_names.is_empty()) {
                    (None, _) => {
                        d.generate(anchor, &format!("{ty}{rest_decl} = "));
                        d.r.append(value);
                    }

                    (Some(g), true) => {
                        d.generate(anchor, &format!("{ty} = if {g} then "));
                        d.r.append(value);
                        d.generate(anchor, " else nil");
                    }

                    // An `if` expression keeps one value, so the names
                    // take the values in a statement.
                    (Some(g), false) => {
                        d.generate(
                            anchor,
                            &format!("{ty}{rest_decl} if {g} then {head}{rest_names} = "),
                        );
                        d.r.append(value);
                        d.generate(anchor, " end");
                    }
                }
            });
            decls.push(decl);

            // `where` before `;` tests this binding, so the next binding
            // runs only when the test holds.
            if let Some(f) = &b.filter {
                let map = self.bind_map(&binds);
                self.renames.push(map);
                let text = self.render_to_string(f);
                self.renames.pop();
                tests.push(format!("({text})"));
                prior.push(format!("({text})"));
            }
        }

        let mut test = tests.join(" and ");

        if let Some(f) = filter {
            let map = self.bind_map(&binds);
            self.renames.push(map);
            let text = self.render_to_string(f);
            self.renames.pop();
            test = format!("{test} and ({text})");
        }

        if *negated {
            test = format!("not ({test})");
        }

        (decls, test, binds)
    }

    /// Writes the declarations of a condition, one space apart.
    fn append_decls(&mut self, anchor: u32, decls: Vec<Renderer<'s>>) {
        for (i, decl) in decls.into_iter().enumerate() {
            if i > 0 {
                self.generate(anchor, " ");
            }

            self.r.append(decl);
        }
    }

    pub(crate) fn if_with_locals(&mut self, span: TokSpan, i: &If) {
        let start = self.byte_start(span);
        let mut cursor = start;
        // Every block this rewrite opens beyond the source `if`'s own `end`.
        let mut extra_ends = 0usize;
        // `if not local x = e then return end` is the guard clause: `x`
        // stays in scope after it, so no `do` wraps the declaration.
        let guard_clause = i.branches.len() == 1
            && i.else_block.is_none()
            && matches!(i.branches[0].0, Cond::Local { negated: true, .. });
        // The scopes a negated condition opens, which close at the `end`.
        let mut opened = 0;

        for (idx, (cond, block)) in i.branches.iter().enumerate() {
            // The keyword token before the condition.
            let kw_tok = self.toks[cond.span().start as usize - 1];
            self.copy(cursor, kw_tok.start);
            let then_tok = self.find_tok_after(cond.span().end, "then");
            let then_end = self.toks[then_tok as usize].end;

            match cond {
                Cond::Expr(e) => {
                    let keyword = if idx == 0 { "if" } else { "elseif" };
                    let c = self.render_to_string(e);
                    self.generate(kw_tok.start, &format!("{keyword} {c} then"));
                }

                // Luau binds and tests the name itself, and the name
                // lives in this branch alone, as in Alloy.
                Cond::Local { .. } if self.native_binding(cond).is_some() => {
                    let b = self.native_binding(cond).expect("checked above");
                    let keyword = if idx == 0 { "if" } else { "elseif" };
                    let binding = self.native_binding_text(b, idx > 0);
                    self.generate(kw_tok.start, &format!("{keyword} {binding} then"));
                }

                Cond::Local { .. } => {
                    let (decls, test, binds) = self.cond_local_parts(cond, kw_tok.start);
                    let lead = if guard_clause {
                        ""
                    } else if idx == 0 {
                        "do "
                    } else {
                        "else do "
                    };

                    // `do` and `if` open two blocks; the source `end` closes
                    // one of them, except in the guard clause, which opens
                    // only the `if`.
                    if !guard_clause {
                        extra_ends += 1;
                    }

                    if idx > 0 {
                        extra_ends += 1;
                    }

                    self.generate(kw_tok.start, lead);
                    self.append_decls(kw_tok.start, decls);
                    self.generate(kw_tok.start, &format!(" if {test} then"));

                    if !matches!(cond, Cond::Local { negated: true, .. }) {
                        self.write_binds(kw_tok.start, " local", &binds);
                    }
                }
            }

            // A name the condition binds shadows a namespace member of
            // that name (LANG_BUGS 129). A negated condition declares it
            // before the `if`, so it reaches the rest of the chain, and
            // past the `end` of a guard clause.
            let negated = matches!(cond, Cond::Local { negated: true, .. });

            if !guard_clause {
                self.scopes.push(HashSet::new());
            }

            for n in super::statements::cond_binds(cond) {
                self.declare_name(n);
            }

            cursor = then_end;
            let body_start = self.block_start_or(block, cursor);
            self.copy(cursor, body_start);
            self.block(block);
            cursor = self.block_end_or(block, body_start);

            match (negated, guard_clause) {
                (false, _) => {
                    self.scopes.pop();
                }

                (true, false) => opened += 1,

                (true, true) => {}
            }
        }

        if let Some(e) = &i.else_block {
            let else_tok = self.toks[e.span.start as usize - 1];
            let else_tok = if e.span.is_empty() {
                self.toks[span.end as usize - 2]
            } else {
                else_tok
            };
            self.copy(cursor, else_tok.end);
            cursor = else_tok.end;
            let body_start = self.block_start_or(e, cursor);
            self.copy(cursor, body_start);
            self.block(e);
            cursor = self.block_end_or(e, body_start);
        }

        for _ in 0..opened {
            self.scopes.pop();
        }

        let end_tok = self.toks[span.end as usize - 1];
        self.copy(cursor, end_tok.start);
        self.copy(end_tok.start, end_tok.end);
        self.generate(end_tok.end, &" end".repeat(extra_ends));
    }

    /// The name a condition tests for nil: `x == nil` or `not x`, on a
    /// plain local or parameter.
    pub(crate) fn nil_test_name(&self, c: &Expr) -> Option<TokSpan> {
        match c {
            Expr::Binary { op, lhs, rhs, .. } if self.text_of(*op) == "==" => {
                match (&**lhs, &**rhs) {
                    (Expr::Name(n), Expr::Nil(_)) => Some(*n),

                    _ => None,
                }
            }

            Expr::Unary { op, operand, .. } if self.text_of(*op) == "not" => match &**operand {
                Expr::Name(n) => Some(*n),

                _ => None,
            },

            _ => None,
        }
    }

    /*
    `if x == nil then x = v end` on a plain local or parameter, with the
    `not x` form and the `else` form beside it. The then-body must be that
    one assignment and nothing else.

    Luau narrows no name after an assignment inside a branch, in either
    solver, so the check artifact writes the same store as an `if`
    expression. The ship artifact keeps the statement, and the
    `manual_coalesce` lint still asks for `??=`.
    */
    pub(crate) fn coalesce_if<'a>(&self, i: &'a If) -> Option<(TokSpan, &'a Expr)> {
        if i.branches.len() != 1 {
            return None;
        }

        let (cond, block) = &i.branches[0];
        let Cond::Expr(c) = cond else {
            return None;
        };
        let name = self.nil_test_name(c)?;

        let [Stmt::Assign(a)] = &block.stmts[..] else {
            return None;
        };

        if a.targets.len() != 1 || a.values.len() != 1 || self.text_of(a.op) != "=" {
            return None;
        }

        let Expr::Name(t) = &a.targets[0] else {
            return None;
        };

        if self.text_of(*t) != self.text_of(name) {
            return None;
        }

        // `x =` is dropped, so it must hold no newline: the output keeps
        // the line count of the source.
        let head = self.byte_start(a.span) as usize..self.byte_start(a.values[0].span()) as usize;

        if self.src[head].contains('\n') {
            return None;
        }

        Some((name, &a.values[0]))
    }

    /// Whether this statement, or anything under it, is a coalescing `if`.
    /// The walk copies a statement whole when nothing under it changes,
    /// so the outer function has to answer for its body.
    pub(crate) fn holds_coalesce_if(&self, s: &Stmt) -> bool {
        if let Stmt::If(i) = s
            && self.coalesce_if(i).is_some()
        {
            return true;
        }

        stmt_children(s).iter().any(|c| match c {
            Child::Expr(_) => false,

            Child::Block(b) => b.stmts.iter().any(|s| self.holds_coalesce_if(s)),

            Child::Function(f) => f.block.stmts.iter().any(|s| self.holds_coalesce_if(s)),
        })
    }

    /// Renders the statement `coalesce_if` matched as
    /// `x = if x == nil then v else x`, then reopens the source `if` with
    /// an empty body so the trailing `else` and `end` keep their places.
    pub(crate) fn coalesce_if_stmt(&mut self, span: TokSpan, i: &If, name: TokSpan, value: &Expr) {
        let start = self.byte_start(span);
        let n = self.text_of(name).to_string();
        let (_, block) = &i.branches[0];
        self.generate(start, &format!("{n} = "));
        // `if COND then` copies from the source, so a condition that
        // spans lines keeps every newline.
        self.copy(start, self.byte_start(block.span));
        let vspan = value.span();
        self.expr(value);
        let mut cursor = self.byte_end(vspan);
        self.generate(cursor, &format!(" else {n} if {n} == nil then"));

        if let Some(e) = &i.else_block {
            let body_start = self.block_start_or(e, cursor);
            self.copy(cursor, body_start);
            self.block(e);
            cursor = self.block_end_or(e, body_start);
        }

        self.copy(cursor, self.byte_end(span));
    }

    pub(crate) fn while_with_local(&mut self, span: TokSpan, w: &While) {
        let start = self.byte_start(span);
        let (decls, test, binds) = self.cond_local_parts(&w.cond, start);
        let do_tok = self.find_tok_after(w.cond.span().end, "do");
        let do_end = self.toks[do_tok as usize].end;
        self.generate(start, "while true do ");
        self.append_decls(start, decls);
        self.generate(start, &format!(" if not ({test}) then break end"));
        self.write_binds(start, " local", &binds);
        // The names shadow a namespace member in the body (LANG_BUGS 129).
        self.scopes.push(HashSet::new());

        for n in super::statements::cond_binds(&w.cond) {
            self.declare_name(n);
        }

        let body_start = self.block_start_or(&w.block, do_end);
        self.copy(do_end, body_start);
        self.block(&w.block);
        self.scopes.pop();
        let after = self.block_end_or(&w.block, body_start);
        let end_tok = self.toks[span.end as usize - 1];
        self.copy(after, end_tok.start);
        self.copy(end_tok.start, end_tok.end);
    }

    /// `if local x = f() then a else b` as an expression: the binding hoists,
    /// and a pattern's names substitute.
    pub(crate) fn if_expr_with_locals(
        &mut self,
        span: TokSpan,
        branches: &[(Cond, Expr)],
        else_value: &Expr,
    ) {
        let anchor = self.byte_start(span);
        let mut text = String::from("(");

        for (idx, (cond, value)) in branches.iter().enumerate() {
            let keyword = if idx == 0 { "if" } else { "elseif" };

            match cond {
                // Past the first condition, every part runs on some paths
                // only, and so does every value.
                Cond::Expr(e) => {
                    let c = if idx == 0 {
                        self.render_to_string(e)
                    } else {
                        self.render_lazy(e)
                    };
                    let v = self.render_lazy(value);
                    text.push_str(&format!("{keyword} {c} then {v} "));
                }

                Cond::Local { .. } if self.native_binding(cond).is_some() => {
                    let b = self.native_binding(cond).expect("checked above");
                    let binding = self.native_binding_text(b, idx > 0);
                    let v = self.render_lazy(value);
                    text.push_str(&format!("{keyword} {binding} then {v} "));
                }

                Cond::Local { .. } => {
                    let (decls, test, binds) = self.cond_local_parts(cond, anchor);

                    for d in decls {
                        // `local x = e` hoists as a temp-like declaration.
                        let d = d.finish().0;
                        let d = d.strip_prefix("local ").unwrap_or(&d).to_string();
                        let (name, value) = d
                            .split_once(" = ")
                            .map(|(a, b)| (a.to_string(), b.to_string()))
                            .unwrap_or((d.clone(), "nil".to_string()));
                        let name = name.split(':').next().unwrap_or(&name).trim().to_string();
                        self.hoists.push(Hoist::Stmt {
                            text: format!("local {name} = {value}"),
                            anchor,
                            exits: false,
                        });
                    }

                    let map = self.bind_map(&binds);
                    self.renames.push(map);
                    let v = self.render_lazy(value);
                    self.renames.pop();
                    text.push_str(&format!("{keyword} {test} then {v} "));
                }
            }
        }

        let e = self.render_lazy(else_value);
        text.push_str(&format!("else {e})"));
        self.generate(anchor, &text);
    }

    /// A test text with every read from `path` cast to `any` in the check
    /// artifact: across an `or`, the checker refines each side by its own
    /// tag and cannot read the other side's fields.
    pub(crate) fn cast_tests(&self, test: &str, path: &str) -> String {
        if !self.options.check {
            return test.to_string();
        }

        test.replace(&format!("{path}."), &format!("({path} :: any)."))
    }

    /// An access path with its root cast to `any` in the check artifact:
    /// `_m1._1` becomes `(_m1 :: any)._1`. The ship artifact keeps it.
    pub(crate) fn cast_root(&self, path: &str) -> String {
        if !self.options.check {
            return path.to_string();
        }

        match path.find(['.', '[']) {
            Some(i) => format!("({} :: any){}", &path[..i], &path[i..]),

            None => path.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    /// `if const a, b = f()` did not parse. It binds each name to the
    /// next value of `f()`, as `local a, b = f()` does, and tests the
    /// first. A later binding of a chain takes the values in a
    /// statement, since an `if` expression keeps one.
    #[test]
    fn a_condition_binds_a_list_of_names() {
        let src = "local function f(): (string?, string?)\n    return 'a', 'b'\nend\nlocal function g(t: string?)\n    if const a, b = f() then\n        print(a, b)\n    end\n    if not const c, d = f() then\n        return\n    end\n    if const s = t; const e, g2 = f() then\n        print(s, c, d, e, g2)\n    end\nend\ng(nil)\n";
        let out = crate::compile(src).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        for want in [
            "local _c1, _c2 = f() if _c1 then local a, b = _c1, _c2",
            "local c, d = f() if not (c) then",
            "local _c2, _c3 if _c1 then _c2, _c3 = f() end if _c1 and _c2 then local s, e, g2 = _c1, _c2, _c3",
        ] {
            assert!(out.ship.contains(want), "{want}\n{}", out.ship);
        }
    }

    /// `enum E as end` wrote `type E = `, which is not Luau. The body
    /// wants a variant, and the report says so.
    #[test]
    fn an_empty_enum_reports_and_still_types() {
        let out = crate::compile("enum Empty as end\nprint(Empty)\n").unwrap();
        let messages: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert!(
            messages.contains(&"an `enum` needs at least one variant"),
            "{messages:?}"
        );
        assert!(out.check.contains("type Empty = never"), "{}", out.check);
    }

    use crate::EmitOptions;

    /// The `AlloyNativeIfLocal` flag keeps the plain binding as Luau's own
    /// `if local` in the ship artifact. Each other shape lowers, and so
    /// does the whole check artifact.
    #[test]
    fn a_plain_binding_stays_native_under_the_option() {
        let src = "local function f(): string?\n    return nil\nend\nif local a = f() then\n    print(a)\nelseif const b: string = f() then\n    print(b)\nelseif local c = f() where #c > 2 then\n    print(c)\nelseif local d = f() then\n    print(d)\nend\nlocal v = if local x = f() then x else 'z'\nif not local n = f() then\n    return\nend\nif local p = f(); local q = f() then\n    print(p, q)\nend\nif const s, t = f() then\n    print(s, t)\nend\nwhile local line = f() do\n    print(line)\nend\nprint(v, n)\n";
        let options = EmitOptions {
            fflags: toml::from_str("AlloyNativeIfLocal = true").unwrap(),
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        for want in [
            "\nif local a = f() then\n",
            // A `const` binding emits `local`, as the lowered form does.
            "\nelseif local b: string = f() then\n",
            "\nelse do local _c1 = f() if _c1 and (#_c1 > 2) then local c = _c1\n",
            "\nelseif local d = f() then\n",
            "local v = (if local x = f() then x else 'z')",
            "local n = f() if not (n) then",
            "do local _c1 = f() local _c2 = if _c1 then f() else nil if _c1 and _c2 then",
            "do local _c1, _c2 = f() if _c1 then local s, t = _c1, _c2",
            "while true do local _c1 = f() if not (_c1) then break end local line = _c1",
        ] {
            assert!(out.ship.contains(want), "{want}\n{}", out.ship);
        }

        assert!(!out.check.contains("if local"), "{}", out.check);
        // Off, the default, no branch stays native.
        let off = crate::compile(src).unwrap();
        assert!(!off.ship.contains("if local"), "{}", off.ship);
    }

    fn messages(src: &str) -> Vec<String> {
        crate::compile(src)
            .unwrap()
            .diagnostics
            .iter()
            .map(|d| d.message.clone())
            .collect()
    }

    fn lint_names(src: &str) -> Vec<&'static str> {
        crate::compile(src)
            .unwrap()
            .lints
            .iter()
            .map(|l| l.name)
            .collect()
    }

    /// The unused-name lints of a compile; a `print` in a fixture draws
    /// its own lint, which these tests are not about.
    fn unused(lints: &[crate::Lint]) -> Vec<crate::Lint> {
        lints
            .iter()
            .filter(|l| l.name == "unused_variable")
            .cloned()
            .collect()
    }

    /// `match e as name with` names the scrutinee's local, and every
    /// arm tests that name. The head stays on its own line.
    #[test]
    fn a_match_alias_names_the_scrutinee_local() {
        let src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal s = State.Loading\nmatch s as state with\n    case Loading then print(state)\n    case Ready(n) then print(n, state)\nend\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(out.ship.contains("do local state = s\n"), "{}", out.ship);
        assert!(
            out.ship.contains("if state == \"Loading\" then"),
            "{}",
            out.ship
        );
        assert!(unused(&out.lints).is_empty(), "{:?}", out.lints);
        assert_eq!(
            src.lines().count(),
            out.ship.lines().count(),
            "the emit keeps the source lines:\n{}",
            out.ship
        );
    }

    /// Two scrutinees take two locals, and the check artifact keeps the
    /// cast that narrows each one.
    #[test]
    fn two_aliases_name_two_locals() {
        let src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal a = State.Loading\nlocal b = State.Loading\nmatch a as left, b as right with\n    case Loading, Loading then print(left, right)\n    default print(left, right)\nend\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship.contains("do local left = a local right = b\n"),
            "{}",
            out.ship
        );
        assert!(
            out.check
                .contains("do local left = (a) :: State local right = (b) :: State\n"),
            "{}",
            out.check
        );
    }

    /// The expression form holds the alias in a closure of its own, so
    /// a guard reads it and nothing after the `end` does.
    #[test]
    fn a_match_expression_alias_takes_a_local() {
        let src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal s = State.Loading\nlocal v = match s as st with\n    case Loading then 0\n    case Ready(n) and n > #tostring(st) then n\n    default 1\nend\nprint(v)\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship
                .contains("local v = (function() local st = s return ("),
            "{}",
            out.ship
        );
        assert!(out.ship.contains(") end)()"), "{}", out.ship);
        assert!(out.ship.contains("#tostring(st)"), "{}", out.ship);
        // The guard reads the alias, so nothing calls it unused.
        assert!(unused(&out.lints).is_empty(), "{:?}", out.lints);

        // The closure holds the name, so a condition that reads its
        // operands again each pass needs no hoist for it.
        let loop_src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal s = State.Loading\nwhile match s as st with\n    case Loading then #tostring(st) > 0\n    case Ready(n) then n > 0\nend do\n    print(1)\nend\n";
        let loops = crate::compile(loop_src).unwrap();

        assert!(loops.diagnostics.is_empty(), "{:?}", loops.diagnostics);
        assert!(
            loops
                .ship
                .contains("while (function() local st = s return ("),
            "{}",
            loops.ship
        );
        assert_eq!(
            src.lines().count(),
            out.ship.lines().count(),
            "the emit keeps the source lines:\n{}",
            out.ship
        );
    }

    /// An alias no arm reads is the ordinary unused-name lint, and its
    /// fix drops the ` as name` from the head.
    #[test]
    fn an_unused_alias_reports_with_a_fix() {
        let src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal s = State.Loading\nmatch s as state with\n    case Loading then print(1)\n    case Ready(n) then print(n)\nend\n";
        let out = crate::compile(src).unwrap();
        let found = unused(&out.lints);
        let [lint] = found.as_slice() else {
            panic!("{:?}", out.lints)
        };

        assert_eq!(
            lint.message,
            "`state` is never read; prefix it with `_` or drop the `as state`"
        );
        assert_eq!(&src[lint.start as usize..lint.end as usize], "state");
        let (fixed, n) = crate::lint::apply_fixes(src, &found);
        assert_eq!(n, 1);
        assert!(fixed.contains("match s with\n"), "{fixed}");
        // An alias the arms read reports nothing, and `_` silences one.
        let read = src.replace("print(1)", "print(state)");
        assert!(unused(&crate::compile(&read).unwrap().lints).is_empty());
        let silenced = src.replace("as state", "as _state");
        assert!(unused(&crate::compile(&silenced).unwrap().lints).is_empty());
    }

    /// The expression form reports an unread alias the same way, and
    /// the source its fix writes still compiles and reports nothing.
    #[test]
    fn the_fix_for_an_unused_alias_still_compiles() {
        let src = "enum State as\n    Loading\n    Ready(number)\nend\nlocal s = State.Loading\nlocal v = match s as st with\n    case Loading then 0\n    case Ready(n) then n\nend\nprint(v)\n";
        let out = crate::compile(src).unwrap();
        let found = unused(&out.lints);
        let [lint] = found.as_slice() else {
            panic!("{:?}", out.lints)
        };

        assert_eq!(&src[lint.start as usize..lint.end as usize], "st");
        let (fixed, n) = crate::lint::apply_fixes(src, &found);

        assert_eq!(n, 1);
        assert!(fixed.contains("local v = match s with\n"), "{fixed}");
        let after = crate::compile(&fixed).unwrap();

        assert!(after.diagnostics.is_empty(), "{:?}", after.diagnostics);
        assert!(unused(&after.lints).is_empty(), "{:?}", after.lints);
    }

    /// `enum Opt<T>`: a constructor returns the enum, so `Opt.Some(1)`
    /// is an `Opt<number>`; a unit variant is a tagged table that casts
    /// to the enum of `any`, so a method call on the union types. The
    /// ship artifact keeps the tagged table and the string.
    #[test]
    fn a_generic_enum_types_its_constructors_and_alias() {
        let src = "export enum Opt<T> as\n    Some(T)\n    Nil\nend\nlocal a: Opt<number> = Opt.Some(1)\nlocal b: Opt<string> = Opt.Nil\nprint(a, b)\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check.starts_with(
                "local __alloy = require(\"@alloy\") local Opt = {} Opt.__index = Opt\n"
            ),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("function Opt.Some<T>(_1: T): Opt<T> return"),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("Opt.Nil = ((\"Nil\" :: any) :: Opt<any>)"),
            "{}",
            out.check
        );
        assert!(
            out.check.contains(
                "export type Opt<T> = { read tag: \"Some\", read _1: T } | { read tag: \"Nil\" }"
            ),
            "{}",
            out.check
        );
        // The ship artifact types the constructor by the variant, for a
        // Luau project that installs the package.
        assert!(
            out.ship.contains(
                "function Opt.Some<T>(_1: T): typeof(setmetatable(({} :: any) :: { tag: \"Some\", _1: T }, Opt)) return (setmetatable({ tag = \"Some\", _1 = _1 }, Opt) :: any) end"
            ),
            "{}",
            out.ship
        );
        assert!(
            out.ship.contains("Opt.Nil = (\"Nil\" :: Opt<any>)"),
            "{}",
            out.ship
        );
    }

    /// A default belongs to the alias alone. A constructor names the
    /// parameters its payload writes, and the enum it returns fills
    /// the rest with the default, or `any`.
    #[test]
    fn a_generic_default_stays_on_the_enum_alias() {
        let src = "enum Either<L, R = string> as\n    Left(L)\n    Right(R)\nend\nlocal e: Either<number> = Either.Left(1)\nprint(e)\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check.contains("type Either<L, R = string> ="),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("function Either.Left<L>(_1: L): Either<L, string>"),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("function Either.Right<R>(_1: R): Either<any, R>"),
            "{}",
            out.check
        );
    }

    /// `impl Opt<T>` in another file: the declaring file's check
    /// artifact declares the method on the class table with the impl's
    /// own generic list, so the impl's `function Opt.map` adds no key
    /// and a call on any `Opt<T>` finds it. A `case Nil` arm tests the
    /// tag, since the unit variant is a table there.
    #[test]
    fn a_cross_file_impl_of_a_generic_enum_declares_its_methods() {
        let src = "export enum Opt<T> as\n    Some(T)\n    Nil\nend\nlocal function f(o: Opt<number>): number\n    return match o with\n        case Nil then 0\n        case Some(v) then v\n    end\nend\nprint(f)\n";
        let options = EmitOptions {
            foreign_impls: vec![crate::extensions::Extension {
                target: "Opt<T>".to_string(),
                name: "map".to_string(),
                is_static: false,
                params: "f: (T) -> T".to_string(),
                ret: Some("Opt<T>".to_string()),
            }],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check
                .contains("Opt.map = (nil :: any) :: <T>(self: Opt<T>, f: (T) -> T) -> Opt<T>"),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("if type(o) == \"table\" and o.tag == \"Nil\" then 0"),
            "{}",
            out.check
        );
        assert!(
            out.check.contains(
                "export type Opt<T> = { read tag: \"Some\", read _1: T, read map: typeof(Opt.map) } | { read tag: \"Nil\", read map: typeof(Opt.map) }"
            ),
            "{}",
            out.check
        );
        assert!(!out.ship.contains("Opt.map"), "{}", out.ship);
        assert!(out.ship.contains("if o == \"Nil\" then 0"), "{}", out.ship);
    }

    /// `Node(Tree<T>, Tree<T>)`: a payload that names the enum. The
    /// solver finds no `T` for `Tree.Node(l, r)` through a metatable
    /// alias, so a generic enum is a plain union of `read` tables, and
    /// the methods of its impl and a derived `clone` sit in each
    /// member as `typeof(Tree.m)`, which keeps the method's own `<T>`.
    #[test]
    fn a_recursive_generic_payload_is_a_plain_union() {
        let src = "@derive(Clone)\nexport enum Tree<T> as\n    Leaf(T)\n    Node(Tree<T>, Tree<T>)\nend\n\nimpl Tree<T> as\n    function depth(self): number\n        return 1\n    end\nend\n\nfunction sumTree(t: Tree<number>): number\n    match t with\n        case Leaf(v) then return v\n        case Node(l, r) then return sumTree(l) + sumTree(r)\n    end\nend\nprint(sumTree(Tree.Leaf(1)))\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check
                .contains("function Tree.Node<T>(_1: Tree<T>, _2: Tree<T>): Tree<T> return"),
            "{}",
            out.check
        );
        assert!(
            out.check.contains(
                "export type Tree<T> = { read tag: \"Leaf\", read _1: T, read clone: typeof(Tree.clone), read depth: typeof(Tree.depth) } | { read tag: \"Node\", read _1: Tree<T>, read _2: Tree<T>, read clone: typeof(Tree.clone), read depth: typeof(Tree.depth) }"
            ),
            "{}",
            out.check
        );
        assert!(
            !out.check.contains("setmetatable(({} :: any) ::"),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("local l, r = _m1._1, _m1._2 return sumTree(l) + sumTree(r)"),
            "{}",
            out.check
        );
    }

    /// A generic enum's alias asks for arguments the arms do not spell,
    /// so the match reads the scrutinee as it is. The arms still cover
    /// the variants, and one short still reports.
    #[test]
    fn a_match_over_a_generic_enum_keeps_the_scrutinee_type() {
        let src = "enum Opt<T> as\n    Some(T)\n    Nil\nend\nlocal function f(o: Opt<number>): number\n    return match o with\n        case Some(v) then v\n        case Nil then 0\n    end\nend\nprint(f)\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(!out.check.contains(":: Opt\n"), "{}", out.check);
        assert!(!out.check.contains(":: Opt "), "{}", out.check);

        let short = "enum Opt<T> as\n    Some(T)\n    Nil\nend\nlocal function f(o: Opt<number>): number\n    return match o with\n        case Some(v) then v\n    end\nend\nprint(f)\n";

        assert_eq!(
            messages(short),
            vec![
                "this match is not exhaustive: `Opt` has no arm for `Nil`; add it or a `default` arm"
            ]
        );
    }

    /// `impl Opt` on `enum Opt<T>` binds no `T`; the report names the
    /// enum, not a struct.
    #[test]
    fn an_impl_without_the_enum_parameters_reports() {
        let src = "enum Opt<T> as\n    Some(T)\n    Nil\nend\nimpl Opt as\n    function get(self): T\n        return (self :: any)._1\n    end\nend\nprint(Opt)\n";

        assert_eq!(
            messages(src),
            vec!["the enum `Opt` takes `<T>`; write `impl Opt<T>` so its methods can name them"]
        );

        let with = "enum Opt<T> as\n    Some(T)\n    Nil\nend\nimpl Opt<T> as\n    function get(self, fallback: T): T\n        return match self with\n            case Some(v) then v\n            case Nil then fallback\n        end\n    end\nend\nprint(Opt)\n";
        let out = crate::compile(with).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check
                .contains("function Opt.get<T>(self: Opt<T>, fallback: T): T"),
            "{}",
            out.check
        );
    }

    /// A generic enum inside a namespace: the match covers its variants
    /// and casts nothing to the flat name.
    #[test]
    fn a_generic_enum_in_a_namespace_matches() {
        let src = "namespace A as\n    enum Opt<T> as\n        Some(T)\n        Nil\n    end\nend\nlocal function f(o: A.Opt<number>): number\n    return match o with\n        case A.Opt.Some(v) then v\n        case A.Opt.Nil then 0\n    end\nend\nprint(f)\n";
        let out = crate::compile(src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(out.check.contains("type A_Opt<T> ="), "{}", out.check);
        assert!(!out.check.contains(":: A_Opt "), "{}", out.check);
        assert!(!out.check.contains(":: A_Opt\n"), "{}", out.check);
    }

    /// An imported `enum Opt<T>` reads as generic through the export
    /// list, by name and through `import * as M`, so the match casts
    /// nothing to the bare name and still covers the variants.
    #[test]
    fn an_imported_generic_enum_skips_the_cast() {
        let variants = vec![("Some".to_string(), 1), ("Nil".to_string(), 0)];
        let types = vec![("./lib".to_string(), vec!["Opt<T>".to_string()])];
        let src = "import { Opt } from \"./lib\"\nlocal function f(o: Opt<number>): number\n    return match o with\n        case Some(v) then v\n        case Nil then 0\n    end\nend\nprint(f)\n";
        let options = EmitOptions {
            import_enums: vec![("Opt".to_string(), variants.clone())],
            import_types: types.clone(),
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(!out.check.contains(":: Opt\n"), "{}", out.check);

        let star = "import * as M from \"./lib\"\nlocal function f(o: M.Opt<number>): number\n    return match o with\n        case M.Opt.Some(v) then v\n        case M.Opt.Nil then 0\n    end\nend\nprint(f)\n";
        let options = EmitOptions {
            import_enums: vec![("M.Opt".to_string(), variants.clone())],
            import_types: types.clone(),
            ..EmitOptions::default()
        };
        let out = crate::compile_with(star, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(!out.check.contains(":: M_Opt"), "{}", out.check);
        assert!(!out.check.contains(":: M.Opt"), "{}", out.check);

        // `import { Opt as O }` keys the enum by `O`; the export list
        // still names it `Opt<T>`.
        let renamed = "import { Opt as O } from \"./lib\"\nlocal function f(o: O<number>): number\n    return match o with\n        case O.Some(v) then v\n        case O.Nil then 0\n    end\nend\nprint(f)\n";
        let options = EmitOptions {
            import_enums: vec![("O".to_string(), variants)],
            import_types: types,
            ..EmitOptions::default()
        };
        let out = crate::compile_with(renamed, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(!out.check.contains(":: O\n"), "{}", out.check);
        assert!(!out.check.contains(":: O "), "{}", out.check);
    }

    /// `import * as Sh` binds the module, so the cast of a match over
    /// `Sh.Shape` reads the type through it. `Sh_Shape` names nothing.
    #[test]
    fn a_star_imported_enum_casts_through_the_module() {
        let options = EmitOptions {
            import_enums: vec![(
                "Sh.Shape".to_string(),
                vec![("Circle".to_string(), 1), ("Dot".to_string(), 0)],
            )],
            import_types: vec![("./shapes".to_string(), vec!["Shape".to_string()])],
            check: true,
            ..EmitOptions::default()
        };
        let src = "import * as Sh from \"./shapes\"\nlocal function f(s: Sh.Shape): number\n    return match s with\n        case Sh.Shape.Circle(r) then r\n        case Sh.Shape.Dot then 0\n    end\nend\nprint(f)\n";
        let out = crate::compile_with(src, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(out.check.contains(":: Sh.Shape"), "{}", out.check);
        assert!(!out.check.contains("Sh_Shape"), "{}", out.check);
    }

    /// A static call of a method an imported enum's impl writes,
    /// `Opt.or_else(o, 5)`, is no missing variant: the impl sits in the
    /// module that declares the enum, and the import index keys it as
    /// `Opt.or_else`. An enum of this file still reports.
    #[test]
    fn a_method_of_an_imported_enum_is_no_missing_variant() {
        let variants = vec![("Some".to_string(), 1), ("Nil".to_string(), 0)];
        let options = EmitOptions {
            import_enums: vec![("Opt".to_string(), variants)],
            import_types: vec![("./lib".to_string(), vec!["Opt<T>".to_string()])],
            import_callables: vec![(
                "Opt.or_else".to_string(),
                crate::flux::Callable {
                    params: Some(2),
                    deprecated: None,
                    exported: true,
                },
            )],
            ..EmitOptions::default()
        };
        let src = "import { Opt } from \"./lib\"\nlocal o: Opt<number> = Opt.Some(1)\nprint(Opt.or_else(o, 5))\n";
        let out = crate::compile_with(src, &options).expect("compiles");

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        let own = "enum Opt as\n    Some(number)\n    Nil\nend\nlocal o = Opt.Some(1)\nprint(Opt.or_else(o, 5))\n";
        let got = messages(own);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0], "`Opt` has no method `or_else`");
    }

    /// `Reached.Walkd` on an imported enum gave the checker's "Key
    /// 'Walkd' not found in table 'Reached'" alone, with no variant list
    /// and no quick fix. The import index names the variants under each
    /// spelling a file binds: a named, a renamed, and a star import.
    #[test]
    fn a_misspelt_variant_of_an_imported_enum_is_an_error() {
        let variants = vec![("Walked".to_string(), 0), ("Skipped".to_string(), 0)];
        let options = EmitOptions {
            import_enums: ["Reached", "R", "E.Reached"]
                .map(|n| (n.to_string(), variants.clone()))
                .to_vec(),
            ..EmitOptions::default()
        };
        let src = "import { Reached } from \"./en\"\nimport { Reached as R } from \"./en\"\nimport * as E from \"./en\"\nprint(Reached.Walkd, R.Walkd, E.Reached.Walkd, R.Walked)\n";
        let out = crate::compile_with(src, &options).expect("compiles");
        let got: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
        let want = |e: &str| {
            format!("`{e}` has no variant `Walkd`; its variants are `Walked` and `Skipped`")
        };

        assert_eq!(got, [want("Reached"), want("R"), want("E.Reached")]);
    }

    /// `impl Named for Mode` gives the enum the trait's default `hi`,
    /// and `Mode.hi(m)` said "`Mode` has no variant `hi`". An impl in
    /// another file gives it `extra` the same way. A typo still reports.
    #[test]
    fn a_trait_default_and_a_foreign_impl_are_no_missing_variant() {
        let src = "trait Named as\n    function hi(self): string\n        return \"hi\"\n    end\nend\nenum Mode as On, Off end\nimpl Named for Mode as\nend\nprint(Mode.hi(Mode.On), Mode.extra(Mode.Off), Mode.hii)\n";
        let options = EmitOptions {
            foreign_impls: vec![crate::extensions::Extension {
                target: "Mode".to_string(),
                name: "extra".to_string(),
                is_static: false,
                params: String::new(),
                ret: None,
            }],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");
        let got: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert_eq!(got, ["`Mode` has no method `hii`; did you mean `hi`?"]);
    }

    /// `State.is_redy(s)` said "`State` has no variant `is_redy`" and
    /// listed the variants. A lower-case member is a method, so the
    /// report names the method and the nearest one, or lists them.
    #[test]
    fn a_misspelt_enum_method_names_the_methods() {
        let src = "enum State as\n    Empty\n    Ripe(number)\nend\nimpl State as\n    function is_ready(self): boolean\n        return $matches(self, Ripe(_))\n    end\n    function grow(self): State\n        return self\n    end\nend\nprint(State.is_redy(State.Empty), State.harvest, State.Rip)\n";

        assert_eq!(
            messages(src),
            [
                "`State` has no method `is_redy`; did you mean `is_ready`?",
                "`State` has no method `harvest`; its methods are `grow` and `is_ready`",
                "`State` has no variant `Rip`; its variants are `Empty` and `Ripe`",
            ]
        );
    }

    #[test]
    fn a_match_over_an_imported_enum_is_exhaustive() {
        let src = "import { R } from \"./e1\"\nlocal function t(r: R): number\n    return match r with\n        case R.A then 1\n        case R.B then 2\n    end\nend\nprint(t)\n";
        let options = EmitOptions {
            import_enums: vec![(
                "R".to_string(),
                vec![("A".to_string(), 0), ("B".to_string(), 0)],
            )],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");
        let messages: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert!(messages.is_empty(), "{messages:?}");
    }

    /// An enum inside an imported namespace reads under its path,
    /// `Geo.Kind`, because the module has no top-level declaration of
    /// it. The path resolved to the rendered name a local namespace
    /// writes, `Geo_Kind`, which the enum index never holds, so every
    /// arm covered nothing and the match reported.
    #[test]
    fn a_match_over_an_imported_namespace_enum_is_exhaustive() {
        let src = "import { Geo } from \"./lib\"\nlocal function t(k: Geo.Kind): number\n    return match k with\n        case Geo.Kind.Round then 1\n        case Geo.Kind.Square then 2\n    end\nend\nprint(t)\n";
        let variants = vec![("Round".to_string(), 0), ("Square".to_string(), 0)];
        let options = EmitOptions {
            import_enums: vec![("Geo.Kind".to_string(), variants.clone())],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");
        let messages: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert!(messages.is_empty(), "{messages:?}");

        // Two levels deep, and one arm short: the message names the enum
        // by its path and the variant with no arm.
        let deep = "import { Outer } from \"./lib\"\nlocal function t(k: Outer.Inner.Kind): number\n    return match k with\n        case Outer.Inner.Kind.Round then 1\n    end\nend\nprint(t)\n";
        let options = EmitOptions {
            import_enums: vec![("Outer.Inner.Kind".to_string(), variants)],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(deep, &options).expect("compiles");
        let messages: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert_eq!(
            messages,
            vec![
                "this match is not exhaustive: `Outer.Inner.Kind` has no arm for `Square`; add it or a `default` arm"
            ]
        );
    }

    /// The check artifact casts a match scrutinee to the enum. An enum
    /// inside an imported namespace reads under its path, `Geo.Kind`,
    /// which is no Luau type, so the cast wrote `:: Geo.Kind` and the
    /// Luau checker reported `Unknown type`. The emit renders the member
    /// under one flat name, and the cast now writes that name.
    #[test]
    fn a_match_casts_an_imported_namespace_enum_to_its_flat_name() {
        let variants = vec![("Small".to_string(), 0), ("Big".to_string(), 1)];
        let src = "import { Geo } from \"./lib\"\nlocal function t(k: Geo.Kind): number\n    return match k with\n        case Geo.Kind.Small then 1\n        case Big(n) then n\n    end\nend\nprint(t)\n";
        let options = EmitOptions {
            import_enums: vec![("Geo.Kind".to_string(), variants.clone())],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).expect("compiles");
        assert!(out.check.contains(":: Geo_Kind"), "{}", out.check);
        assert!(!out.check.contains(":: Geo.Kind"), "{}", out.check);

        // Two levels deep flattens every step.
        let deep = "import { Outer } from \"./lib\"\nlocal function t(k: Outer.Inner.Kind): number\n    return match k with\n        case Outer.Inner.Kind.Small then 1\n        case Big(n) then n\n    end\nend\nprint(t)\n";
        let options = EmitOptions {
            import_enums: vec![("Outer.Inner.Kind".to_string(), variants)],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(deep, &options).expect("compiles");
        assert!(out.check.contains(":: Outer_Inner_Kind"), "{}", out.check);
    }

    /// The shape scan reads a namespace member, so the module that
    /// imports the namespace knows the enum's variants.
    #[test]
    fn the_shape_scan_lists_an_enum_inside_a_namespace() {
        let src = "export namespace Outer as\n    public namespace Inner as\n        public enum Kind as\n            Round\n            Square\n        end\n    end\nend\n";
        let names: Vec<String> = crate::declarations::shapes(src)
            .iter()
            .map(|s| s.name().to_string())
            .collect();

        assert_eq!(names, vec!["Outer.Inner.Kind".to_string()]);
    }

    #[test]
    fn one_arm_that_covers_every_value_needs_no_branch() {
        // `(else v)` is not Luau, so the check artifact writes the value
        // alone. The ship tests the one arm and raises for another value.
        let src = "enum Msg as\n    Join(number)\nend\nlocal function h(m: Msg): number\n    return match m with\n        case Join(n) then n\n    end\nend\nprint(h)\n";
        let out = crate::compile(src).unwrap();
        assert!(
            out.ship.contains(
                "if type(m) == \"table\" and m.tag == \"Join\" then m._1 else error(\"match: no arm covers this value\", 2)"
            ),
            "{}",
            out.ship
        );
        assert!(!out.check.contains("else"), "{}", out.check);
    }

    #[test]
    fn a_rejected_arm_still_writes_a_branch_that_parses() {
        let src = "enum Msg as\n    Join(number)\nend\nlocal function h(m: Msg): number\n    return match m with\n        case Join() then 0\n    end\nend\nprint(h)\n";
        let out = crate::compile(src).unwrap();
        assert!(!out.diagnostics.is_empty());
        assert!(
            out.ship.contains("return (\n        if type(m) == \"table\" and m.tag == \"Join\" then 0 else error(\"match: no arm covers this value\", 2)\n    )"),
            "{}",
            out.ship
        );
        assert!(
            out.check.contains("return (\n         0\n    )"),
            "{}",
            out.check
        );
    }

    #[test]
    fn a_payload_constructor_returns_its_own_variant() {
        // A mixed enum's union holds strings, so a method call on the
        // whole union reports. The constructor gives back one variant,
        // which carries the metatable and the impl methods.
        let src = "enum Shape as\n    Circle(number)\n    Rect(number, number)\n    Empty\nend\nprint(Shape.Rect(1, 2))\n";
        let out = crate::compile(src).unwrap();
        assert!(
            out.check.contains(
                "function Shape.Rect(_1: number, _2: number): typeof(setmetatable(({} :: any) :: { tag: \"Rect\", _1: number, _2: number }, Shape))"
            ),
            "{}",
            out.check
        );
        // The ship artifact types it the same way, for a Luau project
        // that installs the package.
        assert!(
            out.ship.contains(
                "function Shape.Rect(_1: number, _2: number): typeof(setmetatable(({} :: any) :: { tag: \"Rect\", _1: number, _2: number }, Shape))"
            ),
            "{}",
            out.ship
        );
    }

    /// `local one: Kind[] = [Kind.Slide(1)]` gave "the type arguments of
    /// `Kind` differ": the list took the variant's own type, and a list
    /// is invariant. The check artifact casts each item that constructs
    /// a variant to its enum. The ship artifact stays as it was.
    #[test]
    fn a_variant_in_a_list_literal_is_cast_to_its_enum() {
        let src = "enum Kind as\n    Slide(number)\n    Spin(number)\n    Idle\nend\nlocal one: Kind[] = [Kind.Slide(1), Kind.Idle]\nlocal t: { Kind } = { Kind.Spin(2), n = Kind.Spin(3) }\nprint(one, t)\n";
        let out = crate::compile(src).unwrap();

        assert!(
            out.check
                .contains("Array.from<<Kind>>({(Kind.Slide(1) :: Kind), Kind.Idle})"),
            "{}",
            out.check
        );
        assert!(
            out.check
                .contains("{ (Kind.Spin(2) :: Kind), n = Kind.Spin(3) }"),
            "{}",
            out.check
        );
        assert!(
            out.ship.contains("{Kind.Slide(1), Kind.Idle}"),
            "{}",
            out.ship
        );
    }

    #[test]
    fn a_match_reads_its_scrutinee_as_the_enum_in_the_check_artifact() {
        let src = "enum Shape as\n    Circle(number)\n    Rect(number, number)\n    Empty\nend\nlocal s = Shape.Rect(1, 2)\nlocal n = match s with\n    case Circle(r) then r\n    case Rect(w, h) then w\n    case Empty then 0\nend\nprint(n)\n";
        let out = crate::compile(src).unwrap();
        assert!(
            out.check.contains("local _v1 = (s) :: Shape"),
            "{}",
            out.check
        );
        // The ship artifact reads the scrutinee where it stands.
        assert!(!out.ship.contains("(s) :: Shape"), "{}", out.ship);
    }

    #[test]
    fn a_payload_enum_alias_carries_the_metatable() {
        let src = "enum Shape as\n    Circle(number)\n    Rect(number, number)\nend\n";
        let out = crate::compile(src).unwrap();
        assert!(
            out.check.contains(
                "type Shape = typeof(setmetatable(({} :: any) :: { tag: \"Circle\", _1: number }, Shape))"
            ),
            "{}",
            out.check
        );
    }

    /// `case Kind.Big(n) then`: a dotted path names the variant, so a
    /// payload list may follow it. The parser stopped at the path and
    /// reported `expected `then`, found `(``.
    #[test]
    fn a_dotted_path_carries_its_payload() {
        let src = "enum Shape as\n    Circle(number)\n    Empty\nend\nlocal s = Shape.Circle(1)\nmatch s with\n    case Shape.Circle(r) then print(r)\n    case Empty then print(0)\nend\n";
        let out = crate::compile(src).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship
                .contains("_m1.tag == \"Circle\" then local r = _m1._1"),
            "{}",
            out.ship
        );

        // A nested payload pattern reads the same, and a dotted arm
        // counts for exhaustiveness: dropping `Empty` reports it.
        let short = "enum Shape as\n    Circle(number)\n    Empty\nend\nlocal s = Shape.Circle(1)\nmatch s with\n    case Shape.Circle(r) then print(r)\nend\n";
        let got = messages(short);
        assert_eq!(
            got,
            vec![
                "this match is not exhaustive: `Shape` has no arm for `Empty`; add it or a `default` arm"
            ]
        );
    }

    /// Every variant has an arm, so what the match leaves out sits in
    /// a payload. The report names the path, one level and two.
    #[test]
    fn a_missing_nested_arm_names_its_path() {
        let one = "enum Loaded as\n    Some(Result<number, string>)\n    None\nend\nlocal l = Loaded.None\nmatch l with\n    case Some(Ok(v)) then print(v)\n    case Loaded.None then print(0)\nend\n";
        assert_eq!(
            messages(one),
            vec![
                "this match is not exhaustive: `Loaded` has no arm for `Some(Err(_))`; add it or a `default` arm"
            ]
        );

        let two = "enum Loaded as\n    Some(Result<number, string>)\n    None\nend\nenum Box as\n    Hold(Loaded)\n    Empty\nend\nlocal b = Box.Empty\nmatch b with\n    case Hold(Some(Ok(v))) then print(v)\n    case Hold(Loaded.None) then print(0)\n    case Box.Empty then print(1)\nend\n";
        assert_eq!(
            messages(two),
            vec![
                "this match is not exhaustive: `Box` has no arm for `Hold(Some(Err(_)))`; add it or a `default` arm"
            ]
        );
    }

    #[test]
    fn a_match_arm_binds_the_payload_the_variant_carries() {
        let src = "enum Shape as\n    Circle(number)\n    Rect(number, number)\nend\nlocal s = Shape.Circle(1)\nlocal n = match s with\n    case Circle(r, extra) then r\n    case Rect(w) then w\nend\nprint(n)\n";
        let got = messages(src);
        assert!(
            got.iter()
                .any(|m| m == "the variant `Circle` carries 1 value, the arm binds 2"),
            "{got:?}"
        );
        assert!(
            got.iter()
                .any(|m| m == "the variant `Rect` carries 2 values, the arm binds 1"),
            "{got:?}"
        );
    }

    #[test]
    fn a_match_arm_names_a_variant_the_enum_has() {
        let src = "enum Msg as\n    Join(number)\n    Chat(number, string)\nend\nlocal m = Msg.Join(1)\nlocal t = match m with\n    case Join(p) then \"j\"\n    case Chat(p, s) then \"c\"\n    case Quit(p) then \"q\"\nend\nprint(t)\n";
        let got = messages(src);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(
            got[0],
            "`Msg` has no variant `Quit`; its variants are `Join` and `Chat`"
        );
    }

    /// A misspelt unit variant beside `default` read as a binding that
    /// takes every value: no other arm named the enum, so nothing
    /// reported it, and the emit wrote `if true`. The head's type names
    /// the enum, and a capital that no enum owns never binds.
    #[test]
    fn a_misspelt_unit_variant_beside_default_is_an_error() {
        let decl = "enum Kind\n    Pickaxe\n    Axe\nend\n";
        let expr = format!(
            "{decl}local function h(k: Kind): string\n    return match k with\n        case Pickax then \"p\"\n        default \"x\"\n    end\nend\nprint(h)\n"
        );
        let stmt = format!(
            "{decl}local function s(k: Kind)\n    match k with\n        case Pickax then print(1)\n        default print(2)\n    end\nend\nprint(s)\n"
        );
        let want = "`Kind` has no variant `Pickax`; its variants are `Pickaxe` and `Axe`";

        assert_eq!(messages(&expr), [want]);
        assert_eq!(messages(&stmt), [want]);

        // No enum in scope to name: the capital still does not bind.
        let untyped = "local function u(x: number): string\n    return match x with\n        case Big then \"b\"\n        default \"x\"\n    end\nend\nprint(u)\n";
        let got = messages(untyped);
        assert!(
            got.len() == 1 && got[0].starts_with("`Big` is no variant of an enum in scope"),
            "{got:?}"
        );

        // A lowercase name binds, as before.
        let bind = format!(
            "{decl}local function b(k: Kind): string\n    return match k with\n        case Axe then \"a\"\n        case other then \"o\"\n    end\nend\nprint(b)\n"
        );
        assert!(messages(&bind).is_empty(), "{:?}", messages(&bind));
    }

    /// A misspelt bare variant in a payload slot named the enum of the
    /// match. The slot's declared type is the enum it lacks.
    #[test]
    fn a_misspelt_variant_in_a_payload_slot_names_the_slot_enum() {
        let src = "enum Kind\n    Pickaxe\n    Axe\nend\nenum Item\n    Tool(Kind, number)\n    Junk\nend\nlocal function h(i: Item): string\n    return match i with\n        case Tool(Pickax, _) then \"p\"\n        default \"x\"\n    end\nend\nprint(h)\n";
        assert_eq!(
            messages(src),
            ["`Kind` has no variant `Pickax`; its variants are `Pickaxe` and `Axe`"]
        );
    }

    /// A misspelt variant in `if local`, `while local`, or `local P = e`
    /// went unchecked, and the emit tested a tag that never matches. Each
    /// site now checks its pattern the way a match arm does.
    #[test]
    fn a_misspelt_variant_outside_a_match_is_an_error() {
        let decl = "enum Job\n    Idle\n    Build(string)\nend\nenum Phase\n    Wait\n    Running(Job)\nend\n";
        let src = format!(
            "{decl}local function f(job: Job, p: Phase): string\n    if local Biuld(model) = job then return model end\n    local Biuld(m2) = job else return \"idle\" end\n    if local Running(Idel) = p then return \"r\" end\n    while local Runing(j) = p do print(j) end\n    if local Idel = job then print(Idel) end\n    if local Build(Model) = job then print(Model) end\n    return m2\nend\nprint(f)\n"
        );
        let job = "`Job` has no variant `Idel`; its variants are `Idle` and `Build`";

        assert_eq!(
            messages(&src),
            [
                "`Job` has no variant `Biuld`; its variants are `Idle` and `Build`",
                "`Job` has no variant `Biuld`; its variants are `Idle` and `Build`",
                job,
                "`Phase` has no variant `Runing`; its variants are `Wait` and `Running`",
                job,
                "`Model` is no variant of an enum in scope, and a bare name in a pattern binds a new one that takes every value; import the enum that declares it, or bind a name that starts lowercase",
            ]
        );

        // A capital name on a value that may be nil, or is no enum, is a
        // plain binding. A payload name may reuse a local's name.
        let plain = format!(
            "{decl}local function g(maybe: Job?, part: Instance?, job: Job)\n    if local Current = maybe then print(Current) end\n    if local Humanoid = part then print(Humanoid) end\n    const model = \"m\"\n    if local Build(model) = job then print(model) end\nend\nprint(g)\n"
        );
        assert!(messages(&plain).is_empty(), "{:?}", messages(&plain));
        assert!(!lint_names(&plain).contains(&"pattern_shadows_local"));
    }

    /// A typo in the enum of an inner pattern named the variant as
    /// missing from the outer enum. The report names the typo.
    #[test]
    fn a_misspelt_enum_in_an_inner_pattern_names_the_head() {
        let src = "enum Item as\n    Sword(number)\n    Nothing\nend\nenum Purchase as\n    Bought(Item)\n    Denied(string)\nend\nlocal function show(r: Purchase): string\n    return match r with\n        case Purchase.Bought(Itme.Sword(d)) then tostring(d)\n        default \"x\"\n    end\nend\nprint(show)\n";
        assert_eq!(
            messages(src),
            ["`Itme` is not an enum in scope; `Item` has the variant `Sword`"]
        );
    }

    /// `Result` is the runtime's generic enum, and the file binds no
    /// `Result` table. A name under `Ok` reads its type through the
    /// parent, as under any generic enum.
    #[test]
    fn a_name_under_a_nested_result_reads_no_result_table() {
        let src = "enum Loaded as\n    Some(Result<number, string>)\n    None\nend\nlocal l = Loaded.None\nmatch l with\n    case Loaded.Some(Ok(n)) then print(n)\n    default print(0)\nend\n";
        let options = EmitOptions {
            check: true,
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(!out.check.contains("Result.Ok("), "{}", out.check);
        assert!(out.check.contains("_x.tag == \"Ok\""), "{}", out.check);
    }

    /// A name that a nested variant binds takes the payload type in the
    /// check artifact; the checker reads the refined path as `never`.
    #[test]
    fn a_nested_variant_types_its_binding() {
        let src = "enum Item as\n    Sword(number)\n    Nothing\nend\nenum Purchase as\n    Bought(Item)\n    Denied(string)\nend\nlocal r = Purchase.Denied(\"no\")\nmatch r with\n    case Purchase.Bought(Item.Sword(d)) then print(d)\n    default print(0)\nend\n";
        let options = EmitOptions {
            check: true,
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check
                .contains("local d = ((_m1 :: any)._1._1 :: typeof(Item.Sword(nil :: any)._1))"),
            "{}",
            out.check
        );
        // The test below the top narrows nothing.
        assert!(
            out.check.contains(
                "((type((_m1 :: any)._1) == \"table\" and (_m1 :: any)._1.tag == \"Sword\") :: boolean)"
            ),
            "{}",
            out.check
        );
        // The ship artifact reads the path as it is.
        let ship = crate::compile(src).unwrap().ship;
        assert!(ship.contains("local d = _m1._1._1"), "{ship}");
        assert!(
            ship.contains("type(_m1._1) == \"table\" and _m1._1.tag == \"Sword\" then"),
            "{ship}"
        );

        // An `import type` binds no table to call the constructor on, so
        // a function narrows a parameter of the slot's type.
        let typed = "import type { Item } from \"./lib\"\nimport { Purchase } from \"./lib\"\nlocal function f(r: Purchase)\n    match r with\n        case Purchase.Bought(Item.Sword(d)) then print(d)\n        default print(0)\n    end\nend\nprint(f)\n";
        let options = EmitOptions {
            check: true,
            import_enums: vec![
                (
                    "Item".to_string(),
                    vec![("Sword".to_string(), 1), ("Nothing".to_string(), 0)],
                ),
                (
                    "Purchase".to_string(),
                    vec![("Bought".to_string(), 1), ("Denied".to_string(), 1)],
                ),
            ],
            ..EmitOptions::default()
        };
        let out = crate::compile_with(typed, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check.contains(
                "local d = ((_m1 :: any)._1._1 :: typeof((function(_x: typeof(_m1._1)) if type(_x) == \"table\" and _x.tag == \"Sword\" then return _x._1 end return error(\"\") end)(nil :: any)))"
            ),
            "{}",
            out.check
        );
    }

    /// A generic variant under an enum that is not generic has no
    /// constructor to type its payload. A function narrows a parameter of
    /// the slot's type, which the outer constructor gives. A name one
    /// level down reads its path, since only the top narrows the root.
    #[test]
    fn a_nested_generic_variant_types_its_binding() {
        let src = "enum Opt<T> as\n    Some(T)\n    Nil\nend\nenum Wrap as\n    W(Opt<string>)\n    Empty\nend\nenum Pair as\n    Both(Wrap, number)\n    Neither\nend\nlocal p = Pair.Neither\nmatch p with\n    case Pair.Both(Wrap.W(Opt.Some(s)), n) then print(s, n)\n    default print(0)\nend\n";
        let options = EmitOptions {
            check: true,
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.check.contains(
                "local s, n = ((_m1 :: any)._1._1._1 :: typeof((function(_x: typeof(Wrap.W(nil :: any)._1)) if type(_x) == \"table\" and _x.tag == \"Some\" then return _x._1 end return error(\"\") end)(nil :: any))), _m1._2"
            ),
            "{}",
            out.check
        );
    }

    /// A struct and an array pattern under a variant bind through the
    /// same function, with the test of their own level.
    #[test]
    fn a_struct_and_an_array_under_a_variant_type_their_bindings() {
        let src = "type Rec = { name: string }\nenum Box as\n    Full(Rec)\n    List({ number })\nend\nenum Order as\n    B(Box)\n    Nothing\nend\nlocal o = Order.Nothing\nmatch o with\n    case Order.B(Box.Full({ name = m })) then print(m)\n    case Order.B(Box.List([f, ...rest])) then print(f, rest)\n    default print(0)\nend\n";
        let options = EmitOptions {
            check: true,
            ..EmitOptions::default()
        };
        let out = crate::compile_with(src, &options).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        for want in [
            "local m = ((_m1 :: any)._1._1.name :: typeof((function(_x: typeof(Box.Full(nil :: any)._1)) if type(_x) == \"table\" then return _x.name end return error(\"\") end)(nil :: any)))",
            "local f, rest = ((_m1 :: any)._1._1[1] :: typeof((function(_x: typeof(Box.List(nil :: any)._1)) if type(_x) == \"table\" and #_x >= 1 then return _x[1] end return error(\"\") end)(nil :: any)))",
            "Array.slice(((_m1 :: any)._1._1 :: typeof((function(_x: typeof(Box.List(nil :: any)._1)) if type(_x) == \"table\" and #_x >= 1 then return _x end return error(\"\") end)(nil :: any))), 2)",
        ] {
            assert!(out.check.contains(want), "{want}\n{}", out.check);
        }
    }

    #[test]
    fn an_exhaustive_match_statement_closes_its_chain() {
        let src = "enum Shape as\n    Circle(number)\n    Rect(number, number)\nend\nlocal function area(s: Shape): number\n    match s with\n        case Circle(r) then\n            return r\n        case Rect(w, h) then\n            return w * h\n    end\nend\nprint(area)\n";
        let out = crate::compile(src).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship
                .contains("else error(\"match: no arm covers this value\", 2)"),
            "{}",
            out.ship
        );
    }

    /// A save loaded "Uncommon" as a `Rarity`, and the `else` of the
    /// last arm gave it Mythic's weight. The ship now tests the last arm
    /// and raises; the check artifact keeps the `else` for the checker.
    /// A last arm that takes every value stays an `else`.
    #[test]
    fn an_exhaustive_match_expression_tests_its_last_arm() {
        let src = "enum Tier as\n    Low\n    High\nend\nlocal function w(t: Tier): number\n    return match t with\n        case Tier.Low then 1\n        case Tier.High then 99\n    end\nend\nprint(w)\n";
        let out = crate::compile(src).unwrap();
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship.contains(
                "elseif t == Tier.High then 99 else error(\"match: no arm covers this value\", 2)"
            ),
            "{}",
            out.ship
        );
        assert!(out.check.contains("else 99"), "{}", out.check);

        let one = "enum One as\n    Only\nend\nlocal function w(o: One): number\n    return match o with\n        case One.Only then 1\n    end\nend\nprint(w)\n";
        let out = crate::compile(one).unwrap();
        assert!(
            out.ship.contains(
                "if o == One.Only then 1 else error(\"match: no arm covers this value\", 2)"
            ),
            "{}",
            out.ship
        );

        let bound = "local function w(n: number): number\n    return match n with\n        case 1 then 1\n        case m then m\n    end\nend\nprint(w)\n";
        let out = crate::compile(bound).unwrap();
        assert!(!out.ship.contains("error("), "{}", out.ship);
    }

    /// A literal arm covers part of the value, so a `case _` or a
    /// binding after it still makes the match exhaustive.
    #[test]
    fn a_catch_all_after_a_literal_covers() {
        for arm in ["case _ then print(2)", "case n then print(n)"] {
            let src = format!(
                "local function f(x: number)\n    match x with\n        case 1 then print(1)\n        {arm}\n    end\nend\nf(1)\n"
            );
            assert!(messages(&src).is_empty(), "{arm}: {:?}", messages(&src));
        }
        let src = "local function f(x: number)\n    match x with\n        case 1 then print(1)\n        case 2 then print(2)\n    end\nend\nf(1)\n";
        assert_eq!(
            messages(src),
            ["this match is not exhaustive; add a `default` arm"]
        );
    }

    /// A unit variant is a bare name in a pattern, so a misspelt one
    /// reads as a binding. A capital says the author meant a variant.
    #[test]
    fn a_misspelt_unit_variant_in_an_arm_reports() {
        let src = "enum Phase as\n    Lobby\n    Playing(number)\nend\nlocal function d(p: Phase): string\n    return match p with\n        case Lobby then \"a\"\n        case Playing(n) then \"b\"\n        case Finished then \"c\"\n        default \"?\"\n    end\nend\nprint(d)\n";
        let got = messages(src);
        assert!(
            got.iter().any(|m| m
                == "`Phase` has no variant `Finished`; its variants are `Lobby` and `Playing`"),
            "{got:?}"
        );
        // The arms do not cover the enum, so the `default` does run.
        assert!(
            !lint_names(src).contains(&"unreachable_default"),
            "{:?}",
            lint_names(src)
        );
        // A lowercase name is still the catch-all it has always been.
        let bound = "enum Phase as\n    Lobby\n    Playing(number)\nend\nlocal function d(p: Phase): string\n    return match p with\n        case Lobby then \"a\"\n        case rest then \"b\"\n    end\nend\nprint(d)\n";
        assert!(messages(bound).is_empty(), "{:?}", messages(bound));
    }

    #[test]
    fn an_unreachable_default_fires_on_a_match_expression() {
        let src = "enum Color as Red, Green, Blue end\nlocal function full(c: Color): string\n    return match c with\n        case Color.Red then \"r\"\n        case Color.Green then \"g\"\n        case Color.Blue then \"b\"\n        default \"?\"\n    end\nend\nprint(full)\n";
        assert!(
            lint_names(src).contains(&"unreachable_default"),
            "{:?}",
            lint_names(src)
        );
    }

    #[test]
    fn a_default_that_writes_nil_is_not_an_empty_default() {
        let src = "local function pick(t: string): string?\n    return match t with\n        case \"a\" then \"A\"\n        default nil\n    end\nend\nprint(pick)\n";
        assert!(
            !lint_names(src).contains(&"empty_default"),
            "{:?}",
            lint_names(src)
        );
    }

    #[test]
    fn a_default_with_an_empty_block_is_an_empty_default() {
        let src = "enum Color as Red, Green, Blue end\nlocal function f(c: Color)\n    match c with\n        case Color.Red then print(\"r\")\n        default\n    end\nend\nprint(f)\n";
        assert!(
            lint_names(src).contains(&"empty_default"),
            "{:?}",
            lint_names(src)
        );
    }

    /// The value of an `if local`, a match scrutinee, a `try` operand, and
    /// an `await` operand keep their chunks in the output, so the editor
    /// maps a name in them back to its own text, and references and
    /// rename find that site. A whole-line generate mapped every byte
    /// to the statement.
    #[test]
    fn a_copied_operand_maps_back_to_its_own_text() {
        let cases = [
            (
                "local items = {}\nlocal function f(key: string)\n    if local v = items:get(key) then\n        print(v)\n    end\nend\n",
                "items:get(key)",
            ),
            (
                "local items = {}\nlocal function f(key: string)\n    if not local v = items:get(key) then\n        return\n    end\n    print(v)\nend\n",
                "items:get(key)",
            ),
            (
                "local items = {}\nwhile local job = items:pop() do\n    print(job)\nend\n",
                "items:pop()",
            ),
            (
                "enum Shape as\n    Circle(number)\n    Empty\nend\nlocal shapes = { Shape.Empty }\nmatch shapes[1] with\n    case Circle(r) then print(r)\n    case Empty then print(0)\nend\n",
                "shapes[1]",
            ),
            (
                "enum Shape as\n    Circle(number)\n    Empty\nend\nlocal shapes = { Shape.Empty }\nlocal n = match shapes[1] with\n    case Circle(r) then r\n    case Empty then 0\nend\nprint(n)\n",
                "shapes[1]",
            ),
            (
                "local function parse(s: string): Result<number, string>\n    return Ok(1)\nend\nlocal function run(): Result<number, string>\n    local v = try parse(\"1\")\n    return Ok(v)\nend\nprint(run)\n",
                "parse(\"1\")",
            ),
            (
                "local function load(): Future<number>\n    return Future.resolved(1)\nend\nasync function run()\n    local v = await load()\n    print(v)\nend\n",
                "load()",
            ),
        ];

        for (src, needle) in cases {
            let options = EmitOptions {
                check: true,
                ..EmitOptions::default()
            };
            let out = crate::compile_with(src, &options).unwrap();
            assert!(
                out.diagnostics.is_empty(),
                "{needle}: {:?}",
                out.diagnostics
            );
            let at = out
                .check
                .find(needle)
                .unwrap_or_else(|| panic!("{needle}: {}", out.check)) as u32;
            let want = src.find(needle).unwrap() as u32;

            for i in 0..u32::try_from(needle.len()).unwrap() {
                assert_eq!(out.map.to_source(at + i), want + i, "{needle}: offset {i}");
            }
        }
    }

    /// The name a condition binds, `v` in `if local v = f() then`, is
    /// copied from the source into the `local v = _c1` the lowering
    /// writes, so the editor maps the declaration back to the pattern
    /// site and references on `v` find it. A destructuring pattern and
    /// a match arm copy each name the same way.
    #[test]
    fn a_bound_name_maps_back_to_its_pattern_site() {
        let cases = [
            (
                "local function f(): number?\n    return 1\nend\nif local v = f() then\n    print(v)\nend\n",
                "local v = _c1",
                "v = f()",
            ),
            (
                "local function f(): number?\n    return 1\nend\nwhile local w = f() do\n    print(w)\nend\n",
                "local w = _c1",
                "w = f()",
            ),
            (
                "local function pt(): { x: number, y: number }?\n    return { x = 1, y = 2 }\nend\nif local { x, y } = pt() then\n    print(x + y)\nend\n",
                "local x, y = _c1.x, _c1.y",
                "x, y } = pt()",
            ),
            (
                "enum Shape as\n    Circle(number)\n    Empty\nend\nlocal s = Shape.Empty\nmatch s with\n    case Circle(r) then print(r)\n    case Empty then print(0)\nend\n",
                "local r = _m1._1",
                "r) then",
            ),
        ];

        for (src, generated, at_pattern) in cases {
            let options = EmitOptions {
                check: true,
                ..EmitOptions::default()
            };
            let out = crate::compile_with(src, &options).unwrap();
            assert!(out.diagnostics.is_empty(), "{src}: {:?}", out.diagnostics);
            let at =
                out.check
                    .find(generated)
                    .unwrap_or_else(|| panic!("{generated}: {}", out.check)) as u32;
            let want = src.find(at_pattern).unwrap() as u32;
            let name_at = at + "local ".len() as u32;

            assert_eq!(out.map.to_source(name_at), want, "{generated}");
            assert!(!out.map.is_generated(name_at), "{generated}");
        }
    }

    /// A struct pattern of an imported struct covers it, as one of this
    /// file's own does. A dotted path names a struct through a module
    /// or a namespace, and a namespace member tests its flat name.
    #[test]
    fn a_struct_pattern_covers_an_imported_or_qualified_struct() {
        let gem = || vec![("n".to_string(), false)];
        let options = EmitOptions {
            import_struct_fields: vec![("Gem".to_string(), gem()), ("B.Gem".to_string(), gem())],
            ..EmitOptions::default()
        };
        let compile = |src: &str| crate::compile_with(src, &options).unwrap();

        let out = compile(
            "import { Gem } from \"./gem\"\nlocal function f(g: Gem): number\n    return match g with\n        case Gem { n } then n\n    end\nend\nprint(f)\n",
        );
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        let out = compile(
            "import * as B from \"./gem\"\nlocal function f(g: B.Gem | number): number\n    return match g with\n        case B.Gem { n } then n\n        case _ then 0\n    end\nend\nprint(f)\n",
        );
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(
            out.ship.contains("getmetatable(g) == B.Gem then g.n"),
            "{}",
            out.ship
        );

        let out = compile(
            "namespace N\n    struct P\n        x: number\n    end\n    function g(p: P | number): number\n        return match p with\n            case P { x } then x\n            case _ then 0\n        end\n    end\nend\nlocal function f(p: N.P | number): number\n    return match p with\n        case N.P { x } then x\n        case _ then 0\n    end\nend\nprint(f, N.g)\n",
        );
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert_eq!(
            out.ship.matches("getmetatable(p) == N_P then p.x").count(),
            2,
            "{}",
            out.ship
        );
    }

    /// The payload slots of a variant are a product: arms that cover it
    /// only together, with no slot that covers alone, still cover it.
    /// An arm list that leaves one pair out still reports.
    #[test]
    fn payload_slots_cover_as_a_product() {
        let head = "enum Hit as\n    Landed(number)\n    Missed\nend\nenum Wrap as\n    Pair(Hit, Hit)\n    Empty\nend\nlocal function f(w: Wrap): number\n    return match w with\n        case Empty then 0\n        case Pair(Missed, _) then 1\n";
        let full = format!(
            "{head}        case Pair(Landed(n), Landed(l)) then n + l\n        case Pair(Landed(n), Missed) then n\n    end\nend\nprint(f)\n"
        );
        let gap = format!(
            "{head}        case Pair(Landed(n), Landed(l)) then n + l\n    end\nend\nprint(f)\n"
        );
        let either = format!(
            "{head}        case Pair(Landed(_), Landed(_) or Missed) then 2\n    end\nend\nprint(f)\n"
        );

        assert!(messages(&full).is_empty(), "{:?}", messages(&full));
        assert!(messages(&either).is_empty(), "{:?}", messages(&either));
        assert_eq!(
            messages(&gap),
            vec!["this match is not exhaustive; add a `default` arm"]
        );
    }

    /// `local Pt { x = y } = s` binds through a struct pattern, as the
    /// `if local` form does. `Pt` names the struct: the unused-name lint
    /// reads the names in the braces, and a nested `Pt { x }` too. The
    /// check artifact gives each pattern a local of its own, so two
    /// patterns over two structs do not share one union.
    #[test]
    fn a_struct_pattern_local_binds_the_names_in_its_braces() {
        let head = "struct Pt as\n    x: number\nend\nstruct Seg as\n    a: Pt\nend\nconst s = new Seg { a = new Pt { x = 1 } }\n";
        let src = format!(
            "{head}if local Pt {{ x }} = s.a then\n    print(x)\nend\nlocal Seg {{ a = Pt {{ x = ax }} }} = s\nconst Pt {{ x = only }} = s.a\nprint(ax, only)\n"
        );
        let out = crate::compile(&src).unwrap();

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(unused(&out.lints).is_empty(), "{:?}", out.lints);
        assert!(
            out.ship.contains("local ax = _1.a.x") && out.ship.contains("const only = _1.x"),
            "{}",
            out.ship
        );

        assert!(
            out.check.contains("\nlocal _v1 = s if not")
                && out.check.contains("\nlocal _v1 = s.a if not"),
            "{}",
            out.check
        );

        let unread =
            crate::compile(&format!("{head}if local Pt {{ x }} = s.a then\nend\n")).unwrap();
        let fixes: Vec<String> = unused(&unread.lints)
            .iter()
            .filter_map(|l| l.fix.as_ref().map(|f| f.replacement.clone()))
            .collect();
        assert_eq!(fixes, ["x = _x"]);
    }

    /// A match that holds a parse error lost the arm it could not read,
    /// so it reports that error alone and no missing arm.
    #[test]
    fn a_match_with_a_broken_arm_claims_no_coverage() {
        let head = "enum Hit as\n    Block(number)\n    Miss\nend\nlocal function f(h: Hit)\n    match h with\n        case Block(n) then print(n)\n";

        assert_eq!(
            messages(&format!("{head}        case\n    end\nend\nprint(f)\n")),
            ["expected a pattern after `case`"]
        );
        assert_eq!(
            messages(&format!(
                "{head}        case Miss(\n    end\nend\nprint(f)\n"
            )),
            ["this arm opens `(` and never closes it; write `)` before `then`"]
        );
        assert_eq!(
            messages(&format!("{head}    end\nend\nprint(f)\n")),
            [
                "this match is not exhaustive: `Hit` has no arm for `Miss`; add it or a `default` arm"
            ]
        );
    }

    /// A let-else whose `else` falls through runs the code after it with
    /// no match: the names read the wrong payload. The `else` must leave.
    #[test]
    fn a_let_else_must_leave() {
        let get = "local function get(n: number)\n    return if n > 0 then Ok(n) else Err(\"none\")\nend\n";
        let leaves = [
            "local function f()\n    local Ok(v) = get(0) else\n        return\n    end\n    print(v)\nend\nf()\n",
            "local Ok(v) = get(0) else\n    error(\"no value\")\nend\nprint(v)\n",
            "local function f(x: boolean)\n    local Ok(v) = get(0) else\n        if x then return else error(\"x\") end\n    end\n    print(v)\nend\nf(true)\n",
            "local function f()\n    local Ok(v) = get(0) else\n        do\n            return\n        end\n    end\n    print(v)\nend\nf()\n",
            "for i = 1, 3 do\n    local Ok(v) = get(i) else\n        break\n    end\n    print(v)\nend\n",
            "for i = 1, 3 do\n    local Ok(v) = get(i) else\n        continue\n    end\n    print(v)\nend\n",
        ];
        for body in leaves {
            assert!(messages(&format!("{get}{body}")).is_empty(), "{body}");
        }

        let falls = [
            "local Ok(v) = get(0) else\n    print(\"x\")\nend\nprint(v)\n",
            "local Ok(v) = get(0) else end\nprint(v)\n",
            "local function f(x: boolean)\n    local Ok(v) = get(0) else\n        if x then return end\n    end\n    print(v)\nend\nf(true)\n",
            "local function f()\n    local Ok(v) = get(0) else\n        for i = 1, 2 do\n            break\n        end\n    end\n    print(v)\nend\nf()\n",
            "const Ok(v) = get(0) else\n    print(\"x\")\nend\nprint(v)\n",
        ];
        for body in falls {
            let found = messages(&format!("{get}{body}"));
            assert!(
                found.len() == 1
                    && found[0].starts_with("the `else` of a pattern `local` must leave"),
                "{body}\n{found:?}"
            );
        }
    }

    const GENERIC: &str = "this match is not exhaustive; add a `default` arm";

    /// A compile with `AlloyExperimentalStringUnionMatch` on.
    fn union_compiled(src: &str) -> Result<crate::Output, crate::CompileError> {
        let options = crate::EmitOptions {
            fflags: toml::from_str("AlloyExperimentalStringUnionMatch = true").unwrap(),
            ..crate::EmitOptions::default()
        };

        crate::compile_with(src, &options)
    }

    fn union_messages(src: &str) -> Vec<String> {
        union_compiled(src)
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect()
    }

    /// With the flag off a match over a string union keeps the rule of
    /// any literal match: it needs a `default` arm.
    #[test]
    fn a_string_union_match_needs_its_flag() {
        let src = "type Mode = \"a\" | \"b\"\nlocal function f(m: Mode)\n    match m with\n        case \"a\" then print(1)\n        case \"b\" then print(2)\n    end\nend\nf(\"a\")\n";
        let got: Vec<String> = crate::compile(src)
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect();
        assert_eq!(got, [GENERIC]);
        assert!(union_messages(src).is_empty());
    }

    /// A match with no `default` over a name whose annotation is a
    /// union of string literals names each literal with no arm, in the
    /// words of the enum report. Each form of the match and of the
    /// declaration reports.
    #[test]
    fn a_match_over_a_string_union_names_the_missing_literals() {
        let alias = "type Mode = \"idle\" | \"run\" | \"jump\"\n";
        let jump = "this match is not exhaustive: `Mode` has no arm for `\"jump\"`; add it or a `default` arm";
        let cases = [
            // The statement form, on a parameter.
            "local function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case \"run\" then print(2)\n    end\nend\nf(\"idle\")\n",
            // The expression form.
            "local function f(m: Mode)\n    return match m with\n        case \"idle\" then 1\n        case \"run\" then 2\n    end\nend\nprint(f(\"idle\"))\n",
            // `or` alternatives in one arm.
            "local function f(m: Mode)\n    return match m with\n        case \"idle\" or \"run\" then 1\n    end\nend\nprint(f(\"idle\"))\n",
            // A guarded arm does not cover its literal.
            "local function f(m: Mode, ok: boolean)\n    return match m with\n        case \"idle\" or \"run\" then 1\n        case \"jump\" where ok then 2\n    end\nend\nprint(f(\"idle\", true))\n",
            // A local and a `const`.
            "local m: Mode = \"idle\"\nmatch m with\n    case \"idle\" then print(1)\n    case \"run\" then print(2)\nend\n",
            "const m: Mode = \"idle\"\nconst r = match m with\n    case \"idle\" then 1\n    case \"run\" then 2\nend\nprint(r)\n",
        ];

        for body in cases {
            assert_eq!(union_messages(&format!("{alias}{body}")), [jump], "{body}");
        }

        // An inline union has no name, so the report writes the type.
        let inline = "local function f(k: \"a\" | \"b\")\n    match k with\n        case \"a\" then print(1)\n    end\nend\nf(\"a\")\n";
        assert_eq!(
            union_messages(inline),
            [
                "this match is not exhaustive: `\"a\" | \"b\"` has no arm for `\"b\"`; add it or a `default` arm"
            ]
        );

        // An alias of an alias, with members of its own.
        let chain = "type Ground = \"idle\" | \"run\"\ntype Mode = Ground | \"jump\" | \"fall\"\nlocal function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case \"jump\" then print(2)\n    end\nend\nf(\"idle\")\n";
        assert_eq!(
            union_messages(chain),
            [
                "this match is not exhaustive: `Mode` has no arm for `\"run\"` and `\"fall\"`; add them or a `default` arm"
            ]
        );

        assert_eq!(crate::docs::kind_for(jump), "ExhaustiveMatch");
    }

    /// `T?` and `T | nil` add `nil` to the union, and `case nil` is its
    /// arm.
    #[test]
    fn an_optional_string_union_needs_an_arm_for_nil() {
        let alias = "type Mode = \"idle\" | \"run\"\ntype Maybe = Mode?\n";

        for ty in ["Maybe", "Mode?", "Mode | nil", "\"idle\" | \"run\" | nil"] {
            let head = format!(
                "{alias}local function f(m: {ty})\n    return match m with\n        case \"idle\" then 1\n        case \"run\" then 2\n"
            );
            let tail = "    end\nend\nprint(f(\"idle\"))\n";

            assert_eq!(
                union_messages(&format!("{head}{tail}")),
                [format!(
                    "this match is not exhaustive: `{ty}` has no arm for `nil`; add it or a `default` arm"
                )]
            );
            let full = format!("{head}        case nil then 3\n{tail}");
            assert!(
                union_messages(&full).is_empty(),
                "{ty}: {:?}",
                union_messages(&full)
            );
        }
    }

    /// Arms that cover every literal of the union need no `default`.
    /// The type comes from annotation text and the value can be wider
    /// at run time, so the emit raises on a value with no arm, and a
    /// `default` under such arms draws no `unreachable_default`.
    #[test]
    fn a_match_that_covers_a_string_union_is_exhaustive() {
        let alias = "type Mode = \"idle\" | \"run\" | \"jump\"\n";
        let statement = format!(
            "{alias}local function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case \"run\" or \"jump\" then print(2)\n    end\nend\nf(\"idle\")\n"
        );
        let value = format!(
            "{alias}local function f(m: Mode)\n    return match m with\n        case \"idle\" then 1\n        case 'run' then 2\n        case \"jump\" then 3\n    end\nend\nprint(f(\"idle\"))\n"
        );
        let with_default = format!(
            "{alias}local function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case \"run\" or \"jump\" then print(2)\n        default print(3)\n    end\nend\nf(\"idle\")\n"
        );
        let binding = format!(
            "{alias}local function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case other then print(other)\n    end\nend\nf(\"idle\")\n"
        );

        for src in [&statement, &value, &with_default, &binding] {
            assert!(
                union_messages(src).is_empty(),
                "{src}\n{:?}",
                union_messages(src)
            );
            assert!(!lint_names(src).contains(&"unreachable_default"), "{src}");
        }

        for src in [&statement, &value] {
            let out = union_compiled(src).unwrap().ship;
            assert!(
                out.contains("else error(\"match: no arm covers this value\", 2)"),
                "{out}"
            );
        }
    }

    /// The check reads text. When the text does not give the head one
    /// annotation that resolves in this file, the report names no
    /// literal: a wrong name is worse than the plain report.
    #[test]
    fn a_string_union_the_text_cannot_resolve_names_no_literal() {
        let alias = "type Mode = \"idle\" | \"run\" | \"jump\"\n";
        let arms = "        case \"idle\" then print(1)\n        case \"run\" then print(2)\n    end\nend\nprint(f)\n";
        let heads = [
            // A local with no annotation hides the parameter.
            "local function f(m: Mode)\n    local m = tostring(m)\n    match m with\n",
            // No annotation at all.
            "local function f(m)\n    match m with\n",
            // The same name with another annotation in this file.
            "local function g(m: string)\n    print(m)\nend\nprint(g)\nlocal function f(m: Mode)\n    match m with\n",
            // A destructured field has no annotation slot.
            "local function g(m: Mode)\n    print(m)\nend\nprint(g)\nlocal function f(t: { m: string })\n    local { m } = t\n    match m with\n",
            // The name is in no scope here; the annotation is from `g`.
            "local function g(m: Mode)\n    print(m)\nend\nprint(g)\nlocal function f()\n    match m with\n",
            // The head is not a plain name.
            "local function f(t: { m: Mode })\n    match t.m with\n",
            // The alias is not of this file.
            "local function f(m: Other.Mode)\n    match m with\n",
            "local function f(m: Elsewhere)\n    match m with\n",
            // Type parameters, and a member that is no string literal.
            "type Pick<T> = \"idle\" | \"run\" | T\nlocal function f(m: Pick<\"jump\">)\n    match m with\n",
            "type Wide = Mode | number\nlocal function f(m: Wide)\n    match m with\n",
            "type Both = Mode & string\nlocal function f(m: Both)\n    match m with\n",
            "local function f(m: Mode | string)\n    match m with\n",
            "local function f(m: { Mode })\n    match m with\n",
            // Two declarations of the alias name.
            "local function g()\n    type Mode = \"idle\" | \"run\"\n    local m: Mode = \"idle\"\n    print(m)\nend\nprint(g)\nlocal function f(m: Mode)\n    match m with\n",
        ];

        for head in heads {
            assert_eq!(
                union_messages(&format!("{alias}{head}{arms}")),
                [GENERIC],
                "{head}"
            );
        }

        // An arm binds the name again, in each form of the match.
        let rebound = format!(
            "{alias}local function f(m: Mode, t: {{ string }})\n    match t with\n        case [ m ] then\n            match m with\n                case \"idle\" then print(1)\n            end\n        default print(2)\n    end\n    print(m)\nend\nprint(f)\n"
        );
        assert_eq!(union_messages(&rebound), [GENERIC]);
        let rebound = format!(
            "{alias}local function f(m: Mode, t: {{ string }})\n    print(m)\n    return match t with\n        case [ m ] then (match m with\n            case \"idle\" then 1\n        end)\n        default 2\n    end\nend\nprint(f)\n"
        );
        assert_eq!(union_messages(&rebound), [GENERIC]);

        // An arm with another kind of pattern.
        let mixed = format!(
            "{alias}local function f(m: Mode)\n    match m with\n        case \"idle\" then print(1)\n        case {{ kind = \"x\" }} then print(2)\n    end\nend\nprint(f)\n"
        );
        assert_eq!(union_messages(&mixed), [GENERIC]);

        // Two heads.
        let two = format!(
            "{alias}local function f(m: Mode, n: Mode)\n    match m, n with\n        case \"idle\", \"idle\" then print(1)\n    end\nend\nprint(f)\n"
        );
        assert_eq!(union_messages(&two), [GENERIC]);
    }
}
