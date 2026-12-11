//! `static` members of a type: what each artifact holds, and what the
//! source reports. The feature sits behind
//! `AlloyExperimentalStaticMembersSyntax`.

use alloy::EmitOptions;

const ON: &str =
    "AlloyExperimentalStaticMembersSyntax = true\nAlloyExperimentalStaticMembersAnalysis = true\n";

fn compiled_with(src: &str, fflags: &str) -> alloy::Output {
    let options = EmitOptions {
        fflags: toml::from_str(fflags).unwrap(),
        ..EmitOptions::default()
    };

    alloy::compile_with(src, &options).unwrap()
}

fn compiled(src: &str) -> alloy::Output {
    compiled_with(src, ON)
}

fn messages(out: &alloy::Output) -> Vec<&str> {
    out.diagnostics.iter().map(|d| d.message.as_str()).collect()
}

/// The one report a source gives under the flag.
#[track_caller]
fn report(src: &str) -> String {
    let out = compiled(src);
    let got = messages(&out);
    assert_eq!(got.len(), 1, "{got:?}");

    got[0].to_string()
}

const WALLET: &str = "export struct Wallet as
    coins: number = 0
    static made: number = 0
    static const MAX: number = 1000
    private static registry: { Wallet } = {}
end

impl Wallet as
    static function create(coins: number): Wallet
        Wallet.made += 1
        local w = new Wallet { coins = math.min(coins, Wallet.MAX) }
        table.insert(Wallet.registry, w)
        return w
    end

    function balance(self): number
        return self.coins
    end
end

print(Wallet.made, Wallet.MAX)
";

/// Each static below the fields writes its slot on its own line, after
/// the line the type closes on. The class is callable before the first
/// slot runs.
#[test]
fn a_static_writes_its_slot_on_its_own_line() {
    let out = compiled(WALLET);
    assert_eq!(messages(&out), [] as [&str; 0]);
    let lines: Vec<&str> = out.ship.lines().collect();
    assert_eq!(lines.len(), WALLET.lines().count(), "{}", out.ship);
    assert!(
        lines[2].contains("setmetatable(Wallet, { __call"),
        "{}",
        lines[2]
    );
    assert!(lines[2].ends_with("Wallet.made = 0"), "{}", lines[2]);
    assert_eq!(lines[3].trim(), "Wallet.MAX = 1000");
    assert_eq!(lines[4].trim(), "Wallet.registry = {}");
    // The word leaves the function, and the emit is the one of today.
    assert!(
        out.ship
            .contains("function Wallet.create(coins: number): Wallet\n"),
        "{}",
        out.ship
    );
    // A static is no field of a value.
    assert!(!out.ship.contains("made: number"), "{}", out.ship);
    assert!(!out.ship.contains("f.made"), "{}", out.ship);
}

/// The check artifact gives each slot its declared type, and keeps the
/// statics out of the type of a value.
#[test]
fn the_check_artifact_types_each_slot() {
    let out = compiled(WALLET);
    assert!(
        out.check
            .contains("Wallet.made = (function(v: number): number return v end)(0)"),
        "{}",
        out.check
    );
    assert!(!out.check.contains("made: number,"), "{}", out.check);
    assert_eq!(out.check.lines().count(), WALLET.lines().count());

    // With the syntax flag alone the checker reads the slot as `any`.
    let untyped = compiled_with(WALLET, "AlloyExperimentalStaticMembersSyntax = true\n");
    assert_eq!(messages(&untyped), [] as [&str; 0]);
    assert!(
        untyped.check.contains("Wallet.made = (0) :: any"),
        "{}",
        untyped.check
    );
    assert_eq!(untyped.ship, out.ship);
}

/// A static above a field writes on the line the type closes on, in
/// source order, and a value that spans lines keeps its lines below the
/// fields.
#[test]
fn a_static_above_a_field_writes_where_the_type_closes() {
    let src = "struct Grid as
    static made: number = 0
    width: number = 1
    static const NAMES: { string } = {
        \"a\",
        \"b\",
    }
    static last: number = Grid.made + 1
end
print(Grid.NAMES, Grid.last)
";
    let out = compiled(src);
    assert_eq!(messages(&out), [] as [&str; 0]);
    let lines: Vec<&str> = out.ship.lines().collect();
    assert_eq!(lines.len(), src.lines().count(), "{}", out.ship);
    assert!(
        lines[3].contains("Grid.made = 0 Grid.NAMES = {"),
        "{}",
        lines[3]
    );
    assert_eq!(lines[4].trim(), "\"a\",");
    assert_eq!(lines[7].trim(), "Grid.last = Grid.made + 1");

    let spans = "struct Grid as
    static NAMES: { string } = {
        \"a\",
    }
    width: number = 1
end
";
    assert_eq!(
        report(spans),
        "the value of `NAMES` spans lines, and a static above a field writes its slot on one line; move `NAMES` below the fields"
    );
}

/// With the flag off the word reports, and nothing else of the file
/// changes: an impl with no word on its statics compiles as before.
#[test]
fn the_flag_gates_the_word() {
    let off = compiled_with(WALLET, "");
    let not_final = "`static` is not final; set `AlloyExperimentalStaticMembersSyntax = true` under `[fflags]` in alloy.toml to use it";
    assert_eq!(messages(&off), [not_final; 4]);

    let old = "struct Wallet as
    coins: number = 0
    static: number = 1
end

impl Wallet as
    function new(coins: number): Wallet
        return new Wallet { coins = coins }
    end

    function zero(): Wallet
        return Wallet.new(0)
    end
end

local static = 1
print(Wallet.zero(), static)
";
    let off = compiled_with(old, "");
    assert_eq!(messages(&off), [] as [&str; 0]);

    // Under the flag the same file asks for the word on `zero` alone:
    // `new` needs none, and a field or a local named `static` is a name.
    let on = compiled(old);
    assert_eq!(
        messages(&on),
        ["`zero` takes no `self`; a function of the type is written `static function zero`"]
    );
    assert_eq!(on.ship, off.ship);
}

/// The fix writes the word in front of `function`, past `private` and
/// `async`, and leaves `new` and each method as written.
#[test]
fn the_fix_writes_the_missing_word() {
    let src = "struct Wallet as
    coins: number = 0
end

impl Wallet as
    function new(): Wallet
        return new Wallet {}
    end

    private function clamp(n: number): number
        return n
    end

    async function load(): Wallet
        return Wallet.new()
    end

    function balance(self): number
        return self.coins
    end
end
";
    let mut fixed = src.to_string();

    for f in alloy::desugar::statics::static_word_fixes(src).iter().rev() {
        fixed.insert_str(f.start as usize, &f.replacement);
    }

    assert!(fixed.contains("    function new(): Wallet"), "{fixed}");
    assert!(
        fixed.contains("    private static function clamp("),
        "{fixed}"
    );
    assert!(fixed.contains("    async static function load("), "{fixed}");
    assert!(fixed.contains("    function balance(self)"), "{fixed}");
    assert_eq!(messages(&compiled(&fixed)), [] as [&str; 0]);
    assert_eq!(compiled(src).diagnostics.len(), 2);
}

/// A source of a dependency keeps its functions as its author wrote
/// them: the report that asks for the word stays off there.
#[test]
fn a_dependency_source_needs_no_word() {
    let src = "struct Wallet as
    coins: number = 0
end

impl Wallet as
    function zero(): Wallet
        return new Wallet {}
    end
end
";
    let options = EmitOptions {
        fflags: toml::from_str(ON).unwrap(),
        dependency: true,
        ..EmitOptions::default()
    };
    let out = alloy::compile_with(src, &options).unwrap();
    assert_eq!(messages(&out), [] as [&str; 0]);
    assert_eq!(compiled(src).diagnostics.len(), 1);

    assert!(alloy::build::in_package_store(std::path::Path::new(
        "packages/roblox/.ember/alloy_forge/src/core.aly"
    )));
    assert!(!alloy::build::in_package_store(std::path::Path::new(
        "src/shared/wallet.aly"
    )));
}

/// Each report of the proposal, in the compiler's words.
#[test]
fn each_mistake_reports_in_the_words_of_the_proposal() {
    let body = |line: &str| format!("struct Wallet as\n    coins: number = 0\n    {line}\nend\n");

    assert_eq!(
        report(&body("static made: number")),
        "a static needs a value: `static made: number = 0`"
    );
    assert_eq!(
        report(&body("const MAX = 1000")),
        "a constant of the type is written `static const MAX = 1000`"
    );
    assert_eq!(
        report(&body("static const MAX = limit()")),
        "`static const MAX` needs a type: `static const MAX: T = value`; a literal alone gives its own"
    );
    assert_eq!(
        report(&body("static read made: number = 0")),
        "a static takes no `read`; a value that does not change is `static const made`"
    );
    assert_eq!(
        report(&body("static coins: number = 0")),
        "`Wallet` declares `coins` as a static and as a field; one name holds one of the two"
    );
    assert_eq!(
        report("struct Box<T> as\n    value: T\n    static last: T = nil\nend\n"),
        "a static has one slot for every `T`; give it a type that names none"
    );

    let wallet = |rest: &str| {
        format!(
            "struct Wallet as\n    coins: number = 0\n    static made: number = 0\n    static const MAX = 1000\nend\n{rest}"
        )
    };

    assert_eq!(
        report(&wallet(
            "impl Wallet as\n    static function balance(self): number\n        return self.coins\n    end\nend\n"
        )),
        "`static function balance` takes `self`; a method is written `function balance(self)`"
    );
    assert_eq!(
        report(&wallet(
            "impl Wallet as\n    static function balance(): number\n        return self.coins\n    end\nend\n"
        )),
        "`static function balance` takes `self`; a method is written `function balance(self)`"
    );
    assert_eq!(
        report(&wallet(
            "impl Wallet as\n    function count(self): number\n        return self.made\n    end\nend\n"
        )),
        "`made` is a static of `Wallet`; write `Wallet.made`"
    );
    assert_eq!(
        report(&wallet("print(new Wallet { made = 1 })\n")),
        "`made` is a static of `Wallet`, not a field of a value"
    );
    assert_eq!(
        report(&wallet("Wallet.MAX = 2\n")),
        "`MAX` is a `static const`; its value is set once"
    );
    assert_eq!(
        report(&wallet(
            "impl Wallet as\n    static function made(): number\n        return 1\n    end\nend\n"
        )),
        "`made` is a static of `Wallet` and a method of its impl; one name holds one of the two"
    );
    // A write to a plain static is the point of one.
    assert_eq!(
        messages(&compiled(&wallet("Wallet.made = 2\n"))),
        [] as [&str; 0]
    );
}

/// A body that is no struct body takes no static.
#[test]
fn a_static_belongs_in_a_struct_body() {
    let belongs = "`static` belongs in a `struct` body";

    assert_eq!(
        report("enum Status as\n    Active\n    static made: number = 0\nend\n"),
        belongs
    );
    assert_eq!(
        report("interface Named as\n    name: string\n    static made: number = 0\nend\n"),
        belongs
    );
    assert_eq!(report("type Named = { static made: number }\n"), belongs);
    assert_eq!(
        report("trait Shape as\n    function area(self): number\n    static made: number\nend\n"),
        belongs
    );
    assert_eq!(
        report("trait Shape as\n    static function unit(): number\nend\n"),
        "a trait declares methods; a static has no receiver"
    );

    // Off the flag each of these reads as it did.
    for src in [
        "enum Status as\n    Active\n    static made: number = 0\nend\n",
        "type Named = { static made: number }\n",
        "trait Shape as\n    static function unit(): number\nend\n",
    ] {
        let off = compiled_with(src, "");
        assert!(
            messages(&off)
                .iter()
                .all(|m| !m.contains("belongs in") && !m.contains("no receiver")),
            "{:?}",
            messages(&off)
        );
    }
}

/// A unit variant is a string when the code runs, so a plain impl of
/// such an enum takes statics alone. A trait impl keeps `self`.
#[test]
fn a_unit_enum_takes_statics_alone() {
    let src = "enum Status as\n    Active\n    Banned\nend\n\nimpl Status as\n    function describe(self): string\n        return \"x\"\n    end\nend\n";
    assert_eq!(
        report(src),
        "a unit enum is a string at runtime and carries no method; write `static function describe(s: Status)`"
    );

    let fixed = src.replace(
        "function describe(self)",
        "static function describe(s: Status)",
    );
    assert_eq!(messages(&compiled(&fixed)), [] as [&str; 0]);

    let payload = "enum Shape as\n    Circle(number)\nend\n\nimpl Shape as\n    function area(self): number\n        return 1\n    end\nend\n";
    assert_eq!(messages(&compiled(payload)), [] as [&str; 0]);
}

/// `Wallet:create()` passes the table as the first argument. The lint
/// reads a `static function` as it reads a function with no `self`, and
/// its fix writes the dot.
#[test]
fn a_colon_call_of_a_static_function_lints() {
    let src = format!("{WALLET}print(Wallet:create(5))\n");
    let out = compiled(&src);
    let hits: Vec<&alloy::lint::Lint> = out
        .lints
        .iter()
        .filter(|l| l.name == "static_call")
        .collect();
    assert_eq!(hits.len(), 1, "{:?}", out.lints);
    assert_eq!(
        hits[0].fix.as_ref().map(|f| f.replacement.as_str()),
        Some(".")
    );
}

/// A private static is read by the name of its struct, in the impl. A
/// read from outside draws the lint, and a `static const` binds no
/// local for `unused_variable` to find.
#[test]
fn a_private_static_draws_the_lint_from_outside() {
    let src = format!("{WALLET}print(Wallet.registry)\n");
    let out = compiled(&src);
    assert_eq!(messages(&out), [] as [&str; 0]);
    let names: Vec<&str> = out
        .lints
        .iter()
        .map(|l| l.name)
        .filter(|n| matches!(*n, "private_access" | "unused_variable"))
        .collect();
    assert_eq!(names, ["private_access"], "{:?}", out.lints);
}

/// A private function with no `self` lands on the class table, so the
/// impl reaches it as `Wallet.clamp`.
#[test]
fn a_private_static_function_lands_on_the_class_table() {
    let src = "struct Wallet as\n    private coins: number = 0\nend\n\nimpl Wallet as\n    private static function clamp(n: number): number\n        return n\n    end\n\n    function new(n: number): Wallet\n        return new Wallet { coins = Wallet.clamp(n) }\n    end\nend\n";
    let out = compiled(src);
    assert_eq!(messages(&out), [] as [&str; 0]);
    assert!(
        out.check.contains("function Wallet.clamp("),
        "{}",
        out.check
    );
}

/// The formatter keeps the words in front of the member, in one form,
/// and a second pass changes nothing. It adds no word.
#[test]
fn the_formatter_keeps_the_words() {
    let src = "struct Wallet\n    coins:number=0\n    static   made:number=0\n    private static const MAX:number   = 1000\nend\n\nimpl Wallet\n    private   async static function load(): Wallet\n        return new Wallet {}\n    end\n\n    function zero(): Wallet\n        return new Wallet {}\n    end\nend\n";
    let once = alloy::fmt::format(src).unwrap();

    for line in [
        "static made: number = 0\n",
        "private static const MAX: number = 1000\n",
        "private async static function load(): Wallet\n",
        " function zero(): Wallet\n",
    ] {
        assert!(once.contains(line), "{line}{once}");
    }

    assert_eq!(alloy::fmt::format(&once).unwrap(), once);
}

/// A write to a `static const` of an imported struct reports too, by
/// the name the import binds and through `* as M`. A plain static of
/// the same struct takes the write.
#[test]
fn a_write_to_an_imported_constant_reports() {
    let wallet = "export struct Wallet as\n    coins: number = 0\n    static made: number = 0\n    static const MAX = 1000\nend\n";
    let project = alloy::extensions::project_impls(&[wallet.to_string()]);
    assert_eq!(project.static_consts, ["Wallet.MAX"]);

    let options = EmitOptions {
        fflags: toml::from_str(ON).unwrap(),
        foreign_static_consts: project.static_consts,
        ..EmitOptions::default()
    };
    let src = "import { Wallet as W } from \"./wallet\"\nimport * as M from \"./wallet\"\n\nW.MAX = 2\nM.Wallet.MAX = 3\nW.made = 4\n";
    let out = alloy::compile_with(src, &options).unwrap();

    assert_eq!(
        messages(&out),
        ["`MAX` is a `static const`; its value is set once"; 2]
    );
}
