//! Import attributes: `import x from "./file" with { type = "text" }`.
//! The build writes a module for the file as its type reads it, and
//! the import requires that module. A `declare module` of a `.d.aly`
//! adds a type of the project.

use std::fs;
use std::path::{Path, PathBuf};

use alloy::config::Config;

const SYNTAX: &str = "AlloyExperimentalImportAttributesSyntax = true\n";
const BOTH: &str = "AlloyExperimentalImportAttributesSyntax = true\nAlloyExperimentalImportAttributesAnalysis = true\n";

/// A project in the temp directory: `alloy.toml` with `fflags`, and
/// each file of `files` under the root.
fn project(name: &str, fflags: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-attrs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("alloy.toml"),
        format!("[build]\nin = \"src\"\nout = \"build\"\n\n[fflags]\n{fflags}"),
    )
    .unwrap();

    for (path, bytes) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    dir
}

fn build(dir: &Path) -> alloy::build::Report {
    let config = Config::load(&dir.join("alloy.toml")).unwrap();

    alloy::build::run_project(dir, &config).unwrap()
}

fn flux(dir: &Path) -> alloy::build::Report {
    let config = Config::load(&dir.join("alloy.toml")).unwrap();

    alloy::build::flux_project(dir, &config).unwrap()
}

/// Each report of a build: the source, the text under its span, and
/// the message.
fn reports(dir: &Path, report: &alloy::build::Report) -> Vec<(String, String, String)> {
    report
        .diagnostics
        .iter()
        .map(|(rel, d)| {
            let source = fs::read_to_string(dir.join("src").join(rel)).unwrap();

            (
                rel.to_string_lossy().into_owned(),
                source[d.start as usize..d.end as usize].to_string(),
                d.message.clone(),
            )
        })
        .collect()
}

fn read(dir: &Path, path: &str) -> String {
    fs::read_to_string(dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn a_text_import_requires_a_long_string_module() {
    let main = "import readme from \"./ui/README.md\" with { type = \"text\" }\nlocal same = import(\"./ui/README.md\", { with = { type = \"text\" } })\nprint(readme, same)\n";
    let dir = project(
        "text",
        BOTH,
        &[
            ("src/main.aly", main.as_bytes()),
            // A byte order mark and `\r\n` line ends leave the text.
            (
                "src/ui/README.md",
                b"\xef\xbb\xbf## 1.4\r\n- The shop sells pets.\r\n",
            ),
        ],
    );
    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(report.data, [PathBuf::from("ui/README.luau")]);
    assert_eq!(
        read(&dir, "build/ui/README.luau"),
        "return [==[\n## 1.4\n- The shop sells pets.\n]==]\n"
    );

    let out = read(&dir, "build/main.luau");
    assert_eq!(out.lines().count(), main.lines().count(), "{out}");
    assert!(
        out.starts_with("local readme = require(\"./ui/README\")\n"),
        "{out}"
    );
    assert!(
        out.contains("local same = require(\"./ui/README\")\n"),
        "{out}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_bytes_import_requires_a_base64_module() {
    let dir = project(
        "bytes",
        BOTH,
        &[
            (
                "src/ui/main.aly",
                b"import font from \"../assets/font.bin\" with { type = \"bytes\" }\nprint(buffer.len(font))\n",
            ),
            ("src/assets/font.bin", b"\x00\xff\xfe\x01"),
        ],
    );
    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(
        read(&dir, "build/assets/font.luau"),
        "local __alloy = require(\"../alloy\")\nreturn __alloy.from_base64(\"AP/+AQ==\")\n"
    );
    assert!(
        read(&dir, "build/ui/main.luau").starts_with("local font = require(\"../assets/font\")\n")
    );

    let _ = fs::remove_dir_all(&dir);
}

/// `json` and `toml` name the data imports. The clause says what the
/// extension says, so the output is the output with no clause. A file
/// of another extension reads as the type the clause names.
#[test]
fn a_data_import_with_a_clause_builds_as_with_none() {
    let files = |clause: &str| {
        format!(
            "import limits from \"./limits.json\"{clause}\nimport {{ max }} from \"./limits.json\"{clause}\nprint(limits, max)\n"
        )
    };
    let json = b"{\"max\": 12}\n";
    let with = project(
        "data-with",
        BOTH,
        &[
            (
                "src/main.aly",
                files(" with { type = \"json\" }").as_bytes(),
            ),
            ("src/limits.json", json),
        ],
    );
    let without = project(
        "data-without",
        "",
        &[
            ("src/main.aly", files("").as_bytes()),
            ("src/limits.json", json),
        ],
    );

    for dir in [&with, &without] {
        let report = build(dir);
        assert!(report.is_clean(), "{:?}", report.diagnostics);
    }

    assert_eq!(
        read(&with, "build/main.luau"),
        read(&without, "build/main.luau")
    );
    assert_eq!(
        read(&with, "build/limits.luau"),
        read(&without, "build/limits.luau")
    );

    let other = project(
        "data-other",
        BOTH,
        &[
            (
                "src/main.aly",
                b"import { max } from \"./limits.conf\" with { type = \"toml\" }\nprint(max)\n",
            ),
            ("src/limits.conf", b"max = 12\n"),
        ],
    );
    let report = build(&other);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(
        read(&other, "build/limits.luau"),
        "return {\n    max = 12,\n}\n"
    );
    assert_eq!(
        read(&other, "build/main.luau"),
        "local _m1 = require(\"./limits\") local max = _m1.max\nprint(max) return nil\n"
    );

    for dir in [with, without, other] {
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
fn an_inline_import_writes_the_value_in_place() {
    let main = "import inline greeting from \"../greeting.txt\" with { type = \"text\" }\nimport inline icon from \"./icon.bin\" with { type = \"bytes\" }\nimport inline { max } from \"./limits.conf\" with { type = \"json\" }\nprint(greeting, icon, max)\n";
    let dir = project(
        "inline",
        BOTH,
        &[
            ("src/main.aly", main.as_bytes()),
            ("greeting.txt", b"hi \"there\"\r\nbye\n"),
            ("src/icon.bin", b"\x01\x02"),
            ("src/limits.conf", b"{\"max\": 3}"),
        ],
    );
    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    // No module ships for an inline import.
    assert!(report.data.is_empty(), "{:?}", report.data);

    let out = read(&dir, "build/main.luau");
    assert_eq!(out.lines().count(), main.lines().count(), "{out}");

    for want in [
        "local greeting = \"hi \\\"there\\\"\\nbye\\n\"\n",
        "local icon = __alloy.from_base64(\"AQI=\")\n",
        "local max = 3\n",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }

    let _ = fs::remove_dir_all(&dir);
}

const CSV: &str = "--- The rows of a CSV file, each a list of its cells.\nexport function load(text: string, path: string) -> { { string } }\n    local rows: { { string } } = {}\n    for line in text:gmatch(\"[^\\n]+\") do\n        table.insert(rows, line:split(\",\"))\n    end\n    return rows\nend\n";

#[test]
fn a_declared_type_reads_its_file_with_a_decoder() {
    let dir = project(
        "decoder",
        BOTH,
        &[
            (
                "src/types.d.aly",
                b"declare module \"*\" with { type = \"csv\" } from \"./shared/csv\"\ndeclare module \"*.pack\" with { type = \"pack\" } from \"./shared/pack\"\n",
            ),
            ("src/shared/csv.aly", CSV.as_bytes()),
            (
                "src/shared/pack.aly",
                b"export function load(bytes: buffer, path: string) -> number\n    return buffer.len(bytes)\nend\n",
            ),
            (
                "src/data/main.aly",
                b"import prices from \"./prices.csv\" with { type = \"csv\" }\nimport size from \"./a.pack\" with { type = \"pack\" }\nprint(prices[1][1], size)\n",
            ),
            ("src/data/prices.csv", b"sword,10\npet,25\n"),
            ("src/data/a.pack", b"\x01\x02\x03"),
        ],
    );
    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(
        read(&dir, "build/data/prices.luau"),
        "return require(\"../shared/csv\").load([==[\nsword,10\npet,25\n]==], \"src/data/prices.csv\")\n"
    );
    assert_eq!(
        read(&dir, "build/data/a.luau"),
        "local __alloy = require(\"../alloy\")\nreturn require(\"../shared/pack\").load(__alloy.from_base64(\"AQID\"), \"src/data/a.pack\")\n"
    );
    assert!(
        read(&dir, "build/data/main.luau")
            .starts_with("local prices = require(\"./prices\")\nlocal size = require(\"./a\")\n")
    );
    // The definitions file writes nothing for the declaration.
    assert!(!dir.join("build/types.d.luau").exists());

    let _ = fs::remove_dir_all(&dir);
}

/// A body puts a type on the documents its pattern matches. The module
/// the checker reads holds the document under that type. An import
/// with no clause matches too, since `json` is how a `.json` file
/// reads, and the longest pattern applies.
#[test]
fn a_declared_body_types_the_documents_it_matches() {
    let dir = project(
        "body",
        BOTH,
        &[
            (
                "src/types.d.aly",
                b"type Level = { name: string }\ntype Any = { [string]: any }\n\ndeclare module \"*.json\" with { type = \"json\" }\n    default: Any\nend\n\ndeclare module \"src/levels/*.json\" with { type = \"json\" }\n    default: Level\n    name: string\nend\n",
            ),
            (
                "src/main.aly",
                b"import one from \"./levels/one.json\"\nimport other from \"./other.json\" with { type = \"json\" }\nprint(one, other)\n",
            ),
            ("src/levels/one.json", b"{\"name\": \"one\"}"),
            ("src/other.json", b"{\"k\": 1}"),
        ],
    );
    let report = flux(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);

    let check = |path: &str| {
        report
            .dep_artifacts
            .iter()
            .find(|(p, _)| p.ends_with(path))
            .map(|(_, text)| text.clone())
            .unwrap_or_else(|| panic!("no check module {path}"))
    };
    assert_eq!(
        check("build/levels/one.luau"),
        "local document: (Level) & { name: string } = {\n    name = \"one\",\n}\nreturn document\n"
    );
    assert_eq!(
        check("build/other.luau"),
        "local document: Any = {\n    k = 1,\n}\nreturn document\n"
    );

    // The definitions keep their lines, and the declaration is blank.
    let types = report
        .checks
        .iter()
        .find(|c| c.rel.ends_with("types.d.aly"))
        .unwrap();
    assert_eq!(
        types.check.lines().count(),
        types.source.lines().count(),
        "{}",
        types.check
    );
    assert!(!types.check.contains("module"), "{}", types.check);

    // The module that ships is the plain document.
    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(
        read(&dir, "build/levels/one.luau"),
        "return {\n    name = \"one\",\n}\n"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn each_import_report_is_under_the_span_that_caused_it() {
    let main = [
        "import readme from \"./README.md\"",
        "import font from \"./font.bin\"",
        "import rows from \"./rows.csv\" with { type = \"csv\" }",
        "import a from \"./README.md\" with { kind = \"text\" }",
        "import b from \"./limits.toml\" with { type = \"json\" }",
        "import { c } from \"./README.md\" with { type = \"text\" }",
        "import * as d from \"./font.bin\" with { type = \"bytes\" }",
        "import e from \"./gun\" with { type = \"text\" }",
        "import f from \"./font.bin\" with { type = \"text\" }",
        "import g from \"./gone.md\" with { type = \"text\" }",
        "import h from \"./twin.md\" with { type = \"text\" }",
        "import i from \"./README.md\" with { type = \"text\", lazy = true }",
        "print(readme, font, rows, a, b, c, d, e, f, g, h, i)",
        "",
    ]
    .join("\n");
    let dir = project(
        "errors",
        BOTH,
        &[
            ("src/main.aly", main.as_bytes()),
            ("src/README.md", b"# hi\n"),
            ("src/font.bin", b"ab\xff\x00"),
            ("src/rows.csv", b"a,b\n"),
            ("src/limits.toml", b"max = 1\n"),
            ("src/gun.aly", b"export const damage = 1\n"),
            ("src/twin.md", b"twin\n"),
            ("src/twin.aly", b"export const x = 1\n"),
        ],
    );
    let report = build(&dir);
    let got = reports(&dir, &report);
    let want: &[(&str, &str)] = &[
        (
            "\"./README.md\"",
            "\"./README.md\" is no module. Import it with with { type = \"text\" }",
        ),
        (
            "\"./font.bin\"",
            "\"./font.bin\" is no module. Import it with with { type = \"bytes\" }",
        ),
        (
            "\"csv\"",
            "no import type \"csv\"; declare it in a .d.aly: declare module \"*\" with { type = \"csv\" } from \"<decoder>\"",
        ),
        ("{ kind = \"text\" }", "with takes one key, type"),
        (
            "\"json\"",
            "type = \"json\" reads JSON, and limits.toml is TOML",
        ),
        (
            "{ c }",
            "a text import gives one value; bind it with a bare name",
        ),
        (
            "* as d",
            "a bytes import gives one value; bind it with a bare name",
        ),
        (
            "\"./gun\"",
            "\"./gun\" is an Alloy module; an import type reads a file",
        ),
        (
            "\"./font.bin\"",
            "font.bin is not UTF-8 at byte 2; import it with with { type = \"bytes\" }",
        ),
        (
            "\"./gone.md\"",
            "\"./gone.md\" names no file; an import type reads a file",
        ),
        (
            "\"./twin.md\"",
            "data file src/twin.md and src/twin.aly both build src/twin.luau; rename one",
        ),
        (
            "{ type = \"text\", lazy = true }",
            "with takes one key, type",
        ),
    ];
    let got: Vec<(&str, &str)> = got
        .iter()
        .filter(|(rel, ..)| rel == "main.aly")
        .map(|(_, under, message)| (under.as_str(), message.as_str()))
        .collect();
    assert_eq!(got, want);

    let _ = fs::remove_dir_all(&dir);
}

/// A file builds to one module, so the second import that reads it as
/// another type reports, and names the first.
#[test]
fn two_types_on_one_file_report_at_the_second_import() {
    let dir = project(
        "twice",
        BOTH,
        &[
            (
                "src/ui/help.aly",
                b"\n\nimport notes from \"../notes.bin\" with { type = \"text\" }\nprint(notes)\n",
            ),
            (
                "src/zmain.aly",
                b"import notes from \"./notes.bin\" with { type = \"bytes\" }\nprint(notes)\n",
            ),
            ("src/notes.bin", b"plain\n"),
        ],
    );
    let report = build(&dir);
    assert_eq!(
        reports(&dir, &report),
        [(
            "zmain.aly".to_string(),
            "\"./notes.bin\"".to_string(),
            "notes.bin is read as text by ui/help.aly:3 and as bytes here; a file builds to one module"
                .to_string()
        )]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn each_declaration_report_is_on_the_declaration() {
    let types = [
        "declare module \"*/*\" with { type = \"csv\" } from \"./csv\"",
        "declare module \"*\" with { type = \"text\" } from \"./csv\"",
        "declare module \"*\" with { type = \"none\" } from \"./none\"",
        "declare module \"*\" with { type = \"num\" } from \"./num\"",
        "declare module \"*.x\" with { type = \"csv\" }",
        "    default: string",
        "end",
        "declare module \"*.csv\" with { type = \"csv\" } from \"./csv\"",
        "declare module \"a*csv\" with { type = \"csv\" } from \"./csv\"",
        "declare module \"*\" with { type = \"gone\" } from \"./gone\"",
        "",
    ]
    .join("\n");
    let dir = project(
        "declare",
        BOTH,
        &[
            ("src/types.d.aly", types.as_bytes()),
            ("src/csv.aly", CSV.as_bytes()),
            ("src/none.aly", b"export const x = 1\n"),
            (
                "src/num.aly",
                b"export function load(n: number) -> number\n    return n\nend\n",
            ),
        ],
    );
    let report = build(&dir);
    let got = reports(&dir, &report);
    let messages: Vec<&str> = got.iter().map(|(_, _, m)| m.as_str()).collect();
    assert_eq!(
        messages,
        [
            "`declare module` takes a pattern with one `*` at most, and \"*/*\" holds 2",
            "`declare module` cannot give a decoder to \"text\", a built-in type; name a type of your own",
            "`declare module` needs a decoder that exports `load`, and \"./none\" exports none",
            "`declare module` reads a file as `string` or `buffer`, and the first parameter of `load` in \"./num\" is `number`",
            "`declare module` with a body types a `json` or `toml` file, and \"csv\" is neither; a type of your own takes `from \"<decoder>\"`",
            "`declare module` \"a*csv\" and \"*.csv\" at src/types.d.aly:8 both match one file as \"csv\", and the patterns have one length; make one pattern longer",
            "`declare module` reads a file with a decoder, and \"./gone\" names no file",
        ]
    );
    assert_eq!(got[0].1, "declare module \"*/*\" with { type = \"csv\" }");
    assert!(got.iter().all(|(rel, ..)| rel == "types.d.aly"));

    let _ = fs::remove_dir_all(&dir);
}

/// With the syntax flag off the clause reports, and nothing else
/// changes: an import of a file that is no module says what it said.
#[test]
fn the_clause_reports_with_the_flag_off() {
    let dir = project(
        "off",
        "",
        &[
            (
                "src/main.aly",
                b"import readme from \"./README.md\" with { type = \"text\" }\nprint(readme)\n",
            ),
            ("src/README.md", b"# hi\n"),
            (
                "src/types.d.aly",
                b"declare module \"*\" with { type = \"csv\" } from \"./csv\"\n",
            ),
        ],
    );
    let report = build(&dir);
    assert_eq!(
        reports(&dir, &report),
        [
            (
                "main.aly".to_string(),
                "with".to_string(),
                "`with` on an import is not final; set `AlloyExperimentalImportAttributesSyntax = true` under `[fflags]` in alloy.toml to use it".to_string()
            ),
            (
                "types.d.aly".to_string(),
                "declare module \"*\" with { type = \"csv\" }".to_string(),
                "`declare module` is not final; set `AlloyExperimentalImportAttributesSyntax = true` under `[fflags]` in alloy.toml to use it".to_string()
            ),
        ]
    );

    let plain = project(
        "off-plain",
        "",
        &[
            (
                "src/main.aly",
                b"import readme from \"./README.md\"\nprint(readme)\n",
            ),
            ("src/README.md", b"# hi\n"),
        ],
    );
    let report = build(&plain);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(
        read(&plain, "build/main.luau"),
        "local readme = require(\"./README.md\")\nprint(readme) return nil\n"
    );

    for dir in [dir, plain] {
        let _ = fs::remove_dir_all(dir);
    }
}

/// With the syntax flag alone the import runs, and the checker reads
/// its value as `any`. A declared body types no document.
#[test]
fn the_check_artifact_reads_any_with_the_analysis_flag_off() {
    let dir = project(
        "syntax-only",
        SYNTAX,
        &[
            (
                "src/main.aly",
                b"import readme from \"./README.md\" with { type = \"text\" }\nimport one from \"./one.json\"\nprint(readme, one)\n",
            ),
            ("src/README.md", b"# hi\n"),
            ("src/one.json", b"{\"name\": \"one\"}"),
            (
                "src/types.d.aly",
                b"type Level = { name: string }\ndeclare module \"*.json\" with { type = \"json\" }\n    default: Level\nend\n",
            ),
        ],
    );
    let report = flux(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);

    let main = report
        .checks
        .iter()
        .find(|c| c.rel.ends_with("main.aly"))
        .unwrap();
    assert!(
        main.check
            .contains("local readme = (require(\"./README\") :: any)\n"),
        "{}",
        main.check
    );
    // The checker reads the module of the text, and the document
    // carries no declared type.
    let modules: Vec<&str> = report
        .dep_artifacts
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(modules, ["return [==[\n# hi\n]==]\n"]);

    let report = build(&dir);
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert!(read(&dir, "build/main.luau").starts_with("local readme = require(\"./README\")\n"));

    let _ = fs::remove_dir_all(&dir);
}

/// `alloy test` writes the module of each typed import beside the
/// modules of the sources. The spec requires it there.
#[test]
fn a_test_run_writes_the_module_of_each_typed_import() {
    let dir = project(
        "specs",
        BOTH,
        &[
            (
                "src/types.d.aly",
                b"declare module \"*.csv\" with { type = \"csv\" } from \"./shared/csv\"\n",
            ),
            ("src/shared/csv.aly", CSV.as_bytes()),
            (
                "src/data/notes.aly",
                b"import readme from \"./README.md\" with { type = \"text\" }\nimport font from \"./font.bin\" with { type = \"bytes\" }\nimport prices from \"./prices.csv\" with { type = \"csv\" }\n\n@test\nfunction the_imports_read_their_files()\n    $assert_eq(#readme, 5)\n    $assert_eq(buffer.len(font), 2)\n    $assert_eq(prices[1][1], \"sword\")\nend\n",
            ),
            ("src/data/README.md", b"# hi\n"),
            ("src/data/font.bin", b"\x01\x02"),
            ("src/data/prices.csv", b"sword,10\n"),
        ],
    );
    let config = Config::load(&dir.join("alloy.toml")).unwrap();
    let report = alloy::testbuild::run(&dir, &config, true).unwrap();
    assert!(report.is_clean(), "{:?}", report.diagnostics);
    assert_eq!(report.tests, 1);

    let modules = alloy::testbuild::modules_dir(&config);
    let module = |path: &str| read(&dir, &modules.join(path).to_string_lossy());
    assert_eq!(module("data/README.luau"), "return [==[\n# hi\n]==]\n");
    assert_eq!(
        module("data/font.luau"),
        "local __alloy = require(\"../alloy\")\nreturn __alloy.from_base64(\"AQI=\")\n"
    );
    assert_eq!(
        module("data/prices.luau"),
        "return require(\"../shared/csv\").load([==[\nsword,10\n]==], \"src/data/prices.csv\")\n"
    );

    // The spec requires each module by its stem, under the modules.
    let spec = read(
        &dir,
        &config
            .test
            .out
            .join("data/notes.spec.luau")
            .to_string_lossy(),
    );

    for stem in ["README", "font", "prices"] {
        assert!(
            spec.contains(&format!("require(\"../.modules/data/{stem}\")")),
            "{stem}\n{spec}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}
