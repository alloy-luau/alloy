//! The Roblox services as imports, in the editor: the three completion
//! positions, the hover, and the auto-import edit.

use super::super::*;
use super::support::one_file;

/// The labels a completion context gives at an offset.
fn labels_at(src: &str, offset: usize) -> Vec<String> {
    let (st, uri) = one_file(src);
    let ctx = context::detect(src, offset).expect("a context");

    st.context_items(uri, offset, &ctx)
        .iter()
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect()
}

fn items_at(src: &str, offset: usize) -> Vec<Value> {
    let (st, uri) = one_file(src);
    let ctx = context::detect(src, offset).expect("a context");

    st.context_items(uri, offset, &ctx)
}

/// `import { | } from "@game"`: the names in braces are the services.
#[test]
pub(crate) fn the_braces_of_a_game_import_list_the_services() {
    let src = "import {  } from \"@game\"\n";
    let offset = src.find('{').unwrap() + 2;
    let items = items_at(src, offset);
    let labels: Vec<&str> = items
        .iter()
        .map(|i| i["label"].as_str().unwrap_or(""))
        .collect();

    for name in ["Players", "ReplicatedStorage", "TweenService"] {
        assert!(labels.contains(&name), "{name} missing");
    }

    // No module name and no `type` keyword: `"@game"` exports neither.
    assert!(!labels.contains(&"type"), "{labels:?}");

    let players = items
        .iter()
        .find(|i| i["label"] == "Players")
        .expect("Players");
    assert_eq!(players["detail"], "game:GetService(\"Players\")");
    assert!(
        players["documentation"]["value"]
            .as_str()
            .unwrap_or("")
            .starts_with("`Players`: a Roblox service."),
        "{players}"
    );
}

/// `import P from "@game/|"`: the segment after the alias is one
/// service. The old `"game:|"` opens the same list.
#[test]
pub(crate) fn the_segment_after_the_alias_lists_the_services() {
    for (src, head, character) in [
        ("import P from \"@game/\"\n", "@game/", 21),
        ("import P from \"game:\"\n", "game:", 20),
    ] {
        let offset = src.find(head).unwrap() + head.len();
        let items = items_at(src, offset);
        let labels: Vec<&str> = items
            .iter()
            .map(|i| i["label"].as_str().unwrap_or(""))
            .collect();

        for name in ["Players", "RunService"] {
            assert!(labels.contains(&name), "{name} missing: {labels:?}");
        }

        // The edit replaces the segment after the alias, not the whole
        // path, and the item carries the class summary.
        let players = items
            .iter()
            .find(|i| i["label"] == "Players")
            .expect("Players");
        assert_eq!(players["textEdit"]["newText"], "Players");
        assert_eq!(
            players["textEdit"]["range"]["start"]["character"],
            character
        );
        assert_eq!(players["detail"], "game:GetService(\"Players\")");
        assert!(
            players["documentation"]["value"]
                .as_str()
                .unwrap_or("")
                .starts_with("`Players`: a Roblox service."),
            "{players}"
        );
    }

    // A second segment names an instance, not a service, so the list
    // is the sourcemap's, which an empty project has none of.
    let src = "import P from \"@game/ReplicatedStorage/\"\n";
    let offset = src.rfind('"').unwrap();

    assert!(labels_at(src, offset).is_empty());
}

/// `import P from "|"`: the path list offers the alias beside the
/// project's own and the directories, and the old spellings are gone.
#[test]
pub(crate) fn the_import_path_list_offers_the_game_alias() {
    let src = "import P from \"\"\n";
    let offset = src.rfind('"').unwrap();
    let labels = labels_at(src, offset);

    assert!(labels.contains(&"@game".to_string()), "{labels:?}");
    assert!(labels.contains(&"@game/".to_string()), "{labels:?}");
    assert!(!labels.contains(&"game".to_string()), "{labels:?}");
    assert!(!labels.contains(&"game:".to_string()), "{labels:?}");

    // A sibling module takes a `./`; the alias names no file, so it
    // keeps the text it shows.
    let items = items_at(src, offset);
    let game = items.iter().find(|i| i["label"] == "@game").expect("@game");
    assert_eq!(game["textEdit"]["newText"], "@game");
}

/// The hover on the binding and on the path reads the import line and
/// what the service is.
#[test]
pub(crate) fn a_service_hover_reads_the_import_line() {
    let src = "import Players from '@game/Players'\nimport { RunService as Run } from '@game'\n\nprint(Players, Run)\n";
    let first = src.find("@game/Players").unwrap();
    let second = src.find("'@game'").unwrap() + 1;
    let on_binding = service_hover(src, "Players", None).expect("the binding");

    // The binding names its type, the way every other binding hovers.
    assert_eq!(
        on_binding,
        "```alloy\nlocal Players: Players\n```\n\
         `Players`: a Roblox service. The class extends `Instance`."
    );

    // Inside the path one word can name several services, so the
    // statement the reader is in stands instead.
    assert_eq!(
        service_hover(src, "game", Some(first)),
        Some(
            "```alloy\nimport Players from '@game/Players'\n```\n\
             `Players`: a Roblox service. The class extends `Instance`."
                .to_string()
        )
    );
    assert_eq!(
        service_hover(src, "game", Some(second)),
        Some(
            "```alloy\nimport { RunService as Run } from '@game'\n```\n\
             `RunService`: a Roblox service. The class extends `Instance`."
                .to_string()
        )
    );

    // An alias keeps its own name and carries the service's type.
    let alias = service_hover(src, "Run", None).expect("the alias");
    assert!(
        alias.starts_with("```alloy\nlocal Run: RunService\n```"),
        "{alias}"
    );
    assert!(alias.ends_with("`RunService`: a Roblox service. The class extends `Instance`."));

    assert_eq!(service_hover(src, "print", None), None);

    // The old spelling still hovers the same way.
    let old = "import Players from 'game:Players'\n\nprint(Players)\n";
    assert_eq!(
        service_hover(old, "Players", None),
        Some(
            "```alloy\nlocal Players: Players\n```\n\
             `Players`: a Roblox service. The class extends `Instance`."
                .to_string()
        )
    );
}

/// The child offers a service as `local X = game:GetService("X")`.
/// Alloy writes the import instead: a line of its own, or the name in
/// the braces of an `import { ... } from "@game"` the file already has.
#[test]
pub(crate) fn a_service_auto_import_writes_an_import_line() {
    let child = |service: &str| {
        json!([{
            "label": service,
            "kind": 9,
            "detail": "Auto-import",
            "additionalTextEdits": [{
                "newText": format!("local {service} = game:GetService(\"{service}\")\n"),
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
            }],
        }])
    };

    // No import in the file: a new line at the top.
    let (st, uri) = one_file("print(1)\n");
    let mut result = child("Players");
    st.rewrite_child_auto_imports(uri, &mut result);
    assert_eq!(result[0]["label"], "Players");
    assert_eq!(result[0]["detail"], "game:GetService(\"Players\")");
    assert_eq!(
        result[0]["additionalTextEdits"][0]["newText"],
        "import Players from '@game/Players'\n"
    );
    assert_eq!(
        result[0]["additionalTextEdits"][0]["range"]["start"]["line"],
        0
    );

    // A file with imports takes the line under the last one.
    let (st, uri) = one_file("import { helper } from \"./util\"\n\nprint(helper)\n");
    let mut result = child("Players");
    st.rewrite_child_auto_imports(uri, &mut result);
    assert_eq!(
        result[0]["additionalTextEdits"][0]["newText"],
        "import Players from '@game/Players'\n"
    );
    assert_eq!(
        result[0]["additionalTextEdits"][0]["range"]["start"]["line"],
        1
    );

    // A `from "@game"` line already there takes the name into its
    // braces. A file still on the old spelling keeps its own line, so
    // the edit never opens a second list beside the one it has.
    for (src, want) in [
        (
            "import { RunService } from \"@game\"\n\nprint(RunService)\n",
            "import { RunService, Players } from \"@game\"",
        ),
        (
            "import { RunService } from \"game\"\n\nprint(RunService)\n",
            "import { RunService, Players } from \"game\"",
        ),
    ] {
        let (st, uri) = one_file(src);
        let mut result = child("Players");
        st.rewrite_child_auto_imports(uri, &mut result);
        assert_eq!(
            result[0]["additionalTextEdits"][0]["newText"], want,
            "{src}"
        );
        assert_eq!(
            result[0]["additionalTextEdits"][0]["range"]["start"]["line"],
            0
        );
    }

    // A service the file imports is no offer, in any form.
    for src in [
        "import { Players } from \"@game\"\n\nprint(Players)\n",
        "import Players from \"@game/Players\"\n\nprint(Players)\n",
        "import { Players } from \"game\"\n\nprint(Players)\n",
        "import Players from \"game:Players\"\n\nprint(Players)\n",
    ] {
        let (st, uri) = one_file(src);
        let mut result = child("Players");
        st.rewrite_child_auto_imports(uri, &mut result);
        assert_eq!(result.as_array().unwrap().len(), 0, "{src}");
    }
}

/// Go to definition on a service binding lands on the name the import
/// line binds, alias included.
#[test]
pub(crate) fn a_service_binding_goes_to_its_import() {
    let src = "import Players from '@game/Players'\nimport { RunService as Run } from '@game'\n\nprint(Players, Run)\n";
    let at = |word: &str| service_definition(src, "file:///t.aly", word);

    assert_eq!(
        at("Players"),
        Some(json!([{ "uri": "file:///t.aly", "range": {
            "start": { "line": 0, "character": 7 },
            "end": { "line": 0, "character": 14 } } }]))
    );
    // The alias, not the `RunService` it renames.
    assert_eq!(
        at("Run"),
        Some(json!([{ "uri": "file:///t.aly", "range": {
            "start": { "line": 1, "character": 23 },
            "end": { "line": 1, "character": 26 } } }]))
    );
    assert_eq!(at("print"), None);
}

/// A child auto-import row that names a module under a dot folder or an
/// `_Index` folder is dropped: the folder holds a package's own store,
/// not a module the author writes. The editor's `ignoreGlobs` name more.
#[test]
pub(crate) fn a_package_store_is_no_auto_import() {
    let row = |instance: &str, path: &str| {
        json!({
            "label": "y",
            "kind": 9,
            "detail": instance,
            "documentation": { "kind": "markdown", "value": format!(
                "```luau\nlocal y = require({instance})\n\n```\n\n{path}"
            ) },
        })
    };
    let (st, _) = one_file("print(1)\n");
    let ignored = st.import_ignore_globs();

    for (instance, path) in [
        (
            "ReplicatedStorage.Packages[\".ember\"].jecs.test.lol",
            "game/ReplicatedStorage/Packages/.ember/jecs/test/lol",
        ),
        (
            "ReplicatedStorage.Packages._Index.vide.src.mount",
            "game/ReplicatedStorage/Packages/_Index/vide/src/mount",
        ),
    ] {
        assert!(
            ignored.hides(&row(instance, path), instance),
            "{instance} must be hidden"
        );
    }

    let plain = "ReplicatedStorage.Packages.vide";
    assert!(!ignored.hides(&row(plain, "game/ReplicatedStorage/Packages/vide"), plain));

    // A glob the editor sends replaces the default one.
    let mut st = st;
    st.settings = json!({ "completion": { "imports": { "ignoreGlobs": ["**/bench/**"] } } });
    let ignored = st.import_ignore_globs();
    let bench = "ReplicatedStorage.Packages.vide.bench.run";
    assert!(ignored.hides(
        &row(bench, "game/ReplicatedStorage/Packages/vide/bench/run"),
        bench
    ));
    // The default is gone, so `_Index` now falls to the segment test,
    // which stands on its own.
    let index = "ReplicatedStorage.Packages._Index.vide";
    assert!(ignored.hides(
        &row(index, "game/ReplicatedStorage/Packages/_Index/vide"),
        index
    ));
}

/// An instance path spells a part that is no identifier in brackets.
#[test]
pub(crate) fn an_instance_path_reads_a_bracket_part() {
    use super::super::navigation::instance_segments;

    assert_eq!(
        instance_segments("ReplicatedStorage.Packages[\".ember\"].jecs"),
        ["ReplicatedStorage", "Packages", ".ember", "jecs"]
    );
    assert_eq!(
        instance_segments("A.B[\"spawn.bench\"]"),
        ["A", "B", "spawn.bench"]
    );
    assert_eq!(instance_segments("A.B"), ["A", "B"]);
    assert_eq!(instance_segments(""), Vec::<String>::new());
}

/// The whole pass over a project: the child offers a module under
/// `packages/.ember` and one beside it. Only the second reaches the
/// reader, as an Alloy import through the mount alias.
#[test]
pub(crate) fn the_auto_import_pass_drops_a_store_module() {
    let dir = std::env::temp_dir().join(format!("alloy-store-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("packages/.ember/x")).expect("temp dir");
    std::fs::create_dir_all(dir.join("src")).expect("temp dir");
    std::fs::write(
        dir.join("alloy.toml"),
        "[build]\nin = \"src\"\nout = \"out\"\n\n\
         [mount]\npkg = [\"packages\", \"@game/ReplicatedStorage/Packages\"]\n",
    )
    .expect("toml");
    std::fs::write(dir.join("packages/.ember/x/y.luau"), "return {}\n").expect("store module");
    std::fs::write(dir.join("packages/vide.luau"), "return {}\n").expect("package");

    let src = "print(1)\n";
    let main = dir.join("src/main.aly");
    std::fs::write(&main, src).expect("main");

    let uri = format!("file://{}", main.display());
    let mut st = State {
        root: Some(dir.clone()),
        mirror: dir.join("mirror"),
        snippets: true,
        ..State::default()
    };
    let options = EmitOptions {
        file_name: main.to_string_lossy().into_owned(),
        ..EmitOptions::default()
    };
    st.docs.insert(
        uri.clone(),
        Doc::new(
            src.to_string(),
            1,
            &options,
            &alloy::luaux::Config::default(),
            None,
        ),
    );

    // The child binds the service the require reads, so each row
    // carries two edits.
    let row = |name: &str, instance: &str, path: &str| {
        json!({
            "label": name,
            "kind": 9,
            "detail": instance,
            "labelDetails": { "description": instance },
            "documentation": { "kind": "markdown", "value": format!(
                "```luau\nlocal ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\n\
                 local {name} = require({instance})\n\n```\n\n{path}"
            ) },
            "additionalTextEdits": [
                {
                    "newText": "local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\n",
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                },
                {
                    "newText": format!("local {name} = require({instance})\n"),
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                },
            ],
        })
    };
    let mut result = json!([
        row(
            "y",
            "ReplicatedStorage.Packages[\".ember\"].x.y",
            "game/ReplicatedStorage/Packages/.ember/x/y",
        ),
        row(
            "vide",
            "ReplicatedStorage.Packages.vide",
            "game/ReplicatedStorage/Packages/vide",
        ),
    ]);
    st.rewrite_child_auto_imports(&uri, &mut result);

    let items = result.as_array().expect("the rows");
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["label"], "vide");
    assert_eq!(items[0]["detail"], "@pkg/vide");
    assert_eq!(
        items[0]["additionalTextEdits"][0]["newText"],
        "import vide from '@pkg/vide'\n"
    );
    // The row names the module by the spec the import writes, not by
    // its place in the DataModel, and shows the import, not a require.
    assert_eq!(items[0]["labelDetails"]["description"], "@pkg/vide");
    assert_eq!(
        items[0]["documentation"]["value"],
        "```alloy\nimport vide from '@pkg/vide'\n```"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The child offers a module by its name. The row of an Alloy module
/// writes the import that binds something there: the bare name for an
/// `export default`, the export of the module's own name in braces,
/// and the whole module under `* as` for the rest. Each one wrote
/// `import world from`, and `world.aly` has no default (whrp).
#[test]
pub(crate) fn a_module_row_writes_the_import_the_module_takes() {
    let dir = std::env::temp_dir().join(format!("alloy-module-row-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/core")).expect("temp dir");
    std::fs::write(
        dir.join("alloy.toml"),
        "[build]\nin = \"src\"\nout = \"out\"\n\n\
         [mount]\ncore = [\"src/core\", \"@game/ReplicatedStorage/Core\"]\n",
    )
    .expect("toml");

    let mut st = State {
        root: Some(dir.clone()),
        mirror: dir.join("mirror"),
        snippets: true,
        ..State::default()
    };
    let main = dir.join("src/main.aly");
    let mut put = |path: PathBuf, src: &str| {
        std::fs::write(&path, src).expect("source");
        let options = EmitOptions {
            file_name: path.to_string_lossy().into_owned(),
            ..EmitOptions::default()
        };
        st.docs.insert(
            path_to_uri(&path),
            Doc::new(
                src.to_string(),
                1,
                &options,
                &alloy::luaux::Config::default(),
                None,
            ),
        );
    };
    put(main.clone(), "print(1)\n");
    put(dir.join("src/core/world.aly"), "export const world = {}\n");
    put(
        dir.join("src/core/components.aly"),
        "const a = {}\nexport default { ...a }\n",
    );
    put(
        dir.join("src/core/guns.aly"),
        "export function join() end\n",
    );

    let uri = path_to_uri(&main);
    let row = |name: &str| {
        let instance = format!("ReplicatedStorage.Core.{name}");

        json!({
            "label": name,
            "kind": 9,
            "detail": instance,
            "documentation": { "kind": "markdown", "value": format!(
                "```luau\nlocal {name} = require({instance})\n\n```\n\ngame/ReplicatedStorage/Core/{name}"
            ) },
            "additionalTextEdits": [{
                "newText": format!("local {name} = require({instance})\n"),
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
            }],
        })
    };
    let written = |st: &State, rows: Value| -> Vec<String> {
        let mut result = rows;
        st.rewrite_child_auto_imports(&uri, &mut result);

        result
            .as_array()
            .expect("the rows")
            .iter()
            .map(|item| {
                item["additionalTextEdits"][0]["newText"]
                    .as_str()
                    .unwrap_or_default()
                    .trim_end()
                    .to_string()
            })
            .collect()
    };

    assert_eq!(
        written(&st, json!([row("world"), row("components"), row("guns")])),
        [
            "import { world } from '@core/world'",
            "import components from '@core/components'",
            "import * as guns from '@core/guns'",
        ]
    );

    // The proxy offers the export itself with the same line. One row
    // of the two stays.
    let own = json!({
        "label": "world",
        "detail": "auto-import: import { world } from '@core/world'",
        "additionalTextEdits": [{ "newText": "import { world } from '@core/world'\n" }],
    });
    assert_eq!(
        written(&st, json!([row("world"), own])),
        ["import { world } from '@core/world'"]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A project that keeps its tree in a Rojo project file has no
/// `[mount]` table. No module the child offered found its file then, so
/// no package and no module of the project could be imported from the
/// list (alloy-luau/alloy#92). The project file names the build's
/// output; the module the author imports is the source.
#[test]
pub(crate) fn a_project_file_gives_the_mounts_of_a_module_offer() {
    let dir = std::env::temp_dir().join(format!("alloy-rojo-mounts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("temp dir");
    std::fs::write(
        dir.join("alloy.toml"),
        "[build]\nin = \"src\"\nout = \"build\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("default.project.json"),
        r#"{ "name": "p", "tree": { "$className": "DataModel", "ReplicatedStorage": {
            "Source": { "$path": "build" }, "Packages": { "$path": "packages/roblox" } } } }"#,
    )
    .expect("project file");

    let st = State {
        root: Some(dir.clone()),
        mirror: dir.join("mirror"),
        ..State::default()
    };
    let mounts = st.instance_tree().0;

    assert_eq!(
        crate::lsp::proxy::navigation::module_file_of("ReplicatedStorage.Packages.lever", &mounts),
        Some(dir.join("packages/roblox/lever"))
    );
    assert_eq!(
        crate::lsp::proxy::navigation::module_file_of(
            "ReplicatedStorage.Source.ui.button",
            &mounts
        ),
        Some(dir.join("src/ui/button"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The runtime is a folder of modules, so the child offers each one as
/// a module to require. None is a module the author imports: a name of
/// the std comes in by its own import line.
#[test]
pub(crate) fn the_auto_import_pass_drops_a_module_of_the_runtime() {
    let dir = std::env::temp_dir().join(format!("alloy-runtime-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("temp dir");
    // The mount of `src` carries the runtime, at `Game.alloy`. Without
    // the rule, `Game.alloy.std.core` reads as a file under `src`.
    std::fs::write(
        dir.join("alloy.toml"),
        "[build]\nin = \"src\"\nout = \"out\"\n\n\
         [mount]\ngame = [\"src\", \"@game/ReplicatedStorage/Game\"]\n",
    )
    .expect("toml");
    std::fs::write(dir.join("src/util.luau"), "return {}\n").expect("module");

    let src = "print(1)\n";
    let main = dir.join("src/main.aly");
    std::fs::write(&main, src).expect("main");

    let uri = format!("file://{}", main.display());
    let mut st = State {
        root: Some(dir.clone()),
        mirror: dir.join("mirror"),
        snippets: true,
        ..State::default()
    };
    let options = EmitOptions {
        file_name: main.to_string_lossy().into_owned(),
        ..EmitOptions::default()
    };
    st.docs.insert(
        uri.clone(),
        Doc::new(
            src.to_string(),
            1,
            &options,
            &alloy::luaux::Config::default(),
            None,
        ),
    );

    assert_eq!(
        st.instance_tree().1,
        vec!["ReplicatedStorage", "Game", "alloy"]
    );

    let row = |name: &str, instance: &str| {
        json!({
            "label": name,
            "kind": 9,
            "detail": instance,
            "documentation": { "kind": "markdown", "value": format!(
                "```luau\nlocal {name} = require({instance})\n\n```\n\ngame/{}",
                instance.replace('.', "/")
            ) },
            "additionalTextEdits": [{
                "newText": format!("local {name} = require({instance})\n"),
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
            }],
        })
    };
    let mut result = json!([
        row("alloy", "ReplicatedStorage.Game.alloy"),
        row("core", "ReplicatedStorage.Game.alloy.std.core"),
        row("net", "ReplicatedStorage.Game.alloy.std.net"),
        row("util", "ReplicatedStorage.Game.util"),
    ]);
    st.rewrite_child_auto_imports(&uri, &mut result);

    let labels: Vec<&str> = result
        .as_array()
        .expect("the rows")
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert_eq!(labels, vec!["util"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// `@alloy/std/signal` is a name of the std. The runtime holds a file
/// at that path, and a hover that read the file gave the text of the
/// module in place of the std's own entry.
#[test]
pub(crate) fn a_std_spec_names_no_file_of_the_project() {
    let dir = std::env::temp_dir().join(format!("alloy-std-spec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("temp dir");
    alloy::runtime::write(&dir.join("build")).expect("the runtime");
    std::fs::write(
        dir.join(".luaurc"),
        "{ \"aliases\": { \"alloy\": \"./build/alloy\" } }\n",
    )
    .expect("the configuration");

    let main = dir.join("src/main.aly");
    let uri = format!("file://{}", main.display());
    let st = State {
        root: Some(dir.clone()),
        mirror: dir.join("mirror"),
        ..State::default()
    };
    let aliases = project_aliases(&dir.join("src"), Some(&dir));

    // The alias leads to the runtime, so the path is a real file.
    assert!(dir.join("build/alloy/std/signal.luau").is_file());
    assert_eq!(
        st.resolve_spec(&uri, "@alloy"),
        Some(dir.join("build/alloy"))
    );

    for spec in ["@alloy/std", "@alloy/std/signal", "@alloy/std/collections"] {
        assert_eq!(st.resolve_spec(&uri, spec), None, "{spec}");
        assert_eq!(
            alloy::modules::resolve(spec, &main, &aliases),
            None,
            "{spec}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// The main module of the runtime exports each name and declares none.
/// A definition the child gives there moves to the declaration.
#[test]
pub(crate) fn a_definition_in_the_main_module_moves_to_the_declaration() {
    let out = Path::new("/p/build");
    let main = alloy::runtime::main_file(out);
    let st = State::default();
    st.runtimes.borrow_mut().insert(main.clone());

    let line = alloy::runtime::FILES[0]
        .1
        .lines()
        .position(|l| l == "export type Result<T, E> = core.Result<T, E>")
        .expect("the export of Result");
    let range = json!({
        "start": { "line": line, "character": 0 },
        "end": { "line": line, "character": 44 },
    });
    let core = path_to_uri(&out.join("alloy/std/core.luau"));

    // A `Location`, a `LocationLink`, and a line of an `init.luau`
    // that is the author's own.
    let own = json!({ "uri": "file:///p/src/init.luau", "range": range });
    let mut result = json!([
        { "uri": path_to_uri(&main), "range": range },
        { "targetUri": path_to_uri(&main), "targetRange": range, "targetSelectionRange": range },
        own,
    ]);
    st.follow_runtime_exports(&mut result);

    assert_eq!(result[0]["uri"], core);
    assert_eq!(result[1]["targetUri"], core);
    assert_eq!(result[0]["range"], result[1]["targetSelectionRange"]);
    assert_eq!(result[2], own);

    let declared = result[0]["range"]["start"]["line"].as_u64().unwrap() as usize;
    let text = alloy::runtime::FILES
        .iter()
        .find(|(rel, _)| *rel == "std/core.luau")
        .unwrap()
        .1;
    assert!(
        text.lines()
            .nth(declared)
            .unwrap()
            .starts_with("export type Result<T, E> = ResultOk"),
    );

    // A line of the main module that exports no name stays.
    let mut first = json!({ "uri": path_to_uri(&main), "range": {
        "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } } });
    let before = first.clone();
    st.follow_runtime_exports(&mut first);
    assert_eq!(first, before);
}
