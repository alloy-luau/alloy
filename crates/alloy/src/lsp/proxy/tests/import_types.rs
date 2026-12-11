use super::super::*;

const FLAGS: &str = "[build]\nin = \"src\"\nout = \"build\"\n\n[fflags]\nAlloyExperimentalImportAttributesSyntax = true\nAlloyExperimentalImportAttributesAnalysis = true\n";

const TYPES: &str = "type Level = { name: string }\n\ndeclare module \"*.csv\" with { type = \"csv\" } from \"./shared/csv\"\ndeclare module \"src/levels/*.json\" with { type = \"json\" }\n    default: Level\nend\n";

const MAIN: &str = "import readme from \"./README.md\" with { type = \"text\" }\nimport font from \"./font.bin\" with { type = \"bytes\" }\nimport prices from \"./data/prices.csv\" with { type = \"csv\" }\nimport one from \"./levels/one.json\"\nprint(readme, font, prices, one)\n";

/// A server over a project in the temp directory, with `src/main.aly`
/// open, and the root of the project.
fn server(name: &str, config: &str, main: &str) -> (Server, PathBuf) {
    let dir = std::env::temp_dir().join(format!("alloy-lsp-attrs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files: [(&str, &[u8]); 9] = [
        ("alloy.toml", config.as_bytes()),
        ("src/main.aly", main.as_bytes()),
        ("src/types.d.aly", TYPES.as_bytes()),
        ("src/README.md", b"# Notes\n"),
        ("src/font.bin", b"\x00\xff\x01"),
        ("src/data/prices.csv", b"sword,10\n"),
        ("src/levels/one.json", b"{\"name\": \"one\"}"),
        (
            "src/shared/csv.aly",
            b"export function load(text: string, path: string) -> { { string } }\n    return {}\nend\n",
        ),
        ("src/gun.aly", b"export const damage = 1\n"),
    ];

    for (path, bytes) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, bytes).expect("the file");
    }

    let server = Server::new(
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
        Vec::new(),
        None,
    );

    {
        let mut st = server.state.lock().expect("state");
        st.root = Some(dir.clone());
        st.mirror = dir.join("mirror");
    }

    server.open_doc(
        &path_to_uri(&dir.join("src/main.aly")),
        main.to_string(),
        1,
        true,
    );

    (server, dir)
}

fn main_uri(dir: &Path) -> String {
    path_to_uri(&dir.join("src/main.aly"))
}

fn hover_at(server: &Server, dir: &Path, at: usize) -> Option<String> {
    let st = server.state.lock().expect("state");

    st.import_type_hover(&main_uri(dir), at)
        .and_then(|v| v["contents"]["value"].as_str().map(str::to_string))
}

/// The mirror holds the module of each file an import reads by a
/// type: the text, a buffer of the size of the file, the call of the
/// decoder, and the document under the type its declaration gives.
#[test]
fn the_mirror_holds_the_module_of_each_typed_import() {
    let (server, dir) = server("mirror", FLAGS, MAIN);
    let read = |path: &str| {
        std::fs::read_to_string(dir.join("mirror").join(path))
            .unwrap_or_else(|e| panic!("{path}: {e}"))
    };

    assert_eq!(read("src/README.luau"), "return [==[\n# Notes\n]==]\n");
    assert_eq!(read("src/font.luau"), "return buffer.create(3)\n");
    assert_eq!(
        read("src/data/prices.luau"),
        "return require(\"../shared/csv\").load([==[\nsword,10\n]==], \"./data/prices.csv\")\n"
    );
    assert_eq!(
        read("src/levels/one.luau"),
        "local document: Level = {\n    name = \"one\",\n}\nreturn document\n"
    );

    // The shadow requires each module by its stem.
    let st = server.state.lock().expect("state");
    let shadow = &st.docs[&main_uri(&dir)].shadow;
    assert!(
        shadow.starts_with("local readme = require(\"./README\")\n"),
        "{shadow}"
    );

    // The child answers about `README.luau`, and the editor opens the
    // file the import names.
    let module = path_to_uri(&dir.join("mirror/src/README.luau"));
    assert_eq!(
        st.editor_uri(&module).0,
        path_to_uri(&dir.join("src/README.md"))
    );
    drop(st);

    let _ = std::fs::remove_dir_all(dir);
}

/// A change to the file writes its module again: a save through the
/// watcher, and a buffer the editor holds.
#[test]
fn a_change_to_the_file_updates_its_module() {
    let (server, dir) = server("change", FLAGS, MAIN);
    let module = dir.join("mirror/src/README.luau");
    let readme = dir.join("src/README.md");

    {
        let st = server.state.lock().expect("state");
        st.write_mirror(&readme, "# Saved\n");
    }

    assert_eq!(
        std::fs::read_to_string(&module).expect("the module"),
        "return [==[\n# Saved\n]==]\n"
    );

    server.plain_changed(&path_to_uri(&readme), Some("# Typed\n".to_string()), &[]);
    assert_eq!(
        std::fs::read_to_string(&module).expect("the module"),
        "return [==[\n# Typed\n]==]\n"
    );

    // A file of bytes is no text, and reads from the disk.
    std::fs::write(dir.join("src/font.bin"), b"\xff\xfe\xfd\xfc\xfb").expect("the file");
    {
        let st = server.state.lock().expect("state");
        assert!(st.mirror_typed(&dir.join("src/font.bin"), None));
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("mirror/src/font.luau")).expect("the module"),
        "return buffer.create(5)\n"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hover_on_the_bound_name_shows_the_type_and_the_file() {
    let (server, dir) = server("hover", FLAGS, MAIN);

    assert_eq!(
        hover_at(&server, &dir, MAIN.find("readme").expect("the name")).as_deref(),
        Some("```alloy\nreadme: string\n```\nThe text of `README.md`, 8 B.")
    );
    assert_eq!(
        hover_at(&server, &dir, MAIN.find("font").expect("the name") + 1).as_deref(),
        Some("```alloy\nfont: buffer\n```\nThe bytes of `font.bin`, 3 B.")
    );

    // The child types the value of a decoder, and the file goes under
    // its answer.
    let at = MAIN.find("prices").expect("the name");
    assert_eq!(hover_at(&server, &dir, at), None);

    let st = server.state.lock().expect("state");
    let doc = &st.docs[&main_uri(&dir)];
    assert_eq!(
        st.import_type_note(doc, at).as_deref(),
        Some("The csv of `prices.csv`, 9 B, read by `./shared/csv`.")
    );
    // The keyword and the path are no bound name.
    assert_eq!(st.import_type_note(doc, 2), None);
    assert_eq!(
        st.import_type_note(doc, MAIN.find("./README").expect("the path")),
        None
    );
    drop(st);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hover_on_the_type_value_shows_the_declaration() {
    let (server, dir) = server("hover-type", FLAGS, MAIN);

    assert_eq!(
        hover_at(&server, &dir, MAIN.find("\"csv\"").expect("the type") + 2).as_deref(),
        Some(
            "```alloy\ndeclare module \"*.csv\" with { type = \"csv\" } from \"./shared/csv\"\n```\nDeclared in `src/types.d.aly`."
        )
    );
    assert_eq!(
        hover_at(&server, &dir, MAIN.find("\"text\"").expect("the type") + 2).as_deref(),
        Some(
            "```alloy\nwith { type = \"text\" }\n```\nA built-in import type. The file as a `string`."
        )
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn go_to_definition_opens_the_declaration_and_the_file() {
    let (server, dir) = server("definition", FLAGS, MAIN);
    let st = server.state.lock().expect("state");
    let uri = main_uri(&dir);
    let target = |at: usize| {
        st.import_type_definition(&uri, at).map(|v| {
            (
                v[0]["uri"].as_str().expect("a uri").to_string(),
                v[0]["range"]["start"]["line"].as_u64().expect("a line"),
            )
        })
    };

    assert_eq!(
        target(MAIN.find("\"csv\"").expect("the type") + 1),
        Some((path_to_uri(&dir.join("src/types.d.aly")), 2))
    );
    assert_eq!(
        target(MAIN.find("./data/prices.csv").expect("the path")),
        Some((path_to_uri(&dir.join("src/data/prices.csv")), 0))
    );
    assert_eq!(
        target(MAIN.find("./README.md").expect("the path")),
        Some((path_to_uri(&dir.join("src/README.md")), 0))
    );
    // A built-in type has no declaration, and a bound name is the
    // child's.
    assert_eq!(target(MAIN.find("\"text\"").expect("the type") + 1), None);
    assert_eq!(target(MAIN.find("readme").expect("the name")), None);
    drop(st);

    let _ = std::fs::remove_dir_all(dir);
}

/// The list holds the built-in types, then each declared type whose
/// pattern matches the file, with the pattern and the decoder.
#[test]
fn completion_lists_the_types_that_read_the_file() {
    let main = "import rows from \"./data/prices.csv\" with { type = \"\nimport readme from \"./README.md\" with { type = \"t\nprint(rows, readme)\n";
    let (server, dir) = server("completion", FLAGS, main);
    let st = server.state.lock().expect("state");
    let uri = main_uri(&dir);
    let rows = |at: usize| -> Option<Vec<(String, String)>> {
        st.import_type_completion(&uri, at).map(|items| {
            items
                .iter()
                .map(|i| {
                    (
                        i["label"].as_str().expect("a label").to_string(),
                        i["detail"].as_str().expect("a detail").to_string(),
                    )
                })
                .collect()
        })
    };
    let built_in = |name: &str| (name.to_string(), "built-in import type".to_string());
    let first = main.find('\n').expect("a line");

    assert_eq!(
        rows(first),
        Some(vec![
            built_in("text"),
            built_in("bytes"),
            built_in("json"),
            built_in("toml"),
            (
                "csv".to_string(),
                "\"*.csv\" from \"./shared/csv\"".to_string()
            ),
        ])
    );
    // No pattern of the project matches a Markdown file.
    assert_eq!(
        rows(main.find("\"t\n").expect("the slot") + 2),
        Some(vec![
            built_in("text"),
            built_in("bytes"),
            built_in("json"),
            built_in("toml"),
        ])
    );
    // The path is no slot of a type.
    assert_eq!(rows(main.find("./data").expect("the path") + 3), None);
    drop(st);

    let _ = std::fs::remove_dir_all(dir);
}

/// With the analysis flag off the proxy answers nothing of its own,
/// and the module of the file still resolves the require.
#[test]
fn the_proxy_answers_nothing_with_the_analysis_flag_off() {
    let config = "[build]\nin = \"src\"\nout = \"build\"\n\n[fflags]\nAlloyExperimentalImportAttributesSyntax = true\n";
    let (server, dir) = server("syntax-only", config, MAIN);
    let (line, character) = position_of(MAIN, MAIN.find("readme").expect("the name"));
    let message = json!({ "params": {
        "textDocument": { "uri": main_uri(&dir) },
        "position": { "line": line, "character": character },
    } });

    assert!(!server.import_type_answer("textDocument/hover", &main_uri(&dir), &message, &json!(1)));
    assert!(dir.join("mirror/src/README.luau").is_file());
    // No declaration types the document.
    assert_eq!(
        std::fs::read_to_string(dir.join("mirror/src/levels/one.luau")).expect("the module"),
        "return {\n    name = \"one\",\n}\n"
    );

    let _ = std::fs::remove_dir_all(dir);
}

/// An edit of a `declare module` reaches each document that reads a
/// file by a type: the document compiles again.
#[test]
fn an_edit_of_a_declaration_reaches_the_documents_that_import() {
    let (server, dir) = server("declare-edit", FLAGS, MAIN);
    let types = path_to_uri(&dir.join("src/types.d.aly"));
    let problem = |server: &Server| {
        let st = server.state.lock().expect("state");

        st.docs[&main_uri(&dir)]
            .file_imports
            .iter()
            .find(|f| f.ty == "csv")
            .and_then(|f| f.problem.clone())
            .map(|(_, message)| message)
    };

    server.open_doc(&types, TYPES.to_string(), 1, true);
    assert_eq!(problem(&server), None);

    server.change_doc(
        &types,
        2,
        &[json!({ "text": "type Level = { name: string }\n" })],
    );
    assert_eq!(
        problem(&server).as_deref(),
        Some(
            "no import type \"csv\"; declare it in a .d.aly: declare module \"*\" with { type = \"csv\" } from \"<decoder>\""
        )
    );

    let _ = std::fs::remove_dir_all(dir);
}
