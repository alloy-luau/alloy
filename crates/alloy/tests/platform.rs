//! `[target] platform`: the Roblox layer off Roblox, `@cfg` by platform,
//! and the Luau release the output must parse. See the RFC
//! `config-platform-targets`.

use alloy::config::{Platform, TargetConfig};

fn options(platform: Platform, file: &str) -> alloy::EmitOptions {
    alloy::EmitOptions {
        file_name: file.to_string(),
        target: TargetConfig {
            platform,
            luau: None,
        },
        ..alloy::EmitOptions::default()
    }
}

fn compile_on(platform: Platform, src: &str) -> alloy::Output {
    alloy::compile_with(src, &options(platform, "main.aly")).unwrap()
}

/// Each `TargetError` of a source on Lune: the text it sits on, and the
/// form its message names.
fn target_errors(file: &str, src: &str) -> Vec<(String, String)> {
    let out = alloy::compile_with(src, &options(Platform::Lune, file)).unwrap();

    out.diagnostics
        .iter()
        .filter(|d| alloy::docs::kind_for(&d.message) == "TargetError")
        .map(|d| {
            let form = d
                .message
                .strip_suffix(" is Roblox syntax, and [target] platform is \"lune\"")
                .unwrap_or_else(|| panic!("{}", d.message));

            (
                src[d.start as usize..d.end as usize].to_string(),
                form.to_string(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

/// The message is the one the RFC gives, and it names the platform.
#[test]
fn the_message_names_the_form_and_the_platform() {
    for platform in [Platform::Lute, Platform::Lune, Platform::Luau] {
        let out = compile_on(platform, "remote Fire() from client\n");
        let messages: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert_eq!(
            messages,
            [format!(
                "remote is Roblox syntax, and [target] platform is \"{}\"",
                platform.name()
            )]
        );
    }
}

/// A remote reports on its keyword, and each remote attribute on its
/// name.
#[test]
fn a_remote_and_its_attributes_are_target_errors() {
    assert_eq!(
        target_errors("main.aly", "export remote Fire(n: number) from client\n"),
        pairs(&[("remote", "remote")])
    );

    for attribute in [
        "@unreliable",
        "@ratelimit(5)",
        "@timeout(5)",
        "@validate(check)",
        "@immediate",
        "@wire(table)",
    ] {
        let src = format!("{attribute}\nremote Fire(n: number) from client\n");
        let name = attribute.split('(').next().unwrap();

        assert_eq!(
            target_errors("main.aly", &src),
            pairs(&[(&name[1..], name), ("remote", "remote")]),
            "{attribute}"
        );
    }
}

#[test]
fn a_message_a_reply_and_a_parallel_are_target_errors() {
    assert_eq!(
        target_errors(
            "main.aly",
            "message Heat(job: number) reply(job: number) as parallel\n"
        ),
        pairs(&[
            ("message", "message"),
            ("reply", "reply"),
            ("parallel", "parallel")
        ])
    );
    assert_eq!(
        target_errors("main.aly", "parallel do\n    print(1)\nend\n"),
        pairs(&[("parallel", "parallel")])
    );
    // A name the file declares is a name on every platform.
    assert_eq!(
        target_errors(
            "main.aly",
            "local message, reply, parallel, remote = 1, 2, 3, 4\nprint(message, reply, parallel, remote)\n"
        ),
        pairs(&[])
    );
}

/// Off Roblox a file has no side and no Actor.
#[test]
fn a_side_or_an_actor_in_the_file_name_is_a_target_error() {
    for (file, forms) in [
        ("boot.server.aly", vec![".server. in the file name"]),
        ("hud.client.aly", vec![".client. in the file name"]),
        (
            "sim.server.actor.aly",
            vec![".server. in the file name", ".actor. in the file name"],
        ),
        ("src/server/main.aly", vec![]),
    ] {
        let found: Vec<String> = target_errors(file, "print(1)\n")
            .into_iter()
            .map(|(_, form)| form)
            .collect();

        assert_eq!(found, forms, "{file}");
    }

    // On Roblox the names mean what they did.
    let out = alloy::compile_with("print(1)\n", &options(Platform::Roblox, "boot.server.aly"));
    assert!(out.unwrap().diagnostics.is_empty());
}

#[test]
fn a_roblox_condition_of_cfg_is_a_target_error() {
    for name in ["server", "client", "studio", "edit", "running"] {
        let src = format!("@cfg({name})\nlocal function f() end\nf()\n");
        let form = format!("@cfg({name})");

        assert_eq!(
            target_errors("main.aly", &src),
            pairs(&[(name, &form)]),
            "{name}"
        );
    }

    // On a statement, and inside a joined condition.
    assert_eq!(
        target_errors(
            "main.aly",
            "@cfg(any(studio, test) and not server)\nprint(1)\n"
        ),
        pairs(&[("studio", "@cfg(studio)"), ("server", "@cfg(server)")])
    );
    // `test` is the test runner's, on every platform.
    assert_eq!(
        target_errors("main.aly", "@cfg(test)\nprint(1)\n"),
        pairs(&[])
    );
}

#[test]
fn a_child_lookup_is_a_target_error() {
    assert_eq!(
        target_errors(
            "main.aly",
            "local function f(root)\n    return root=>Gui, root->Hud\nend\nf(1)\n"
        ),
        pairs(&[("=>", "=>"), ("->", "->")])
    );
    // A function type and a lambda arrow are not lookups.
    assert_eq!(
        target_errors(
            "main.aly",
            "type F = (number) -> string\nlocal f: F = function(n) return tostring(n) end\nprint(f(1))\n"
        ),
        pairs(&[])
    );
}

#[test]
fn a_game_import_is_a_target_error() {
    for spec in [
        "\"@game/Players\"",
        "\"@game\"",
        "\"@game/ReplicatedStorage/Shared/economy\"",
        "\"game:Players\"",
    ] {
        let names = match spec {
            "\"@game\"" => "{ Players }",
            _ => "Players",
        };
        let src = format!("import {names} from {spec}\nprint(Players)\n");

        assert_eq!(
            target_errors("main.aly", &src),
            pairs(&[(spec, "@game")]),
            "{spec}"
        );
    }
}

#[test]
fn the_net_and_roblox_std_modules_are_target_errors() {
    assert_eq!(
        target_errors(
            "main.aly",
            "import { Net } from \"@alloy/std/net\"\nimport type { R15Character } from \"@alloy/std/roblox\"\nprint(Net)\n"
        ),
        pairs(&[
            ("\"@alloy/std/net\"", "@alloy/std/net"),
            ("\"@alloy/std/roblox\"", "@alloy/std/roblox")
        ])
    );
    // Through the facade the name decides.
    assert_eq!(
        target_errors(
            "main.aly",
            "import { HashMap, Net } from \"@alloy/std\"\nprint(HashMap, Net)\n"
        ),
        pairs(&[("Net", "Net")])
    );
    // With no import, where `[std] globals` lets the name through.
    assert_eq!(
        target_errors("main.aly", "print(Net.get)\n"),
        pairs(&[("Net", "Net")])
    );
    // The core modules stay.
    assert_eq!(
        target_errors(
            "main.aly",
            "import { HashMap } from \"@alloy/std/collections\"\nimport { Signal } from \"@alloy/std/signal\"\nimport { Width } from \"@alloy/std/width\"\nprint(HashMap, Signal, Width)\n"
        ),
        pairs(&[])
    );
}

/// A tag that names a Roblox class is the Roblox layer. A tag that
/// names a component of the file is not.
#[test]
fn a_markup_tag_of_a_roblox_class_is_a_target_error() {
    let src = "local function create(n: any, props: any): any return n, props end\n\nlocal function Card(props: { title: string })\n    return props.title\nend\n\nlocal function view()\n    return <Card title=\"a\" />\nend\n\nlocal function frame()\n    return <Frame><TextLabel Text=\"a\" /></Frame>\nend\n\nprint(view, frame)\n";
    let compile = |platform| {
        alloy::compile_file(
            "view.alx",
            src,
            &options(platform, "view.alx"),
            Some(&alloy::luaux::Config::bare()),
            None,
        )
        .unwrap()
    };
    let found: Vec<(String, String)> = compile(Platform::Lune)
        .diagnostics
        .iter()
        .filter(|d| alloy::docs::kind_for(&d.message) == "TargetError")
        .map(|d| {
            (
                src[d.start as usize..d.end as usize].to_string(),
                d.message.clone(),
            )
        })
        .collect();

    assert_eq!(
        found,
        pairs(&[
            (
                "Frame",
                "<Frame> is Roblox syntax, and [target] platform is \"lune\""
            ),
            (
                "TextLabel",
                "<TextLabel> is Roblox syntax, and [target] platform is \"lune\""
            )
        ])
    );
    assert!(
        compile(Platform::Roblox).diagnostics.is_empty(),
        "{:?}",
        compile(Platform::Roblox).diagnostics
    );
}

/// The core of the language reports nothing off Roblox: the width
/// types, `delete`, `destroy`, `using`, `after`, and `Signal`.
#[test]
fn the_core_forms_are_no_target_errors() {
    let src = "import { Signal } from \"@alloy/std/signal\"\n\nstruct Hp as\n    @u8 value: number\nend\n\nlocal changed: Signal<number> = Signal.new()\nlocal box = { destroy = function() end }\n\nlocal function run()\n    using scope = box\n    destroy box\n    destroy box after 2\n    delete box\n    after 1 do\n        print(new Hp { value = 1 })\n    end\nend\n\nprint(changed, run)\n";
    let out = compile_on(Platform::Lune, src);

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
}

/// Nothing of this reports on Roblox, which is also the platform of a
/// compile with no `[target]`.
#[test]
fn roblox_takes_every_form() {
    let src = "import Players from \"@game/Players\"\nimport { Net } from \"@alloy/std/net\"\n\n@unreliable\nremote Fire(@u8 n: number) from client\nmessage Heat(job: number) reply(job: number) as parallel\n\n@cfg(server)\nlocal function f(root: Instance)\n    return root=>Gui, root->Hud\nend\n\nprint(Players, Net, f)\n";

    for out in [
        compile_on(Platform::Roblox, src),
        alloy::compile_with(src, &alloy::EmitOptions::default()).unwrap(),
    ] {
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    }
}

const LOG: &str = "@cfg(roblox)\nlocal function log(line: string)\n    game:GetService(\"TestService\"):Message(line)\nend\n\n@cfg(not roblox)\nlocal function log(line: string)\n    print(line)\nend\n\nlog(\"a\")\n";

/// The example of the RFC: one of the two functions is left, with no
/// check at run time, in the ship artifact and in the check artifact.
#[test]
fn cfg_keeps_the_code_of_the_platform_and_drops_the_rest() {
    let roblox = "\nlocal function log(line: string)\n    game:GetService(\"TestService\"):Message(line)\nend\n\n\n\n\n\n\nlog(\"a\") return nil\n";
    let other = "\n\n\n\n\n\nlocal function log(line: string)\n    print(line)\nend\n\nlog(\"a\") return nil\n";
    let blank = |text: &str| -> String {
        text.lines()
            .map(|l| l.trim_end())
            .collect::<Vec<_>>()
            .join("\n")
    };

    for (platform, want) in [
        (Platform::Roblox, roblox),
        (Platform::Lune, other),
        (Platform::Lute, other),
        (Platform::Luau, other),
    ] {
        let out = compile_on(platform, LOG);

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert_eq!(blank(&out.ship), want.trim_end(), "{platform:?}");
        assert_eq!(blank(&out.check), want.trim_end(), "{platform:?}");
        assert_eq!(out.ship.lines().count(), LOG.lines().count());
        assert!(!out.ship.contains("cfg"), "{}", out.ship);
    }
}

/// Code for another platform is not checked against this one: a Roblox
/// form under `@cfg(roblox)` is no `TargetError` on Lune.
#[test]
fn dropped_code_reports_nothing() {
    let src = "@cfg(roblox)\nlocal function child(root)\n    return root=>Gui\nend\n\n@cfg(lune or lute)\nprint(\"here\")\n\n@cfg(any(luau, roblox))\nprint(\"there\")\n";
    let out = compile_on(Platform::Lune, src);

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(out.ship.contains("print(\"here\")"), "{}", out.ship);
    assert!(!out.ship.contains("there"), "{}", out.ship);
    assert!(!out.ship.contains("WaitForChild"), "{}", out.ship);
    // The one `print` left is the one a lint sees.
    let prints = out.lints.iter().filter(|l| l.name == "print_debug").count();
    assert_eq!(prints, 1, "{:?}", out.lints);
}

/// A comment above a `@cfg` that holds still documents the declaration.
#[test]
fn a_comment_above_a_cfg_that_holds_stays_the_doc() {
    let src = "--- The name of the host.\n@cfg(not roblox)\nexport function host(): string\n    return \"lune\"\nend\n";
    let out = compile_on(Platform::Lune, src);

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(
        out.ship.starts_with(
            "--- The name of the host.\n--              \nlocal function host(): string\n"
        ),
        "{}",
        out.ship
    );

    let missing = |out: &alloy::Output| out.lints.iter().any(|l| l.name == "missing_doc");
    assert!(!missing(&out), "{:?}", out.lints);
    // The lint does run: the same export with no comment reports.
    assert!(missing(&compile_on(Platform::Lune, &src[26..])));
}

/// It must still parse. The parse error is the report, and the file
/// compiles as written.
#[test]
fn dropped_code_must_parse() {
    let out = compile_on(Platform::Lune, "@cfg(roblox)\nlocal function f(\nend\n");

    assert!(!out.diagnostics.is_empty());
    assert!(!out.parsed_clean);
}

/// A platform beside a side: the platform folds, and the runtime reads
/// the side as before.
#[test]
fn a_platform_joins_a_side() {
    let out = compile_on(Platform::Roblox, "@cfg(roblox and server)\nstart()\n");

    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(
        out.ship
            .contains("if (true and __alloy.cfg.server()) then start() end"),
        "{}",
        out.ship
    );

    // A platform that fails decides the whole condition.
    let out = compile_on(Platform::Roblox, "@cfg(lune and server)\nstart()\n");
    assert!(!out.ship.contains("start"), "{}", out.ship);

    // A namespace and a local drop the same way.
    let out = compile_on(
        Platform::Lune,
        "@cfg(roblox)\nnamespace Engine as\n    function stop() end\nend\n\n@cfg(roblox)\nconst services = game\n\n@cfg(lune)\nconst here = 1\nprint(here)\n",
    );
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert!(!out.ship.contains("Engine"), "{}", out.ship);
    assert!(!out.ship.contains("services"), "{}", out.ship);
    assert!(out.ship.contains("here = 1"), "{}", out.ship);
}

/// `[target] luau` below the release that parses `const`: the ship
/// artifact writes `local`, and every byte keeps its place.
#[test]
fn const_lowers_to_local_for_an_older_luau() {
    let src = "const LIMIT = 3\nconst function twice(n: number)\n    const out = n * 2\n    return out\nend\nlocal const = LIMIT\nprint(twice(const))\n";
    let on = |platform, luau| {
        alloy::compile_with(
            src,
            &alloy::EmitOptions {
                target: TargetConfig { platform, luau },
                ..alloy::EmitOptions::default()
            },
        )
        .unwrap()
    };

    // The defaults: Roblox, the plain VM and Lute 1.0.0 parse `const`,
    // and Lune 0.10.4 does not.
    for (platform, keeps) in [
        (Platform::Roblox, true),
        (Platform::Luau, true),
        (Platform::Lune, false),
        (Platform::Lute, true),
    ] {
        let out = on(platform, None);

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert_eq!(out.ship.contains("const LIMIT"), keeps, "{platform:?}");
    }

    let lowered = on(Platform::Lune, None);
    assert!(
        lowered.ship.starts_with(
            "local LIMIT = 3\nlocal function twice(n: number)\n    local out = n * 2\n    return out\nend\nlocal const = LIMIT\nprint(twice(const))"
        ),
        "{}",
        lowered.ship
    );
    // The analyzer still reads the word.
    assert!(lowered.check.contains("const LIMIT"), "{}", lowered.check);

    // The key wins over the platform, both ways.
    assert!(on(Platform::Lune, Some(728)).ship.contains("const LIMIT"));
    assert!(on(Platform::Roblox, Some(709)).ship.contains("local LIMIT"));

    // The compiler checks the assignment before the word goes.
    let out = compile_on(Platform::Lune, "const a = 1\na = 2\n");
    assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
    assert_eq!(
        alloy::docs::kind_for(&out.diagnostics[0].message),
        "ConstError"
    );
}

/// Off Roblox `after` and a timed `destroy` reach the scheduler through
/// the runtime, since `task` and Debris are Roblox globals.
#[test]
fn after_goes_through_the_runtime_off_roblox() {
    let src = "local box = { destroy = function() end }\nafter 2 do\n    print(1)\nend\ndestroy box after 3\n";
    let roblox = compile_on(Platform::Roblox, src);
    let lune = compile_on(Platform::Lune, src);

    assert!(
        roblox.ship.contains("task.delay(2, function()"),
        "{}",
        roblox.ship
    );
    assert!(
        lune.ship.contains("__alloy.after(2, function()"),
        "{}",
        lune.ship
    );
    assert!(!lune.ship.contains("task."), "{}", lune.ship);
    assert!(
        lune.ship.contains("__alloy.destroy_after(box, 3)"),
        "{}",
        lune.ship
    );
    assert_eq!(lune.ship.lines().count(), roblox.ship.lines().count());
}

use std::fs;
use std::path::{Path, PathBuf};

use alloy::config::Config;
use alloy::lint::{Level, level_of};

fn parse(toml: &str) -> Config {
    Config::parse(toml, Path::new("alloy.toml")).unwrap()
}

/// The defaults of three tables follow the platform: no Roblox types,
/// no engine doubles, and the Roblox lints off. A key the project
/// writes wins, and a lint named in `[lint.rules]` beats its group.
#[test]
fn the_defaults_follow_the_platform() {
    let roblox = parse("[build]\nin = \"src\"\n");

    assert!(roblox.flux.roblox_types);
    assert!(roblox.test.shim);
    assert!(roblox.lint.rules.is_empty());
    assert_eq!(roblox, parse("[target]\nplatform = \"roblox\"\n"));

    for platform in ["lute", "lune", "luau"] {
        let config = parse(&format!("[target]\nplatform = \"{platform}\"\n"));

        assert!(!config.flux.roblox_types, "{platform}");
        assert!(!config.test.shim, "{platform}");

        // The `roblox` group, and the three lints the RFC names.
        for lint in [
            "deprecated_global",
            "manual_child_lookup",
            "deprecated_method",
            "instance_new_parent",
            "deprecated_body_mover",
            "service_in_loop",
            "prefer_destroy",
            "game_alias",
        ] {
            assert_eq!(
                level_of(&config.lint, lint),
                Level::Allow,
                "{platform} {lint}"
            );
        }

        // A lint of no Roblox group keeps its level.
        assert_eq!(
            level_of(&config.lint, "unused_variable"),
            level_of(&roblox.lint, "unused_variable")
        );
    }

    let written = parse(
        "[target]\nplatform = \"lune\"\n\n[flux]\nroblox_types = true\n\n[test]\nshim = true\n\n[lint.rules]\nservice_in_loop = \"deny\"\nmanual_child_lookup = \"warn\"\n",
    );

    assert!(written.flux.roblox_types);
    assert!(written.test.shim);
    assert_eq!(level_of(&written.lint, "service_in_loop"), Level::Deny);
    assert_eq!(level_of(&written.lint, "manual_child_lookup"), Level::Warn);
    // The rest of the group stays off.
    assert_eq!(level_of(&written.lint, "deprecated_method"), Level::Allow);
}

/// `[target] luau` is the number of a release, and each platform has a
/// default.
#[test]
fn the_luau_release_has_a_default_for_each_platform() {
    assert_eq!(parse("").target.luau(), 728);
    assert_eq!(parse("[target]\nplatform = \"luau\"\n").target.luau(), 728);
    assert_eq!(parse("[target]\nplatform = \"lune\"\n").target.luau(), 694);
    assert_eq!(parse("[target]\nplatform = \"lute\"\n").target.luau(), 728);
    assert_eq!(
        parse("[target]\nplatform = \"lune\"\nluau = 730\n")
            .target
            .luau(),
        730
    );
    assert!(Config::parse("[target]\nluau = \"new\"\n", Path::new("alloy.toml")).is_err());
}

fn project(name: &str, target: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-platform-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/lib")).unwrap();
    fs::write(
        dir.join("alloy.toml"),
        format!("[build]\nin = \"src\"\nout = \"build\"\n{target}"),
    )
    .unwrap();
    // A Rojo project and an alias, as a Roblox project has them.
    fs::write(
        dir.join("default.project.json"),
        "{ \"name\": \"demo\", \"tree\": { \"$className\": \"DataModel\", \"ReplicatedStorage\": { \"Demo\": { \"$path\": \"src\" } } } }\n",
    )
    .unwrap();
    fs::write(
        dir.join(".luaurc"),
        "{ \"aliases\": { \"lib\": \"src/lib\", \"vendor\": \"vendor\" } }\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/lib/util.aly"),
        "export function twice(n: number): number\n    return n * 2\nend\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.aly"),
        "import { twice } from \"@lib/util\"\n\nstruct Point as\n    x: number\nend\n\nconst four = twice(2)\nprint(new Point { x = four })\n",
    )
    .unwrap();

    dir
}

/// Off Roblox the output is a folder of modules with the layout of
/// `[build] in`: no Rojo project, no sourcemap, an alias left as a
/// string, a `.luaurc` that resolves it, and the core of the runtime.
#[test]
fn a_build_off_roblox_writes_plain_modules() {
    let dir = project("lune", "\n[target]\nplatform = \"lune\"\n");
    let config = Config::load(&dir.join("alloy.toml")).unwrap();
    let report = alloy::build::run_project(&dir, &config).unwrap();

    assert!(report.is_clean(), "{report:?}");
    assert!(!dir.join(".alloy/build.project.json").exists());
    assert!(!dir.join("sourcemap.json").exists());
    assert!(
        report
            .project_files
            .iter()
            .all(|f| f.ends_with("alloy.schema.json")),
        "{:?}",
        report.project_files
    );

    let main = fs::read_to_string(dir.join("build/main.luau")).unwrap();
    assert!(main.contains("require(\"@lib/util\")"), "{main}");
    assert!(main.contains("require(\"./alloy\")"), "{main}");
    // Lune 0.10.4 does not parse `const`.
    assert!(main.contains("local four = twice(2)"), "{main}");
    assert!(dir.join("build/lib/util.luau").is_file());

    let luaurc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("build/.luaurc")).unwrap()).unwrap();
    assert_eq!(
        luaurc,
        serde_json::json!({ "aliases": { "lib": "./lib", "vendor": "../vendor", "alloy": "./alloy" } })
    );

    for gone in ["remote", "net", "roblox"] {
        assert!(
            !dir.join(format!("build/alloy/std/{gone}.luau")).exists(),
            "{gone}"
        );
    }

    let core = fs::read_to_string(dir.join("build/alloy/std/core.luau")).unwrap();
    assert!(
        core.contains("require(\"@lune/task\")"),
        "the scheduler of Lune"
    );
    let _ = fs::remove_dir_all(&dir);

    // The same project with no `[target]` builds as it always did.
    let dir = project("roblox", "");
    let config = Config::load(&dir.join("alloy.toml")).unwrap();
    let report = alloy::build::run_project(&dir, &config).unwrap();

    assert!(report.is_clean(), "{report:?}");
    assert!(dir.join(".alloy/build.project.json").is_file());
    assert!(dir.join("sourcemap.json").is_file());
    assert!(!dir.join("build/.luaurc").exists());
    assert!(dir.join("build/alloy/std/remote.luau").is_file());

    let main = fs::read_to_string(dir.join("build/main.luau")).unwrap();
    assert!(
        main.contains("require(\"@game/ReplicatedStorage/Demo/lib/util\")"),
        "{main}"
    );
    assert!(main.contains("const four = twice(2)"), "{main}");
    let _ = fs::remove_dir_all(&dir);
}

/// A build that changes platform leaves no file of the other one: the
/// Roblox modules of the runtime go, and the `.luaurc` goes back.
#[test]
fn a_change_of_platform_cleans_the_output() {
    let dir = project("switch", "");
    let roblox = Config::load(&dir.join("alloy.toml")).unwrap();
    alloy::build::run_project(&dir, &roblox).unwrap();
    assert!(dir.join("build/alloy/std/net.luau").is_file());

    let mut luau = roblox.clone();
    luau.target.platform = Platform::Luau;
    alloy::build::run_project(&dir, &luau).unwrap();
    assert!(!dir.join("build/alloy/std/net.luau").exists());
    assert!(dir.join("build/.luaurc").is_file());

    alloy::build::run_project(&dir, &roblox).unwrap();
    assert!(dir.join("build/alloy/std/net.luau").is_file());
    assert!(!dir.join("build/.luaurc").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// A Roblox form fails the build off Roblox, and the file writes no
/// output.
#[test]
fn a_remote_fails_the_build_off_roblox() {
    let dir = project("remote", "\n[target]\nplatform = \"luau\"\n");
    fs::write(
        dir.join("src/net.aly"),
        "export remote Fire(n: number) from client\n",
    )
    .unwrap();
    let config = Config::load(&dir.join("alloy.toml")).unwrap();
    let report = alloy::build::run_project(&dir, &config).unwrap();
    let found: Vec<(String, String)> = report
        .diagnostics
        .iter()
        .map(|(file, d)| {
            (
                file.to_string_lossy().into_owned(),
                alloy::docs::labeled(&d.message),
            )
        })
        .collect();

    assert_eq!(
        found,
        pairs(&[(
            "net.aly",
            "TargetError: remote is Roblox syntax, and [target] platform is \"luau\""
        )])
    );
    assert!(!dir.join("build/net.luau").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// `alloy test` off Roblox writes a spec with no engine doubles.
#[test]
fn a_spec_off_roblox_loads_no_engine_doubles() {
    let source = "export function twice(n: number): number\n    return n * 2\nend\n\n@test\nfunction doubles()\n    $assert(twice(2) == 4)\nend\n";
    let spec = |config: &Config| {
        alloy::testbuild::spec(
            config,
            Path::new("/none"),
            Path::new("src/m.aly"),
            source,
            None,
            &[],
        )
        .unwrap()
        .unwrap()
        .0
    };

    assert!(!spec(&parse("[target]\nplatform = \"lune\"\n")).contains("shim"));
    assert!(spec(&parse("")).contains("shim"));
}

/// The runtime of the `luau` platform loads in a VM with no `task` and
/// no `game`. A Future settles on the coroutine fallback. `after` and
/// `Future.delay` raise, since a delay that runs at once would pass for
/// one that waited.
#[test]
fn a_wait_raises_on_the_luau_platform() {
    let src = "export function probe(): (number, boolean, string, boolean, string)\n    local sum = 0\n    async do\n        sum += 1\n    end\n    local ok, why = pcall(function()\n        after 1 do\n            sum += 1\n        end\n    end)\n    local ok2, why2 = pcall(function()\n        return Future.delay(1)\n    end)\n    return sum, ok, tostring(why), ok2, tostring(why2)\nend\n";
    let out = compile_on(Platform::Luau, src);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

    let lua = mlua::Lua::new();
    let runtime: mlua::Table = lua
        .load(alloy::runtime::chunk_for(Platform::Luau))
        .eval()
        .unwrap();

    for gone in ["remote", "Net", "wire"] {
        assert!(!runtime.contains_key(gone).unwrap(), "{gone}");
    }

    let require = lua
        .create_function(move |_, _: String| Ok(runtime.clone()))
        .unwrap();
    lua.globals().set("require", require).unwrap();
    let exports: mlua::Table = lua.load(out.ship.as_str()).eval().unwrap();
    let probe: mlua::Function = exports.get("probe").unwrap();
    let (sum, ok, why, ok2, why2): (i64, bool, String, bool, String) = probe.call(()).unwrap();

    assert_eq!(sum, 1, "the async block ran, and the `after` block did not");
    assert!(!ok && !ok2);
    assert!(
        why.ends_with("after needs a scheduler, and [target] platform is \"luau\""),
        "{why}"
    );
    assert!(
        why2.ends_with("Future.delay needs a scheduler, and [target] platform is \"luau\""),
        "{why2}"
    );
}
