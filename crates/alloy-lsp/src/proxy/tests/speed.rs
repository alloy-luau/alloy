//! Guards for the speed of the editor. Each test counts the work that
//! one action costs: the messages luau-lsp gets, and the files that
//! compile. A count does not change with the machine, so a slow path
//! fails here before a project shows it.
//!
//! The faults these hold off, measured on a game of 229 files with
//! 0.2.0: a restart showed false errors for 8.9 s, one key in a module
//! with 17 importers took 3.8 s, and a save there took 11 s.

use super::super::*;
use super::documents::{Recorder, alias_root};
use super::support::files;

/// The files that import `core.aly`.
const IMPORTERS: usize = 12;

/// A project where `IMPORTERS` files import one module, a server on
/// it, and the log of what the server sends luau-lsp.
fn project(name: &str) -> (Arc<Server>, Arc<Mutex<Vec<u8>>>, PathBuf) {
    let mut sources = vec![
        (
            "alloy.toml".to_string(),
            "[build]\nin = \"src\"\nout = \"build\"\n",
        ),
        ("src/core.aly".to_string(), CORE),
    ];

    for k in 0..IMPORTERS {
        sources.push((format!("src/user_{k}.aly"), USER));
    }

    let listed: Vec<(&str, &str)> = sources.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let dir = alias_root(name, &listed);
    let log = Arc::new(Mutex::new(Vec::new()));
    let server = Arc::new(Server::new(
        Box::new(Recorder(Arc::clone(&log))),
        Box::new(std::io::sink()),
        Vec::new(),
        None,
    ));

    {
        let mut st = server.state.lock().expect("state");
        st.root = Some(dir.clone());
        st.mirror = dir.join("mirror");
    }

    (server, log, dir)
}

/// How many messages with this method the log holds.
fn sent(log: &Arc<Mutex<Vec<u8>>>, method: &str) -> usize {
    let text = String::from_utf8_lossy(&log.lock().expect("the log")).into_owned();

    text.matches(&format!("\"method\":\"{method}\"")).count()
}

/// How many documents the server compiled since the count `before`.
fn compiled(server: &Arc<Server>, before: usize) -> usize {
    server.compiles.load(std::sync::atomic::Ordering::Relaxed) - before
}

/// The project files luau-lsp holds open: each `didOpen` under `src`.
/// The runtime is one more document, the same for every project.
fn opened(log: &Arc<Mutex<Vec<u8>>>) -> usize {
    let text = String::from_utf8_lossy(&log.lock().expect("the log")).into_owned();

    text.matches("\"method\":\"textDocument/didOpen\"").count()
        - text
            .matches("/build/alloy/init.luau\",\"languageId\"")
            .count()
}

/// The editor opens a file of the project, or changes its text.
fn edit(server: &Arc<Server>, dir: &Path, rel: &str, version: u32, text: &str) {
    let uri = path_to_uri(&dir.join(rel));
    let message = match version {
        1 => json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": {
                "uri": uri, "languageId": "alloy-luau", "version": 1, "text": text,
            } },
        }),

        _ => json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }],
            },
        }),
    };

    server.handle_client(message);
}

/// A module with a struct: the shadow of an importer holds the fields,
/// so a new field is a new shadow for each importer.
const CORE: &str = "export struct Cog as\n    teeth: number\nend\n";
const WIDER: &str = "export struct Cog as\n    teeth: number\n    width: number\nend\n";
const USER: &str =
    "import { Cog } from './core'\n\nconst cog = new Cog { teeth = 1 }\nprint(cog)\n";

/// A start gives luau-lsp one document: the one the editor holds. Each
/// other file is a shadow on disk. With every shadow open, luau-lsp
/// checked the whole project before the open file was right.
#[test]
fn a_start_opens_one_document_in_the_child() {
    let (server, log, dir) = project("speed-start");

    edit(&server, &dir, "src/user_0.aly", 1, USER);
    server.open_workspace();

    assert_eq!(opened(&log), 1);
    assert_eq!(
        compiled(&server, 0),
        IMPORTERS + 1,
        "each file compiles once"
    );

    // The pass wrote each other shadow as a file of the mirror.
    let shadow = {
        let st = server.state.lock().expect("state");

        st.mirror_path(&dir.join("src/user_5.luau"))
    };
    assert!(shadow.is_file(), "{}", shadow.display());

    // A second document costs one more open, and no file opens again.
    edit(&server, &dir, "src/core.aly", 1, CORE);
    assert_eq!(opened(&log), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

/// One key in a module costs one change in luau-lsp. No importer
/// compiles on the request thread: with 17 importers that was 3.8 s a
/// key. The pass over the importers runs after the keys stop, and a
/// pass with nothing new compiles nothing.
#[test]
fn a_key_in_a_module_compiles_no_importer() {
    let (server, log, dir) = project("speed-key");
    let core = dir.join("src/core.aly");

    server.open_workspace();
    edit(&server, &dir, "src/core.aly", 1, CORE);
    edit(&server, &dir, "src/user_0.aly", 1, USER);
    server.refresh_importers(std::slice::from_ref(&core), true);
    log.lock().expect("the log").clear();

    let before = compiled(&server, 0);
    edit(&server, &dir, "src/core.aly", 2, WIDER);

    assert_eq!(
        compiled(&server, before),
        1,
        "the key compiles its own file"
    );
    assert_eq!(sent(&log, "textDocument/didChange"), 1);
    assert_eq!(sent(&log, "textDocument/didOpen"), 0);

    // The pass after the key compiles each importer once.
    let before = compiled(&server, 0);
    server.refresh_importers(std::slice::from_ref(&core), true);
    assert_eq!(compiled(&server, before), IMPORTERS);
    log.lock().expect("the log").clear();

    // The module is the same as at that pass: nothing compiles, and
    // luau-lsp hears nothing.
    let before = compiled(&server, 0);
    server.refresh_importers(std::slice::from_ref(&core), true);
    assert_eq!(compiled(&server, before), 0);
    assert_eq!(log.lock().expect("the log").len(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

/// A save answers before any importer compiles. The pass ran two times
/// on the request thread, 11 s a save with 17 importers.
#[test]
fn a_save_waits_for_no_importer() {
    let (server, log, dir) = project("speed-save");
    let core = dir.join("src/core.aly");

    server.open_workspace();
    edit(&server, &dir, "src/core.aly", 1, CORE);
    edit(&server, &dir, "src/core.aly", 2, WIDER);
    std::fs::write(&core, WIDER).expect("the save");
    log.lock().expect("the log").clear();

    let before = compiled(&server, 0);
    server.handle_client(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didSave",
        "params": { "textDocument": { "uri": path_to_uri(&core) } },
    }));

    assert_eq!(compiled(&server, before), 0);
    assert_eq!(sent(&log, "textDocument/didChange"), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

/// luau-lsp sets its workspace up again for each configuration it gets,
/// 2.7 s of CPU on that game, and VS Code sends the same one many
/// times. The same settings reach luau-lsp once.
#[test]
fn the_same_configuration_reaches_the_child_once() {
    let (server, log, dir) = project("speed-config");
    let configure = |hints: bool| {
        server.handle_client(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": { "settings": { "luau-lsp": { "inlayHints": { "variableTypes": hints } } } },
        }));
    };

    server.open_workspace();
    configure(true);
    log.lock().expect("the log").clear();

    configure(true);
    assert_eq!(sent(&log, "workspace/didChangeConfiguration"), 0);

    configure(false);
    assert_eq!(sent(&log, "workspace/didChangeConfiguration"), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

/// A document the editor sends during the pass over the workspace
/// waits for its end. luau-lsp checked it against a mirror with half
/// of its shadows, and the editor showed 12 false errors in one file.
#[test]
fn a_document_waits_for_the_end_of_the_pass() {
    let (server, log, dir) = project("speed-hold");
    let open = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": "file:///m/a.luau", "text": "" } },
    });

    server.hold_documents();
    server.to_child(&open);
    assert_eq!(sent(&log, "textDocument/didOpen"), 0);

    // A message about no document does not wait.
    server.to_child(&json!({ "jsonrpc": "2.0", "method": "workspace/didChangeConfiguration" }));
    assert_eq!(sent(&log, "workspace/didChangeConfiguration"), 1);

    server.release_documents();
    assert_eq!(sent(&log, "textDocument/didOpen"), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Each completion reads the names the modules pass on with
/// `export { a } from`. The list costs a parse of every such file, 40 ms
/// on that game, so the second completion reads the first one's list.
#[test]
fn a_second_completion_builds_no_list_again() {
    let st = files(&[
        ("file:///t.aly", "wh\n"),
        ("file:///wheel.aly", "export const wheel = 1\n"),
        ("file:///link.aly", "export { wheel } from './wheel'\n"),
    ]);
    let list = || {
        st.auto_imports("file:///t.aly", 0, 2);

        st.passed_on
            .borrow()
            .clone()
            .expect("the list of the completion")
    };
    let first = list();

    assert!(Arc::ptr_eq(&first, &list()));
}
