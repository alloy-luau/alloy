//! `alloy self <command>`: the editor setup for `alloy.toml`.
//!
//! Alloy does not install or update itself. Cargo does that, or a tool
//! manager such as Rokit or Ember.

use std::path::PathBuf;
use std::process::ExitCode;

use crate::help;
use crate::self_code;
use crate::ui::{self, Painter};

fn fail(message: &str) {
    eprintln!("{}", Painter::for_stderr().fail(message));
}

pub(crate) fn run(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("schema") => {
            print!("{}", alloy::schema::to_string());
            return ExitCode::SUCCESS;
        }

        Some("--help" | "-h" | "help") | None => {
            print!("{}", help::render_plain(help::SELF_TEXT, ui::want_color()));
            return ExitCode::SUCCESS;
        }

        _ => {}
    }

    let dir = match args.iter().position(|a| a == "--dir") {
        Some(i) => match args.get(i + 1) {
            Some(d) => PathBuf::from(d),

            None => {
                fail("--dir needs a path");
                return ExitCode::FAILURE;
            }
        },

        None => match default_dir() {
            Some(d) => d,

            None => {
                fail("cannot find your home directory; pass --dir <path>");
                return ExitCode::FAILURE;
            }
        },
    };

    match args.first().map(String::as_str) {
        Some("code") => self_code::run(&dir, args.iter().any(|a| a == "--dry-run")),

        other => {
            fail(&format!(
                "unknown self command `{}`",
                other.unwrap_or_default()
            ));
            eprint!("{}", help::render_plain(help::SELF_TEXT, false));
            ExitCode::FAILURE
        }
    }
}

/// `~/.alloy/bin`. `self code` writes the schema beside it, as
/// `~/.alloy/alloy.schema.json`.
fn default_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".alloy").join("bin"))
}
