//! The shipped runtime, held to what a reader cannot see by reading it.

/// `allowed` closes over the rate limiter's state. Declared after that
/// function, the two names are globals inside it: the bucket lookup
/// indexes nil on the first rate-limited call, and the handler that
/// `on_ratelimited` sets never fires.
#[test]
fn the_rate_limiter_declares_its_state_before_it_reads_it() {
    for name in ["buckets", "on_limited"] {
        let first = alloy::runtime::SOURCE
            .find(name)
            .unwrap_or_else(|| panic!("the runtime names `{name}`"));
        let declared = alloy::runtime::SOURCE
            .find(&format!("local {name} "))
            .unwrap_or_else(|| panic!("the runtime declares `{name}`"));

        assert_eq!(
            first,
            declared + "local ".len(),
            "`{name}` is read before its `local`"
        );
    }
}

/// `new Set(list)` fills the set, as `Set.from(list)` does. `Set.new`
/// took no argument, so the list went nowhere, the set came out empty,
/// and neither the build nor the checker said so. `HashMap`, `Array`,
/// and `Queue` had the same trap.
#[test]
fn a_new_collection_takes_the_values_it_is_given() {
    let src = "import { Array, HashMap, Queue, Set } from \"@alloy/std/collections\"\nexport function probe(): (number, number?, number, number?)\n    local s = new Set([ \"a\", \"b\", \"a\" ])\n    local m = new HashMap({ a = 1 })\n    local xs = new Array([ 1, 2 ])\n    local q = new Queue([ 3, 4 ])\n    return s:len(), m:get(\"a\"), xs:len(), q:pop()\nend\n";
    let out = alloy::compile(src).unwrap();
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

    let lua = mlua::Lua::new();
    let runtime: mlua::Table = lua.load(alloy::runtime::chunk()).eval().unwrap();
    let require = lua
        .create_function(move |_, _: String| Ok(runtime.clone()))
        .unwrap();
    lua.globals().set("require", require).unwrap();
    let exports: mlua::Table = lua.load(out.ship.as_str()).eval().unwrap();
    let probe: mlua::Function = exports.get("probe").unwrap();
    let got: (i64, Option<i64>, i64, Option<i64>) = probe.call(()).unwrap();

    assert_eq!(got, (2, Some(1), 2, Some(3)), "{}", out.ship);
}

/// A remote keeps its attributes in `spec.attrs`, and `Attributes.get`
/// reads `__attrs`, so `Attributes.get(Greet, command)` gave nil.
#[test]
fn a_remote_answers_attributes_get() {
    let lua = mlua::Lua::new();
    let runtime: mlua::Table = lua.load(alloy::runtime::chunk()).eval().unwrap();
    lua.globals().set("alloy", runtime).unwrap();

    let got: (i64, String) = lua
        .load(
            r#"
            local command = alloy.attribute("command", { "remote" }, { "level", "help" })
            local Greet = alloy.remote({ name = "Greet", kind = "function", from_client = true, from_server = false, params = { "name" }, defaults = {}, attrs = { command = { 3, "Greets." } } })
            local got = alloy.Attributes.get(Greet, command)
            return got.level, got.help
            "#,
        )
        .eval()
        .unwrap();

    assert_eq!(got, (3, "Greets.".to_string()));
}

/// A package ships its own copy of the runtime. `attach` kept a
/// function's attributes in a table local to one copy, so a package
/// that read `Attributes.get(f, tagged)` for a game function got nil.
#[test]
fn every_copy_of_the_runtime_reads_the_attributes_of_a_function() {
    let lua = mlua::Lua::new();
    let game: mlua::Table = lua.load(alloy::runtime::chunk()).eval().unwrap();
    let package: mlua::Table = lua.load(alloy::runtime::chunk()).eval().unwrap();
    lua.globals().set("game_alloy", game).unwrap();
    lua.globals().set("package_alloy", package).unwrap();

    let got: (bool, String) = lua
        .load(
            r#"
            local tagged = package_alloy.attribute("tagged", { "function" }, {})
            local hint = package_alloy.attribute("hint", { "function" }, { "text" })
            local f = game_alloy.attach(function() end, { tagged = {}, hint = { "x" } })
            return package_alloy.Attributes.get(f, tagged), package_alloy.Attributes.of(f).hint[1]
            "#,
        )
        .eval()
        .unwrap();

    assert_eq!(got, (true, "x".to_string()));
}

/// The runtime's `@cfg(server)` and `@cfg(client)` call RunService, and
/// a module that branches on a side does too. The shim's RunService had
/// no `IsServer` or `IsClient`, so each call raised in a spec.
#[test]
fn the_shim_answers_each_side_check_the_runtime_makes() {
    let lua = mlua::Lua::new();
    lua.load(alloy::SHIM).exec().unwrap();
    let runtime: mlua::Table = lua.load(alloy::runtime::chunk()).eval().unwrap();
    lua.globals().set("alloy", runtime).unwrap();

    let got: (bool, bool, bool, bool, bool) = lua
        .load(
            "local c = alloy.cfg return c.server(), c.client(), c.running(), c.studio(), c.edit()",
        )
        .eval()
        .unwrap();

    assert_eq!(got, (true, true, true, false, false));
}

/// Luau copies the table a module returns in one walk, and the walk
/// stops at `LuauTarjanChildLimit` types: 10000 in Luau, and luau-lsp
/// and Studio raise it to 15000. Past the limit the module reads as
/// `any`, a user file gets false errors, and the one report is this
/// line on the runtime. The Net library took the walk to 15012.
///
/// The test gives the checker no flag, so it holds the runtime to the
/// limit of the luau-lsp on this machine. It skips with no luau-lsp.
#[test]
fn the_runtime_checks_under_the_default_node_limit() {
    let Some(binary) = alloy::typecheck::find_luau_lsp(&alloy::config::FluxConfig::default())
    else {
        eprintln!("skipped: luau-lsp is not installed");

        return;
    };
    let dir = std::env::temp_dir().join(format!("alloy-runtime-limit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    alloy::runtime::write(&dir).unwrap();

    // No Roblox definitions: an unknown global is a report of its own,
    // and the walk counts the types of each module alone.
    let out = std::process::Command::new(&binary)
        .args(["analyze", "--flag:LuauSolverV2=true"])
        .args(
            alloy::runtime::FILES
                .iter()
                .map(|(rel, _)| format!("alloy/{rel}")),
        )
        .current_dir(&dir)
        .output()
        .expect("luau-lsp runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        !text.contains("too complex"),
        "the types of the runtime pass the node limit of {}",
        binary.display()
    );
}
