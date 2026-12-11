//! The documentation of every Alloy construct, in one table.
//!
//! The server answers a hover and a completion from it, and `alloy doc`
//! prints it. A key is the word as written, with its sigil: `struct`,
//! `??=`, `$dbg`, `@derive`, `derive:Eq`, and `topic:strict` for the
//! articles that no token names.

mod book;
mod keywords;
mod members;
mod table;

pub use book::{BOOK, LINT_CODE, SITE, Section, book_url, section};
pub use keywords::ALLOY_KEYWORDS;
pub use members::{
    MEMBER_KINDS, MEMBERS, Member, MemberKind, TYPE_SIGNATURES, member, member_fits, member_hover,
    member_markdown, member_names, member_owner, member_spot, members, split_member, type_head,
    type_markdown, type_signature, value_head,
};
pub use table::{STYLE, TABLE, keys_with_prefix, lookup};

/// The kinds a diagnostic prints, each with the book section that
/// explains it. `alloy doc <kind>` opens the section, so every kind
/// `kind_for` and the checker name has a row here.
pub const KINDS: &[(&str, &str)] = &[
    ("ActorError", "3.15"),
    ("AlloyError", "4.1"),
    ("AsyncError", "3.3"),
    ("AttributeContract", "3.11"),
    ("AttributeError", "3.11"),
    ("BoundError", "3.6"),
    ("ConstError", "6.1"),
    ("ConstructorError", "3.6"),
    ("DataError", "5.11"),
    ("DeclareError", "6.1"),
    ("DirectiveError", "4.4"),
    ("DuplicateError", "6.1"),
    ("EnumError", "3.4"),
    ("ExhaustiveMatch", "4.2"),
    ("ImportError", "3.2"),
    ("IngotError", "5.12"),
    ("InternalError", "4.1"),
    ("LuauLimit", "5.1"),
    ("MacroError", "3.10"),
    ("MarkupError", "3.13"),
    ("ParallelError", "3.15"),
    ("ReservedWord", "6.1"),
    ("ResultError", "4.1"),
    ("StructError", "3.6"),
    ("SyntaxError", "6.1"),
    ("TargetError", "5.8"),
    ("TestError", "3.14"),
    ("TraitContract", "3.6"),
    ("TypeError", "5.4"),
    ("UnknownModule", "3.2"),
    ("WireType", "4.3"),
];

/// The section a kind name opens, in any case: `alloy doc structerror`
/// opens what `alloy doc StructError` does.
pub fn kind_section(name: &str) -> Option<&'static Section> {
    KINDS
        .iter()
        .find(|(kind, _)| kind.eq_ignore_ascii_case(name))
        .and_then(|(_, number)| section(number))
}

/// The kinds a section explains, for its page.
pub fn section_kinds(number: &str) -> Vec<&'static str> {
    KINDS
        .iter()
        .filter(|(_, n)| *n == number)
        .map(|(kind, _)| *kind)
        .collect()
}

/// The words of a diagnostic, lower case, and the kind they name. The
/// first match wins, from the most specific wording to the least.
const KIND_RULES: &[(&[&str], &str)] = &[
    (&["internal:"], "InternalError"),
    // A form of the Roblox layer on another platform. The report names
    // the form, `remote` or `@cfg(server)`, which a rule below would read.
    (
        &["is roblox syntax, and [target] platform is"],
        "TargetError",
    ),
    // A std module that needs a host, on Roblox or on the plain VM.
    (
        &["needs the lune or lute platform, and [target] platform is"],
        "TargetError",
    ),
    // A limit of the Luau compiler. The report quotes a name of the
    // module, which could reach any rule below.
    (&["luau cannot compile this module"], "LuauLimit"),
    // The condition of an attribute contract. A report quotes the
    // condition and the names of the author, `result` among them, which
    // could reach any rule below.
    (
        &["a contract condition", "` asks for `"],
        "AttributeContract",
    ),
    // A static of a type. A report names the author's members, which
    // could reach any rule below.
    (&["not a field of a value"], "ConstructorError"),
    (&["is a `static const`"], "ConstError"),
    (&["a unit enum is a string"], "EnumError"),
    (
        &[
            "`static ",
            "`static` is not final",
            "`static` belongs",
            "a static ",
            "is a static of",
            "as a static",
            "static `",
        ],
        "StructError",
    ),
    // An import with a `with` clause. A report quotes the path of a
    // file and the name of a type, which could reach any rule below.
    (&["is not utf-8 at byte"], "DataError"),
    (&["`declare module`"], "DeclareError"),
    (
        &[
            "with takes one key, type",
            "`with` on an import",
            "is no module. import it with",
            "no import type \"",
            "\" reads json, and",
            "\" reads toml, and",
            "import gives one value",
            "an import type reads a file",
            "a file builds to one module",
        ],
        "ImportError",
    ),
    // Parallel Luau. A report names the author's message and function
    // names, which could reach any rule below, `Result` among them.
    (
        &[
            "a message takes `reply(...)` and then `as parallel`",
            "a message writes `reply(...)` before",
        ],
        "SyntaxError",
    ),
    (&["an actor message carries only data"], "WireType"),
    (
        &["a `parallel` block", "the parallel handler of"],
        "ParallelError",
    ),
    (
        &[
            "`.actor.`",
            "message `",
            "a message takes",
            "a message reaches",
            "a message binds",
            "a message call",
        ],
        "ActorError",
    ),
    // A struct field with no name. The report quotes the field, so a
    // name like `result` or `remote` would reach a rule below.
    (&["a struct takes each field by name"], "StructError"),
    // A negation the analyzer cannot build, said before it tries.
    (&["negates twice", "luau cannot negate"], "TypeError"),
    // A name after the rest of a pattern: the parser's report, which
    // the struct rule below would read by its word `fields`.
    (
        &["takes the fields that are left", "`...rest` takes no type"],
        "SyntaxError",
    ),
    // A parameter pattern whose type is missing, doubled, partial, or
    // optional. A field its struct lacks reads as the struct literal's
    // report of the same words.
    (
        &[
            "has no type; annotate the parameter",
            "states the shape twice",
            "types some fields and not others",
            "a pattern needs a value",
        ],
        "TypeError",
    ),
    // The removal report names a declaration kind, which the rules
    // below would read as the kind's own family. The `export *` report
    // names the forms Alloy takes, and the same holds.
    (&["`global` is removed", "has no `export *"], "ImportError"),
    // An attribute's argument list that never closes. The report names
    // the attribute, which could reach any rule below.
    // A block with no `end`. The report names the word that opened
    // it, `export` or `struct`, which a rule below would read.
    (
        &["and never closes it; write", "needs an `end`"],
        "SyntaxError",
    ),
    // Luau's attribute list and `@allow`. The words of a lint name in
    // the report could reach any rule below. A std module's attribute
    // path names the module, which the std rule below would read.
    (
        &[
            "has no attribute `",
            "in this list twice",
            "`deprecated` takes",
            "`native` takes no argument",
            "`checked` takes no argument",
            "`@allow`",
            "and `@allow` quiets lints",
        ],
        "AttributeError",
    ),
    // A std name with no import, and a std import that names nothing.
    // The name in the report could reach any rule below.
    (
        &[
            "is in the std; write",
            "is no std module",
            "the std has no",
            "; it is in \"@alloy/std",
            "\"@alloy/std\" has no",
            "\"@alloy/std/",
        ],
        "ImportError",
    ),
    // An attribute on a target it does not take. The report names the
    // targets, and `remote`, `test` or `struct` would reach a rule below.
    (&["has no meaning on"], "AttributeError"),
    // A member of a namespace reached by its bare name. The author's
    // name sits in the report, so a name like `remote_ctl` or
    // `testatr` would reach the wire or the test rule below.
    (&["is an attribute of"], "AttributeError"),
    (&["is a macro of"], "MacroError"),
    (&["needs `as` before its body"], "SyntaxError"),
    // The forms a Luau user writes from another language. Each names
    // the Alloy form, and the rules below would read the declaration
    // word in the sentence as that declaration's own family.
    (&["closes with `end`, not braces"], "SyntaxError"),
    (&["one name holds one declaration"], "DuplicateError"),
    // A variant or an enum method that takes a name the emit gives the
    // enum. The words `type test` and `field` in the sentence would
    // reach the test rule and the struct rule below.
    (
        &[
            "a variant cannot be named",
            "an enum method cannot be named",
        ],
        "EnumError",
    ),
    (&["a comment starts with"], "SyntaxError"),
    (&["interpolation hole is empty"], "SyntaxError"),
    (
        &[
            "has no `++`",
            "has no `let`",
            "has no `mut`",
            "type arguments at a call take",
        ],
        "SyntaxError",
    ),
    // A pattern that binds the name the match head aliased, and two
    // values of one head under one name. No rule below reads either
    // sentence, and the default kind is not the one the parser
    // reports them as.
    (
        &["is the alias of the match", "the alias of another value"],
        "SyntaxError",
    ),
    // An arm that holds the other form: a value where a statement arm
    // goes, and statements where an expression arm goes. The parser
    // reports both, and no rule below reads either sentence.
    (&["arm takes a statement"], "SyntaxError"),
    (&["`declare` takes", "`declare` belongs"], "DeclareError"),
    // A header the parser cannot read. The `trait` rule below would
    // read the word as a contract report.
    (&["takes no type parameters"], "SyntaxError"),
    // A turbofish inside a type argument list; the parser reports it.
    (
        &[
            "a type is written",
            "a type takes its arguments in one",
            // The rules read the message in lower case.
            "is rust's arm",
            "`default` takes no",
            "a `match` head ends in `with`",
            "a guard reads `where`",
            "a match whose arms run statements",
            "this arm gives no value",
            "alternatives join with `or`",
        ],
        "SyntaxError",
    ),
    (&["markup:"], "MarkupError"),
    (&["names no module"], "UnknownModule"),
    (&["is a script, not a module"], "UnknownModule"),
    (&["returns nothing to import"], "UnknownModule"),
    (&["ingot `"], "IngotError"),
    (&["reserved word"], "ReservedWord"),
    (&["is already declared in"], "DeclareError"),
    (&["a definitions file cannot reach"], "DeclareError"),
    // A namespace or a function used above its declaration. The struct
    // and enum forms name their own kind in the sentence. The function
    // form carries the author's name, and `remote` or `trait` as that
    // name would reach the rules below.
    (
        &["move the namespace above it", "move the function above it"],
        "DeclareError",
    ),
    (
        &["in macro expansion", "returns from the function"],
        "MacroError",
    ),
    (
        &[
            "not exhaustive",
            "no arm for",
            "a bare name in a pattern binds",
        ],
        "ExhaustiveMatch",
    ),
    // The `impl` header names a struct and an enum in one sentence;
    // the enum rule below would take it.
    (&["an `impl` targets"], "StructError"),
    (
        &["remote", "holds a whole number from", "`@wire`"],
        "WireType",
    ),
    (&["cannot reach past a `try do`"], "ResultError"),
    (&["directive"], "DirectiveError"),
    (&["result"], "ResultError"),
    // After `result`, so `try await` on a Result keeps that kind.
    (&["await", "async"], "AsyncError"),
    (&["a `const`"], "ConstError"),
    // Before the test rule: `test ` also matches a struct the user
    // named `Test`, and a message about constructing one says
    // `new Test { ... }`. The `new ` marker is the narrower of the
    // two, so it answers first.
    (&["`new ", "constructor", "construct"], "ConstructorError"),
    // Before the `@test` rule: `@test` on a method is about where
    // the attribute goes, not about a test.
    (&["goes on a function, not a method"], "AttributeError"),
    (&["@test", "test "], "TestError"),
    (&["@cfg"], "AttributeError"),
    // An intrinsic names itself with its sigil: `$nameof`, `$map`.
    (&["macro", "`$"], "MacroError"),
    // An attribute contract: the report names the attribute and the
    // clause it broke. Above the import rule, because the word
    // `requires` holds the word `require`.
    (
        &["` requires ", "`each ", "`requires`"],
        "AttributeContract",
    ),
    (&["attribute", "derive"], "AttributeError"),
    (&["data file"], "DataError"),
    // A module the importer names that the parser cannot read. The
    // words of the report name neither `import` nor `module`.
    (&["does not parse"], "ImportError"),
    (&["import", "export", "require", "module"], "ImportError"),
    // A bound on a generic. Before the trait rule: the report names
    // the trait the bound asks for, and it is about the argument.
    (&["does not implement"], "BoundError"),
    (
        &["does not write", "parameters in", "trait"],
        "TraitContract",
    ),
    (&["field", "sealed", "struct"], "StructError"),
    (&["variant", "enum"], "EnumError"),
    (
        &[
            "expected",
            "unexpected",
            "unterminated",
            "needs a",
            "found",
            "cannot follow",
        ],
        "SyntaxError",
    ),
];

/// The kind of a compiler diagnostic, from its text: the word before
/// the colon in `ReservedWord: ...`, the way the checker names its own.
pub fn kind_for(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();

    KIND_RULES
        .iter()
        .find(|(words, _)| words.iter().any(|w| m.contains(w)))
        .map(|(_, kind)| *kind)
        .unwrap_or("AlloyError")
}

/// A compiler diagnostic as the editor and the CLI show it: its kind,
/// a colon, its text.
pub fn labeled(message: &str) -> String {
    // `markup:` names the kind, and the kind prints in front of the
    // text; printing both says it twice.
    let text = message.strip_prefix("markup: ").unwrap_or(message);

    format!("{}: {text}", kind_for(message))
}

/// The book section a compiler diagnostic prints as its code: the
/// section of its kind. `alloy doc 6.1` then lists `DuplicateError`,
/// the kind the line names, and `alloy doc DuplicateError` opens 6.1.
pub fn code_for(message: &str) -> Option<&'static str> {
    kind_section(kind_for(message)).map(|s| s.number)
}

#[cfg(test)]
mod tests {
    /// `alloy doc <kind>` opens a section for every kind a diagnostic
    /// prints: the ones `kind_for` names, its fallback, and the ones
    /// the type checker names.
    /// `kind_for` reads the message in lower case, so a rule word with a
    /// capital never matched: "is Rust's arm" fell to `AlloyError`.
    #[test]
    fn every_kind_rule_word_is_lower_case() {
        for (words, kind) in super::KIND_RULES {
            for w in *words {
                assert_eq!(*w, w.to_ascii_lowercase(), "{kind}");
            }
        }

        for message in [
            "an arm reads `case Ok(v) then ...`; `=>` after a pattern is Rust's arm",
            "`default` takes no `then`: write `default \"x\"`",
            "a `match` head ends in `with`: `match n with`",
        ] {
            assert_eq!(super::kind_for(message), "SyntaxError", "{message}");
        }
    }

    #[test]
    fn every_diagnostic_kind_names_a_section() {
        let named = super::KIND_RULES
            .iter()
            .map(|(_, kind)| *kind)
            .chain(["AlloyError", "TypeError"]);

        for kind in named {
            assert!(
                super::kind_section(kind).is_some(),
                "`{kind}` opens no section"
            );
        }

        for (kind, number) in super::KINDS {
            assert!(
                super::section(number).is_some(),
                "{kind}: no section {number}"
            );
            assert_eq!(
                super::kind_section(&kind.to_ascii_lowercase()).map(|s| s.number),
                Some(*number)
            );
        }
    }

    /// The code a diagnostic prints is the section of its kind, so the
    /// page that code opens lists the kind in its `Reports:` line.
    #[test]
    fn every_kind_is_listed_by_the_section_its_code_opens() {
        for (kind, _) in super::KINDS {
            let code = super::kind_section(kind).map(|s| s.number).unwrap();

            assert!(
                super::section_kinds(code).contains(kind),
                "{kind}: section {code} does not list it"
            );
        }
    }

    /// A name the enum's emit takes is an enum report. The sentence
    /// says `type test` and `field`, which other rules read.
    #[test]
    fn a_reserved_enum_name_is_an_enum_error() {
        for message in [
            "a variant cannot be named `is`; the enum's type test `E.is(v)` takes that name",
            "an enum method cannot be named `tag`; each variant keeps its name in the field `tag`",
        ] {
            assert_eq!(super::kind_for(message), "EnumError", "{message}");
        }
    }

    /// An attribute list that never closes is the parser's report,
    /// whatever the attribute's name reads as.
    #[test]
    fn an_unclosed_attribute_is_a_syntax_error() {
        let message = "`@deprecated` opens `{` and never closes it; write `})` after its arguments";

        assert_eq!(super::kind_for(message), "SyntaxError");
    }

    /// Each report of an import with a `with` clause has the kind its
    /// RFC gives it. The path and the type a report quotes are the
    /// author's, and reach no other rule.
    #[test]
    fn an_import_type_report_has_its_kind() {
        for (message, kind) in [
            (
                "\"./struct.md\" is no module. Import it with with { type = \"text\" }",
                "ImportError",
            ),
            (
                "no import type \"csv\"; declare it in a .d.aly: declare module \"*\" with { type = \"csv\" } from \"<decoder>\"",
                "ImportError",
            ),
            ("with takes one key, type", "ImportError"),
            (
                "type = \"json\" reads JSON, and limits.toml is TOML",
                "ImportError",
            ),
            (
                "a text import gives one value; bind it with a bare name",
                "ImportError",
            ),
            (
                "\"./enum\" is an Alloy module; an import type reads a file",
                "ImportError",
            ),
            (
                "notes.bin is read as text by ui/help.aly:3 and as bytes here; a file builds to one module",
                "ImportError",
            ),
            (
                "notes.bin is not UTF-8 at byte 412; import it with with { type = \"bytes\" }",
                "DataError",
            ),
            (
                "`declare module` takes a pattern with one `*` at most, and \"*/*\" holds 2",
                "DeclareError",
            ),
            (
                "`with` on an import is not final; set `AlloyExperimentalImportAttributesSyntax = true` under `[fflags]` in alloy.toml to use it",
                "ImportError",
            ),
        ] {
            assert_eq!(super::kind_for(message), kind, "{message}");
        }
    }

    /// A missing `end` is the parser's report. `export` on line 1 read
    /// as an import report, ImportError(3.2).
    #[test]
    fn a_missing_end_is_a_syntax_error() {
        for word in ["export", "function", "struct", "enum"] {
            let message = format!("`{word}` on line 1 needs an `end`");

            assert_eq!(super::kind_for(&message), "SyntaxError", "{message}");
        }
    }

    /// The `Future` entry documents every member the std declares. The
    /// two drift apart the moment the std grows a method, and the doc
    /// is the only place a reader looks.
    #[test]
    fn the_future_topic_names_every_member_of_the_std() {
        let documented = super::member_names("Future");
        let mut names: Vec<&str> = Vec::new();

        // The members of the type: `read name: (...) -> ...`.
        let at = crate::runtime::SOURCE
            .find("export type Future<T, R... = ()> = {")
            .expect("Future type");
        let body = &crate::runtime::SOURCE[at..];
        let end = body.find("\n}").expect("end of the type");

        for line in body[..end].lines() {
            if let Some(rest) = line.trim().strip_prefix("read ")
                && let Some(name) = rest.split(':').next()
                && !name.starts_with("__")
            {
                names.push(name);
            }
        }

        // The statics: `function Future.name<T>(...)`.
        for line in crate::runtime::SOURCE.lines() {
            if let Some(rest) = line.strip_prefix("function Future.")
                && let Some(name) = rest.split(['<', '(']).next()
                && !name.starts_with("__")
            {
                names.push(name);
            }
        }

        for name in names {
            assert!(
                documented.contains(&name),
                "the std has `Future.{name}`; the members do not"
            );
        }
    }

    /// A fresh project imports each std name, so a lead example that
    /// reads a std value without its import reports an `ImportError`
    /// when a reader copies it.
    #[test]
    fn every_std_lead_example_imports_the_value_it_reads() {
        for (module, names) in crate::std_names::MODULES
            .iter()
            .chain(crate::std_names::HOST_MODULES)
        {
            for name in *names {
                let Some(text) = super::lookup(name) else {
                    continue;
                };
                let lead = text
                    .strip_prefix("```alloy\n")
                    .and_then(|t| t.split("```").next())
                    .unwrap_or_default();

                if crate::std_names::owned(name) || !lead.contains(&format!("{name}.")) {
                    continue;
                }

                let import = format!("import {{ {name} }} from \"@alloy/std/{module}\"");
                assert!(lead.contains(&import), "`{name}` reads without `{import}`");
            }
        }
    }

    /// A reader copies the lead example of an entry into a fresh project,
    /// so the first `alloy` block of each entry checks there as written.
    /// A form, a fragment, or code that needs a second file takes a bare
    /// fence instead. The type check of `alloy flux` is too slow for a
    /// unit test, so this test runs `alloy check` alone.
    #[test]
    fn every_lead_example_checks_in_a_fresh_project() {
        let dir = std::env::temp_dir().join(format!("alloy-doc-leads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("alloy.toml"), crate::config::TEMPLATE).unwrap();
        let config = crate::config::Config::load(&dir.join("alloy.toml")).unwrap();
        // A name of a host module needs a platform that has a host.
        let mut hosted = config.clone();
        hosted.target.platform = crate::config::Platform::Lune;
        let mut failed = Vec::new();

        for (key, text) in super::TABLE {
            let config = match crate::std_names::host_module_of(key) {
                Some(_) => &hosted,

                None => &config,
            };

            let Some(lead) = text
                .split("```alloy\n")
                .nth(1)
                .and_then(|t| t.split("```").next())
            else {
                continue;
            };

            std::fs::write(dir.join("src/example.aly"), lead).unwrap();
            let report = crate::build::check_project(&dir, config).unwrap();
            let errors: Vec<&str> = report
                .diagnostics
                .iter()
                .map(|(_, d)| d.message.as_str())
                .chain(report.failures.iter().map(|(_, f)| f.as_str()))
                .collect();

            if !errors.is_empty() {
                failed.push(format!("`{key}`: {}", errors.join("; ")));
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// Every member's example is Alloy the compiler accepts. A doc
    /// example that does not compile is worse than none: a reader
    /// copies it. A fresh project makes no std name ambient, so the
    /// compile does not either, and an example imports what it reads.
    #[test]
    fn every_member_example_compiles() {
        let options = crate::EmitOptions {
            std_globals: crate::std_names::Globals::None,
            ..crate::EmitOptions::default()
        };

        for (owner, members) in super::MEMBERS {
            for m in *members {
                let out = crate::compile_with(m.example, &options)
                    .unwrap_or_else(|e| panic!("{owner}.{}: {}", m.name, e.located(m.example)));

                assert!(
                    out.diagnostics.is_empty(),
                    "{owner}.{}: {}",
                    m.name,
                    out.diagnostics
                        .iter()
                        .map(|d| d.message.clone())
                        .collect::<Vec<_>>()
                        .join("; ")
                );
            }
        }
    }

    /// Every block of the style article compiles. A Luau block shows
    /// the old form, which Alloy reads too, and an Alloy block shows the
    /// form to write. `alloy init` copies the article into the agent
    /// guide, so a broken example reaches every new project.
    #[test]
    fn every_style_example_compiles() {
        let blocks: Vec<&str> = super::STYLE
            .split("```")
            .skip(1)
            .step_by(2)
            .filter_map(|b| {
                b.strip_prefix("alloy\n")
                    .or_else(|| b.strip_prefix("luau\n"))
            })
            .collect();

        assert!(blocks.len() > 10, "{} blocks", blocks.len());

        // The article shows the forms behind a flag, so each flag is on.
        let options = crate::EmitOptions {
            fflags: crate::fflags::FFlags(
                crate::fflags::FLAGS
                    .iter()
                    .map(|f| (f.name.to_string(), crate::fflags::FlagValue::Bool(true)))
                    .collect(),
            ),
            ..crate::EmitOptions::default()
        };

        for block in blocks {
            let out = crate::compile_with(block, &options)
                .unwrap_or_else(|e| panic!("{}\n{block}", e.located(block)));

            assert!(
                out.diagnostics.is_empty(),
                "{block}\n{:?}",
                out.diagnostics
                    .iter()
                    .map(|d| d.message.clone())
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A doc example shows the form the lints ask for, so a reader who
    /// copies one gets no `prefer_new` report. Every `alloy` block of
    /// the table counts, and every member example.
    #[test]
    fn no_doc_example_draws_prefer_new() {
        let blocks = super::TABLE.iter().flat_map(|(key, text)| {
            text.split("```alloy\n")
                .skip(1)
                .filter_map(|t| t.split("```").next())
                .map(move |b| (key.to_string(), b))
        });
        let examples = super::MEMBERS.iter().flat_map(|(owner, members)| {
            members
                .iter()
                .map(move |m| (format!("{owner}.{}", m.name), m.example))
        });
        let hits: Vec<String> = blocks
            .chain(examples)
            .filter_map(|(key, src)| {
                let out = crate::compile(src).ok()?;
                let lint = out.lints.iter().find(|l| l.name == "prefer_new")?;

                Some(format!("`{key}`: {}", lint.message))
            })
            .collect();

        assert!(hits.is_empty(), "{}", hits.join("\n"));
    }

    /// A member's signature opens with its own name: a static and a
    /// method carry the owner and the sigil the call takes, and a plain
    /// member may name itself alone.
    #[test]
    fn every_signature_names_its_owner_and_member() {
        for (owner, members) in super::MEMBERS {
            for m in *members {
                let heads = match m.kind {
                    super::MemberKind::Static => vec![format!("{owner}.{}", m.name)],
                    super::MemberKind::Method => vec![format!("{owner}:{}", m.name)],
                    _ => vec![format!("{owner}.{}", m.name), m.name.to_string()],
                };

                assert!(
                    heads.iter().any(|h| m.signature.starts_with(h)),
                    "{owner}.{} signs as `{}`, which opens with none of {heads:?}",
                    m.name,
                    m.signature
                );
                assert!(!m.doc.is_empty(), "{owner}.{} has no doc", m.name);
                assert!(!m.example.is_empty(), "{owner}.{} has no example", m.name);
            }
        }
    }

    /// Every entry with members is a Std entry, and none of the Std
    /// entries keeps a pipe table: a member is a section now.
    #[test]
    fn no_std_entry_holds_a_table() {
        for (key, _) in super::MEMBERS {
            let text = super::lookup(key).unwrap_or_else(|| panic!("no entry for `{key}`"));

            assert!(!text.contains("|---|"), "`{key}` still holds a table");
        }

        // `Traits` groups the shapes a bound names; it is the one std
        // entry that is not a type of its own.
        for (key, _) in super::TYPE_SIGNATURES {
            assert!(super::lookup(key).is_some(), "no entry for `{key}`");
        }

        for (key, _) in super::MEMBERS {
            assert!(
                *key == "Traits" || super::type_signature(key).is_some(),
                "`{key}` documents members and no signature"
            );
        }
    }

    /// The config blocks of the markup topic are configs a project can
    /// copy: each one loads and lowers.
    #[test]
    fn every_markup_config_block_loads() {
        let text = super::lookup("topic:markup").expect("the topic");
        let blocks: Vec<&str> = text
            .split("```toml\n")
            .skip(1)
            .filter_map(|b| b.split("```").next())
            .filter(|b| b.contains("[alx."))
            .collect();

        assert_eq!(blocks.len(), 3);

        for block in blocks {
            let config = crate::config::Config::parse(block, std::path::Path::new("alloy.toml"))
                .unwrap_or_else(|e| panic!("{e}\n{block}"));
            config
                .alx
                .to_markup()
                .unwrap_or_else(|e| panic!("{e}\n{block}"));
        }
    }

    #[test]
    fn a_dotted_topic_names_one_member() {
        assert_eq!(
            super::split_member("HashMap:get").map(|(k, m)| (k, m.name)),
            Some(("HashMap", "get"))
        );
        assert_eq!(
            super::split_member("HashMap.get").map(|(k, m)| (k, m.name)),
            Some(("HashMap", "get"))
        );
        assert_eq!(
            super::split_member("Signal.new").map(|(k, m)| (k, m.name)),
            Some(("Signal", "new"))
        );
        assert!(super::split_member("HashMap.nope").is_none());
        assert!(super::split_member("Nope.get").is_none());
        assert!(super::split_member("HashMap").is_none());
    }
}
