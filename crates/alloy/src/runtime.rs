//! The runtime, shipped with the compiler: a folder of Luau modules.
//!
//! `init.luau` is the main module. Emitted code requires it, and it
//! requires each module under `std` and exports every name. A module
//! under `std` is a file of its own, so each one has its own budget of
//! locals and its own walk in the checker.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The folder the build writes the runtime to, under the output root.
/// A require of `<out>/alloy` finds the `init.luau` inside it.
pub const DIR: &str = "alloy";

/// The file the runtime was before it became a folder. A build removes
/// it: beside the folder, Luau reads `<out>/alloy` as two modules.
pub const LEGACY_FILE: &str = "alloy.luau";

/// Each module: its path under the runtime folder, and its text. The
/// main module is first. A module comes after each module it requires.
pub const FILES: &[(&str, &str)] = &[
    ("init.luau", include_str!("../std/alloy/init.luau")),
    ("std/core.luau", include_str!("../std/alloy/std/core.luau")),
    (
        "std/signal.luau",
        include_str!("../std/alloy/std/signal.luau"),
    ),
    (
        "std/remote.luau",
        include_str!("../std/alloy/std/remote.luau"),
    ),
    (
        "std/width.luau",
        include_str!("../std/alloy/std/width.luau"),
    ),
    ("std/net.luau", include_str!("../std/alloy/std/net.luau")),
    (
        "std/types.luau",
        include_str!("../std/alloy/std/types.luau"),
    ),
    (
        "std/traits.luau",
        include_str!("../std/alloy/std/traits.luau"),
    ),
    (
        "std/serde.luau",
        include_str!("../std/alloy/std/serde.luau"),
    ),
    (
        "std/roblox.luau",
        include_str!("../std/alloy/std/roblox.luau"),
    ),
];

/// The text of every module under `std`, one after the other, for a
/// reader of the declarations: `export type Future<...>`,
/// `function Future.name(`. No VM loads it; see `chunk`.
pub const SOURCE: &str = concat!(
    include_str!("../std/alloy/std/core.luau"),
    include_str!("../std/alloy/std/signal.luau"),
    include_str!("../std/alloy/std/remote.luau"),
    include_str!("../std/alloy/std/width.luau"),
    include_str!("../std/alloy/std/net.luau"),
    include_str!("../std/alloy/std/types.luau"),
    include_str!("../std/alloy/std/traits.luau"),
    include_str!("../std/alloy/std/serde.luau"),
    include_str!("../std/alloy/std/roblox.luau"),
);

/// The main module on disk, under an output root.
pub fn main_file(out: &Path) -> PathBuf {
    out.join(DIR).join(FILES[0].0)
}

/// Every file of the runtime on disk, under an output root.
pub fn files(out: &Path) -> impl Iterator<Item = (PathBuf, &'static str)> {
    let dir = out.join(DIR);

    FILES.iter().map(move |(rel, text)| (dir.join(rel), *text))
}

/// Whether a path on disk is the runtime of an output root: the folder,
/// or the file of a project written before the runtime was a folder.
pub fn is_runtime(out: &Path, disk: &Path) -> bool {
    disk == out.join(DIR) || disk == out.join(LEGACY_FILE)
}

/// Writes the runtime under an output root. A file that already holds
/// its text stays as it is, so a watcher sees no change.
pub fn write(out: &Path) -> std::io::Result<()> {
    // The file of an older build shadows the folder.
    match std::fs::remove_file(out.join(LEGACY_FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),

        _ => {}
    }

    for (path, text) in files(out) {
        if std::fs::read_to_string(&path).ok().as_deref() == Some(text) {
            continue;
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        std::fs::write(&path, text)?;
    }

    Ok(())
}

/// Where the name a line of the main module exports is declared: the
/// path of the module under the runtime folder, the line there, and
/// the length of that line. The main module holds no declaration of
/// its own, so a reader sent to one of its lines wants the line this
/// gives. `None` for a line that exports no name.
pub fn declaration_of_export(line: usize) -> Option<(&'static str, usize, usize)> {
    let text = FILES[0].1.lines().nth(line)?;
    let (name, module, is_type) = match text.strip_prefix("export type ") {
        // `export type Result<T, E> = core.Result<T, E>`. The last ` = `
        // is the alias: `Future<T, R... = ()>` holds one in a default.
        Some(rest) => {
            let name = rest.split(['<', ' ']).next()?;
            let module = rest.rsplit_once(" = ")?.1.split('.').next()?;

            (name, module, true)
        }

        // `\tResult = core.Result,`
        None => {
            let (name, value) = text.trim().trim_end_matches(',').split_once(" = ")?;
            let (module, member) = value.split_once('.')?;

            (member == name).then_some((name, module, false))?
        }
    };
    let (rel, source) = FILES.iter().find(|(rel, _)| {
        rel.strip_suffix(".luau")
            .and_then(|r| r.strip_prefix("std/"))
            == Some(module)
    })?;
    let ends = |rest: &str, stops: &[char]| rest.starts_with(stops);

    source.lines().enumerate().find_map(|(at, l)| {
        let declares = match is_type {
            true => l
                .strip_prefix("export type ")
                .and_then(|l| l.strip_prefix(name))
                .is_some_and(|rest| ends(rest, &['<', ' '])),

            false => ["function alloy.", "alloy."].iter().any(|head| {
                l.strip_prefix(head)
                    .and_then(|l| l.strip_prefix(name))
                    .is_some_and(|rest| ends(rest, &['<', '(', ' ']))
            }),
        };

        declares.then_some((*rel, at, l.len()))
    })
}

/// The name of a module where no file system holds it: `alloy` for the
/// main module, `alloy/std/net` for `std/net.luau`.
fn module_name(rel: &str) -> String {
    let stem = rel.strip_suffix(".luau").unwrap_or(rel);

    match stem.strip_suffix("init") {
        Some(dir) => format!("{DIR}/{dir}").trim_end_matches('/').to_string(),

        None => format!("{DIR}/{stem}"),
    }
}

/// The text of a module with each require of another module of the
/// runtime written as `<call>("alloy/std/<name>")`.
fn linked(rel: &str, text: &str, call: &str) -> String {
    // A path in `init.luau` starts at the runtime folder. A path in a
    // module under `std` starts at `std`.
    let own = module_name(rel);
    let beside = match rel.rsplit_once('/') {
        Some((dir, _)) => format!("{DIR}/{dir}"),

        None => DIR.to_string(),
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(at) = rest.find("require(\"") {
        let spec_start = at + "require(\"".len();
        let Some(len) = rest[spec_start..].find("\")") else {
            break;
        };
        let spec = &rest[spec_start..spec_start + len];
        let target = match (spec.strip_prefix("@self/"), spec.strip_prefix("./")) {
            (Some(tail), _) => Some(format!("{own}/{tail}")),

            (_, Some(tail)) => Some(format!("{beside}/{tail}")),

            _ => None,
        };

        out.push_str(&rest[..at]);

        match target {
            Some(name) => out.push_str(&format!("{call}(\"{name}\")")),

            None => out.push_str(&rest[at..spec_start + len + 2]),
        }

        rest = &rest[spec_start + len + 2..];
    }

    out.push_str(rest);
    out
}

/// The modules for a checker with no file system, such as the one of
/// the playground: each name, and the text with its requires written by
/// those names. The main module is `alloy`.
pub fn modules() -> Vec<(String, String)> {
    FILES
        .iter()
        .map(|(rel, text)| (module_name(rel), linked(rel, text, "require")))
        .collect()
}

/// The runtime as one chunk, for a VM with no file system: the config
/// reader, the playground, a test. The chunk returns what the main
/// module returns. Each module is a function, so it keeps its own
/// budget of locals, and it runs once, on its first require.
pub fn chunk() -> &'static str {
    static CHUNK: LazyLock<String> = LazyLock::new(|| {
        let mut out = String::from(
            "local __modules, __loaded = {}, {}\n\
             local function __require(name)\n\
             \tlocal module = __loaded[name]\n\
             \tif module == nil then\n\
             \t\tmodule = __modules[name]()\n\
             \t\t__loaded[name] = module\n\
             \tend\n\
             \treturn module\n\
             end\n",
        );

        for (rel, text) in FILES {
            out.push_str(&format!(
                "__modules[\"{}\"] = function()\n{}\nend\n",
                module_name(rel),
                linked(rel, text, "__require")
            ));
        }

        out.push_str(&format!("return __require(\"{DIR}\")\n"));
        out
    });

    &CHUNK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_has_the_name_of_its_path() {
        assert_eq!(module_name("init.luau"), "alloy");
        assert_eq!(module_name("std/net.luau"), "alloy/std/net");
    }

    #[test]
    fn a_linked_module_names_each_module_it_requires() {
        let main = linked(
            "init.luau",
            "local a = require(\"@self/std/core\")\n",
            "__require",
        );
        let leaf = linked("std/net.luau", "local a = require(\"./core\")\n", "require");
        let other = linked("std/net.luau", "require(\"@lest\")", "require");

        assert_eq!(main, "local a = __require(\"alloy/std/core\")\n");
        assert_eq!(leaf, "local a = require(\"alloy/std/core\")\n");
        assert_eq!(other, "require(\"@lest\")");
    }

    #[test]
    fn an_export_of_the_main_module_leads_to_its_declaration() {
        let main = FILES[0].1;
        let line_of = |text: &str| main.lines().position(|l| l == text).expect(text);
        let declared = |text: &str| {
            let (rel, at, len) = declaration_of_export(line_of(text)).expect(text);
            let source = FILES.iter().find(|(r, _)| *r == rel).unwrap().1;
            let line = source.lines().nth(at).unwrap();

            assert_eq!(line.len(), len);

            (rel, line.to_string())
        };

        let (rel, line) = declared("export type Result<T, E> = core.Result<T, E>");
        assert_eq!(rel, "std/core.luau");
        assert!(
            line.starts_with("export type Result<T, E> = ResultOk"),
            "{line}"
        );

        let (rel, line) = declared("export type Future<T, R... = ()> = core.Future<T, R...>");
        assert_eq!(rel, "std/core.luau");
        assert!(line.starts_with("export type Future<"), "{line}");

        let (rel, line) = declared("export type NetResponse = net.NetResponse");
        assert_eq!(rel, "std/net.luau");
        assert_eq!(line, "export type NetResponse = {");

        assert_eq!(
            declared("\tSignal = signal.Signal,"),
            ("std/signal.luau", "alloy.Signal = Signal".to_string())
        );
        assert_eq!(declared("\tfuture = core.future,").0, "std/core.luau");

        // A line that exports nothing.
        assert_eq!(
            declaration_of_export(line_of("return table.freeze({")),
            None
        );
        assert_eq!(declaration_of_export(0), None);
    }

    /// The main module exports each name a module under `std` gives.
    /// A name the main module leaves out exists for a plain require of
    /// that module and is `nil` on `__alloy`.
    #[test]
    fn the_main_module_exports_every_name_of_every_module() {
        let lua = mlua::Lua::new();
        let missing: Vec<String> = lua
            .load(format!(
                "{}\nlocal missing = {{}}\n\
                 local main = __require(\"alloy\")\n\
                 for name, module in __loaded do\n\
                 \tif name ~= \"alloy\" then\n\
                 \t\tfor key in module do\n\
                 \t\t\tif key ~= \"__internal\" and main[key] == nil then\n\
                 \t\t\t\ttable.insert(missing, name .. \".\" .. key)\n\
                 \t\t\tend\n\
                 \t\tend\n\
                 \tend\n\
                 end\n\
                 return missing",
                chunk()
                    .trim_end()
                    .strip_suffix("return __require(\"alloy\")")
                    .unwrap()
            ))
            .eval()
            .unwrap();

        assert!(missing.is_empty(), "the main module leaves out {missing:?}");
    }

    /// The main module exports each type a module under `std` exports.
    #[test]
    fn the_main_module_exports_every_type_of_every_module() {
        let main = FILES[0].1;

        for line in SOURCE.lines() {
            let Some(rest) = line.strip_prefix("export type ") else {
                continue;
            };
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();

            assert!(
                main.lines().any(|l| l
                    .strip_prefix("export type ")
                    .and_then(|l| l.strip_prefix(name.as_str()))
                    .is_some_and(|l| l.starts_with(['<', ' ']))),
                "the main module exports no type `{name}`"
            );
        }
    }
}
