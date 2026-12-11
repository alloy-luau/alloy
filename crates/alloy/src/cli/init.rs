//! `alloy init`: scaffolds `alloy.toml`, a Luau configuration, and the
//! first files of a game, a plugin, a package, or a portable project.
//!
//! The command opens the wizard when a terminal runs it. A script, a
//! pipe and a CI job have no terminal, so they get the plain path and
//! read the same behaviour they read before the wizard. Each question
//! has a flag, and a flag is an answer: `--type package` with no
//! terminal writes a package and asks nothing. `--yes` asks nothing on a
//! terminal too.

use std::fmt::Display;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use alloy::config;

use crate::cli::init_plan::{
    Answers, Guide, Kind, Manager, Preset, Runner, Runtime, key, named, plan, presets,
};
use crate::fail;
use crate::ui::{self, Painter};

/// The paths of `alloy init`. A run that asks nothing and has no answer
/// flag writes the two plain files. A script that ran `alloy init`
/// before the wizard reads the same thing. `--non-interactive` forces
/// that over `--yes` and `--interactive`. An answer flag or `--yes`
/// writes the project of the answers. The wizard runs where a terminal
/// can answer it, or where `--interactive` asks for it.
pub(crate) fn init(args: &[String]) -> ExitCode {
    let has = |long: &str, short: &str| args.iter().any(|a| a == long || a == short);
    let dir = Path::new(".");
    let flags = match Flags::read(dir, args) {
        Ok(flags) => flags,

        Err(e) => {
            fail(&e);

            return ExitCode::FAILURE;
        }
    };
    let quiet = has("--non-interactive", "-n");
    let terminal = std::io::stdin().is_terminal();
    let wizard = !quiet && (has("--interactive", "-i") || terminal);

    if quiet && !flags.any() {
        return init_at(dir);
    }

    if quiet || has("--yes", "-y") || (!wizard && flags.any()) {
        return recommended_init(dir, flags);
    }

    if wizard {
        return wizard_init(dir, flags, terminal);
    }

    init_at(dir)
}

/// The answers the command line gives. A question with an answer here
/// is not asked.
#[derive(Default)]
struct Flags {
    kind: Option<Kind>,
    runtime: Option<Runtime>,
    name: Option<String>,
    manager: Option<Manager>,
    runner: Option<Runner>,
    preset: Option<Preset>,
    strict: Option<bool>,
    guide: Option<Guide>,
}

const MANAGERS: [Manager; 4] = [
    Manager::Ember,
    Manager::Pesde,
    Manager::Wally,
    Manager::None,
];
const RUNNERS: [Runner; 2] = [Runner::Lest, Runner::None];
const GUIDES: [Guide; 4] = [Guide::Agents, Guide::Claude, Guide::Both, Guide::None];
const MODES: [&str; 2] = ["strict", "nonstrict"];

/// The value of `flag`, when the line has the flag.
fn value<'a>(args: &'a [String], flag: &str) -> Result<Option<&'a str>, String> {
    let Some(at) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };

    match args.get(at + 1) {
        Some(value) if !value.starts_with('-') => Ok(Some(value)),

        _ => Err(format!("`{flag}` takes a value")),
    }
}

/// The option that the value of `flag` names.
fn choice<T: Display + Clone>(
    args: &[String],
    flag: &str,
    options: &[T],
) -> Result<Option<T>, String> {
    let Some(word) = value(args, flag)? else {
        return Ok(None);
    };

    match named(options, word) {
        Some(option) => Ok(Some(option.clone())),

        None => Err(format!(
            "`{flag} {word}` is not a choice; `{flag}` takes {}",
            options.iter().map(key).collect::<Vec<_>>().join(", ")
        )),
    }
}

impl Flags {
    fn read(dir: &Path, args: &[String]) -> Result<Self, String> {
        let runtime = choice(args, "--platform", &Runtime::ALL)?;
        let kind = choice(args, "--type", &Kind::ALL)?;

        // A platform is the answer of a portable project alone.
        let kind = match (kind, runtime) {
            (Some(Kind::Portable) | None, Some(_)) => Some(Kind::Portable),

            (Some(_), Some(_)) => {
                return Err("`--platform` goes with `--type portable` alone".to_string());
            }

            (kind, None) => kind,
        };

        Ok(Self {
            kind,
            runtime,
            name: value(args, "--name")?.map(str::to_string),
            manager: choice(args, "--manager", &MANAGERS)?,
            runner: choice(args, "--runner", &RUNNERS)?,
            preset: choice(args, "--preset", &presets(dir))?,
            strict: choice(args, "--mode", &MODES)?.map(|mode| mode == "strict"),
            guide: choice(args, "--guide", &GUIDES)?,
        })
    }

    fn any(&self) -> bool {
        self.kind.is_some()
            || self.name.is_some()
            || self.manager.is_some()
            || self.runner.is_some()
            || self.preset.is_some()
            || self.strict.is_some()
            || self.guide.is_some()
    }

    /// Whether a flag answers each question after the name.
    fn all_of_the_rest(&self) -> bool {
        self.manager.is_some()
            && self.runner.is_some()
            && self.preset.is_some()
            && self.strict.is_some()
            && self.guide.is_some()
    }

    /// The recommended setup, with each answer the line gives.
    fn over(self, mut a: Answers) -> Answers {
        a.kind = self.kind.unwrap_or(a.kind);
        a.runtime = self.runtime.unwrap_or(a.runtime);
        // `.` is this folder, as the wizard reads it.
        a.name = self.name.filter(|name| name != ".").unwrap_or(a.name);
        a.manager = self.manager.unwrap_or(a.manager);
        a.runner = self.runner.unwrap_or(a.runner);
        a.preset = self.preset.unwrap_or(a.preset);
        a.strict = self.strict.unwrap_or(a.strict);
        a.guide = self.guide.unwrap_or(a.guide);

        a
    }
}

/// The name the wizard offers for `[project] name`: the folder's own.
fn folder_name(dir: &Path) -> String {
    std::path::absolute(dir)
        .ok()
        .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "game".to_string())
}

/// Whether the folder already carries a Luau configuration.
fn has_luau_config(dir: &Path) -> bool {
    dir.join(".config.luau").is_file() || dir.join(".luaurc").is_file()
}

/// `alloy init --yes`, or an answer flag with no terminal: the
/// recommended setup with the answers of the line, and no prompt. It
/// needs no terminal, so a bootstrap script reaches the same scaffold
/// the wizard writes.
fn recommended_init(dir: &Path, flags: Flags) -> ExitCode {
    let p = Painter::for_stdout();
    let path = dir.join(config::FILE_NAME);

    if path.exists() {
        fail(&format!("{} already exists", path.display()));

        return ExitCode::FAILURE;
    }

    let answers = flags.over(Answers::recommended(
        &folder_name(dir),
        has_luau_config(dir),
    ));

    write_plan(dir, &answers, &p)
}

/// Writes the schema that the `#:schema` line of `alloy.toml` names, so
/// the editor finds it before the first build. The build rewrites it
/// with the ingots' tables.
fn write_schema(dir: &Path, p: &Painter) {
    let path = dir.join(".alloy/alloy.schema.json");

    if path.exists() {
        return;
    }

    let text =
        serde_json::to_string_pretty(&alloy::schema::project(&[])).unwrap_or_default() + "\n";
    let written =
        std::fs::create_dir_all(dir.join(".alloy")).and_then(|()| std::fs::write(&path, text));

    if written.is_ok() {
        println!("{}", p.wrote(".alloy/alloy.schema.json"));
    }
}

/// Writes `alloy.toml` and one Luau configuration. A folder with
/// neither file gets a `.config.luau` with strict mode and the `@alloy`
/// alias. A folder that already has `.config.luau` or `.luaurc` keeps
/// that one file, and gains only the mode and the alias it lacks.
fn init_at(dir: &Path) -> ExitCode {
    let path = dir.join(config::FILE_NAME);

    let p = Painter::for_stdout();

    if path.exists() {
        fail(&format!("{} already exists", path.display()));
        return ExitCode::FAILURE;
    }

    // The wizard and `--yes` name the project after its folder; the
    // plain path does the same.
    let name = toml::Value::String(folder_name(dir)).to_string();
    let text = config::TEMPLATE.replacen("name = \"game\"", &format!("name = {name}"), 1);

    if let Err(e) = std::fs::write(&path, text) {
        fail(&format!("cannot write {}: {e}", path.display()));
        return ExitCode::FAILURE;
    }

    println!("{}", p.wrote(&path.display().to_string()));
    write_schema(dir, &p);

    if !init_luau_config(dir, &p) {
        return ExitCode::FAILURE;
    }

    println!(
        "{}",
        p.ok("ready; put sources under src and run `alloy build`")
    );

    ExitCode::SUCCESS
}

/// The Luau configuration of `alloy init`. `.config.luau` wins when the
/// folder has both, as it does for Luau itself.
fn init_luau_config(dir: &Path, p: &Painter) -> bool {
    let luau = dir.join(".config.luau");
    let rc = dir.join(".luaurc");
    let name = if luau.is_file() {
        ".config.luau"
    } else if rc.is_file() {
        ".luaurc"
    } else {
        // Neither file: one new `.config.luau` carries both keys.
        match std::fs::write(&luau, config::CONFIG_LUAU_TEMPLATE) {
            Ok(()) => println!("{}", p.wrote(".config.luau")),

            Err(e) => {
                fail(&format!("cannot write .config.luau: {e}"));

                return false;
            }
        }

        return true;
    };

    let path = dir.join(name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,

        Err(e) => {
            fail(&format!("cannot read {name}: {e}"));

            return false;
        }
    };
    let edited = if name == ".luaurc" {
        alloy::luau_config::add_defaults_luaurc(&text).ok()
    } else {
        alloy::luau_config::add_defaults_config_luau(&text)
    };
    let Some((text, added)) = edited else {
        println!(
            "{}",
            p.note(&format!(
                "{name} is not a table this reader understands; add `alloy = \"./build/alloy\"` to its aliases by hand"
            ))
        );

        return true;
    };

    if added.is_empty() {
        println!(
            "{}",
            p.note(&format!("{name} already has strict mode and @alloy"))
        );

        return true;
    }

    match std::fs::write(&path, text) {
        Ok(()) => {
            println!("{}", p.wrote(&format!("{name}: {}", added.join(", "))));

            true
        }

        Err(e) => {
            fail(&format!("cannot write {name}: {e}"));

            false
        }
    }
}

/// The prompt colors, the `Painter` palette rather than the crate's
/// defaults: the marks of `ok`, `wrote`, `note`, and `fail`, and a bold
/// question.
fn render_config() -> inquire::ui::RenderConfig<'static> {
    use inquire::ui::{Attributes, Color, RenderConfig, StyleSheet, Styled};

    let rgb = |(r, g, b): (u8, u8, u8)| Color::rgb(r, g, b);
    let lilac = rgb(ui::LILAC);
    let dim = rgb(ui::DIM);

    let mut config = RenderConfig::empty()
        .with_prompt_prefix(Styled::new("?").with_fg(lilac))
        .with_answered_prompt_prefix(Styled::new("\u{2713}").with_fg(lilac))
        .with_highlighted_option_prefix(Styled::new("\u{2192}").with_fg(lilac))
        .with_selected_checkbox(Styled::new("[x]").with_fg(lilac))
        .with_unselected_checkbox(Styled::new("[ ]").with_fg(dim))
        .with_scroll_up_prefix(Styled::new("^").with_fg(dim))
        .with_scroll_down_prefix(Styled::new("v").with_fg(dim))
        .with_canceled_prompt_indicator(Styled::new("cancelled").with_fg(rgb(ui::AMBER)))
        .with_answer(StyleSheet::empty().with_fg(lilac))
        .with_help_message(StyleSheet::empty().with_fg(dim))
        .with_default_value(StyleSheet::empty().with_fg(dim))
        .with_selected_option(Some(StyleSheet::empty().with_fg(lilac)))
        .with_error_message(
            inquire::ui::ErrorMessageRenderConfig::empty()
                .with_prefix(Styled::new("\u{2717}").with_fg(rgb(ui::RED)))
                .with_message(StyleSheet::empty().with_fg(rgb(ui::RED))),
        );
    // The question itself, bold, as `Painter::bold` writes a label.
    config.prompt = StyleSheet::empty().with_attr(Attributes::BOLD);

    config
}

/// Why the wizard stops before the last answer.
enum Stop {
    /// Esc, ctrl-c, or the end of a piped input. Nothing is written.
    Cancelled,
    Failed(String),
}

/// One answer of a terminal prompt. Ctrl-c is a cancel: the crossterm
/// backend hands it back rather than raising a signal, so the terminal
/// is restored and the folder stays untouched.
fn answered<T>(r: inquire::error::InquireResult<T>) -> Result<T, Stop> {
    r.map_err(|e| match e {
        inquire::InquireError::OperationCanceled | inquire::InquireError::OperationInterrupted => {
            Stop::Cancelled
        }

        e => Stop::Failed(e.to_string()),
    })
}

/// Where the wizard reads its answers. `None` is a terminal, which gets
/// the `inquire` prompts. A pipe gets each question as plain lines and
/// gives one line per answer. A script can then drive the wizard, and a
/// test can read what it asks.
type Piped<'a> = Option<&'a mut std::io::StdinLock<'static>>;

/// Prints the label of a piped prompt, then reads the answer and
/// prints it back, since a pipe shows no typing. An empty line takes
/// the default. The end of the input is a cancel.
fn piped_line(input: &mut impl BufRead, label: &str) -> Result<String, Stop> {
    print!("  {label}: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();

    match input.read_line(&mut line) {
        Ok(0) => {
            println!();

            Err(Stop::Cancelled)
        }

        Ok(_) => {
            println!("{}", line.trim());

            Ok(line.trim().to_string())
        }

        Err(e) => Err(Stop::Failed(e.to_string())),
    }
}

/// One choice from a list. The list starts on `options[start]`.
fn select<T: Display + Clone>(
    piped: Piped,
    question: &str,
    help: &str,
    options: Vec<T>,
    start: usize,
) -> Result<T, Stop> {
    let Some(input) = piped else {
        return answered(
            inquire::Select::new(question, options)
                .with_starting_cursor(start)
                .with_help_message(help)
                .prompt(),
        );
    };

    println!("? {question} ({help})");

    for (i, option) in options.iter().enumerate() {
        println!("  {}. {option}", i + 1);
    }

    loop {
        let word = piped_line(input, &format!("number or name [{}]", start + 1))?;
        let picked = match word.parse::<usize>() {
            _ if word.is_empty() => options.get(start),

            Ok(n) => n.checked_sub(1).and_then(|i| options.get(i)),

            Err(_) => named(&options, &word),
        };

        match picked {
            Some(option) => return Ok(option.clone()),

            None => println!(
                "  `{word}` is not in the list; type a number from 1 to {}, or a name",
                options.len()
            ),
        }
    }
}

/// One yes or no.
fn confirm(piped: Piped, question: &str, help: &str, default: bool) -> Result<bool, Stop> {
    let Some(input) = piped else {
        return answered(
            inquire::Confirm::new(question)
                .with_default(default)
                .with_help_message(help)
                .prompt(),
        );
    };

    println!("? {question} ({help})");

    loop {
        let word = piped_line(input, if default { "y or n [y]" } else { "y or n [n]" })?;

        match word.to_lowercase().as_str() {
            "" => return Ok(default),

            "y" | "yes" => return Ok(true),

            "n" | "no" => return Ok(false),

            _ => println!("  `{word}` is not an answer; type y or n"),
        }
    }
}

/// One line of text. An empty answer is the default.
fn text(piped: Piped, question: &str, help: &str, default: &str) -> Result<String, Stop> {
    let Some(input) = piped else {
        return answered(
            inquire::Text::new(question)
                .with_default(default)
                .with_help_message(help)
                .prompt(),
        );
    };

    println!("? {question} ({help})");
    let word = piped_line(input, &format!("name [{default}]"))?;

    Ok(if word.is_empty() {
        default.to_string()
    } else {
        word
    })
}

/// The wizard. It asks the type, the runtime of a portable project, and
/// the name. One confirm then offers the recommended answer for every
/// other question, and `no` there opens them, each one already on the
/// recommended answer. A question that a flag answers is not asked.
fn ask(dir: &Path, flags: Flags, mut piped: Piped) -> Result<Answers, Stop> {
    let folder = folder_name(dir);
    let mut a = Answers::recommended(&folder, has_luau_config(dir));
    // Each answer below is on the screen, so the report repeats none.
    a.recommended = false;

    a.kind = match flags.kind {
        Some(kind) => kind,

        None => select(
            piped.as_deref_mut(),
            "What is this project?",
            "the type sets the folders, the mounts, and the first sources",
            Kind::ALL.to_vec(),
            0,
        )?,
    };

    if a.kind == Kind::Portable {
        a.runtime = match flags.runtime {
            Some(runtime) => runtime,

            None => select(
                piped.as_deref_mut(),
                "Which runtime runs it?",
                "`[target] platform`; the project gets no Roblox mounts and no Roblox types",
                Runtime::ALL.to_vec(),
                0,
            )?,
        };
    }

    let name = match &flags.name {
        Some(name) => name.clone(),

        None => text(
            piped.as_deref_mut(),
            "Project name?",
            if a.kind == Kind::Package {
                "`[project] name`. `scope/name` also sets the ember scope. `.` is this folder"
            } else {
                "`[project] name`: the name in the project files Alloy writes. `.` is this folder"
            },
            &folder,
        )?,
    };
    // `.` is what a reader types for "this folder", the way every other
    // command reads it.
    a.name = match name.trim() {
        "" | "." => folder,

        trimmed => trimmed.to_string(),
    };

    let fast = flags.all_of_the_rest()
        || confirm(
            piped.as_deref_mut(),
            "Use the recommended setup for the rest?",
            "ember, lest, the `temper` preset, strict mode, and an AGENTS.md",
            true,
        )?;
    let (manager, runner, preset, strict, guide) = (
        flags.manager,
        flags.runner,
        flags.preset,
        flags.strict,
        flags.guide,
    );

    // A flag is an answer on either path. Every list below starts on
    // the recommended answer, so enter alone walks the same setup the
    // confirm writes.
    a.manager = match manager {
        Some(manager) => manager,

        None if fast => a.manager,

        None => select(
            piped.as_deref_mut(),
            "Package manager?",
            "alloy runs none of them; it writes the manifest and names the command",
            MANAGERS.to_vec(),
            0,
        )?,
    };
    a.runner = match runner {
        Some(runner) => runner,

        None if fast => a.runner,

        None => select(
            piped.as_deref_mut(),
            "Test runner?",
            "`[test] lest`; @test writes a spec either way",
            RUNNERS.to_vec(),
            0,
        )?,
    };
    a.preset = match preset {
        Some(preset) => preset,

        None if fast => a.preset,

        None => {
            let list = presets(dir);
            // `temper` is the one preselected; it sits second in the
            // built-in three, and a preset file of that name replaces
            // it in place.
            let start = list.iter().position(|p| p.name == "temper").unwrap_or(0);

            select(
                piped.as_deref_mut(),
                "Style preset?",
                "sets the [fmt] and [lint] tables; `alloy doc init` lists them",
                list,
                start,
            )?
        }
    };
    a.strict = match strict {
        Some(strict) => strict,

        None if fast => a.strict,

        None => confirm(
            piped.as_deref_mut(),
            "Strict mode for every file?",
            "`languagemode` in .config.luau; a port often wants nonstrict",
            true,
        )?,
    };
    a.guide = match guide {
        Some(guide) => guide,

        None if fast => a.guide,

        None => select(
            piped,
            "Agent guide?",
            "a file that explains Alloy to a coding agent; a file already there stays as it is",
            GUIDES.to_vec(),
            0,
        )?,
    };

    Ok(a)
}

/// `alloy init` on a terminal, or `alloy init --interactive`: the
/// questions, then the files. A folder that already has an `alloy.toml`
/// is refused before the first question, so no answer is asked for
/// nothing. With stdin on a pipe the answers come from its lines.
fn wizard_init(dir: &Path, flags: Flags, terminal: bool) -> ExitCode {
    let p = Painter::for_stdout();
    let path = dir.join(config::FILE_NAME);

    if path.exists() {
        fail(&format!("{} already exists", path.display()));

        return ExitCode::FAILURE;
    }

    if terminal {
        inquire::set_global_render_config(render_config());
    }

    let mut lines = (!terminal).then(|| std::io::stdin().lock());

    let answers = match ask(dir, flags, lines.as_mut()) {
        Ok(answers) => answers,

        Err(Stop::Cancelled) => {
            println!("{}", p.note("cancelled; nothing written"));

            return ExitCode::FAILURE;
        }

        Err(Stop::Failed(e)) => {
            fail(&e);

            return ExitCode::FAILURE;
        }
    };

    write_plan(dir, &answers, &p)
}

/// Writes what the answers plan, and prints the report the other
/// commands print: a line per file, the notes, then the next command.
fn write_plan(dir: &Path, answers: &Answers, p: &Painter) -> ExitCode {
    let plan = plan(answers);

    for folder in &plan.dirs {
        if let Err(e) = std::fs::create_dir_all(dir.join(folder)) {
            fail(&format!("cannot create {}: {e}", folder.display()));

            return ExitCode::FAILURE;
        }

        println!("{}", p.wrote(&format!("{}/", folder.display())));
    }

    for (rel, text) in &plan.files {
        let target = dir.join(rel);

        // A file the author already wrote stays as it is; only
        // `alloy.toml` is refused outright, and that is checked first.
        if target.exists() {
            println!(
                "{}",
                p.note(&format!(
                    "{} is already there; left as it is",
                    rel.display()
                ))
            );

            continue;
        }

        if let Err(e) = std::fs::write(&target, text) {
            fail(&format!("cannot write {}: {e}", rel.display()));

            return ExitCode::FAILURE;
        }

        println!("{}", p.wrote(&rel.display().to_string()));
    }

    write_schema(dir, p);

    // The folder has a Luau configuration already: it keeps it, and
    // gains the mode and the alias it lacks.
    if answers.has_luau_config && !init_luau_config(dir, p) {
        return ExitCode::FAILURE;
    }

    for note in &plan.notes {
        println!("{}", p.note(note));
    }

    let next: Vec<String> = plan.next.iter().map(|c| format!("`{c}`")).collect();
    println!("{}", p.ok(&format!("ready; run {}", next.join(", then "))));

    if let Some(line) = &plan.last {
        println!("{}", p.note(line));
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alloy-init-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the folder");

        dir
    }

    /// `alloy init` in each of the three states a folder can be in.
    #[test]
    fn init_writes_one_luau_configuration() {
        let p = Painter::for_stdout();

        // Neither file: a new `.config.luau`, and no `.luaurc`.
        let bare = temp("bare");
        assert!(init_luau_config(&bare, &p));
        assert!(!bare.join(".luaurc").exists());
        let written = std::fs::read_to_string(bare.join(".config.luau")).expect("the file");
        assert_eq!(written, config::CONFIG_LUAU_TEMPLATE);

        // A `.luaurc` alone: the mode and the alias join it, the other
        // keys stay, and no `.config.luau` is written.
        let rc = temp("luaurc");
        std::fs::write(
            rc.join(".luaurc"),
            "{ \"aliases\": { \"pkg\": \"Packages\" } }\n",
        )
        .expect("the file");
        assert!(init_luau_config(&rc, &p));
        assert!(!rc.join(".config.luau").exists());
        let read = alloy::luau_config::parse_luaurc(
            &std::fs::read_to_string(rc.join(".luaurc")).expect("the file"),
        )
        .expect("a table");
        assert_eq!(read.language_mode.as_deref(), Some("strict"));
        assert_eq!(
            read.aliases,
            vec![
                ("alloy".to_string(), "./build/alloy".to_string()),
                ("pkg".to_string(), "Packages".to_string()),
            ]
        );

        // A `.config.luau` alone: the same, in place.
        let luau = temp("config-luau");
        std::fs::write(
            luau.join(".config.luau"),
            "return {\n    luau = {\n        languagemode = \"nonstrict\",\n    },\n}\n",
        )
        .expect("the file");
        assert!(init_luau_config(&luau, &p));
        assert!(!luau.join(".luaurc").exists());
        let read = alloy::luau_config::parse_config_luau(
            &std::fs::read_to_string(luau.join(".config.luau")).expect("the file"),
        )
        .expect("a table");
        // The user's own mode is never rewritten.
        assert_eq!(read.language_mode.as_deref(), Some("nonstrict"));
        assert_eq!(
            read.aliases,
            vec![("alloy".to_string(), "./build/alloy".to_string())]
        );

        // A second run adds nothing.
        let before = std::fs::read_to_string(luau.join(".config.luau")).expect("the file");
        assert!(init_luau_config(&luau, &p));
        assert_eq!(
            std::fs::read_to_string(luau.join(".config.luau")).expect("the file"),
            before
        );

        for dir in [bare, rc, luau] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// With both files, `.config.luau` is the one edited, as Luau reads
    /// it first.
    #[test]
    fn init_edits_the_file_luau_reads_first() {
        let dir = temp("both");
        std::fs::write(dir.join(".luaurc"), "{}\n").expect("the file");
        std::fs::write(dir.join(".config.luau"), "return { luau = {} }\n").expect("the file");
        assert!(init_luau_config(&dir, &Painter::for_stdout()));

        assert_eq!(
            std::fs::read_to_string(dir.join(".luaurc")).expect("the file"),
            "{}\n"
        );
        let read = alloy::luau_config::parse_config_luau(
            &std::fs::read_to_string(dir.join(".config.luau")).expect("the file"),
        )
        .expect("a table");
        assert_eq!(read.language_mode.as_deref(), Some("strict"));
        assert_eq!(
            read.aliases,
            vec![("alloy".to_string(), "./build/alloy".to_string())]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The non-interactive path writes the template and the Luau
    /// configuration byte for byte, whatever the wizard writes beside
    /// it. A script reads the same two files it read before.
    #[test]
    fn the_plain_path_writes_the_template_with_the_folder_name() {
        let dir = temp("plain");
        let _ = init_at(&dir);

        // The template as it is, with the folder's name for the project.
        let folder = folder_name(&dir);
        assert_eq!(
            std::fs::read_to_string(dir.join("alloy.toml")).expect("alloy.toml"),
            config::TEMPLATE.replacen("name = \"game\"", &format!("name = \"{folder}\""), 1)
        );
        assert_ne!(folder, "game");
        assert_eq!(
            std::fs::read_to_string(dir.join(".config.luau")).expect(".config.luau"),
            config::CONFIG_LUAU_TEMPLATE
        );

        // Nothing else but the schema alloy.toml names: no src, no
        // .gitignore, no manifest.
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .expect("the folder")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();

        assert_eq!(
            names,
            vec![
                ".alloy".to_string(),
                ".config.luau".to_string(),
                "alloy.toml".to_string()
            ]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--yes` writes the recommended scaffold with no prompt, and
    /// `--non-interactive` still writes today's two files over it.
    #[test]
    fn the_yes_flag_writes_the_recommended_setup() {
        let dir = temp("yes");
        let _ = recommended_init(&dir, Flags::default());

        let text = std::fs::read_to_string(dir.join("alloy.toml")).expect("alloy.toml");
        let config = config::Config::parse(&text, &dir.join("alloy.toml")).expect("the config");

        assert_eq!(config.mount.len(), 3);
        assert_eq!(config.fmt, config::FmtConfig::default());
        assert!(config.test.lest);
        assert!(dir.join("ember.toml").is_file());
        assert!(dir.join("src/client").is_dir());
        assert_eq!(config.project.name, folder_name(&dir));

        // The agent guide: AGENTS.md alone.
        let guide = std::fs::read_to_string(dir.join("AGENTS.md")).expect("AGENTS.md");
        assert!(guide.contains("strict superset of Luau"), "{guide}");
        assert!(!dir.join("CLAUDE.md").exists());

        // A second run refuses, as the plain path does.
        let before = std::fs::read_to_string(dir.join("alloy.toml")).expect("alloy.toml");
        let _ = recommended_init(&dir, Flags::default());
        assert_eq!(
            std::fs::read_to_string(dir.join("alloy.toml")).expect("alloy.toml"),
            before
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The wizard writes what the plan holds, and leaves a file the
    /// author already wrote as it is.
    #[test]
    fn the_wizard_writes_its_plan_and_clobbers_nothing() {
        let dir = temp("wizard");
        std::fs::write(dir.join(".gitignore"), "mine\n").expect("the file");

        let preset = crate::cli::init_plan::built_in_presets()
            .into_iter()
            .find(|p| p.name == "forge")
            .expect("forge");
        let answers = Answers {
            kind: Kind::Game,
            runtime: Runtime::Lune,
            name: "starfall".to_string(),
            manager: Manager::Ember,
            runner: Runner::None,
            preset,
            strict: false,
            guide: Guide::None,
            has_luau_config: false,
            recommended: false,
        };
        let _ = write_plan(&dir, &answers, &Painter::for_stdout());

        for folder in ["src/client", "src/server", "src/shared"] {
            assert!(dir.join(folder).is_dir(), "{folder}");
        }

        let text = std::fs::read_to_string(dir.join("alloy.toml")).expect("alloy.toml");
        let config = config::Config::parse(&text, &dir.join("alloy.toml")).expect("the config");

        assert_eq!(config.project.name, "starfall");
        assert_eq!(config.fmt.column_width, 80);
        assert!(!config.test.lest);
        assert_eq!(config.mount.len(), 3);
        assert!(dir.join("ember.toml").is_file());

        let mode = alloy::luau_config::parse_config_luau(
            &std::fs::read_to_string(dir.join(".config.luau")).expect(".config.luau"),
        )
        .expect("a table");
        assert_eq!(mode.language_mode.as_deref(), Some("nonstrict"));

        // The author's own `.gitignore` is not overwritten.
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore")).expect(".gitignore"),
            "mine\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each question has a flag, and a flag is an answer over the
    /// recommended setup. A value that names no choice is an error, and
    /// so is a platform for a type that runs on Roblox.
    #[test]
    fn a_flag_answers_its_question() {
        let dir = temp("flags");
        let args =
            |line: &str| -> Vec<String> { line.split_whitespace().map(str::to_string).collect() };

        assert!(!Flags::read(&dir, &[]).expect("no flag").any());

        let flags = Flags::read(
            &dir,
            &args(
                "--type package --name acme/gears --manager none --runner none \
                 --preset forge --mode nonstrict --guide claude",
            ),
        )
        .expect("the flags");
        assert!(flags.any() && flags.all_of_the_rest());

        let a = flags.over(Answers::recommended("folder", false));
        assert_eq!(a.kind, Kind::Package);
        assert_eq!(a.name, "acme/gears");
        assert_eq!(a.manager, Manager::None);
        assert_eq!(a.runner, Runner::None);
        assert_eq!(a.preset.name, "forge");
        assert!(!a.strict);
        assert_eq!(a.guide, Guide::Claude);

        // A platform alone asks for a portable project.
        let flags = Flags::read(&dir, &args("--platform luau")).expect("the flags");
        assert_eq!(flags.kind, Some(Kind::Portable));
        assert_eq!(flags.runtime, Some(Runtime::Luau));
        assert!(!flags.all_of_the_rest());

        // `.` names the folder.
        let flags = Flags::read(&dir, &args("--name .")).expect("the flags");
        assert_eq!(
            flags.over(Answers::recommended("folder", false)).name,
            "folder"
        );

        for line in [
            "--type gmae",
            "--type",
            "--type game --platform lune",
            "--name --yes",
        ] {
            assert!(Flags::read(&dir, &args(line)).is_err(), "{line}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A guide already in the folder stays as it is, and the other
    /// guide of `both` is still written.
    #[test]
    fn an_existing_guide_is_left_as_it_is() {
        let dir = temp("guide");
        std::fs::write(dir.join("AGENTS.md"), "mine\n").expect("the file");

        let mut answers = Answers::recommended("starfall", false);
        answers.guide = Guide::Both;
        let _ = write_plan(&dir, &answers, &Painter::for_stdout());

        assert_eq!(
            std::fs::read_to_string(dir.join("AGENTS.md")).expect("AGENTS.md"),
            "mine\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).expect("CLAUDE.md"),
            crate::cli::init_plan::agent_guide(&answers)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
