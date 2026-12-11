//! An import into another project: that project builds by its own
//! `alloy.toml`, and the importer requires its output.

use std::fs;
use std::path::{Path, PathBuf};

use alloy::config::Config;

const TOML: &str = "[build]\nin = \"src\"\nout = \"build\"\n";
const UTIL: &str = "export function double(n: number): number\n    return n * 2\nend\n";

/// A folder of sibling projects, each with `src/` and the same
/// `alloy.toml`.
fn workspace(name: &str, projects: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-across-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    for p in projects {
        fs::create_dir_all(dir.join(p).join("src")).unwrap();
        fs::write(dir.join(p).join("alloy.toml"), TOML).unwrap();
    }

    dir
}

fn build(root: &Path) -> alloy::build::Report {
    let config = Config::load(&root.join("alloy.toml")).unwrap();

    alloy::build::run_project(root, &config).unwrap()
}

fn messages(report: &alloy::build::Report) -> Vec<String> {
    report
        .diagnostics
        .iter()
        .map(|(rel, d)| format!("{}:{} {}", rel.display(), d.start, d.message))
        .collect()
}

#[test]
fn a_build_requires_the_output_of_the_other_project() {
    let dir = workspace("two", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    fs::write(
        dir.join("main/src/main.aly"),
        "import { double } from \"../../shared/src/util\"\n\nprint(double(21))\n",
    )
    .unwrap();

    let report = build(&dir.join("main"));

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert_eq!(
        fs::read_to_string(dir.join("main/build/main.luau")).unwrap(),
        "local _m1 = require(\"../../shared/build/util\") local double = _m1.double\n\nprint(double(21)) return nil\n"
    );
    // The dependency built under its own `out`, runtime and all. The
    // project's counts leave those files out, so a note carries them.
    assert!(dir.join("shared/build/util.luau").is_file());
    assert!(dir.join("shared/build/alloy/init.luau").is_file());
    assert!(!dir.join("main/build/util.luau").exists());
    assert_eq!(
        report.notes,
        vec!["dependency ../shared: 1 written, 0 up to date".to_string()]
    );

    let again = build(&dir.join("main"));

    assert_eq!(
        again.notes,
        vec!["dependency ../shared: 0 written, 1 up to date".to_string()]
    );

    // `check` follows the same route and writes nothing.
    let _ = fs::remove_dir_all(dir.join("shared/build"));
    let config = Config::load(&dir.join("main/alloy.toml")).unwrap();
    let report = alloy::build::check_project(&dir.join("main"), &config).unwrap();

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(!dir.join("shared/build").exists());

    let _ = fs::remove_dir_all(&dir);
}

/// `export { } from` requires its module as an import does, so it
/// builds the other project and requires its output. It wrote the
/// source path, which no build writes, and built nothing.
#[test]
fn a_re_export_builds_the_other_project() {
    let dir = workspace("re-export", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    fs::write(
        dir.join("main/src/barrel.aly"),
        "export { double } from \"../../shared/src/util\"\n",
    )
    .unwrap();

    let report = build(&dir.join("main"));

    assert!(report.is_clean(), "{:?}", messages(&report));
    let out = fs::read_to_string(dir.join("main/build/barrel.luau")).unwrap();
    assert!(
        out.contains("require(\"../../shared/build/util\")"),
        "{out}"
    );
    assert!(dir.join("shared/build/util.luau").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_chain_of_three_builds_from_the_end() {
    let dir = workspace("chain", &["a", "b", "c"]);
    fs::write(
        dir.join("a/src/a.aly"),
        "import { b } from \"../../b/src/b\"\nprint(b(1))\n",
    )
    .unwrap();
    fs::write(
        dir.join("b/src/b.aly"),
        "import { c } from \"../../c/src/c\"\nexport function b(n: number): number\n    return c(n) + 1\nend\n",
    )
    .unwrap();
    fs::write(
        dir.join("c/src/c.aly"),
        "export function c(n: number): number\n    return n * 10\nend\n",
    )
    .unwrap();

    let report = build(&dir.join("a"));

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(
        fs::read_to_string(dir.join("a/build/a.luau"))
            .unwrap()
            .contains("require(\"../../b/build/b\")")
    );
    assert!(
        fs::read_to_string(dir.join("b/build/b.luau"))
            .unwrap()
            .contains("require(\"../../c/build/c\")")
    );
    assert!(dir.join("c/build/c.luau").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_cycle_of_projects_is_one_report_naming_both() {
    let dir = workspace("cycle", &["a", "b"]);
    fs::write(
        dir.join("a/src/a.aly"),
        "import { b } from \"../../b/src/b\"\nexport local a = b\n",
    )
    .unwrap();
    fs::write(
        dir.join("b/src/b.aly"),
        "import { a } from \"../../a/src/a\"\nexport local b = a\n",
    )
    .unwrap();

    let report = build(&dir.join("a"));
    let messages = messages(&report);

    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with(
            "a.aly:18 \"../../b/src/b\" is in the project at ../b, which does not build:"
        ),
        "{}",
        messages[0]
    );
    assert!(
        messages[0].ends_with(
            "this project and ../b import each other; move the shared part into a third project"
        ),
        "{}",
        messages[0]
    );
    assert!(!dir.join("a/build/a.luau").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_under_no_project_reports_at_the_import() {
    let dir = workspace("loose", &["main"]);
    fs::create_dir_all(dir.join("loose")).unwrap();
    fs::write(dir.join("loose/util.aly"), UTIL).unwrap();
    fs::write(
        dir.join("main/src/main.aly"),
        "import { double } from \"../../loose/util\"\nprint(double(2))\n",
    )
    .unwrap();

    let report = build(&dir.join("main"));

    assert_eq!(
        messages(&report),
        vec![
            "main.aly:23 \"../../loose/util\" is outside this project and no alloy.toml holds it; give it a project (`alloy init` there) or move it under [build] in".to_string()
        ]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_dependency_that_fails_names_its_first_error() {
    let dir = workspace("bad", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), "local x = y ??\n").unwrap();
    fs::write(
        dir.join("main/src/main.aly"),
        "import { double } from \"../../shared/src/util\"\nprint(double(2))\n",
    )
    .unwrap();

    let report = build(&dir.join("main"));
    let messages = messages(&report);

    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with(
            "main.aly:23 \"../../shared/src/util\" is in the project at ../shared, which does not build: ../shared/src/util.aly:"
        ),
        "{}",
        messages[0]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_data_file_of_the_other_project_builds_under_its_out() {
    let dir = workspace("data", &["main", "shared"]);
    fs::write(dir.join("shared/src/cfg.json"), "{ \"answer\": 42 }\n").unwrap();
    fs::write(
        dir.join("main/src/main.aly"),
        "import cfg from \"../../shared/src/cfg.json\"\nprint(cfg.answer)\n",
    )
    .unwrap();

    let report = build(&dir.join("main"));

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(
        fs::read_to_string(dir.join("main/build/main.luau"))
            .unwrap()
            .contains("require(\"../../shared/build/cfg\")")
    );
    assert!(dir.join("shared/build/cfg.luau").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn flux_sees_the_other_project_and_types_the_import() {
    let dir = workspace("flux", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    fs::write(
        dir.join("main/src/main.aly"),
        "import { double } from \"../../shared/src/util\"\n\nprint(double(\"x\"))\n",
    )
    .unwrap();

    let root = dir.join("main");
    let config = Config::load(&root.join("alloy.toml")).unwrap();
    let report = alloy::build::flux_project(&root, &config).unwrap();

    assert!(report.is_clean(), "{:?}", messages(&report));
    // The check artifact requires the dependency's output, and the
    // dependency's artifact rides along for the checker's mirror.
    assert!(
        report.checks[0]
            .check
            .contains("require(\"../../shared/build/util\")"),
        "{}",
        report.checks[0].check
    );
    assert!(
        report
            .dep_artifacts
            .iter()
            .any(|(p, text)| p.ends_with("shared/build/util.luau") && text.contains("double")),
        "{:?}",
        report
            .dep_artifacts
            .iter()
            .map(|(p, _)| p)
            .collect::<Vec<_>>()
    );
    assert!(!dir.join("shared/build").exists(), "flux writes nothing");

    // Only a machine without a working luau-lsp skips: an analyzer that
    // runs and says nothing is the bug, not a reason to pass.
    if alloy::typecheck::find_luau_lsp(&config.flux).is_none() {
        eprintln!("skipped: luau-lsp is not installed");

        return;
    }

    let analysis = alloy::typecheck::analyze(&root, &config, &report.checks, &report.dep_artifacts)
        .expect("the type check runs");
    let errors: Vec<String> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{}:{} {}", d.line, d.col, d.message))
        .collect();

    assert_eq!(
        errors,
        vec!["3:16 Expected this to be 'number', but got 'string'".to_string()]
    );

    let _ = fs::remove_dir_all(&dir);
}

/// A project with an installed Alloy package, as `embr install` lays it
/// out: the package's own project under `packages/luau/.ember/geo`, and
/// beside it a `.luau` link file and an `.aly` link that re-exports the
/// sources. The package's `build` holds Luau from an older compiler,
/// with no types on its constructors.
fn installed_package(name: &str) -> PathBuf {
    let dir = workspace(name, &["app"]);
    let root = dir.join("app");
    let links = root.join("packages/luau");
    let geo = links.join(".ember/geo");
    fs::create_dir_all(geo.join("src")).unwrap();
    fs::create_dir_all(geo.join("build")).unwrap();
    fs::write(geo.join("alloy.toml"), TOML).unwrap();
    fs::write(
        geo.join("src/init.aly"),
        "export struct Point as\n    x: number\n    y: number\nend\n\nexport enum Color as Red, Blue end\n",
    )
    .unwrap();
    fs::write(geo.join("build/init.luau"), PUBLISHED).unwrap();
    fs::write(
        links.join("geo.luau"),
        "local module = require(\"./.ember/geo/build\")\nexport type Point = module.Point\nexport type Color = module.Color\nreturn module\n",
    )
    .unwrap();
    fs::write(
        links.join("geo.aly"),
        "export { Point, Color } from \"./.ember/geo/src\"\n",
    )
    .unwrap();
    fs::write(
        root.join(".luaurc"),
        "{ \"aliases\": { \"packages\": \"./packages/luau\" } }\n",
    )
    .unwrap();

    dir
}

/// The Luau of `geo` that alloy 0.1.2 published.
const PUBLISHED: &str = "local Point = {} Point.__index = Point setmetatable(Point, { __call = function(_, f) return setmetatable(f, Point) end }) function Point.new(f) return Point(f) end\nexport type Point = typeof(setmetatable(({} :: any) :: { x: number, y: number }, Point))\nlocal Color = {} Color.Red = \"Red\" Color.Blue = \"Blue\"\nexport type Color = \"Red\" | \"Blue\"\nreturn { Point = Point, Color = Color }\n";

/// Flux checks an import of an installed package against the check
/// artifacts of the package's sources. It read the published Luau, and
/// reported `new Point { }` as a missing `__new` and `Color.Red` as a
/// `string`.
#[test]
fn flux_types_an_installed_package_by_its_sources() {
    let dir = installed_package("package-flux");
    let root = dir.join("app");
    fs::write(
        root.join("src/main.aly"),
        "import { Point, Color } from '@packages/geo'\n\nconst p = new Point { x = 3, y = 4 }\nconst c: Color = Color.Red\nconst bad: Color = 'Green'\nprint(p.x, c, bad)\n",
    )
    .unwrap();

    let config = Config::load(&root.join("alloy.toml")).unwrap();
    let report = alloy::build::flux_project(&root, &config).unwrap();

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(
        report
            .dep_artifacts
            .iter()
            .any(|(p, text)| p.ends_with("geo/build/init.luau") && text.contains("__new")),
        "{:?}",
        report
            .dep_artifacts
            .iter()
            .map(|(p, _)| p)
            .collect::<Vec<_>>()
    );

    if alloy::typecheck::find_luau_lsp(&config.flux).is_none() {
        eprintln!("skipped: luau-lsp is not installed");

        return;
    }

    let analysis = alloy::typecheck::analyze(&root, &config, &report.checks, &report.dep_artifacts)
        .expect("the type check runs");
    let errors: Vec<String> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{}:{} {}", d.line, d.col, d.message))
        .collect();

    assert_eq!(
        errors,
        vec!["5:20 Expected this to be '\"Blue\" | \"Red\"', but got '\"Green\"'".to_string()]
    );
    // The mirror opens the links on its way: the package keeps the
    // Luau it shipped.
    assert_eq!(
        fs::read_to_string(root.join("packages/luau/.ember/geo/build/init.luau")).unwrap(),
        PUBLISHED
    );

    let _ = fs::remove_dir_all(&dir);
}

/// A package whose own flag is on, with a function that has no `static`
/// word. The report that asks for the word stays off in a package
/// store, so the package builds from its sources. A source of the
/// project itself still draws the report.
#[test]
fn a_package_needs_no_static_word() {
    let dir = installed_package("package-static");
    let root = dir.join("app");
    let geo = root.join("packages/luau/.ember/geo");
    let flagged = format!("{TOML}\n[fflags]\nAlloyExperimentalStaticMembersSyntax = true\n");
    fs::write(geo.join("alloy.toml"), &flagged).unwrap();
    fs::write(root.join("alloy.toml"), &flagged).unwrap();
    fs::write(
        geo.join("src/init.aly"),
        "export struct Point as\n    x: number\n    y: number\nend\n\nimpl Point as\n    function zero(): Point\n        return new Point { x = 0, y = 0 }\n    end\nend\n\nexport enum Color as Red, Blue end\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.aly"),
        "import { Point } from '@packages/geo'\n\nprint(Point.zero())\n",
    )
    .unwrap();

    let config = Config::load(&root.join("alloy.toml")).unwrap();
    let report = alloy::build::flux_project(&root, &config).unwrap();

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(
        report
            .dep_artifacts
            .iter()
            .any(|(p, text)| p.ends_with("geo/build/init.luau")
                && text.contains("function Point.zero")),
        "the package builds from its sources"
    );

    fs::write(
        root.join("src/own.aly"),
        "struct Own as\n    n: number\nend\n\nimpl Own as\n    function zero(): Own\n        return new Own { n = 0 }\n    end\nend\n",
    )
    .unwrap();

    let report = alloy::build::flux_project(&root, &config).unwrap();
    let own = messages(&report);

    assert_eq!(own.len(), 1, "{own:?}");
    assert!(own[0].contains("`zero` takes no `self`"), "{own:?}");

    let _ = fs::remove_dir_all(&dir);
}

/// A relative import of the `.aly` link requires the `.luau` link file
/// beside it. The link sits under the project's own root, outside `in`,
/// and the build reported that the project imports itself.
#[test]
fn a_relative_import_of_a_package_link_requires_its_luau() {
    let dir = installed_package("package-relative");
    let root = dir.join("app");
    fs::write(
        root.join("src/main.aly"),
        "import { Point } from '../packages/luau/geo'\n\nprint(new Point { x = 1, y = 2 })\n",
    )
    .unwrap();

    let report = build(&root);

    assert!(report.is_clean(), "{:?}", messages(&report));
    let out = fs::read_to_string(root.join("build/main.luau")).unwrap();
    assert!(out.contains("require('../packages/luau/geo')"), "{out}");
    // The build leaves the package to `embr install`.
    assert_eq!(
        fs::read_to_string(root.join("packages/luau/.ember/geo/build/init.luau")).unwrap(),
        PUBLISHED
    );

    let _ = fs::remove_dir_all(&dir);
}

/// A mount of the other project's output gives the require its place.
/// Roblox climbs instances, so the disk path failed there, and luau-lsp
/// read it the same way in the check artifact. The mount may sit beside
/// the root, `../shared/build`, or inside it.
#[test]
fn a_mounted_dependency_takes_its_place() {
    let dir = workspace("mounted", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    fs::create_dir_all(dir.join("main/src/server")).unwrap();
    fs::write(
        dir.join("main/src/server/main.server.aly"),
        "import { double } from \"../../../shared/src/util\"\n\nprint(double(21))\n",
    )
    .unwrap();
    let place = "require(\"@game/ReplicatedStorage/Shared/util\")";

    for mount in ["../shared/build", "lib/build"] {
        if mount == "lib/build" {
            fs::rename(dir.join("shared"), dir.join("main/lib")).unwrap();
            fs::write(
                dir.join("main/src/server/main.server.aly"),
                "import { double } from \"../../lib/src/util\"\n\nprint(double(21))\n",
            )
            .unwrap();
        }

        fs::write(
            dir.join("main/alloy.toml"),
            format!(
                "{TOML}\n[mount]\nserver = [\"src/server\", \"@game/ServerScriptService/Server\"]\nlib = [\"{mount}\", \"@game/ReplicatedStorage/Shared\"]\n"
            ),
        )
        .unwrap();

        let root = dir.join("main");
        let report = build(&root);
        assert!(report.is_clean(), "{mount}: {:?}", messages(&report));
        let ship = fs::read_to_string(root.join("build/server/main.server.luau")).unwrap();
        assert!(ship.contains(place), "{mount}: {ship}");

        let config = Config::load(&root.join("alloy.toml")).unwrap();
        let report = alloy::build::flux_project(&root, &config).unwrap();
        assert!(
            report.checks[0].check.contains(place),
            "{mount}: {}",
            report.checks[0].check
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

/// On a fresh clone the other project has no output on disk. The
/// sourcemap read the mount there and found no module, so flux failed
/// until a build; it reads the artifacts in the mirror now.
#[test]
fn flux_types_a_mounted_dependency_before_a_build() {
    let dir = workspace("mounted-flux", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    fs::create_dir_all(dir.join("main/src/server")).unwrap();
    fs::write(
        dir.join("main/src/server/main.server.aly"),
        "import { double } from \"../../../shared/src/util\"\n\nprint(double(\"x\"))\n",
    )
    .unwrap();
    fs::write(
        dir.join("main/alloy.toml"),
        format!(
            "{TOML}\n[mount]\nserver = [\"src/server\", \"@game/ServerScriptService/Server\"]\nlib = [\"../shared/build\", \"@game/ReplicatedStorage/Shared\"]\n"
        ),
    )
    .unwrap();

    let root = dir.join("main");
    let config = Config::load(&root.join("alloy.toml")).unwrap();
    let report = alloy::build::flux_project(&root, &config).unwrap();

    assert!(report.is_clean(), "{:?}", messages(&report));
    assert!(!dir.join("shared/build").exists(), "flux writes nothing");

    if alloy::typecheck::find_luau_lsp(&config.flux).is_none() {
        eprintln!("skipped: luau-lsp is not installed");

        return;
    }

    let analysis = alloy::typecheck::analyze(&root, &config, &report.checks, &report.dep_artifacts)
        .expect("the type check runs");
    let errors: Vec<String> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{} {}", d.line, d.message))
        .collect();

    assert_eq!(
        errors,
        vec!["3 Expected this to be 'number', but got 'string'".to_string()]
    );

    let _ = fs::remove_dir_all(&dir);
}

/// A dependency's `Result` is the importer's `Result`. Each project
/// required its own copy of the runtime, which is a second module to
/// Luau, and a `Result<nil, string>` return around a call into the
/// dependency hit the checker's limit. The cases: a package as `embr
/// install` lays it out, that package under a mount, and a project
/// beside the root.
#[test]
fn a_dependency_result_is_the_result_of_the_importer() {
    const LIB: &str = "export function save(key: string): Result<nil, string>\n    if key == \"\" then\n        return Err(\"empty\")\n    end\n\n    return Ok(nil)\nend\n";
    const USE: &str = "\n\nfunction store(key: string): Result<nil, string>\n    return save(key)\nend\n\nprint(store(\"a\"))\n";

    let dir = workspace("result", &["app", "lib"]);
    let root = dir.join("app");
    let package = root.join("packages/luau/.ember/lib");
    fs::create_dir_all(package.join("src")).unwrap();
    fs::write(package.join("alloy.toml"), TOML).unwrap();
    fs::write(package.join("src/init.aly"), LIB).unwrap();
    fs::write(
        root.join("packages/luau/lib.luau"),
        "return require(\"./.ember/lib/build\")\n",
    )
    .unwrap();
    fs::write(
        root.join("packages/luau/lib.aly"),
        "export { save } from \"./.ember/lib/src\"\n",
    )
    .unwrap();
    fs::write(dir.join("lib/src/util.aly"), LIB).unwrap();
    fs::create_dir_all(root.join("src/server")).unwrap();
    let mount = "\n[mount]\nserver = [\"src/server\", \"@game/ServerScriptService/Server\"]\npackages = [\"packages/luau\", \"@game/ReplicatedStorage/Packages\"]\n";

    for (case, toml, import) in [
        ("installed", "", "@packages/lib"),
        ("mounted", mount, "@packages/lib"),
        ("beside", "", "../../../lib/src/util"),
    ] {
        fs::write(root.join("alloy.toml"), format!("{TOML}{toml}")).unwrap();
        fs::write(
            root.join(".luaurc"),
            "{ \"aliases\": { \"packages\": \"./packages/luau\" } }\n",
        )
        .unwrap();
        fs::write(
            root.join("src/server/main.server.aly"),
            format!("import {{ save }} from '{import}'{USE}"),
        )
        .unwrap();

        let config = Config::load(&root.join("alloy.toml")).unwrap();
        let report = alloy::build::flux_project(&root, &config).unwrap();
        assert!(report.is_clean(), "{case}: {:?}", messages(&report));

        if alloy::typecheck::find_luau_lsp(&config.flux).is_none() {
            eprintln!("skipped: luau-lsp is not installed");

            return;
        }

        let analysis =
            alloy::typecheck::analyze(&root, &config, &report.checks, &report.dep_artifacts)
                .expect("the type check runs");
        let errors: Vec<String> = analysis
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| format!("{} {}", d.line, d.message))
            .collect();

        assert_eq!(errors, Vec::<String>::new(), "{case}");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_file_follows_the_same_route() {
    let dir = workspace("one", &["main", "shared"]);
    fs::write(dir.join("shared/src/util.aly"), UTIL).unwrap();
    let path = dir.join("main/src/main.aly");
    let source = "import { double } from \"../../shared/src/util\"\nprint(double(21))\n";
    fs::write(&path, source).unwrap();

    let options = alloy::EmitOptions::default().imports_for_file(&path, source);
    let out = alloy::compile_file(&path.to_string_lossy(), source, &options, None, None).unwrap();
    let outside = alloy::build::file_outside(&path, None, &out.imports, &out.data_refs, true);

    assert!(outside.problems.is_empty(), "{:?}", outside.problems);
    assert_eq!(
        outside.rewrites,
        vec![(
            "../../shared/src/util".to_string(),
            "../../shared/build/util".to_string()
        )]
    );
    assert!(dir.join("shared/build/util.luau").is_file());

    // `--out` moves the output, and the require follows from there.
    let outside = alloy::build::file_outside(
        &path,
        Some(&dir.join("main/dist/main.luau")),
        &out.imports,
        &out.data_refs,
        false,
    );

    assert_eq!(outside.rewrites[0].1, "../../shared/build/util");

    let _ = fs::remove_dir_all(&dir);
}
