//! `alloy init` as a script and a pipe run it: the flags, the piped
//! wizard, and the plain path. Each project it writes must build.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ALLOY: &str = env!("CARGO_BIN_EXE_alloy");

/// A new, empty folder.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-cli-init-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");

    dir
}

/// The exit code and the output of `alloy <args>` run at `root`, with
/// `input` on stdin. Stdin is a pipe, so no run here has a terminal.
fn run(root: &Path, args: &[&str], input: &str) -> (i32, String) {
    let mut child = Command::new(ALLOY)
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("alloy runs");
    // A run that reads nothing closes the pipe first, so the write may fail.
    let _ = child
        .stdin
        .take()
        .expect("the pipe")
        .write_all(input.as_bytes());
    let out = child.wait_with_output().expect("alloy ends");

    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

/// The names in a folder, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the folder")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();

    names
}

/// `alloy build` and the compile and lints of `alloy flux` pass on the
/// project at `root`, with no report.
fn builds(root: &Path) {
    for args in [&["build"][..], &["flux", "--no-typecheck"]] {
        let (status, out) = run(root, args, "");

        assert_eq!(status, 0, "{args:?}: {out}");
        assert!(
            out.contains("0 errors, 0 warnings") || args[0] == "build",
            "{out}"
        );
    }
}

/// The flags make a project of one type with no prompt, and each file
/// the type needs is there.
fn makes(kind: &str, extra: &[&str], files: &[&str]) -> PathBuf {
    let root = folder(kind);
    let args = [&["init", "--type", kind, "--name", "starfall"], extra].concat();
    let (status, out) = run(&root, &args, "");

    assert_eq!(status, 0, "{out}");
    assert!(!out.contains('?'), "a flag run asks nothing: {out}");

    for file in files {
        assert!(root.join(file).is_file(), "{file} is missing: {out}");
    }

    builds(&root);

    root
}

#[test]
fn a_game_builds() {
    let root = makes(
        "game",
        &[],
        &[
            "alloy.toml",
            ".config.luau",
            ".gitignore",
            "ember.toml",
            "AGENTS.md",
            "src/client/main.client.aly",
            "src/server/main.server.aly",
            "src/shared/greeting.aly",
        ],
    );

    // The mounts place each folder, so the build writes the Rojo
    // project, and the server reaches the shared module by its place.
    assert!(root.join("default.project.json").is_file());
    let server = std::fs::read_to_string(root.join("build/server/main.server.luau"))
        .expect("the server script");
    assert!(
        server.contains("@game/ReplicatedStorage/Shared/greeting"),
        "{server}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_plugin_builds() {
    let root = makes(
        "plugin",
        &[],
        &[
            "alloy.toml",
            ".config.luau",
            ".gitignore",
            "default.project.json",
            "src/main.server.aly",
        ],
    );

    // The Rojo project stays as `init` wrote it, and the build derives
    // no DataModel files from it.
    let project = std::fs::read_to_string(root.join("default.project.json")).expect("the project");
    assert!(project.contains("\"$path\": \"build\""), "{project}");
    assert!(root.join("build/main.server.luau").is_file());
    assert!(!root.join("sourcemap.json").exists());
    assert!(!root.join(".alloy/build.project.json").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_package_builds() {
    let root = makes(
        "package",
        &[],
        &["alloy.toml", ".config.luau", "ember.toml", "src/index.aly"],
    );

    // The module `ember.toml` names is the one the build writes.
    let manifest = std::fs::read_to_string(root.join("ember.toml")).expect("ember.toml");
    assert!(
        manifest.contains("main = \"build/index.luau\""),
        "{manifest}"
    );
    assert!(root.join("build/index.luau").is_file());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_portable_project_builds() {
    let root = makes(
        "portable",
        &["--platform", "luau"],
        &["alloy.toml", ".config.luau", ".gitignore", "src/main.aly"],
    );

    let toml = std::fs::read_to_string(root.join("alloy.toml")).expect("alloy.toml");
    assert!(toml.contains("[target]\nplatform = \"luau\"\n"), "{toml}");
    assert!(!toml.contains("[mount]"), "{toml}");
    assert!(root.join("build/main.luau").is_file());
    assert!(!root.join("default.project.json").exists());
    assert!(!root.join("sourcemap.json").exists());

    let _ = std::fs::remove_dir_all(&root);
}

/// `--interactive` on a pipe reads one line per answer. A wrong answer
/// gets one line that says why and the question again. An empty line
/// takes the default.
#[test]
fn the_wizard_reads_piped_answers() {
    let root = folder("piped");
    let (status, out) = run(
        &root,
        &["init", "--interactive"],
        "gmae\nportable\n9\nlute\n\nn\nnone\n2\nforge\nmaybe\nn\nclaude\n",
    );

    assert_eq!(status, 0, "{out}");
    assert!(
        out.contains("`gmae` is not in the list; type a number from 1 to 4, or a name"),
        "{out}"
    );
    assert!(out.contains("`9` is not in the list"), "{out}");
    assert!(
        out.contains("`maybe` is not an answer; type y or n"),
        "{out}"
    );

    let toml = std::fs::read_to_string(root.join("alloy.toml")).expect("alloy.toml");
    assert!(toml.contains("platform = \"lute\""), "{toml}");
    assert!(toml.contains("lest = false"), "{toml}");
    assert!(toml.contains("column_width = 80"), "{toml}");
    // The empty answer took the name of the folder.
    let name = root.file_name().expect("a name").to_string_lossy();
    assert!(toml.contains(&format!("name = \"{name}\"")), "{toml}");

    let luau = std::fs::read_to_string(root.join(".config.luau")).expect(".config.luau");
    assert!(luau.contains("\"nonstrict\""), "{luau}");
    assert!(root.join("CLAUDE.md").is_file());
    assert!(!root.join("AGENTS.md").exists());
    assert!(!root.join("ember.toml").exists());

    builds(&root);

    // A flag answers its question, so the wizard does not ask it.
    let flagged = folder("piped-flags");
    let (status, out) = run(
        &flagged,
        &["init", "-i", "--type", "plugin", "--name", "tool"],
        "\n",
    );

    assert_eq!(status, 0, "{out}");
    assert!(!out.contains("What is this project?"), "{out}");
    assert!(!out.contains("Project name?"), "{out}");
    assert!(
        out.contains("Use the recommended setup for the rest?"),
        "{out}"
    );
    assert!(flagged.join("default.project.json").is_file());

    for dir in [root, flagged] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The input ends before the last answer: the wizard writes nothing.
#[test]
fn a_wizard_that_loses_its_input_writes_nothing() {
    let root = folder("cut");
    let (status, out) = run(
        &root,
        &["init", "--interactive"],
        "package\nacme/gears\nn\n",
    );

    assert_ne!(status, 0, "{out}");
    assert!(out.contains("cancelled; nothing written"), "{out}");
    assert!(names(&root).is_empty(), "{:?}", names(&root));

    let _ = std::fs::remove_dir_all(&root);
}

/// With no terminal and no flag, `alloy init` asks nothing and writes
/// the two plain files, as it did before the wizard had types.
/// `--non-interactive` does the same.
#[test]
fn no_terminal_and_no_flag_writes_the_plain_files() {
    for args in [&["init"][..], &["init", "--non-interactive", "--yes"]] {
        let root = folder(&format!("plain-{}", args.len()));
        let (status, out) = run(&root, args, "");

        assert_eq!(status, 0, "{out}");
        assert!(!out.contains('?'), "{out}");
        assert_eq!(names(&root), [".alloy", ".config.luau", "alloy.toml"]);

        // A second run refuses, and so does each other path.
        for again in [
            &["init"][..],
            &["init", "--type", "plugin"],
            &["init", "-i"],
        ] {
            let (status, out) = run(&root, again, "");

            assert_ne!(status, 0, "{again:?}: {out}");
            assert!(out.contains("alloy.toml already exists"), "{out}");
        }

        assert_eq!(names(&root), [".alloy", ".config.luau", "alloy.toml"]);

        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A value that names no choice stops the run before a file is written.
#[test]
fn a_wrong_flag_value_writes_nothing() {
    let root = folder("wrong");

    for (args, reason) in [
        (
            &["init", "--type", "gmae"][..],
            "`--type gmae` is not a choice; `--type` takes game, plugin, package, portable",
        ),
        (
            &["init", "--type", "game", "--platform", "lune"],
            "`--platform` goes with `--type portable` alone",
        ),
        (&["init", "--name"], "`--name` takes a value"),
    ] {
        let (status, out) = run(&root, args, "");

        assert_ne!(status, 0, "{args:?}: {out}");
        assert!(out.contains(reason), "{args:?}: {out}");
        assert!(names(&root).is_empty(), "{args:?}");
    }

    let _ = std::fs::remove_dir_all(&root);
}
