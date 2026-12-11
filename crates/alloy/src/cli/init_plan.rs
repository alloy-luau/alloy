//! The answers of `alloy init`, and the files they write.
//!
//! The prompts are a thin shell over `plan`: the wizard fills an
//! `Answers`, `plan` turns it into the files, the folders, and the
//! closing summary, and the command writes them. Nothing is written
//! until every question is answered, so a cancelled wizard writes
//! nothing.

use std::path::{Path, PathBuf};

use alloy::config;

/// The type of the project. A game lands in a DataModel, a plugin runs
/// in Studio, a package is required by another project, and a portable
/// project runs off Roblox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Game,
    Plugin,
    Package,
    Portable,
}

impl Kind {
    /// The types, in the order the wizard lists them.
    pub(crate) const ALL: [Kind; 4] = [Kind::Game, Kind::Plugin, Kind::Package, Kind::Portable];
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Kind::Game => f.write_str("game: client, server, and shared folders with mounts"),

            Kind::Plugin => f.write_str("plugin: a Roblox Studio plugin that Rojo builds"),

            Kind::Package => f.write_str("package: a library that other projects install"),

            Kind::Portable => f.write_str("portable: runs off Roblox, on Lune, Lute, or Luau"),
        }
    }
}

/// The runtime of a portable project: a `[target] platform` other than
/// `roblox`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runtime {
    Lune,
    Lute,
    Luau,
}

impl Runtime {
    /// The runtimes, in the order the wizard lists them.
    pub(crate) const ALL: [Runtime; 3] = [Runtime::Lune, Runtime::Lute, Runtime::Luau];

    /// The value of `[target] platform`.
    fn name(self) -> &'static str {
        match self {
            Runtime::Lune => "lune",

            Runtime::Lute => "lute",

            Runtime::Luau => "luau",
        }
    }

    /// The command that runs the entry module of the build.
    fn run(self) -> &'static str {
        match self {
            Runtime::Lune => "lune run build/main",

            Runtime::Lute => "lute run build/main.luau",

            Runtime::Luau => "luau build/main.luau",
        }
    }
}

impl std::fmt::Display for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Runtime::Lune => f.write_str("lune: the Lune runtime"),

            Runtime::Lute => f.write_str("lute: the runtime of the Luau team"),

            Runtime::Luau => f.write_str("luau: the plain Luau VM, with no scheduler"),
        }
    }
}

/// The word that names an option: the text before the colon of its
/// line in a list, in lower case. A flag takes this word, and so does a
/// piped answer.
pub(crate) fn key(option: &impl std::fmt::Display) -> String {
    let line = option.to_string();

    line.split(':').next().unwrap_or_default().to_lowercase()
}

/// The option a word names. `agents` names `AGENTS.md`.
pub(crate) fn named<'a, T: std::fmt::Display>(options: &'a [T], word: &str) -> Option<&'a T> {
    let word = word.to_lowercase();

    options.iter().find(|o| {
        let key = key(*o);

        key == word || key.strip_suffix(".md") == Some(word.as_str())
    })
}

/// The package manager the project uses. Alloy runs none of them and
/// depends on none of them; it writes the manifest it can and names the
/// command the author runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manager {
    Ember,
    Pesde,
    Wally,
    None,
}

impl std::fmt::Display for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Manager::Ember => f.write_str("ember: writes ember.toml with the wally index"),

            Manager::Pesde => f.write_str("pesde: run `pesde init` yourself"),

            Manager::Wally => f.write_str("wally: run `wally init` yourself"),

            Manager::None => f.write_str("none: no manifest"),
        }
    }
}

/// The test runner. `@test` writes specs either way; a runner executes
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runner {
    Lest,
    None,
}

impl std::fmt::Display for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Runner::Lest => f.write_str("lest: `alloy test --run` runs the specs"),

            Runner::None => f.write_str("none: the specs are written and nothing runs them"),
        }
    }
}

/// The agent guide: a file that explains Alloy to a coding agent.
/// AGENTS.md is the name most agents read, and Claude Code reads
/// CLAUDE.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guide {
    Agents,
    Claude,
    Both,
    None,
}

impl std::fmt::Display for Guide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Guide::Agents => f.write_str("AGENTS.md: the file most coding agents read"),

            Guide::Claude => f.write_str("CLAUDE.md: the file Claude Code reads"),

            Guide::Both => f.write_str("both: the same guide in AGENTS.md and CLAUDE.md"),

            Guide::None => f.write_str("none: no agent guide"),
        }
    }
}

impl Guide {
    /// The files of the choice. Each one holds the same guide.
    pub(crate) fn files(self) -> &'static [&'static str] {
        match self {
            Guide::Agents => &["AGENTS.md"],

            Guide::Claude => &["CLAUDE.md"],

            Guide::Both => &["AGENTS.md", "CLAUDE.md"],

            Guide::None => &[],
        }
    }
}

/// `anneal`: soft. The formatter's own layout, every lint off but the
/// ones that name broken code, and nothing pedantic.
pub(crate) const ANNEAL: &str = "\
[fmt]
recommended = true

[lint]
recommended = false
strict = false

[lint.rules]
correctness = \"deny\"
";

/// `temper`: balanced. What `alloy init` writes today.
pub(crate) const TEMPER: &str = "\
[fmt]
recommended = true
column_width = 100
indent_type = \"spaces\"
indent_width = 2
quote_style = \"force-single\"

[lint]
recommended = true
strict = true

[lint.rules]
# raw_require = \"allow\"
";

/// `forge`: hard. The narrowest layout the `[fmt]` keys allow, the
/// pedantic group on, and both documentation lints on.
pub(crate) const FORGE: &str = "\
[fmt]
recommended = true
column_width = 80
indent_type = \"spaces\"
indent_width = 4
quote_style = \"force-double\"
leading_zero = \"add\"
call_parentheses = \"always\"
collapse_simple_statement = \"never\"
trailing_comma = true
align_struct_fields = true
expand_imports = true

[fmt.call_chains]
style = \"method\"
min_calls = 3

[fmt.sort_requires]
enabled = true
grouping = \"by-kind\"

[lint]
recommended = true
strict = true

[lint.rules]
correctness = \"deny\"
naming = \"warn\"
missing_doc = \"warn\"
missing_doc_type = \"warn\"
";

/// One style preset: the name the wizard shows, the `[fmt]` and
/// `[lint]` tables it writes, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Preset {
    pub name: String,
    /// The TOML the preset splices into `alloy.toml`.
    pub toml: String,
    /// One line for the list: what the preset is for.
    pub about: String,
}

impl std::fmt::Display for Preset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.about.is_empty() {
            f.write_str(&self.name)
        } else {
            write!(f, "{}: {}", self.name, self.about)
        }
    }
}

impl Preset {
    fn built_in(name: &str, about: &str, toml: &str) -> Self {
        Self {
            name: name.to_string(),
            toml: toml.to_string(),
            about: about.to_string(),
        }
    }
}

/// The three built-in presets, in order from soft to hard. `temper` is
/// the one the wizard preselects.
pub(crate) fn built_in_presets() -> Vec<Preset> {
    vec![
        Preset::built_in("anneal", "soft; for a port or a spike", ANNEAL),
        temper(),
        Preset::built_in("forge", "hard; strict and pedantic", FORGE),
    ]
}

/// The preset the wizard preselects, and the one the recommended setup
/// writes.
pub(crate) fn temper() -> Preset {
    Preset::built_in("temper", "balanced; what alloy init writes", TEMPER)
}

/// The directory of the author's own presets: `~/.alloy/presets`,
/// beside the toolchain `alloy self install` writes.
pub(crate) fn user_preset_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".alloy").join("presets"))
}

/// The directory of the project's own presets.
pub(crate) fn project_preset_dir(root: &Path) -> PathBuf {
    root.join(".alloy").join("presets")
}

/// One preset file. The file name is the name shown, and the text is
/// the `[fmt]` and `[lint]` tables. A file that holds another table is
/// refused: the wizard splices the text into `alloy.toml`, and a second
/// `[build]` there would not parse.
fn read_preset(path: &Path) -> Option<Preset> {
    let text = std::fs::read_to_string(path).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;

    if !table.keys().all(|k| k == "fmt" || k == "lint") {
        return None;
    }

    // The tables of a preset are `alloy.toml` tables, so the project
    // reader is the one that checks the values.
    config::Config::parse(&text, path).ok()?;

    Some(Preset {
        name: path.file_stem()?.to_str()?.to_string(),
        toml: format!("{}\n", text.trim_end()),
        about: String::new(),
    })
}

/// Every `.toml` under a preset directory, by name.
fn presets_in(dir: &Path) -> Vec<Preset> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Preset> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|p| read_preset(&p))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));

    out
}

/// The presets the wizard lists: the three built in, then the author's
/// own from `~/.alloy/presets` and the project's `.alloy/presets`. A
/// file that takes a built-in name replaces that preset, so a team can
/// redefine `temper` and still see one entry.
pub(crate) fn presets(root: &Path) -> Vec<Preset> {
    let mut out = built_in_presets();
    let found = user_preset_dir()
        .map(|d| presets_in(&d))
        .unwrap_or_default()
        .into_iter()
        .chain(presets_in(&project_preset_dir(root)));

    for preset in found {
        match out.iter().position(|p| p.name == preset.name) {
            Some(i) => out[i] = preset,

            None => out.push(preset),
        }
    }

    out
}

/// Every answer of the wizard. One struct so `plan` is a pure function
/// of it and a test can drive every combination.
#[derive(Debug, Clone)]
pub(crate) struct Answers {
    pub kind: Kind,
    /// The runtime of a portable project. No other type reads it.
    pub runtime: Runtime,
    /// `[project] name`, the name in the project files Alloy writes.
    pub name: String,
    pub manager: Manager,
    pub runner: Runner,
    pub preset: Preset,
    /// Strict mode in the Luau configuration the wizard writes.
    pub strict: bool,
    /// The agent guide, AGENTS.md or CLAUDE.md, the wizard writes.
    pub guide: Guide,
    /// The folder already has a `.config.luau` or a `.luaurc`, so the
    /// wizard edits that file instead of writing one.
    pub has_luau_config: bool,
    /// No prompt ran: the recommended setup answered each question
    /// that no flag did. The report then names every answer, so nothing
    /// is guessed at.
    pub recommended: bool,
}

impl Answers {
    /// The recommended setup: a game, since that is the common case on
    /// Roblox, ember, lest, `temper`, strict mode, and an AGENTS.md.
    /// `--yes` writes exactly this, and each question of the wizard
    /// starts on it.
    pub fn recommended(name: &str, has_luau_config: bool) -> Self {
        Self {
            kind: Kind::Game,
            runtime: Runtime::Lune,
            name: name.to_string(),
            manager: Manager::Ember,
            runner: Runner::Lest,
            preset: temper(),
            strict: true,
            guide: Guide::Agents,
            has_luau_config,
            recommended: true,
        }
    }
}

/// What the wizard writes, and what it says afterwards.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Folders to create, before the files.
    pub dirs: Vec<PathBuf>,
    /// Files to write, each path relative to the project root.
    pub files: Vec<(PathBuf, String)>,
    /// Lines of the closing report, after the written files.
    pub notes: Vec<String>,
    /// The commands the author runs next, in order.
    pub next: Vec<String>,
    /// The last line of the report, under the next command.
    pub last: Option<String>,
}

/// The `[mount]` table of a game: the three folders and where each one
/// lands in the DataModel.
const GAME_MOUNTS: &str = "\
[mount]
client = [\"src/client\", \"@game/StarterPlayer/StarterPlayerScripts/Client\"]
server = [\"src/server\", \"@game/ServerScriptService/Server\"]
shared = [\"src/shared\", \"@game/ReplicatedStorage/Shared\"]
";

/// The `ember.toml` the wizard writes, in the shape of the manifest in
/// `examples/test`. The manifest carries no dependency yet; `embr add`
/// writes the first one.
const EMBER_TOML: &str = "\
# Manifest for this project. See https://emberpm.dev/docs
# Add dependencies with `embr add <scope/name>`, then run `embr install`.

[dependencies]

[indices]
wally = \"https://github.com/UpliftGames/wally-index\"
";

/// The scope `ember.toml` holds until the author writes a real one.
const NO_SCOPE: &str = "scope";

/// The scope and the name of a package. `acme/gears` gives both, and a
/// bare name has no scope yet.
fn scoped(name: &str) -> (Option<&str>, &str) {
    match name.split_once('/') {
        Some((scope, rest)) => (Some(scope), rest),

        None => (None, name),
    }
}

/// The `ember.toml` of the answers. A package declares itself in
/// `[package]` and names the module a project requires in `[target]`,
/// as the official packages do. A portable project names its runtime,
/// so `embr install` uses the layout of that runtime.
fn ember_toml(a: &Answers) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_string()).to_string();

    match a.kind {
        Kind::Game | Kind::Plugin => EMBER_TOML.to_string(),

        Kind::Package => {
            let (scope, name) = scoped(&a.name);
            let name = quoted(&format!("{}/{name}", scope.unwrap_or(NO_SCOPE)));

            format!(
                "# Manifest for this package. See https://emberpm.dev/docs\n\
                 # `embr publish` runs `alloy build`, then publishes the package.\n\
                 \n\
                 [package]\n\
                 # The name is `scope/name`. The scope is your Ember account or team.\n\
                 name = {name}\n\
                 version = \"0.1.0\"\n\
                 description = \"\"\n\
                 license = \"MIT\"\n\
                 \n\
                 [target]\n\
                 environment = \"roblox\"\n\
                 language = \"alloy\"\n\
                 # The module a project gets when it requires the package.\n\
                 main = \"build/index.luau\"\n\
                 includes = [\"src\", \"build\", \"alloy.toml\"]\n\
                 \n\
                 [dependencies]\n\
                 \n\
                 [indices]\n\
                 wally = \"https://github.com/UpliftGames/wally-index\"\n"
            )
        }

        Kind::Portable => {
            // Ember names the plain VM `portable`.
            let environment = match a.runtime {
                Runtime::Luau => "portable",

                runtime => runtime.name(),
            };

            format!(
                "# Manifest for this project. See https://emberpm.dev/docs\n\
                 # Add dependencies with `embr add <scope/name>`, then run `embr install`.\n\
                 \n\
                 [target]\n\
                 environment = \"{environment}\"\n\
                 language = \"alloy\"\n\
                 \n\
                 [dependencies]\n"
            )
        }
    }
}

/// The Rojo project of a plugin. It mounts the build output as the
/// plugin itself, so the tree has no DataModel and Alloy derives no
/// instance path from it.
fn plugin_project(a: &Answers) -> String {
    let project = serde_json::json!({ "name": a.name, "tree": { "$path": "build" } });

    serde_json::to_string_pretty(&project).unwrap_or_default() + "\n"
}

/// The module a game shares and a package exports: one function.
const GREETING: &str = "\
--- Returns the greeting for `name`.
export function greet(name: string) -> string
  return `hello, {name}`
end
";

/// The first sources of each type: the least code that builds, passes
/// `alloy flux`, and shows where the code of the type goes.
fn sources(a: &Answers) -> Vec<(&'static str, String)> {
    let script = |who: &str| {
        format!("import {{ greet }} from '@shared/greeting'\n\nprint(greet('{who}'))\n")
    };

    match a.kind {
        Kind::Game => vec![
            ("src/client/main.client.aly", script("client")),
            ("src/server/main.server.aly", script("server")),
            ("src/shared/greeting.aly", GREETING.to_string()),
        ],

        Kind::Plugin => {
            // The name goes into a Luau string, so its quote and its
            // backslash take an escape.
            let name = a.name.replace('\\', "\\\\").replace('\'', "\\'");

            vec![(
                "src/main.server.aly",
                format!(
                    "const toolbar = plugin:CreateToolbar('{name}')\n\
                     const button = toolbar:CreateButton('Greet', 'Prints a greeting to the output', '')\n\
                     \n\
                     button.Click:Connect(function()\n  print('hello from {name}')\nend)\n"
                ),
            )]
        }

        Kind::Package => vec![("src/index.aly", GREETING.to_string())],

        // `local`, not `const`: the build writes `const` as it is, and
        // the Luau of Lune 0.10 does not parse it.
        Kind::Portable => vec![(
            "src/main.aly",
            "--- Returns the greeting for `name`.\n\
             local function greet(name: string) -> string\n  return `hello, {name}`\nend\n\
             \n\
             print(greet('world'))\n"
                .to_string(),
        )],
    }
}

/// The agent guide. `{layout}`, `{commands}`, and `{style}` take the
/// parts that depend on the answers.
const AGENT_GUIDE: &str = include_str!("agents.md");

/// The text of the agent guide for one set of answers. The style
/// section is the article `alloy doc style` prints, so the two cannot
/// drift.
pub(crate) fn agent_guide(a: &Answers) -> String {
    AGENT_GUIDE
        .replace("{layout}", &guide_layout(a))
        .replace("{commands}", &guide_commands(a))
        .replace("{style}", &guide_style())
}

/// The folders and files of the project, as `alloy.toml` and the
/// answers set them.
fn guide_layout(a: &Answers) -> String {
    let mut out = String::new();

    match a.kind {
        Kind::Game => {
            out.push_str(
                "- `src` holds the sources: `src/client`, `src/server`, and `src/shared`.\n",
            );
            out.push_str("- `build` holds the Luau that `alloy build` writes. Git ignores it.\n");
        }

        Kind::Plugin => {
            out.push_str(
                "- `src` holds the sources. `src/main.server.aly` is the script that Studio runs.\n",
            );
            out.push_str("- `build` holds the Luau that `alloy build` writes. Git ignores it.\n");
            out.push_str(
                "- `default.project.json` is the Rojo project of the plugin. It mounts `build` as the plugin.\n",
            );
        }

        Kind::Package => {
            out.push_str(
                "- `src` holds the sources. `src/index.aly` is the module a project requires.\n",
            );
            out.push_str("- `build` holds the Luau that `alloy build` writes.\n");
        }

        Kind::Portable => {
            out.push_str(
                "- `src` holds the sources. `src/main.aly` is the module the runtime runs.\n",
            );
            out.push_str("- `build` holds the Luau that `alloy build` writes. Git ignores it.\n");
            out.push_str(&format!(
                "- `[target] platform` is `{}`. The project runs off Roblox, so write no Roblox syntax: no `remote`, no `@game` path, and no Roblox class.\n",
                a.runtime.name()
            ));
        }
    }

    out.push_str("- `tests` holds the specs that `alloy test` writes.\n");
    out.push_str(
        "- The Luau configuration, `.config.luau` or `.luaurc`, sets the language mode and the `@alloy` alias.\n",
    );

    if a.manager == Manager::Ember {
        out.push_str(if a.kind == Kind::Package {
            "- `ember.toml` declares the package and lists the packages it needs.\n"
        } else {
            "- `ember.toml` lists the packages.\n"
        });
    }

    if a.kind == Kind::Game {
        out.push_str(
            "\nThe `[mount]` table says where each folder lands in the DataModel:\n\n```toml\n",
        );
        out.push_str(GAME_MOUNTS);
        out.push_str("```\n");
    }

    out.trim_end().to_string()
}

/// The commands an agent runs in this project.
fn guide_commands(a: &Answers) -> String {
    let mut out = String::from(
        "- `alloy build` compiles every source to Luau under `build`. `alloy build -W` builds again after each change.\n\
         - `alloy check` compiles every source and writes nothing. It reports the errors and the lints.\n\
         - `alloy flux` runs the full analysis: the compile, the type check of luau-lsp, and the lints. Run it before you finish a change. `alloy flux --fix` applies the rewrites that keep the program the same.\n\
         - `alloy fmt` formats the sources in place. `alloy fmt --check` writes nothing and fails when a file would change.\n",
    );

    out.push_str(if a.runner == Runner::Lest {
        "- `alloy test --run` writes a lest spec for each `@test` function, then runs the suite.\n"
    } else {
        "- `alloy test` writes a lest spec for each `@test` function. No runner runs them in this project.\n"
    });
    out.push_str("- `alloy doc <topic>` explains a keyword, an operator, a lint, or an article.\n");

    match a.kind {
        Kind::Plugin => out.push_str(&format!(
            "- `{}` builds the plugin into the plugins folder of Studio. Run `alloy build` first.\n",
            plugin_build(a)
        )),

        Kind::Portable => out.push_str(&format!(
            "- `{}` runs the program. Run `alloy build` first.\n",
            a.runtime.run()
        )),

        Kind::Game | Kind::Package => {}
    }

    if a.manager == Manager::Ember {
        out.push_str(
            "- `embr add <scope/name>` adds a package to `ember.toml`. `embr install` installs the packages. `embr publish` publishes a package to the registry.\n",
        );
    }

    out.trim_end().to_string()
}

/// The style article as a section of the guide. The title goes, since
/// the section has a heading of its own, and each bold line that heads
/// a part becomes a heading one level down.
fn guide_style() -> String {
    let body = alloy::docs::STYLE
        .split_once("\n\n")
        .map_or(alloy::docs::STYLE, |(_, rest)| rest);

    body.lines()
        .map(
            |line| match line.strip_prefix("**").and_then(|l| l.strip_suffix("**")) {
                Some(heading) if !heading.contains("**") => format!("### {heading}"),

                _ => line.to_string(),
            },
        )
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_string()
}

/// The `alloy.toml` of one set of answers. The preset supplies the
/// `[fmt]` and `[lint]` tables; every other table holds a default, as
/// `config::TEMPLATE` does, so the file says what the project can
/// change.
fn alloy_toml(a: &Answers) -> String {
    let game = a.kind == Kind::Game;
    let portable = a.kind == Kind::Portable;
    let mut out = String::from(
        "#:schema .alloy/alloy.schema.json\n\
         [build]\n\
         in = \"src\"\n\
         out = \"build\"\n\
         exclude = []\n\
         clean = false\n\
         artifact = \"ship\"\n\
         \n\
         [emit]\n",
    );

    // The timeout of `WaitForChild`, which only Roblox has.
    if !portable {
        out.push_str("wait_timeout = 5\n");
    }

    out.push_str("# std_require = \"@alloy\"\n\n[std]\nglobals = \"none\"\n\n");
    out.push_str(a.preset.toml.trim_end());
    out.push_str("\n\n[flux]\ntypecheck = true\n");

    // Off Roblox the type check loads no Roblox globals, and a spec
    // loads no engine doubles.
    if portable {
        out.push_str("roblox_types = false\n");
    }

    out.push_str("definitions = []\n\n[test]\nout = \"tests\"\nsuite = \"alloy\"\n");
    out.push_str(if a.runner == Runner::Lest {
        "lest = true\n"
    } else {
        "lest = false\n"
    });
    out.push_str(if portable {
        "shim = false\n"
    } else {
        "shim = true\n"
    });
    out.push_str("\n[project]\n");

    // The scope of a package belongs to `ember.toml`.
    let name = match a.kind {
        Kind::Package => scoped(&a.name).1,

        _ => &a.name,
    };
    out.push_str(&format!("name = \"{}\"\n", name.replace('"', "\\\"")));

    // The place the runtime lands. It is the default either way; the
    // wizard writes it so the author sees the name and can move it. A
    // plugin and a portable project have no DataModel to place it in:
    // the runtime stays in the build output, beside the modules.
    if matches!(a.kind, Kind::Game | Kind::Package) {
        out.push_str(&format!("runtime = \"{}\"\n", config::DEFAULT_RUNTIME));
    }

    if game {
        out.push_str("sourcemap = true\nsource_of_truth = true\nmount_aliases = true\n\n");
        out.push_str(GAME_MOUNTS);
    } else {
        // A package has no DataModel tree of its own, so Alloy writes
        // no project file and no sourcemap for it. A plugin is its own
        // tree, and a portable project has none.
        out.push_str("sourcemap = false\nsource_of_truth = false\n");
    }

    if portable {
        out.push_str(&format!(
            "\n[target]\nplatform = \"{}\"\n",
            a.runtime.name()
        ));
    }

    out
}

/// The command that builds a plugin into the plugins folder of Studio.
fn plugin_build(a: &Answers) -> String {
    let file = format!("{}.rbxm", a.name);

    // A shell splits a name at a space.
    if file.contains(' ') {
        format!("rojo build --plugin \"{file}\"")
    } else {
        format!("rojo build --plugin {file}")
    }
}

/// The `.gitignore`: the build output, and the sourcemap of a game.
/// `.alloy` carries its own, which the build writes.
fn gitignore(a: &Answers) -> String {
    let mut out = String::from("# Written by `alloy init`.\nbuild/\n");

    if a.kind == Kind::Game {
        out.push_str("sourcemap.json\n");
    }

    if a.manager == Manager::Ember {
        out.push_str("packages/\n.ember-patch/\n");
    }

    out
}

/// The files, the folders, and the report of one set of answers.
pub(crate) fn plan(a: &Answers) -> Plan {
    let mut plan = Plan::default();

    let toml = alloy_toml(a);
    // The sources take the layout of the preset, so `alloy fmt --check`
    // passes on a new project.
    let fmt = config::Config::parse(&toml, Path::new(config::FILE_NAME))
        .map(|c| c.fmt)
        .unwrap_or_default();

    plan.files.push((PathBuf::from(config::FILE_NAME), toml));

    match a.kind {
        Kind::Game => {
            for folder in ["client", "server", "shared"] {
                plan.dirs.push(PathBuf::from("src").join(folder));
            }
        }

        Kind::Plugin | Kind::Package | Kind::Portable => plan.dirs.push(PathBuf::from("src")),
    }

    // A package keeps the choice of what Git ignores, as it did before.
    if a.kind != Kind::Package {
        plan.files.push((PathBuf::from(".gitignore"), gitignore(a)));
    }

    if a.kind == Kind::Plugin {
        plan.files
            .push((PathBuf::from("default.project.json"), plugin_project(a)));
    }

    for (path, text) in sources(a) {
        let text = alloy::fmt::format_with(&text, &fmt).unwrap_or(text);

        plan.files.push((PathBuf::from(path), text));
    }

    // A folder that already has a Luau configuration keeps it; the
    // command adds the mode and the alias it lacks.
    if !a.has_luau_config {
        plan.files
            .push((PathBuf::from(".config.luau"), config_luau(a.strict)));
    }

    match a.manager {
        Manager::Ember => {
            plan.files
                .push((PathBuf::from("ember.toml"), ember_toml(a)));
            plan.next.push("embr add <scope/name>".to_string());

            if a.kind == Kind::Package && scoped(&a.name).0.is_none() {
                plan.notes.push(format!(
                    "ember.toml: write your scope in place of `{NO_SCOPE}` in `[package] name` before `embr publish`"
                ));
            }
        }

        // Alloy does not know the shape of either manifest, so it
        // writes none: the manager's own command writes one that is
        // right.
        Manager::Pesde => {
            plan.notes
                .push("pesde writes its own manifest; alloy init writes none".to_string());
            plan.next.push("pesde init".to_string());
        }

        Manager::Wally => {
            plan.notes
                .push("wally writes its own manifest; alloy init writes none".to_string());
            plan.next.push("wally init".to_string());
        }

        Manager::None => {}
    }

    let guide = agent_guide(a);

    for name in a.guide.files() {
        plan.files.push((PathBuf::from(name), guide.clone()));
    }

    if a.runner == Runner::None {
        plan.notes.push(
            "`[test] lest = false`: `alloy test` still writes a spec per @test, and no runner runs them"
                .to_string(),
        );
    }

    plan.notes.push(format!("style preset `{}`", a.preset.name));

    // No prompt ran, so the report names each answer rather than leaving
    // the author to guess.
    if a.recommended {
        plan.notes.push(format!(
            "no question was asked; the setup is {}",
            summary(a)
        ));
        plan.last = Some(format!(
            "this made {}; `alloy init --help` lists the types and the flags",
            described(a)
        ));
    }

    plan.next.push("alloy build".to_string());

    match a.kind {
        Kind::Plugin => plan.next.push(plugin_build(a)),

        Kind::Portable => plan.next.push(a.runtime.run().to_string()),

        Kind::Game | Kind::Package => {}
    }

    plan
}

/// The type in a sentence: `a game`, `a portable project on lune`.
fn described(a: &Answers) -> String {
    match a.kind {
        Kind::Portable => format!("a portable project on {}", a.runtime.name()),

        kind => format!("a {}", key(&kind)),
    }
}

/// The answers in one line, for the report of a run with no prompt.
fn summary(a: &Answers) -> String {
    let kind = described(a);
    let manager = match a.manager {
        Manager::None => "no package manager".to_string(),

        manager => key(&manager),
    };
    let runner = match a.runner {
        Runner::Lest => "lest",

        Runner::None => "no test runner",
    };
    let mode = if a.strict { "strict" } else { "nonstrict" };
    let guide = match a.guide {
        Guide::Agents => "an AGENTS.md",

        Guide::Claude => "a CLAUDE.md",

        Guide::Both => "an AGENTS.md and a CLAUDE.md",

        Guide::None => "no agent guide",
    };

    format!(
        "{kind}, {manager}, {runner}, the `{}` preset, {mode} mode, and {guide}",
        a.preset.name
    )
}

/// The `.config.luau` of a fresh folder. Strict mode is the default;
/// the wizard writes `nonstrict` when the author asks for it, which a
/// port needs.
pub(crate) fn config_luau(strict: bool) -> String {
    if strict {
        config::CONFIG_LUAU_TEMPLATE.to_string()
    } else {
        config::CONFIG_LUAU_TEMPLATE.replace("\"strict\"", "\"nonstrict\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers(kind: Kind, manager: Manager, runner: Runner, preset: &str) -> Answers {
        let preset = built_in_presets()
            .into_iter()
            .find(|p| p.name == preset)
            .expect("a built-in preset");

        Answers {
            kind,
            runtime: Runtime::Lune,
            name: "game".to_string(),
            manager,
            runner,
            preset,
            strict: true,
            guide: Guide::None,
            has_luau_config: false,
            recommended: false,
        }
    }

    fn written(plan: &Plan, name: &str) -> Option<String> {
        plan.files
            .iter()
            .find(|(p, _)| p == Path::new(name))
            .map(|(_, text)| text.clone())
    }

    /// Every preset, in every kind, assembles an `alloy.toml` the
    /// reader accepts. A preset that names a key wrong would pass the
    /// wizard and fail the next command.
    #[test]
    fn every_preset_writes_a_file_the_reader_accepts() {
        for preset in built_in_presets() {
            for kind in Kind::ALL {
                let a = answers(kind, Manager::None, Runner::Lest, &preset.name);
                let text = written(&plan(&a), "alloy.toml").expect("alloy.toml");
                let config = config::Config::parse(&text, Path::new("alloy.toml"))
                    .unwrap_or_else(|e| panic!("{} / {kind:?}: {e}", preset.name));

                assert!(
                    config.unknown_rules().is_empty(),
                    "{:?}",
                    config.unknown_rules()
                );
                assert!(
                    config.deprecations().is_empty(),
                    "{:?}",
                    config.deprecations()
                );
            }
        }
    }

    /// The three presets set the two tables, and nothing else.
    #[test]
    fn the_presets_differ_where_they_say_they_do() {
        let of = |name: &str| {
            let a = answers(Kind::Package, Manager::None, Runner::Lest, name);
            let text = written(&plan(&a), "alloy.toml").expect("alloy.toml");

            config::Config::parse(&text, Path::new("alloy.toml")).expect("the config")
        };

        // anneal: the formatter's own layout, every lint off but the
        // group that names broken code.
        let anneal = of("anneal");
        assert!(anneal.fmt.recommended);
        assert_eq!(anneal.fmt.column_width, 100);
        assert!(!anneal.lint.recommended);
        assert!(!anneal.lint.strict);
        assert_eq!(
            anneal.lint.rules.get("correctness"),
            Some(&alloy::lint::Level::Deny)
        );

        // temper: what the non-interactive path writes.
        let temper = of("temper");
        assert_eq!(temper.fmt, config::FmtConfig::default());
        assert_eq!(temper.lint, config::LintConfig::default());

        // forge: the narrowest layout, and both documentation lints.
        let forge = of("forge");
        assert_eq!(forge.fmt.column_width, 80);
        assert_eq!(forge.fmt.quote_style, config::QuoteStyle::ForceDouble);
        assert!(forge.fmt.align_struct_fields);
        assert!(forge.fmt.expand_imports);
        assert!(forge.fmt.sort_requires.enabled);
        assert_eq!(
            forge.fmt.sort_requires.grouping,
            config::RequireGrouping::ByKind
        );
        assert_eq!(forge.fmt.call_chains.style, config::CallChainStyle::Method);
        assert!(forge.lint.strict);

        for lint in ["missing_doc", "missing_doc_type", "naming"] {
            assert!(forge.lint.rules.contains_key(lint), "{lint} is missing");
        }
    }

    /// A game gets the three folders, the mounts, and a `.gitignore`.
    #[test]
    fn a_game_mounts_three_folders() {
        let plan = plan(&answers(Kind::Game, Manager::None, Runner::Lest, "temper"));

        assert_eq!(
            plan.dirs,
            vec![
                PathBuf::from("src/client"),
                PathBuf::from("src/server"),
                PathBuf::from("src/shared"),
            ]
        );

        let text = written(&plan, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");

        assert_eq!(
            config.mount["client"],
            config::Mount(
                "src/client".into(),
                "@game/StarterPlayer/StarterPlayerScripts/Client".into()
            )
        );
        assert_eq!(
            config.mount["server"],
            config::Mount(
                "src/server".into(),
                "@game/ServerScriptService/Server".into()
            )
        );
        assert_eq!(
            config.mount["shared"],
            config::Mount("src/shared".into(), "@game/ReplicatedStorage/Shared".into())
        );
        assert!(config.project.sourcemap);
        assert!(config.project.source_of_truth);

        let ignore = written(&plan, ".gitignore").expect(".gitignore");
        assert!(ignore.contains("build/\n"));
        assert!(ignore.contains("sourcemap.json\n"));
        assert!(!ignore.contains("packages/"));
    }

    /// A package gets one folder, no mounts, and the `[project]` keys
    /// that say Alloy describes no DataModel tree for it.
    #[test]
    fn a_package_writes_no_mounts() {
        let plan = plan(&answers(
            Kind::Package,
            Manager::None,
            Runner::Lest,
            "temper",
        ));

        assert_eq!(plan.dirs, vec![PathBuf::from("src")]);
        assert!(written(&plan, ".gitignore").is_none());

        let text = written(&plan, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");

        assert!(config.mount.is_empty());
        assert!(!config.project.sourcemap);
        assert!(!config.project.source_of_truth);
    }

    /// The manager writes what its shape is known for, and names the
    /// command the author runs next.
    #[test]
    fn each_manager_writes_what_it_can() {
        let of = |manager| plan(&answers(Kind::Package, manager, Runner::Lest, "temper"));

        let ember = of(Manager::Ember);
        let manifest = written(&ember, "ember.toml").expect("ember.toml");
        assert!(manifest.contains("[dependencies]"));
        assert!(manifest.contains("wally = \"https://github.com/UpliftGames/wally-index\""));
        assert!(toml::from_str::<toml::Table>(&manifest).is_ok());
        assert_eq!(
            ember.next,
            vec![
                "embr add <scope/name>".to_string(),
                "alloy build".to_string()
            ]
        );

        // Neither shape is known here, so neither writes a manifest.
        for (manager, command) in [
            (Manager::Pesde, "pesde init"),
            (Manager::Wally, "wally init"),
        ] {
            let p = of(manager);
            // alloy.toml, the first source, and the Luau configuration.
            assert_eq!(p.files.len(), 3, "{manager:?} wrote a manifest");
            assert!(p.next.iter().any(|c| c == command), "{:?}", p.next);
            assert!(
                p.notes
                    .iter()
                    .any(|n| n.contains("writes its own manifest")),
                "{:?}",
                p.notes
            );
        }

        let none = of(Manager::None);
        assert_eq!(none.files.len(), 3);
        assert_eq!(none.next, vec!["alloy build".to_string()]);

        // A game with ember also ignores the folder embr installs into.
        let ignore = written(
            &plan(&answers(Kind::Game, Manager::Ember, Runner::Lest, "temper")),
            ".gitignore",
        )
        .expect(".gitignore");
        assert!(ignore.contains("packages/\n"));
        assert!(ignore.contains(".ember-patch/\n"));
    }

    /// With no runner, `[test] lest` is off and the summary says the
    /// specs are still written.
    #[test]
    fn no_runner_still_writes_the_specs() {
        let p = plan(&answers(
            Kind::Package,
            Manager::None,
            Runner::None,
            "temper",
        ));
        let text = written(&p, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");

        assert!(!config.test.lest);
        assert!(
            p.notes.iter().any(|n| n.contains("no runner runs them")),
            "{:?}",
            p.notes
        );

        let on = plan(&answers(
            Kind::Package,
            Manager::None,
            Runner::Lest,
            "temper",
        ));
        let text = written(&on, "alloy.toml").expect("alloy.toml");
        assert!(
            config::Config::parse(&text, Path::new("alloy.toml"))
                .expect("the config")
                .test
                .lest
        );
    }

    /// The mode answer reaches the Luau configuration, and a folder
    /// that has one already gets no second file.
    #[test]
    fn the_mode_answer_writes_the_luau_configuration() {
        let mut a = answers(Kind::Package, Manager::None, Runner::Lest, "temper");
        assert_eq!(
            written(&plan(&a), ".config.luau").as_deref(),
            Some(config::CONFIG_LUAU_TEMPLATE)
        );

        a.strict = false;
        let text = written(&plan(&a), ".config.luau").expect(".config.luau");
        let read = alloy::luau_config::parse_config_luau(&text).expect("a table");
        assert_eq!(read.language_mode.as_deref(), Some("nonstrict"));
        assert_eq!(
            read.aliases,
            vec![("alloy".to_string(), "./build/alloy".to_string())]
        );

        a.has_luau_config = true;
        assert!(written(&plan(&a), ".config.luau").is_none());
    }

    /// The recommended setup is a game with ember, lest, and `temper`,
    /// and the report names every answer and the way to a package.
    #[test]
    fn the_recommended_setup_names_what_it_answered() {
        let a = Answers::recommended("starfall", false);

        assert_eq!(a.kind, Kind::Game);
        assert_eq!(a.manager, Manager::Ember);
        assert_eq!(a.runner, Runner::Lest);
        assert_eq!(a.preset.name, "temper");
        assert!(a.strict);

        let p = plan(&a);
        let text = written(&p, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");

        assert_eq!(config.project.name, "starfall");
        assert_eq!(config.fmt, config::FmtConfig::default());
        assert_eq!(config.lint, config::LintConfig::default());
        assert_eq!(config.mount.len(), 3);
        assert!(config.test.lest);
        assert!(written(&p, "ember.toml").is_some());
        assert!(written(&p, ".gitignore").is_some());
        assert_eq!(written(&p, "AGENTS.md"), Some(agent_guide(&a)));
        assert!(written(&p, "CLAUDE.md").is_none());

        assert!(
            p.notes.iter().any(|n| n.contains("a game, ember, lest")),
            "{:?}",
            p.notes
        );
        assert!(
            p.last
                .as_deref()
                .is_some_and(|l| l.contains("this made a game; `alloy init --help`")),
            "{:?}",
            p.last
        );

        // The full question list says nothing about a recommendation.
        let asked = plan(&answers(Kind::Game, Manager::Ember, Runner::Lest, "temper"));
        assert!(asked.last.is_none());
        assert!(
            !asked
                .notes
                .iter()
                .any(|n| n.contains("no question was asked"))
        );
    }

    /// The source text of each type parses, and the plan lays it out as
    /// the preset says. `forge` indents by four and quotes with `"`.
    #[test]
    fn the_first_sources_take_the_layout_of_the_preset() {
        for kind in Kind::ALL {
            let a = answers(kind, Manager::None, Runner::Lest, "forge");
            let fmt = config::Config::parse(FORGE, Path::new("forge.toml"))
                .expect("forge")
                .fmt;

            for (path, text) in sources(&a) {
                let laid_out =
                    alloy::fmt::format_with(&text, &fmt).unwrap_or_else(|e| panic!("{path}: {e}"));

                assert_eq!(written(&plan(&a), path), Some(laid_out), "{path}");
            }
        }

        let game = plan(&answers(Kind::Game, Manager::None, Runner::Lest, "forge"));
        assert!(
            written(&game, "src/server/main.server.aly")
                .is_some_and(|t| t.contains("from \"@shared/greeting\"")),
        );
    }

    /// A plugin gets one script, a Rojo project that mounts the build
    /// output as the plugin, and no mount in `alloy.toml`.
    #[test]
    fn a_plugin_is_its_own_tree() {
        let mut a = answers(Kind::Plugin, Manager::None, Runner::Lest, "temper");
        a.name = "it's a tool".to_string();
        let p = plan(&a);

        assert_eq!(p.dirs, vec![PathBuf::from("src")]);

        let text = written(&p, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");
        assert!(config.mount.is_empty());
        assert!(!config.project.sourcemap);
        assert!(!config.project.source_of_truth);
        assert!(!text.contains("@game"), "{text}");

        let project: serde_json::Value =
            serde_json::from_str(&written(&p, "default.project.json").expect("the project"))
                .expect("JSON");
        assert_eq!(
            project,
            serde_json::json!({ "name": "it's a tool", "tree": { "$path": "build" } })
        );

        // The quote of the name takes an escape in the script.
        let script = written(&p, "src/main.server.aly").expect("the script");
        assert!(
            script.contains("plugin:CreateToolbar('it\\'s a tool')"),
            "{script}"
        );
        assert_eq!(
            p.next,
            vec![
                "alloy build".to_string(),
                "rojo build --plugin \"it's a tool.rbxm\"".to_string()
            ]
        );

        let ignore = written(&p, ".gitignore").expect(".gitignore");
        assert!(ignore.contains("build/\n"));
        assert!(!ignore.contains("sourcemap.json"));
    }

    /// A package with ember declares itself in `[package]` and names the
    /// module the build writes. A scope in the name goes to `ember.toml`
    /// alone, and a name with no scope gets a note.
    #[test]
    fn a_package_declares_itself_to_ember() {
        let mut a = answers(Kind::Package, Manager::Ember, Runner::Lest, "temper");
        a.name = "acme/gears".to_string();
        let p = plan(&a);

        let manifest: toml::Table =
            toml::from_str(&written(&p, "ember.toml").expect("ember.toml")).expect("the manifest");
        assert_eq!(manifest["package"]["name"].as_str(), Some("acme/gears"));
        assert_eq!(manifest["package"]["version"].as_str(), Some("0.1.0"));
        assert_eq!(manifest["target"]["language"].as_str(), Some("alloy"));
        assert_eq!(
            manifest["target"]["main"].as_str(),
            Some("build/index.luau")
        );
        assert!(written(&p, "src/index.aly").is_some());
        assert!(
            !p.notes.iter().any(|n| n.contains("scope")),
            "{:?}",
            p.notes
        );

        let text = written(&p, "alloy.toml").expect("alloy.toml");
        let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");
        assert_eq!(config.project.name, "gears");

        a.name = "gears".to_string();
        let p = plan(&a);
        let manifest: toml::Table =
            toml::from_str(&written(&p, "ember.toml").expect("ember.toml")).expect("the manifest");
        assert_eq!(manifest["package"]["name"].as_str(), Some("scope/gears"));
        assert!(
            p.notes.iter().any(|n| n.contains("write your scope")),
            "{:?}",
            p.notes
        );
    }

    /// A portable project names its runtime in `[target] platform`.
    /// Nothing in its `alloy.toml` is for Roblox: no mount, no Roblox
    /// types, no engine doubles, no `WaitForChild` timeout.
    #[test]
    fn a_portable_project_names_its_runtime() {
        for (runtime, platform, environment, run) in [
            (
                Runtime::Lune,
                config::Platform::Lune,
                "lune",
                "lune run build/main",
            ),
            (
                Runtime::Lute,
                config::Platform::Lute,
                "lute",
                "lute run build/main.luau",
            ),
            (
                Runtime::Luau,
                config::Platform::Luau,
                "portable",
                "luau build/main.luau",
            ),
        ] {
            let mut a = answers(Kind::Portable, Manager::Ember, Runner::Lest, "temper");
            a.runtime = runtime;
            let p = plan(&a);

            let text = written(&p, "alloy.toml").expect("alloy.toml");
            let config = config::Config::parse(&text, Path::new("alloy.toml")).expect("the config");
            assert_eq!(config.target.platform, platform);
            assert!(config.mount.is_empty());
            assert!(!config.flux.roblox_types);
            assert!(!config.test.shim);
            assert!(!config.project.sourcemap);
            assert!(!text.contains("@game"), "{text}");
            assert!(!text.contains("wait_timeout"), "{text}");

            let manifest: toml::Table =
                toml::from_str(&written(&p, "ember.toml").expect("ember.toml"))
                    .expect("the manifest");
            assert_eq!(
                manifest["target"]["environment"].as_str(),
                Some(environment)
            );

            assert!(written(&p, "src/main.aly").is_some());
            assert_eq!(p.next.last().map(String::as_str), Some(run));
            assert!(agent_guide(&a).contains(&format!("`{run}` runs the program")));
        }

        // A project on Roblox keeps the default platform.
        let game = plan(&answers(Kind::Game, Manager::None, Runner::Lest, "temper"));
        assert!(
            !written(&game, "alloy.toml")
                .expect("alloy.toml")
                .contains("[target]")
        );
    }

    /// The report of a run with no prompt names each answer.
    #[test]
    fn the_summary_names_each_answer() {
        let mut a = answers(Kind::Portable, Manager::None, Runner::None, "forge");
        a.runtime = Runtime::Lute;
        a.strict = false;
        a.guide = Guide::Both;

        assert_eq!(
            summary(&a),
            "a portable project on lute, no package manager, no test runner, the `forge` preset, nonstrict mode, and an AGENTS.md and a CLAUDE.md"
        );
    }

    /// A flag and a piped answer name an option by the word before the
    /// colon of its line.
    #[test]
    fn a_word_names_an_option() {
        assert_eq!(named(&Kind::ALL, "Plugin"), Some(&Kind::Plugin));
        assert_eq!(named(&Runtime::ALL, "luau"), Some(&Runtime::Luau));
        assert_eq!(
            named(&[Guide::Agents, Guide::None], "agents"),
            Some(&Guide::Agents)
        );
        assert_eq!(
            named(&[Guide::Agents, Guide::None], "agents.md"),
            Some(&Guide::Agents)
        );
        assert_eq!(named(&Kind::ALL, "plug"), None);
        assert_eq!(
            named(&built_in_presets(), "forge").map(|p| p.name.as_str()),
            Some("forge")
        );
    }

    /// Each guide answer writes its files, and both hold one text.
    #[test]
    fn each_guide_answer_writes_its_files() {
        let mut a = answers(Kind::Game, Manager::Ember, Runner::Lest, "temper");
        let names = |p: &Plan| -> Vec<String> {
            p.files
                .iter()
                .map(|(path, _)| path.display().to_string())
                .filter(|n| n.ends_with(".md"))
                .collect()
        };

        for (guide, files) in [
            (Guide::Agents, vec!["AGENTS.md"]),
            (Guide::Claude, vec!["CLAUDE.md"]),
            (Guide::Both, vec!["AGENTS.md", "CLAUDE.md"]),
            (Guide::None, vec![]),
        ] {
            a.guide = guide;
            let p = plan(&a);

            assert_eq!(names(&p), files, "{guide:?}");

            for file in files {
                assert_eq!(written(&p, file), Some(agent_guide(&a)), "{file}");
            }
        }
    }

    /// The guide says what Alloy is, the layout and the commands the
    /// answers give, the style article whole, and how to look a topic
    /// up. Its template leaves no slot unfilled.
    #[test]
    fn the_guide_follows_the_answers() {
        let game = agent_guide(&answers(Kind::Game, Manager::Ember, Runner::Lest, "temper"));

        assert!(game.contains("strict superset of Luau"), "{game}");
        assert!(game.contains(GAME_MOUNTS), "{game}");
        assert!(game.contains("`alloy test --run`"), "{game}");
        assert!(game.contains("`embr publish`"), "{game}");
        assert!(game.contains("claude mcp add alloy -- alloy mcp"), "{game}");

        for command in ["build", "check", "flux", "fmt", "doc <topic>"] {
            assert!(game.contains(&format!("`alloy {command}`")), "{command}");
        }

        // The style article, with its bold part titles as headings.
        assert!(
            game.contains("\n## Style\n\nAlloy code must read as Alloy"),
            "{game}"
        );
        assert!(game.contains("\n### File kinds\n"), "{game}");
        assert!(game.contains("\n### Syntax\n"), "{game}");
        assert!(game.contains("\n### Layout\n"), "{game}");
        assert!(
            game.contains("const origin = new Vector3(0, 10, 0)"),
            "{game}"
        );
        assert!(!game.contains("**Writing Alloy"), "{game}");

        for slot in ["{layout}", "{commands}", "{style}"] {
            assert!(!game.contains(slot), "{slot} is left in the guide");
        }

        let package = agent_guide(&answers(
            Kind::Package,
            Manager::None,
            Runner::None,
            "temper",
        ));

        assert!(!package.contains("[mount]"), "{package}");
        assert!(!package.contains("embr"), "{package}");
        assert!(package.contains("No runner runs them"), "{package}");
    }

    /// A preset file is named by its file name and holds the two
    /// tables. A file that holds another table, or a value the reader
    /// refuses, is not a preset.
    #[test]
    fn a_preset_file_holds_the_two_tables_alone() {
        let dir = std::env::temp_dir().join(format!("alloy-presets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the folder");

        std::fs::write(dir.join("house.toml"), "[fmt]\ncolumn_width = 72\n").expect("the file");
        std::fs::write(dir.join("wide.toml"), "[build]\nout = \"dist\"\n").expect("the file");
        std::fs::write(dir.join("bad.toml"), "[fmt]\nquote_style = \"nope\"\n").expect("the file");
        std::fs::write(dir.join("notes.md"), "[fmt]\n").expect("the file");
        // A file that takes a built-in name replaces it.
        std::fs::write(dir.join("temper.toml"), "[fmt]\ncolumn_width = 60\n").expect("the file");

        let found = presets_in(&dir);
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["house", "temper"], "{names:?}");
        assert_eq!(found[0].toml, "[fmt]\ncolumn_width = 72\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The list is the three built in, then the project's own. A file
    /// that takes a built-in name replaces that preset in place, so
    /// `temper` stays the second entry the wizard preselects.
    #[test]
    fn a_project_preset_joins_the_built_in_three() {
        let root = std::env::temp_dir().join(format!("alloy-preset-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(project_preset_dir(&root)).expect("the folder");
        std::fs::write(
            project_preset_dir(&root).join("house.toml"),
            "[fmt]\ncolumn_width = 72\n",
        )
        .expect("the file");
        std::fs::write(
            project_preset_dir(&root).join("temper.toml"),
            "[fmt]\ncolumn_width = 60\n",
        )
        .expect("the file");

        let list = presets(&root);
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();

        assert_eq!(
            names,
            vec!["anneal", "temper", "forge", "house"],
            "{names:?}"
        );
        assert_eq!(list[1].toml, "[fmt]\ncolumn_width = 60\n");

        let _ = std::fs::remove_dir_all(&root);
    }
}
