//! Conditional attribute contracts: a `where` on a `requires` clause,
//! folded from the arguments of each use. The feature sits behind its
//! flag.

use alloy::EmitOptions;

const ON: &str = "AlloyExperimentalConditionalContractsSyntax = true\n";

fn compiled_with(src: &str, fflags: &str) -> alloy::Output {
    let options = EmitOptions {
        fflags: toml::from_str(fflags).unwrap(),
        ..EmitOptions::default()
    };

    alloy::compile_with(src, &options).unwrap()
}

/// The reports of a source with the flag on.
fn messages(src: &str) -> Vec<String> {
    compiled_with(src, ON)
        .diagnostics
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// The one message a source reports, with no other.
#[track_caller]
fn one(src: &str) -> String {
    let m = messages(src);
    assert_eq!(m.len(), 1, "{m:?}");

    m.into_iter().next().expect("a message")
}

/// An attribute with one clause under `condition`, and one use of it on
/// an `impl` with no members. `use_site` is the attribute as the use
/// writes it.
fn gate(params: &str, condition: &str, use_site: &str) -> String {
    format!(
        "attribute gate({params}) on impl as\n    requires function Run(self) where {condition}\nend\n\nstruct S as\n    x: number\nend\n\n{use_site}\nimpl S as\nend\n\nprint(S)\n"
    )
}

/// Whether the clause of [`gate`] holds at the use. The `impl` has no
/// members, so a clause that holds reports its member, and no other
/// report is right.
#[track_caller]
fn holds(params: &str, condition: &str, use_site: &str) -> bool {
    let m = messages(&gate(params, condition, use_site));

    match m.as_slice() {
        [] => false,

        [one] if one.ends_with("`S` has no `Run`") => true,

        other => panic!("{condition:?} at {use_site:?}: {other:?}"),
    }
}

const PROVIDER: &str = concat!(
    "enum Lifecycle as\n    Init\n    Start\nend\n\n",
    "attribute provider(lifecycles: Lifecycle[], dbgVal: boolean) on impl as\n",
    "    requires private function each lifecycles (self)\n",
    "    requires private field test: number where dbgVal\n",
    "end\n\n",
    "struct PlayerDataProvider as\n    x: number\nend\n\n",
);

/// The example of the RFC, in its words. The report lands on the
/// attribute, and the editor gets the member to write.
#[test]
fn a_missing_member_names_the_condition() {
    let src = format!(
        "{PROVIDER}@provider([ Lifecycle.Init ], true)\nimpl PlayerDataProvider as\n    private function Init(self)\n    end\nend\n\nprint(PlayerDataProvider)\n"
    );
    let m = one(&src);
    assert_eq!(
        m,
        "`@provider` asks for `private field test: number` when `dbgVal` is true; `PlayerDataProvider` has no `test`"
    );
    assert_eq!(alloy::docs::kind_for(&m), "AttributeContract");
    assert_eq!(alloy::docs::code_for(&m), Some("3.11"));

    let out = compiled_with(&src, ON);
    assert_eq!(
        out.diagnostics[0].start as usize,
        src.find("@provider").unwrap()
    );
    assert_eq!(out.contract_gaps.len(), 1, "{:?}", out.contract_gaps);
    assert_eq!(out.contract_gaps[0].member, "test");
}

/// The flag of the use decides: `false` asks for no field, and a type
/// that carries the field meets the clause.
#[test]
fn a_boolean_parameter_turns_a_clause_on_and_off() {
    let off = format!(
        "{PROVIDER}@provider([ Lifecycle.Init ], false)\nimpl PlayerDataProvider as\n    private function Init(self)\n    end\nend\n\nprint(PlayerDataProvider)\n"
    );
    let out = compiled_with(&off, ON);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(out.contract_gaps.is_empty(), "{:?}", out.contract_gaps);

    let met = concat!(
        "attribute provider(dbgVal: boolean) on impl as\n",
        "    requires private field test: number where dbgVal\n",
        "end\n\n",
        "struct P as\n    private test: number\nend\n\n",
        "@provider(true)\nimpl P as\nend\n\nprint(P)\n"
    );
    assert_eq!(messages(met), [] as [&str; 0]);

    assert!(holds("on: boolean", "on", "@gate(true)"));
    assert!(!holds("on: boolean", "on", "@gate(false)"));
    // The record form names the parameter by its key.
    assert!(holds("on: boolean", "on", "@gate({ on = true })"));
    assert!(!holds("on: boolean", "on", "@gate({ on = false })"));
}

/// Each of the six comparisons, against a number and against a string.
/// The literal stands on either side.
#[test]
fn a_comparison_reads_a_parameter_against_a_literal() {
    for (condition, argument, want) in [
        ("count == 2", "2", true),
        ("count == 2", "3", false),
        ("count ~= 2", "3", true),
        ("count ~= 2", "2", false),
        ("count < 2", "1", true),
        ("count < 2", "2", false),
        ("count <= 2", "2", true),
        ("count <= 2", "3", false),
        ("count > 0", "1", true),
        ("count > 0", "0", false),
        ("count >= 2", "2", true),
        ("count >= 2", "1", false),
        ("0 < count", "1", true),
        ("count > -1", "0", true),
        ("count == 0x10", "16", true),
        ("count == 1_000", "1e3", true),
    ] {
        let use_site = format!("@gate({argument})");
        assert_eq!(
            holds("count: number", condition, &use_site),
            want,
            "{condition} at {use_site}"
        );
    }

    for (condition, argument, want) in [
        ("mode == \"server\"", "\"server\"", true),
        ("mode == \"server\"", "\"client\"", false),
        ("mode ~= \"server\"", "'client'", true),
        ("mode == 'server'", "\"server\"", true),
        ("mode < \"b\"", "\"a\"", true),
    ] {
        let use_site = format!("@gate({argument})");
        assert_eq!(
            holds("mode: string", condition, &use_site),
            want,
            "{condition} at {use_site}"
        );
    }

    // A union of string literals is a string.
    assert!(holds(
        "mode: \"server\" | \"client\"",
        "mode == \"server\"",
        "@gate(\"server\")"
    ));
    assert!(holds("on: boolean", "on == false", "@gate(false)"));
}

/// `#list` is the count of a list parameter.
#[test]
fn a_count_reads_a_list_parameter() {
    assert!(holds("steps: string[]", "#steps > 0", "@gate([ \"a\" ])"));
    assert!(!holds("steps: string[]", "#steps > 0", "@gate([])"));
    assert!(holds(
        "steps: string[]",
        "#steps == 2",
        "@gate({ steps = [ \"a\", \"b\" ] })"
    ));
}

/// `not`, `and`, `or`, and parentheses over the other forms.
#[test]
fn not_and_or_and_parentheses_join_conditions() {
    let params = "on: boolean, count: number";

    for (condition, use_site, want) in [
        ("not on", "@gate(false, 0)", true),
        ("not on", "@gate(true, 0)", false),
        ("on and count > 0", "@gate(true, 1)", true),
        ("on and count > 0", "@gate(true, 0)", false),
        ("on or count > 0", "@gate(false, 1)", true),
        ("on or count > 0", "@gate(false, 0)", false),
        ("not (on or count > 0)", "@gate(false, 0)", true),
        ("not (on or count > 0)", "@gate(true, 0)", false),
        ("(on)", "@gate(true, 0)", true),
        (
            "not on and count == 1 or count == 2",
            "@gate(true, 2)",
            true,
        ),
        (
            "not on and (count == 1 or count == 2)",
            "@gate(true, 2)",
            false,
        ),
    ] {
        assert_eq!(
            holds(params, condition, use_site),
            want,
            "{condition} at {use_site}"
        );
    }
}

/// A use that gives no value for a parameter takes the default of the
/// declaration, by position and in the record form.
#[test]
fn a_default_stands_in_for_an_argument_the_use_leaves_out() {
    assert!(holds("on: boolean = true", "on", "@gate"));
    assert!(!holds("on: boolean = false", "on", "@gate"));
    // The argument of the use wins over the default.
    assert!(!holds("on: boolean = true", "on", "@gate(false)"));
    assert!(holds("count: number = 3", "count > 2", "@gate"));
    assert!(holds(
        "mode: string = \"server\"",
        "mode == \"server\"",
        "@gate"
    ));
    assert!(holds("steps: string[] = [ \"a\" ]", "#steps == 1", "@gate"));
    assert!(holds(
        "count: number, on: boolean = true",
        "on and count == 1",
        "@gate({ count = 1 })"
    ));
}

/// With `each` the condition covers every entry: all the members, or
/// none.
#[test]
fn each_reads_its_where_for_every_entry() {
    let src = |flag: &str| {
        format!(
            concat!(
                "enum Lifecycle as\n    Init\n    Start\nend\n\n",
                "attribute provider(lifecycles: Lifecycle[], dbgVal: boolean) on impl as\n",
                "    requires private function each lifecycles (self) where dbgVal\n",
                "end\n\n",
                "struct P as\n    x: number\nend\n\n",
                "@provider([ Lifecycle.Init, Lifecycle.Start ], {})\nimpl P as\nend\n\nprint(P)\n"
            ),
            flag
        )
    };
    assert_eq!(
        messages(&src("true")),
        [
            "`@provider` asks for `private function Init(self)` when `dbgVal` is true; `P` has no `Init`",
            "`@provider` asks for `private function Start(self)` when `dbgVal` is true; `P` has no `Start`",
        ]
    );
    assert_eq!(messages(&src("false")), [] as [&str; 0]);
}

/// The grammar error of the RFC, for each thing a condition cannot
/// read. The clause then asks for nothing, so the use reports nothing.
#[test]
fn a_condition_reads_parameters_and_literals_alone() {
    for (condition, culprit, what) in [
        ("os.time()", "os.time()", "a call"),
        ("count == os.time()", "os.time()", "a call"),
        ("t.x == 1", "t.x", "an index"),
        ("count == {}", "{}", "a table"),
        ("count == [ 1 ]", "[ 1 ]", "a table"),
        ("other", "other", "no parameter"),
        ("other > 1", "other", "no parameter"),
        ("#other > 1", "other", "no parameter"),
        ("count + 1 > 2", "count + 1", "neither"),
        ("(not on) == true", "not on", "neither"),
        ("count == nil", "nil", "neither"),
    ] {
        let m = one(&gate(
            "on: boolean, count: number",
            condition,
            "@gate(true, 1)",
        ));
        assert_eq!(
            m,
            format!(
                "a contract condition reads the attribute's parameters and literals; `{culprit}` is {what}"
            ),
            "{condition}"
        );
        assert_eq!(alloy::docs::kind_for(&m), "AttributeContract");
    }
}

/// The two open questions of the RFC stay closed. A condition reads
/// neither the entry of an `each` nor a field of a record argument.
#[test]
fn a_condition_reads_no_each_entry_and_no_record_field() {
    let entry = concat!(
        "attribute provider(lifecycles: string[]) on impl as\n",
        "    requires function each lifecycles (self) where lifecycle ~= \"Init\"\n",
        "end\n"
    );
    assert_eq!(
        one(entry),
        "a contract condition reads the attribute's parameters and literals; `lifecycle` is no parameter"
    );

    let field = concat!(
        "attribute provider(options) on impl as\n",
        "    requires function Debug(self) where options.debug\n",
        "end\n"
    );
    assert_eq!(
        one(field),
        "a contract condition reads the attribute's parameters and literals; `options.debug` is an index"
    );
}

/// A condition is true or false: a boolean parameter or a comparison.
/// A comparison sets a parameter beside a literal of its kind.
#[test]
fn a_condition_is_a_boolean_parameter_or_a_comparison() {
    let params = "steps: string[], count: number, limit: number";

    for (condition, culprit) in [
        ("3", "3"),
        ("#steps", "#steps"),
        ("count > 0 and true", "true"),
    ] {
        assert_eq!(
            one(&gate(params, condition, "@gate([], 1, 1)")),
            format!(
                "a contract condition takes a boolean parameter or a comparison; `{culprit}` is neither"
            ),
            "{condition}"
        );
    }

    for condition in ["count == limit", "1 == 1", "#steps == \"a\""] {
        let m = one(&gate(params, condition, "@gate([], 1, 1)"));
        assert_eq!(
            m,
            format!(
                "a contract condition compares a parameter with a literal of its kind; `{condition}` does not"
            )
        );
        assert_eq!(alloy::docs::kind_for(&m), "AttributeContract");
    }
}

/// A parameter with a type holds one kind of value. The declaration
/// reports a condition that reads it as another kind.
#[test]
fn a_typed_parameter_is_read_as_its_kind() {
    let params = "mode: string, count: number, steps: string[], side: Side";
    let side = "enum Side as\n    Server\n    Client\nend\n\n";

    for (condition, message) in [
        (
            "mode",
            "a contract condition reads `mode` as a boolean; `mode` is a `string`",
        ),
        (
            "not count",
            "a contract condition reads `count` as a boolean; `count` is a `number`",
        ),
        (
            "#mode > 0",
            "a contract condition reads `mode` as a list; `mode` is a `string`",
        ),
        (
            "count > \"0\"",
            "a contract condition reads `count` as a string; `count` is a `number`",
        ),
        // A list parameter stands in a condition as `#list` alone.
        (
            "steps",
            "a contract condition reads `steps` as a boolean; `steps` is a `string[]`",
        ),
        (
            "steps == 2",
            "a contract condition reads `steps` as a number; `steps` is a `string[]`",
        ),
        (
            "side == \"Server\"",
            "a contract condition reads `side` as a string; `side` is a `Side`",
        ),
    ] {
        let src = format!(
            "{side}{}",
            gate(params, condition, "@gate(\"a\", 1, [], Side.Server)")
        );
        let m = one(&src);
        assert_eq!(m, message, "{condition}");
        assert_eq!(alloy::docs::kind_for(&m), "AttributeContract");
    }

    // A type alias reads as the type it names.
    let alias = format!(
        "type Mode = \"a\" | \"b\"\n{}",
        gate("mode: Mode", "mode == \"a\"", "@gate(\"a\")")
    );
    assert_eq!(
        one(&alias),
        "`@gate` asks for `function Run(self)` when `mode == \"a\"` is true; `S` has no `Run`"
    );
}

/// A parameter with no type says nothing, so the fold reads the literal
/// the use writes. A literal of another kind gives no answer, and the
/// clause asks for nothing.
#[test]
fn a_parameter_with_no_type_reads_the_literal_it_gets() {
    assert!(holds("on", "on", "@gate(true)"));
    assert!(!holds("on", "on", "@gate(false)"));
    assert!(holds("count", "count > 1", "@gate(2)"));
    assert!(!holds("on", "on", "@gate(\"yes\")"));
    assert!(!holds("count", "count > 1", "@gate(\"2\")"));
}

/// The fold reads a literal. An argument that is a name or a call gives
/// it no value, so the use reports the argument and not a member.
#[test]
fn an_argument_that_is_no_literal_reports_at_the_use() {
    for argument in ["flag", "flag()", "t.flag"] {
        let src = format!(
            "local flag, t = true, {{}}\n{}",
            gate("on: boolean", "on", &format!("@gate({argument})"))
        );
        let out = compiled_with(&src, ON);
        let m: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            m,
            [format!(
                "a contract condition of `@gate` reads `on` as a literal; `{argument}` is not one"
            )],
            "{argument}"
        );
        assert_eq!(alloy::docs::kind_for(m[0]), "AttributeContract");
        assert_eq!(
            out.diagnostics[0].start as usize,
            src.find(&format!("({argument})")).unwrap() + 1
        );
    }

    // A parameter no condition reads takes any expression, as before.
    let src = format!(
        "local flag = 1\n{}",
        gate("on: boolean, other: number", "on", "@gate(false, flag)")
    );
    assert_eq!(messages(&src), [] as [&str; 0]);
}

/// With the flag off, a `where` reports at the declaration and its
/// clause asks for nothing.
#[test]
fn a_where_reports_with_the_flag_off() {
    let src = gate("on: boolean", "on", "@gate(true)");
    let out = compiled_with(&src, "");
    let m: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        m,
        [
            "`where` on a `requires` clause is not final; set `AlloyExperimentalConditionalContractsSyntax = true` under `[fflags]` in alloy.toml to use it"
        ]
    );
    assert_eq!(
        out.diagnostics[0].start as usize,
        src.find("where").unwrap()
    );
    assert!(out.contract_gaps.is_empty(), "{:?}", out.contract_gaps);
    assert!(out.contract_uses.is_empty(), "{:?}", out.contract_uses);

    // The analysis flag reads the syntax flag, and does nothing alone.
    let alone = compiled_with(
        &src,
        "AlloyExperimentalConditionalContractsAnalysis = true\n",
    );
    assert_eq!(alone.diagnostics, out.diagnostics);
    assert!(alone.contract_uses.is_empty());
}

/// A contract with no `where` compiles the same with the flag on and
/// with it off: the reports, the gaps, and both artifacts.
#[test]
fn the_flag_changes_nothing_for_a_contract_with_no_where() {
    let src = concat!(
        "enum Lifecycle as\n    Init\n    Start\nend\n\n",
        "attribute provider(lifecycles: Lifecycle[], flag: boolean = false) on impl as\n",
        "    requires private function each lifecycles (self)\n",
        "    requires private field state: number\n",
        "end\n\n",
        "struct P as\n    x: number\nend\n\n",
        "local on = true\n",
        "@provider([ Lifecycle.Init, Lifecycle.Start ], on)\nimpl P as\n",
        "    private function Init(self)\n    end\nend\n\nprint(P)\n"
    );
    let (on, off) = (compiled_with(src, ON), compiled_with(src, ""));
    assert_eq!(on.diagnostics.len(), 2, "{:?}", on.diagnostics);
    assert_eq!(on.diagnostics, off.diagnostics);
    assert_eq!(on.contract_gaps, off.contract_gaps);
    assert_eq!(on.ship, off.ship);
    assert_eq!(on.check, off.check);
    assert!(on.contract_uses.is_empty(), "{:?}", on.contract_uses);
}

/// A condition adds no output. The two artifacts of a contract are the
/// same with the `where` and with no `where`.
#[test]
fn a_condition_emits_nothing() {
    let src = |condition: &str| {
        format!(
            "attribute gate(on: boolean) on impl as\n    requires function Run(self){condition}\nend\n\nstruct S as\n    x: number\nend\n\n@gate(true)\nimpl S as\n    function Run(self)\n    end\nend\n\nprint(S)\n"
        )
    };
    let with = compiled_with(&src(" where on"), ON);
    let without = compiled_with(&src(""), ON);
    assert!(with.diagnostics.is_empty(), "{:?}", with.diagnostics);
    assert_eq!(with.ship, without.ship);
    assert_eq!(with.check, without.check);
    assert!(!with.ship.contains("where"), "{}", with.ship);
}

/// The output lists the clauses that hold at each use, with `each`
/// expanded. The hover of the use reads the list.
#[test]
fn the_output_lists_the_clauses_that_hold_at_a_use() {
    let clauses = |arguments: &str| {
        let src = format!(
            "{PROVIDER}@provider({arguments})\nimpl PlayerDataProvider as\nend\n\nprint(PlayerDataProvider)\n"
        );
        let out = compiled_with(&src, ON);
        assert_eq!(out.contract_uses.len(), 1, "{:?}", out.contract_uses);
        let held = &out.contract_uses[0];
        assert_eq!(
            &src[held.start as usize..held.end as usize],
            format!("@provider({arguments})")
        );

        held.clauses.clone()
    };
    assert_eq!(
        clauses("[ Lifecycle.Init, Lifecycle.Start ], true"),
        [
            "private function Init(self)",
            "private function Start(self)",
            "private field test: number"
        ]
    );
    assert_eq!(
        clauses("[ Lifecycle.Start ], false"),
        ["private function Start(self)"]
    );
    assert_eq!(clauses("[], false"), [] as [&str; 0]);
}

/// An imported attribute folds at the use, in the file that imports
/// it. The default of the declaration crosses the import with it.
#[test]
fn an_imported_attribute_folds_where_it_is_used() {
    let dir = std::env::temp_dir().join(format!(
        "alloy-conditional-contracts-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.aly"),
        "export attribute provider(dbgVal: boolean = true) on impl as\n    requires private field test: number where dbgVal\nend\n",
    )
    .unwrap();
    let main = dir.join("main.aly");
    let reports = |use_site: &str| -> Vec<String> {
        let source = format!(
            "import {{ @provider }} from \"./lib\"\n\nstruct P as\n    x: number\nend\n\n{use_site}\nimpl P as\nend\n\nprint(P)\n"
        );
        std::fs::write(&main, &source).unwrap();
        let options = EmitOptions {
            fflags: toml::from_str(ON).unwrap(),
            ..EmitOptions::default().imports(&source, &main, &[])
        };

        alloy::compile_with(&source, &options)
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect()
    };
    let missing = "`@provider` asks for `private field test: number` when `dbgVal` is true; `P` has no `test`";
    assert_eq!(reports("@provider"), [missing]);
    assert_eq!(reports("@provider(true)"), [missing]);
    assert_eq!(reports("@provider(false)"), [] as [&str; 0]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// The hover of the declaration keeps the `where`: it knows no use.
#[test]
fn the_hover_of_the_declaration_keeps_the_condition() {
    let decls = alloy::declarations::summaries(PROVIDER, false);
    let hover = &decls
        .iter()
        .find(|d| d.name == "@provider")
        .expect("the attribute")
        .hover;
    assert!(
        hover.contains("- `private field test: number where dbgVal`"),
        "{hover}"
    );
}

/// `where` sits last on the clause, on its line.
#[test]
fn a_where_ends_its_clause_on_one_line() {
    let reports = |clause: &str| {
        messages(&format!(
            "attribute gate(on: boolean) on impl as\n{clause}\nend\n"
        ))
    };

    for clause in [
        "    requires function Run where on",
        "    requires field state where on",
        "    requires function Run(self): number where on",
    ] {
        assert_eq!(reports(clause), [] as [&str; 0], "{clause}");
    }

    assert_eq!(
        reports("    requires function Run(self) where"),
        ["expected a condition, found end of line"]
    );
    // A `where` on the next line belongs to no clause.
    assert_eq!(
        reports("    requires function Run(self)\n    where on"),
        ["expected `requires`, found `where`"]
    );
}
