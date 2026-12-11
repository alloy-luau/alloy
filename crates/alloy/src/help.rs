//! The help screen: the logo on the left, the commands on the right.
//! A narrow terminal gets the logo above the text instead.

use crate::art;
use crate::ui::{self, BOLD, RESET};

/// Columns between the logo and the text.
const GAP: usize = 4;

/// The text column. A heading is bold; a line that starts with two
/// spaces is an entry, and the words in `<>` after the name belong to it.
const TEXT: &str = "\
alloy {version}
A strict superset of Luau that compiles to plain Luau.

Usage: alloy <command> [options]

Commands:
  build [file]    Build the project, or one file; -W watches
  check [file]    Compile, write nothing, report errors and lints
  flux [file]     Compile, type-check, and lint; --fix applies rewrites
  lint [file]     Run the lints alone; --fix applies rewrites
  fmt [paths]     Format the sources in place
  test [file]     Write a lest spec per source with a @test; --run runs it
  doc [topic]     Explain a keyword, an operator, a lint, an article
  init            Start a game, a plugin, a package, or a portable project
  migrate         Rewrite alloy.toml as .config.aly
  ingot           Scaffold, inspect, or run an extension
  mcp             Serve the docs to a coding agent over MCP
  self            Set up an editor for alloy.toml, or print its schema
  help            Show this screen

Options:
  -h, --help      This screen; after a command, its options
  -V, --version   Print the version
";

/// The help text for `alloy self`, shown without the logo.
pub const SELF_TEXT: &str = "\
Usage: alloy self <command> [options]

Commands:
  code            Write ~/.alloy/alloy.schema.json and point VS Code and Zed at it.
                  Run it again after an update of alloy
  schema          Print the JSON Schema of alloy.toml

Options:
  --dir <path>    With code: write the schema beside <path>, not beside
                  ~/.alloy/bin
  --dry-run       With code: print the edits and write nothing

Alloy does not install or update itself. Cargo or a tool manager does.

Install:
  cargo install alloy-luau
  rokit add alloy-luau/alloy
  embr tool add alloy
";

/// The help text for `alloy lsp`. The main screen does not list the
/// command: an editor extension runs it, not a person.
pub const LSP_TEXT: &str = "\
Usage: alloy lsp [options] [-- <luau-lsp arguments>]

Starts the Alloy language server on stdin and stdout. An editor
extension runs this command. The server compiles each Alloy buffer in
memory, gives the Luau to a child luau-lsp, and maps each answer back
to the source.

Options:
  --luau-lsp <path>     The luau-lsp binary for the child. The default is
                        ALLOY_LUAU_LSP, then luau-lsp on PATH
  --definitions <path>  A definitions file for the child, .d.luau or
                        .d.aly. A relative path reads from the workspace
                        root. Repeatable
  --docs <path>         The API docs JSON for the child, for hover text
  --old-solver          Run the child with the old type solver
  --log-level <level>   What stderr shows: off, error, warn, info, debug,
                        or trace. The default is ALLOY_LSP_LOG, then warn
  --log                 The same as --log-level trace
  -V, --version         Print the version of the server
  -- <arguments>        Pass the rest to luau-lsp as given

The project adds its own definitions: every .d.aly under [build] in,
and each [flux] definitions entry.
";

pub const INGOT_TEXT: &str = "\
Usage: alloy ingot <command> [options]

An ingot is an Alloy extension: an executable beside an ingot.toml that
edits source before the desugar, edits the ship Luau after it, lints,
formats after Anneal, and answers hover, completion, and code actions
in the editor. `alloy doc ingots` explains them; the alloy-ingot crate
is the guest side.

Commands:
  new <name>      Write a Rust project for an ingot in ./<name>
  install [name]  Fetch the ingots the project declares and does not
                  have; with a name, that one
  update [name]   Fetch the latest release of every ingot whose version
                  is \"^\"; a pinned version stays where it is
  info <dir>      Print what the ingot in <dir> declares
  run <dir> <file> [options]
                  Push one file through the ingot and print the result.
                  The nearest alloy.toml gives the options and the root.
                  The exit is 1 when the host refuses an edit

Options of run:
  --lint          Print the lint findings instead of the transform
  --output        Run the output hook over the compiled Luau
  --format        Run the format hook over the file as it is
  --hover <byte>  Ask for the hover at a byte offset
  --complete <byte>
                  Ask for the completions at a byte offset
";

pub const INIT_TEXT: &str = "\
Usage: alloy init [options]

Starts a project in the current folder: alloy.toml, one Luau
configuration, and the first files of the type you pick. An existing
alloy.toml is never overwritten, and a file that is already there stays
as it is.

Types:
  game       src/client, src/server, and src/shared, with a [mount] entry
             and a first source for each. The default
  plugin     A Roblox Studio plugin: src/main.server.aly, and a
             default.project.json that mounts the build as the plugin
  package    A library that other projects install: src/index.aly, and
             an ember.toml that declares the package
  portable   A project that runs off Roblox: src/main.aly, and
             [target] platform set to lune, lute, or luau

`alloy init` in a terminal opens the wizard. It asks the type, the
runtime of a portable project, and the name. One confirm then offers the
recommended setup for the rest: ember, lest, the temper preset, strict
mode, and an AGENTS.md. Answer no and it asks those five, each one
already on the recommended answer. It writes nothing until every
question is answered, and ctrl-c leaves the folder as it was.

Each question has a flag. A question with a flag is not asked, and
`--yes` takes the recommended answer for every other one. With no
terminal, one answer flag is enough: `alloy init --type package --name
acme/gears` asks nothing.

A script, a pipe and a CI job have no terminal to answer with. With no
flag they get the plain path, exactly as before: alloy.toml and the
Luau configuration, and no other file. A folder with neither
.config.luau nor .luaurc gets a .config.luau with strict mode and the
@alloy alias; a folder that has one keeps it and gains only the mode and
the alias it lacks. `--interactive` on a pipe reads one line per answer:
a number of the list, a name, or an empty line for the default.

Options:
  --type <type>         game, plugin, package, or portable
  --platform <runtime>  lune, lute, or luau; makes a portable project
  --name <name>         [project] name; the default is the folder name.
                        scope/name also sets the scope of a package
  --manager <name>      ember, pesde, wally, or none
  --runner <name>       lest or none
  --preset <name>       anneal, temper, forge, or a preset file
  --mode <mode>         strict or nonstrict
  --guide <name>        agents, claude, both, or none
  -y, --yes             Ask nothing; take the recommended answer for
                        each question with no flag
  -i, --interactive     Open the wizard, even with no terminal
  -n, --non-interactive Ask nothing. With no answer flag it takes the
                        plain path, and it wins over --yes and -i

The agent guide explains Alloy to a coding agent: the layout, the
commands, the rules of `alloy doc style`, and `alloy mcp`. The wizard
writes it as AGENTS.md, CLAUDE.md, both, or neither, and never
overwrites a guide that is already there.

The wizard lists three style presets, anneal, temper, and forge, plus
every preset file in ~/.alloy/presets and .alloy/presets. A preset is a
TOML file holding a [fmt] table and a [lint] table, and its file name is
the name shown. `alloy doc init` explains all of it.
";

pub const MCP_TEXT: &str = "\
Usage: alloy mcp

Serves the Alloy docs to a coding agent over MCP, the Model Context
Protocol. The agent starts the server and talks to it over stdio:
JSON-RPC 2.0, one message per line. Only protocol messages go to
stdout. The text is the text of `alloy doc`.

Tools:
  search_docs     Rank the topics by a query; each hit has a snippet
  read_doc        Print one topic as markdown, as `alloy doc` has it
  list_topics     List every topic, by group
  style_guide     Print the style article, `alloy doc style`

Register it with Claude Code:
  claude mcp add alloy -- alloy mcp

Another MCP client takes the command `alloy mcp`, with no arguments.
";

pub const BUILD_TEXT: &str = "\
Usage: alloy build [file] [options]

With no file, builds the project of the nearest alloy.toml. With one,
compiles that .aly, .d.aly, or .alx file to stdout, or under --out. A
file that reports an error is not written; its last output stays. The
build runs no lint; alloy check reports them, and a denied one fails
that run.

Options:
  -W, --watch           Build again after every change, until ctrl-c
  --out <dir>           Write the output under <dir>
  --config <file>       Read this alloy.toml instead of the nearest one
  --check               Emit the check artifact, what luau-lsp sees
  --map                 Print the chunk map of one file
  --wait-timeout <s>    Seconds for every WaitForChild that => emits
";

pub const CHECK_TEXT: &str = "\
Usage: alloy check [file...] [options]

Compiles every source, or the files named, and writes nothing. Reports the
compiler's diagnostics and the lints at the levels [lint.rules] gives
them; exits with one on any diagnostic or denied lint.

`--@alloy-expect-error` silences the line it covers, and a stale one is
settled under `alloy flux`, which runs the type check.

Options:
  --fix                 Apply the rewrites that keep the program the same
  --config <file>       Read this alloy.toml instead of the nearest one
  --strict              Turn the strict-only lints on for this run
  --deny-warnings       Fail on any warning
";

pub const LINT_TEXT: &str = "\
Usage: alloy lint [file...] [options]

Runs the lints over the project, or the files named, and nothing else. The
lints are Flux's, in eight groups: correctness, suspicious, style,
complexity, perf, roblox, pedantic, naming, and the checker's own under
`luau`. `alloy doc lints` names them all; the [lint.rules] table of
alloy.toml sets their levels by name or by group.

Options:
  --fix                 Apply the rewrites that keep the program the same
  -W, -A, -D <name>     Warn, allow, or deny a lint or a group for this run
  --config <file>       Read this alloy.toml instead of the nearest one
  --strict              Turn the pedantic group on for this run; on by default
  --deny-warnings       Fail on any warning
  --list                Print every lint and its level, in the [lint.rules] form
";

pub const FLUX_TEXT: &str = "\
Usage: alloy flux [file] [options]

Flux is the whole analysis in one run, what clippy is to cargo. It
compiles every source, runs luau-lsp over the check artifact and maps
the type errors onto the Alloy lines, and runs every lint at its
[lint.rules] level: the eight groups of Flux's own, plus the checker's lints under
the `luau` group. With one file it compiles and lints that file.

Options:
  --fix                 Apply the rewrites that keep the program the same
  -W, -A, -D <name>     Warn, allow, or deny a lint or a group for this run
  --watch               Run again after every change, until ctrl-c
  --explain <lint>      Print the page of one lint and exit
  --no-typecheck        Skip luau-lsp for this run
  --config <file>       Read this alloy.toml instead of the nearest one
  --strict              Turn the pedantic group on for this run; on by default
  --deny-warnings       Fail on any warning
  --list                Print every lint and its level, in the [lint.rules] form

The [flux] table names the luau-lsp binary and the definitions files,
and sets the limits of the complexity lints. `alloy doc flux` explains it.
";

pub const TEST_TEXT: &str = "\
Usage: alloy test [file] [options]

Builds the project, then writes one lest spec per source that holds a
@test function, under the [test] out folder. Each spec carries the
tests and every top-level statement they reach: the imports, the
locals, the structs and their impls. The rest of the module stays out.
With one file, prints its spec.

Options:
  --run                 Run lest on the suite afterwards
  --coverage            Run lest with line coverage
  --filter <text>       Run the tests whose name holds <text>
  -- <args>             Pass the rest to lest as given
  -W, --watch           Write again after every change, until ctrl-c
  --check               Write nothing; fail when a spec would change
  --out <dir>           Write the specs under <dir>
  --config <file>       Read this alloy.toml instead of the nearest one

`alloy doc test` explains the layout and the lest.toml it writes.
";

pub const MIGRATE_TEXT: &str = "\
Usage: alloy migrate

Rewrites alloy.toml in the current folder as .config.aly, then removes
alloy.toml. While both files exist, alloy.toml wins.

The new file keeps every key and every comment, and the [fmt] table
of the project sets its quotes and its indent. Before it writes, the
command loads the new file and compares the two configs; when they
differ, it writes nothing. It never overwrites a .config.aly.
";

pub const FMT_TEXT: &str = "\
Usage: alloy fmt [paths] [options]

Formats the project's .aly and .alx files in place, or the paths given.
Anneal lays the code out from the tokens and the [fmt] options; the
program stays the same. `[fmt] recommended = false` leaves the layout of
each file as it is and applies the keys the project sets over that.
`alloy doc fmt` lists the options.

Options:
  --check               Write nothing; fail when a file would change
  --config <file>       Read this alloy.toml instead of the nearest one
";

pub const DOC_TEXT: &str = "\
Usage: alloy doc [topic] [options]

Prints one entry: a keyword, an operator, an intrinsic, an attribute, a
std name, a lint, or an article such as `strict`. A section number or
an error kind, `3.6` or `StructError`, opens the section a diagnostic
names. With no topic, lists them all.

Options:
  --json                Print every entry and lint as JSON
";

/// Renders the full help screen.
pub fn render(color: bool) -> String {
    let text = TEXT.replace("{version}", alloy::VERSION);
    let text_lines: Vec<String> = text.lines().map(|l| style_line(l, color)).collect();

    let logo = art::logo(color);
    let logo_lines: Vec<&str> = logo.lines().collect();
    let logo_w = logo_lines
        .iter()
        .map(|l| ui::visible_width(l))
        .max()
        .unwrap_or(0);

    let text_w = text_lines
        .iter()
        .map(|l| ui::visible_width(l))
        .max()
        .unwrap_or(0);

    let side_by_side = ui::term_width() >= logo_w + GAP + text_w;
    let mut out = String::new();

    if side_by_side {
        let rows = logo_lines.len().max(text_lines.len());
        let logo_off = (rows - logo_lines.len()) / 2;
        let text_off = (rows - text_lines.len()) / 2;

        for row in 0..rows {
            let logo_line = row
                .checked_sub(logo_off)
                .and_then(|i| logo_lines.get(i).copied())
                .unwrap_or("");

            let text_line = row
                .checked_sub(text_off)
                .and_then(|i| text_lines.get(i))
                .map(String::as_str)
                .unwrap_or("");

            out.push_str(logo_line);

            for _ in 0..logo_w - ui::visible_width(logo_line) + GAP {
                out.push(' ');
            }

            out.push_str(&tint(text_line, row, rows, color));

            while out.ends_with(' ') {
                out.pop();
            }

            out.push('\n');
        }
    } else {
        out.push_str(&logo);
        out.push_str("\n\n");

        let rows = text_lines.len();

        for (row, line) in text_lines.iter().enumerate() {
            out.push_str(&tint(line, row, rows, color));
            out.push('\n');
        }
    }

    out
}

/// Renders a help text that has no logo, such as `alloy self`.
pub fn render_plain(text: &str, color: bool) -> String {
    let lines: Vec<String> = text.lines().map(|l| style_line(l, color)).collect();
    let rows = lines.len();
    let mut out = String::new();

    for (row, line) in lines.iter().enumerate() {
        out.push_str(&tint(line, row, rows, color));
        out.push('\n');
    }

    out
}

/// Makes a heading bold, and the name of an entry bold.
fn style_line(line: &str, color: bool) -> String {
    if !color || line.is_empty() {
        return line.to_owned();
    }

    if let Some(rest) = line.strip_prefix("  ") {
        // The name ends at the first run of two spaces.
        let split = rest.find("  ").unwrap_or(rest.len());
        let (name, desc) = rest.split_at(split);

        return format!("  {BOLD}{name}{RESET}{desc}");
    }

    if line.ends_with(':') || line.starts_with("alloy ") {
        return format!("{BOLD}{line}{RESET}");
    }

    line.to_owned()
}

/// Paints one text row in the gradient color of its row. The color is
/// applied again after every reset, so a bold span keeps the color.
fn tint(line: &str, row: usize, rows: usize, color: bool) -> String {
    if !color || line.is_empty() {
        return line.to_owned();
    }

    let c = ui::fg(art::row_color(row, rows));
    let reapplied = line.replace(RESET, &format!("{RESET}{c}"));

    format!("{c}{reapplied}{RESET}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_render_lists_every_command() {
        let help = render(false);

        for name in [
            "build", "check", "flux", "lint", "fmt", "test", "doc", "init", "mcp", "self",
        ] {
            assert!(help.contains(name), "{name} is missing");
        }

        assert!(!help.contains('\x1b'));
        assert!(help.contains(alloy::VERSION));
    }

    #[test]
    fn entry_name_is_bold() {
        let line = style_line("  build <file>          Compile", true);
        assert_eq!(line, "  \x1b[1mbuild <file>\x1b[0m          Compile");
    }
}
