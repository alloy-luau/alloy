//! `alloy <command> --help` prints the usage and runs nothing. The
//! subcommands of `self` and `ingot` are the ones that acted: `alloy
//! self code --help` must not edit the editor settings.

use std::path::{Path, PathBuf};
use std::process::Command;

const ALLOY: &str = env!("CARGO_BIN_EXE_alloy");

/// An empty folder with a `bin` in it. `self code --dir <folder>/bin`
/// writes its schema into the folder, so a run that acted leaves a file.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-help-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).expect("the folder");

    dir
}

/// The folder holds `bin` and nothing else.
fn untouched(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| entries.count() == 1)
        && std::fs::read_dir(dir.join("bin")).is_ok_and(|entries| entries.count() == 0)
}

/// Every `self` and `ingot` subcommand answers `--help` and `-h` with
/// its usage, and touches nothing.
#[test]
fn help_of_a_subcommand_runs_nothing() {
    let dir = scratch("sub");

    for (command, subs, usage) in [
        ("self", ["code", "schema"].as_slice(), "Usage: alloy self"),
        (
            "ingot",
            ["new", "info", "install", "update", "run"].as_slice(),
            "Usage: alloy ingot",
        ),
    ] {
        for sub in subs {
            for flag in ["--help", "-h"] {
                let mut run = Command::new(ALLOY);
                run.args([command, sub, flag]).current_dir(&dir);

                // `--dir` is an option of `self` alone.
                if command == "self" {
                    run.arg("--dir").arg(dir.join("bin"));
                }

                let out = run.output().expect("the run");
                let text = String::from_utf8_lossy(&out.stdout);

                assert!(out.status.success(), "alloy {command} {sub} {flag} failed");
                assert!(
                    text.contains(usage),
                    "alloy {command} {sub} {flag} printed {text}"
                );
                assert!(untouched(&dir), "alloy {command} {sub} {flag} wrote a file");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// A flag `self` does not take stops the run, so a typo of `--dry-run`
/// never writes.
#[test]
fn an_unknown_flag_stops_self_code() {
    let dir = scratch("flag");
    let out = Command::new(ALLOY)
        .args(["self", "code", "--dry-rnu", "--dir"])
        .arg(dir.join("bin"))
        .output()
        .expect("the run");

    assert!(!out.status.success());
    assert!(untouched(&dir), "the run wrote a file");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("`--dry-rnu` is not an option"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Alloy does not manage its own install. Each old command fails, and
/// the usage it prints names what does the work now.
#[test]
fn the_install_commands_are_gone() {
    for sub in ["install", "update", "uninstall"] {
        let out = Command::new(ALLOY)
            .args(["self", sub])
            .output()
            .expect("the run");
        let text = String::from_utf8_lossy(&out.stderr);

        assert!(!out.status.success(), "alloy self {sub} ran");
        assert!(
            text.contains(&format!("unknown self command `{sub}`")),
            "{text}"
        );
        assert!(text.contains("cargo install alloy-luau"), "{text}");
    }
}

/// The server is a command of `alloy`. The main screen leaves it out,
/// and the command prints its own options.
#[test]
fn lsp_is_a_hidden_command_with_its_own_help() {
    let run = |args: &[&str]| {
        let out = Command::new(ALLOY).args(args).output().expect("the run");

        assert!(out.status.success(), "alloy {} failed", args.join(" "));

        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let main = run(&["--help"]);
    assert!(main.contains(" self "), "{main}");
    assert!(!main.contains(" lsp "), "{main}");

    for flag in ["--help", "-h"] {
        let text = run(&["lsp", flag]);

        assert!(text.contains("Usage: alloy lsp"), "{text}");
        assert!(text.contains("--luau-lsp <path>"), "{text}");
    }

    assert!(run(&["lsp", "--version"]).starts_with(&format!("alloy lsp {}", alloy::VERSION)));
}
