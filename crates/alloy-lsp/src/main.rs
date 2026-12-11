//! `alloy-lsp` entry point.
//!
//! The server owns the editor connection over stdio. It desugars each
//! Alloy buffer in memory, feeds the emitted Luau to a child luau-lsp
//! process as shadow documents, and maps every result back to source
//! positions. See `proxy.rs`.
//!
//! Arguments:
//!
//! - `--luau-lsp <path>`: the child binary. Default: `ALLOY_LUAU_LSP`,
//!   then `luau-lsp` on the PATH.
//! - `--definitions <path>`: a definitions file for the child. The
//!   `.d.aly` files compile into `.d.luau` files in the cache directory,
//!   and the ones that name each other share one. A relative path
//!   reads from the workspace root. Repeatable. The project's own list
//!   joins them: every `.d.aly` under `[build] in` and each
//!   `[flux] definitions` entry, the list `alloy flux` reads. Every
//!   `impl` on a foreign type under the root is injected into the
//!   definitions that declare the target.
//! - `--docs <path>`: the API docs JSON for the child, for hover text.
//! - `--old-solver`: do not pass `--flag:LuauSolverV2=true`.
//! - `--log-level <level>`: what stderr shows: `off`, `error`, `warn`,
//!   `info`, `debug`, or `trace`. Default: `ALLOY_LSP_LOG`, then `warn`.
//! - `--log`: the same as `--log-level trace`.
//! - Everything after `--` goes to the child as is.

mod block_end;
mod components;
mod config_aly;
mod context;
mod doc;
mod extensions;
mod imports;
mod ingots;
mod keywords;
mod log;
mod markup;
mod names;
mod proxy;
mod rpc;
mod settings;
mod tokens;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};

fn main() -> ExitCode {
    alloy_syntax::parser::run_with_deep_stack(run)
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("{}", version());
        return ExitCode::SUCCESS;
    }

    let mut child_path = std::env::var("ALLOY_LUAU_LSP").unwrap_or_else(|_| "luau-lsp".to_string());
    let mut definitions: Vec<PathBuf> = Vec::new();
    let mut docs: Option<String> = None;
    let mut new_solver = true;
    // An unnamed level in the variable, such as `1`, means trace, so the
    // old on or off use keeps working.
    let mut level = match std::env::var("ALLOY_LSP_LOG") {
        Ok(value) => log::Level::parse(&value).unwrap_or(log::Level::Trace),

        Err(_) => log::Level::DEFAULT,
    };
    let mut passthrough: Vec<String> = Vec::new();
    // Argument complaints wait until the level is known.
    let mut warnings: Vec<String> = Vec::new();
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--luau-lsp" if i + 1 < args.len() => {
                child_path = args[i + 1].clone();
                i += 1;
            }

            "--definitions" if i + 1 < args.len() => {
                definitions.push(PathBuf::from(&args[i + 1]));
                i += 1;
            }

            "--docs" if i + 1 < args.len() => {
                docs = Some(args[i + 1].clone());
                i += 1;
            }

            "--old-solver" => new_solver = false,

            "--log" => level = log::Level::Trace,

            "--log-level" if i + 1 < args.len() => {
                match log::Level::parse(&args[i + 1]) {
                    Some(l) => level = l,

                    None => warnings.push(format!(
                        "unknown log level {}; expected one of {}",
                        args[i + 1],
                        log::Level::NAMES.join(", ")
                    )),
                }

                i += 1;
            }

            "--" => {
                passthrough.extend(args[i + 1..].iter().cloned());

                break;
            }

            "--stdio" => {}

            other => warnings.push(format!("unknown argument {other}")),
        }

        i += 1;
    }

    log::set(level);

    for w in &warnings {
        log::warn(w);
    }

    // The editor's first message names the workspace, and the workspace
    // names its definitions, so the child starts after that message.
    let mut stdin = BufReader::new(std::io::stdin());
    let first = match rpc::read_message(&mut stdin) {
        Ok(Some(message)) => message,

        _ => return ExitCode::SUCCESS,
    };

    let mut exts = Vec::new();
    let mut workspace_root: Option<PathBuf> = None;

    if let Some(root) = first
        .pointer("/params/rootUri")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            first
                .pointer("/params/workspaceFolders/0/uri")
                .and_then(serde_json::Value::as_str)
        })
        .and_then(proxy::uri_to_path)
    {
        // A path the editor setting gives reads from the workspace, as
        // `[flux] definitions` reads from the project root.
        for d in &mut definitions {
            if d.is_relative() {
                *d = root.join(&*d);
            }
        }

        for d in workspace_definitions(&root) {
            if !definitions
                .iter()
                .any(|p| alloy::modules::normalize(p) == d)
            {
                definitions.push(d);
            }
        }

        exts = extensions::collect(&workspace_files(&root, |n| {
            n.ends_with(".aly") && !n.ends_with(".d.aly")
        }));
        workspace_root = Some(root);
    }

    let config = workspace_root
        .as_deref()
        .and_then(|r| alloy::config::Config::find_within(r, r))
        .and_then(|p| alloy::config::Config::load(&p).ok());
    // `[flux] new_solver = false` in the root's alloy.toml runs the old
    // solver, the way `--old-solver` does.
    let new_solver = new_solver && !config.as_ref().is_some_and(|c| !c.flux.new_solver);

    // `[flux] roblox_types = false`, the default off Roblox: the child
    // gets no Roblox globals, as `alloy flux` loads none.
    if config.as_ref().is_some_and(|c| !c.flux.roblox_types) {
        definitions.retain(|p| !alloy::typecheck::is_roblox_definitions(p));
    }

    let mut child_args: Vec<String> = vec!["lsp".to_string(), "--stdio".to_string()];

    // The editor's `fflags` section arrives in the first message.
    let editor_options = first
        .pointer("/params/initializationOptions")
        .cloned()
        .unwrap_or(serde_json::Value::Null);

    // The Luau flags of `[fflags]` in alloy.toml go first, so the
    // editor's own list wins over them.
    if let Some(c) = &config {
        child_args.extend(c.fflags.luau_args());
    }

    for flag in settings::child_flags(&editor_options) {
        if flag == "--flag:LuauSolverV2=true" && !new_solver {
            continue;
        }

        child_args.push(flag);
    }

    // The rig types `Player.Character`. The editor's `rig` setting wins
    // over `[roblox] rig` in alloy.toml.
    let rig = editor_options
        .get("rig")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .or_else(|| config.as_ref().map(|c| c.roblox.rig.clone()))
        .unwrap_or_else(|| "R15".to_string());
    let mut injected = std::collections::HashSet::new();

    let mut given: Vec<PathBuf> = Vec::new();
    // The files the child reads for the `.d.aly` files, with the line
    // each one starts on: a report on the one goes to the other.
    let mut sources: Vec<(PathBuf, alloy::declarations::Segment)> = Vec::new();
    let (declared, plain): (Vec<PathBuf>, Vec<PathBuf>) = definitions
        .into_iter()
        .partition(|p| p.to_string_lossy().ends_with(".d.aly"));
    let merged = merge_declared(&declared, &extensions::cache_dir(workspace_root.as_deref()));

    for (path, segments) in plain.into_iter().map(|p| (p, Vec::new())).chain(merged) {
        match extensions::apply(&path, &exts, &rig, &mut injected, workspace_root.as_deref()) {
            Ok(p) => {
                child_args.push(format!("--definitions={}", p.display()));
                sources.extend(segments.into_iter().map(|s| (p.clone(), s)));
                given.push(p);
            }

            Err(e) => log::error(&format!("definitions {}: {e}", path.display())),
        }
    }

    match extensions::primitives_file(&exts, &mut injected, workspace_root.as_deref()) {
        Ok(Some(p)) => child_args.push(format!("--definitions={}", p.display())),

        Ok(None) => {}

        Err(e) => log::error(&format!("primitive extensions: {e}")),
    }

    for (i, ext) in exts.iter().enumerate() {
        if !injected.contains(&i) {
            log::warn(&format!(
                "impl {}: no definitions file declares the target, so {} has no type in the editor",
                ext.target, ext.name
            ));
        }
    }

    if let Some(docs) = &docs {
        child_args.push(format!("--docs={docs}"));
    }

    child_args.extend(passthrough);

    let mut child = match Command::new(&child_path)
        .args(&child_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,

        Err(e) => {
            log::error(&format!(
                "cannot start {child_path}: {e}; pass --luau-lsp <path> or set ALLOY_LUAU_LSP"
            ));
            return ExitCode::FAILURE;
        }
    };

    let child_in = child.stdin.take().expect("piped");
    let child_out = child.stdout.take().expect("piped");
    // The child's stderr still goes to ours; the last line of it names
    // what went wrong when the child dies.
    let stderr_tail = Arc::new(Mutex::new(String::new()));
    let stderr_reader = child.stderr.take().map(|child_err| {
        let tail = Arc::clone(&stderr_tail);

        alloy_syntax::parser::spawn_deep(move || {
            for line in BufReader::new(child_err).lines().map_while(Result::ok) {
                eprintln!("{line}");

                // A flag the binary does not know is a notice of every
                // start, hundreds of lines of it, and no reason to exit:
                // as the last line it named itself the cause
                // (alloy-luau/alloy#91).
                if !line.trim().is_empty() && !line.starts_with("Unknown FFlag") {
                    *tail.lock().unwrap_or_else(|e| e.into_inner()) = line;
                }
            }
        })
    });

    let server = Arc::new(proxy::Server::new(
        Box::new(child_in),
        Box::new(std::io::stdout()),
        exts,
        docs.map(PathBuf::from),
    ));
    {
        let mut st = server.state.lock().unwrap_or_else(|e| e.into_inner());
        st.definitions = given;
        st.definition_sources = sources;
        st.old_solver = !child_args.iter().any(|a| a == "--flag:LuauSolverV2=true");
    }

    // Child -> editor on its own thread.
    let reader_server = Arc::clone(&server);
    let child_name = child_path.clone();
    let _reader = alloy_syntax::parser::spawn_deep(move || {
        let mut reader = BufReader::new(child_out);

        loop {
            match rpc::read_message(&mut reader) {
                Ok(Some(message)) => reader_server.handle_child(message),

                Ok(None) => break,

                Err(e) => {
                    log::error(&format!("child stream: {e}"));

                    break;
                }
            }
        }

        // The child is gone and every request the editor has out with
        // it. A shutdown expects this; otherwise the editor hears what
        // died and restarts the server, instead of waiting forever.
        if reader_server
            .stopping
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }

        // Stdout can close before the stderr thread reads the last
        // line, and the report then lost the reason. A grandchild may
        // hold stderr open, so the wait has a bound.
        if let Some(reader) = stderr_reader {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);

            while !reader.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }

            if reader.is_finished() {
                let _ = reader.join();
            }
        }

        let last = stderr_tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let text = match last.is_empty() {
            true => format!("luau-lsp ({child_name}) exited"),

            false => format!("luau-lsp ({child_name}) exited: {last}"),
        };

        log::error(&text);
        reader_server.to_client(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "window/showMessage",
            "params": { "type": 1, "message": text },
        }));
        std::process::exit(1);
    });

    // The project's folders on their own thread: an editor that sends
    // no watcher notification still hears about a package install.
    let poll_server = Arc::clone(&server);
    alloy_syntax::parser::spawn_deep(move || poll_server.poll_files());

    // Editor -> child on the main thread, the first message included.
    if !server.handle_client(first) {
        return ExitCode::SUCCESS;
    }

    // A thread reads the editor, so the main thread sees what waits
    // behind the message in hand. `None` is the end of the stream.
    let (tx, rx) = std::sync::mpsc::channel::<Option<serde_json::Value>>();
    std::thread::spawn(move || {
        loop {
            let message = match rpc::read_message(&mut stdin) {
                Ok(message) => message,

                Err(e) => {
                    log::error(&format!("client stream: {e}"));

                    None
                }
            };
            let end = message.is_none();

            if tx.send(message).is_err() || end {
                break;
            }
        }
    });

    /*
    Each edit compiles the document before the next message is read. On
    Strata on an NTFS disk, one compile took 300 ms, so 12 keystrokes
    queued 3.6 s of compiles in front of the completion typed after
    them. The edits to one document that wait in a row now compile once.
    */
    let mut next: Option<Option<serde_json::Value>> = None;

    loop {
        let Some(mut message) = next.take().unwrap_or_else(|| rx.recv().ok().flatten()) else {
            break;
        };

        loop {
            match rx.try_recv() {
                Ok(Some(more)) if rpc::merge_change(&mut message, &more) => {}

                Ok(other) => {
                    next = Some(other);

                    break;
                }

                Err(_) => break,
            }
        }

        if !server.handle_client(message) {
            break;
        }
    }

    // The editor is done with us, so the child's own exit is expected.
    server
        .stopping
        .store(true, std::sync::atomic::Ordering::Relaxed);

    // The child gets a second to leave on its own; a child still
    // loading its definitions never answered the shutdown, and the
    // editor kills a server that lingers.
    let gone = std::time::Instant::now() + std::time::Duration::from_secs(1);

    while std::time::Instant::now() < gone {
        match child.try_wait() {
            Ok(Some(_)) => break,

            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),

            Err(_) => break,
        }
    }

    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }

    let _ = std::io::stdout().flush();

    ExitCode::SUCCESS
}

/// The version line, with the commit when the build had one.
fn version() -> String {
    let base = format!(
        "alloy-lsp {} (alloy {}",
        env!("CARGO_PKG_VERSION"),
        alloy::VERSION
    );

    match option_env!("ALLOY_LSP_COMMIT") {
        Some(commit) => format!("{base}, commit {commit})"),

        None => format!("{base})"),
    }
}

/// The definitions of a workspace: the list `alloy flux` reads when
/// the root holds a configuration, else every `.d.aly` under the root.
fn workspace_definitions(root: &Path) -> Vec<PathBuf> {
    let project = alloy::config::Config::find_within(root, root)
        .and_then(|p| alloy::config::Config::load(&p).ok().map(|c| (p, c)));

    match project {
        Some((path, config)) => {
            alloy::build::definition_files(path.parent().unwrap_or(root), &config)
                .iter()
                .map(|p| alloy::modules::normalize(p))
                .collect()
        }

        None => workspace_files(root, |name| name.ends_with(".d.aly")),
    }
}

/// Every file under a workspace root whose name passes `keep`, outside
/// the build output, `node_modules`, `target`, and each dot directory
/// but `.alloy` and `.ember`.
fn workspace_files(root: &Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    // The climb stops at the workspace root, so a project never reads
    // the build directory of a sibling under the same parent.
    let out = alloy::config::Config::find_within(root, root).and_then(|p| {
        alloy::config::Config::load(&p)
            .ok()
            .map(|c| p.parent().unwrap_or(root).join(&c.build.out))
    });
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();

            if path.is_dir() {
                // The rule of the shadow scan (`proxy::walk`): a dot
                // directory holds tooling state. Strata keeps 2,406
                // copies of its sources under `.claude/worktrees`, and
                // an `impl` of a stale copy reached the definitions.
                if matches!(name.as_str(), "node_modules" | "target")
                    || (name.starts_with('.') && !matches!(name.as_str(), ".alloy" | ".ember"))
                    || out.as_deref() == Some(path.as_path())
                {
                    continue;
                }

                stack.push(path);
            } else if keep(&name) {
                found.push(path);
            }
        }
    }

    found.sort();

    found
}

/// Every `.d.aly` compiled, and merged into definitions files in `dir`,
/// the workspace's cache folder, with the line each one starts on. The
/// child loads its definitions in no set order, so the files that name
/// each other share one file. A file that does not compile stays out,
/// and the log says why.
fn merge_declared(
    paths: &[PathBuf],
    dir: &Path,
) -> Vec<(PathBuf, Vec<alloy::declarations::Segment>)> {
    let mut parts = Vec::new();

    for path in paths {
        let compiled = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|source| {
                let options = alloy::EmitOptions {
                    file_name: path.to_string_lossy().into_owned(),
                    definitions: true,
                    ..alloy::EmitOptions::default()
                };

                alloy::compile_with(&source, &options)
                    .map(|out| (out.check, source))
                    .map_err(|e| e.to_string())
            });

        match compiled {
            Ok((check, source)) => parts.push((path.clone(), check, source)),

            Err(e) => log::error(&format!("definitions {}: {e}", path.display())),
        }
    }

    let mut out = Vec::new();

    for (i, (text, segments)) in alloy::declarations::merge_definitions(&parts)
        .into_iter()
        .enumerate()
    {
        let target = dir.join(format!("declared-{i}.d.luau"));

        match std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&target, text)) {
            Ok(()) => out.push((target, segments)),

            Err(e) => log::error(&format!("definitions {}: {e}", target.display())),
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scan of a workspace reads no dot directory but `.alloy` and
    /// `.ember`. One project kept 2,406 stale copies of its sources in
    /// one, and each start parsed them all.
    #[test]
    fn the_workspace_scan_skips_a_dot_directory() {
        let dir = std::env::temp_dir().join(format!("alloy-scan-dots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        for folder in ["src", ".cache/copy", ".ember/pkg", "node_modules/x"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("a.aly"), "print(1)\n").unwrap();
        }

        let mut found: Vec<PathBuf> = workspace_files(&dir, |name| name.ends_with(".aly"))
            .into_iter()
            .map(|p| p.strip_prefix(&dir).unwrap().to_path_buf())
            .collect();
        found.sort();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            found,
            [
                PathBuf::from(".ember/pkg/a.aly"),
                PathBuf::from("src/a.aly")
            ]
        );
    }

    /// Two `.d.aly` of one file name wrote one compiled copy, and the
    /// second overwrote the first. Each now reaches the child.
    #[test]
    fn two_declaration_files_of_one_name_both_reach_the_child() {
        let dir = std::env::temp_dir().join(format!("alloy-defs-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("client")).unwrap();
        std::fs::create_dir_all(dir.join("server")).unwrap();
        std::fs::write(
            dir.join("client/types.d.aly"),
            "declare client_fn: number\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("server/types.d.aly"),
            "declare server_fn: number\n",
        )
        .unwrap();

        let paths = [
            dir.join("client/types.d.aly"),
            dir.join("server/types.d.aly"),
        ];
        let merged = merge_declared(&paths, &dir.join("cache"));
        let texts: Vec<String> = merged
            .iter()
            .map(|(p, _)| std::fs::read_to_string(p).unwrap())
            .collect();

        assert_eq!(
            texts,
            ["declare client_fn: number\n", "declare server_fn: number\n"]
        );
        assert_eq!(merged[1].1[0].source, paths[1]);

        for (p, _) in &merged {
            let _ = std::fs::remove_file(p);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
