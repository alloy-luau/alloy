//! `None` of the std, behind `AlloyExperimentalNoneValue`.

use std::fs;
use std::process::Command;

use alloy::EmitOptions;

const FLAG: &str = "AlloyExperimentalNoneValue = true\n";

fn compiled(src: &str, fflags: &str) -> alloy::Output {
    let options = EmitOptions {
        fflags: toml::from_str(fflags).unwrap(),
        ..EmitOptions::default()
    };

    alloy::compile_with(src, &options).unwrap()
}

fn messages(out: &alloy::Output) -> Vec<&str> {
    out.diagnostics.iter().map(|d| d.message.as_str()).collect()
}

/// Runs the ship artifact with `luau`. `None` when `luau` is not installed.
fn run(name: &str, ship: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("alloy-none-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    alloy::runtime::write(&dir).unwrap();
    fs::write(
        dir.join(".luaurc"),
        "{ \"aliases\": { \"alloy\": \"./alloy\" } }\n",
    )
    .unwrap();
    fs::write(dir.join("main.luau"), ship).unwrap();
    let run = Command::new("luau")
        .arg("main.luau")
        .current_dir(&dir)
        .output();
    let _ = fs::remove_dir_all(&dir);

    let Ok(run) = run else {
        eprintln!("skipped: luau is not installed");

        return None;
    };

    Some(String::from_utf8_lossy(&run.stdout).into_owned() + &String::from_utf8_lossy(&run.stderr))
}

#[test]
fn none_stays_in_a_table_and_a_guard_tests_for_it() {
    let src = "local function show(v: number | None) -> string\n    return match v with\n        case n where n == None then \"empty\"\n        default \"full\"\n    end\nend\n\nlocal patch = { level = None }\nprint(show(patch.level), show(3), patch.level == nil)\n";
    let out = compiled(src, FLAG);

    assert!(messages(&out).is_empty(), "{:?}", messages(&out));

    if let Some(printed) = run("std", &out.ship) {
        assert_eq!(printed, "empty\tfull\tfalse\n");
    }

    let off = compiled(src, "");
    assert!(
        messages(&off)
            .iter()
            .all(|m| m.contains("AlloyExperimentalNoneValue")),
        "{:?}",
        messages(&off)
    );
    assert!(!messages(&off).is_empty());
}

/// The desugar does not know the type of the head, so a bare `None` names a
/// variant and never the std value.
#[test]
fn a_bare_none_pattern_names_a_variant() {
    let src = "local function f(x: number | None) -> number\n    return match x with\n        case None then 0\n        default 1\n    end\nend\nprint(f)\n";
    let out = compiled(src, FLAG);
    let found = messages(&out);

    assert!(
        found.iter().any(|m| m.contains("case v where v == None")),
        "{found:?}"
    );
}

#[test]
fn a_none_variant_of_the_file_comes_before_the_std() {
    let src = "enum Slot as\n    Some(number),\n    None,\nend\n\nlocal function show(v: Slot) -> string\n    return match v with\n        case Some(n) then tostring(n)\n        case None then \"empty\"\n    end\nend\n\nprint(show(Slot.None), show(Slot.Some(2)))\n";
    let out = compiled(src, "");

    assert!(messages(&out).is_empty(), "{:?}", messages(&out));
    assert!(!out.ship.contains("__alloy.None"), "{}", out.ship);

    if let Some(printed) = run("variant", &out.ship) {
        assert_eq!(printed, "empty\t2\n");
    }
}
