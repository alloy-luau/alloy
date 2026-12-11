//! The std modules that need a host: `@alloy/std/fs`, `process`, `io`
//! and `system`. Lune and Lute take them. Roblox and the plain VM
//! refuse the import.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use alloy::config::{Config, Platform, TargetConfig};

fn compile_on(platform: Platform, src: &str) -> alloy::Output {
    let options = alloy::EmitOptions {
        file_name: "main.aly".to_string(),
        target: TargetConfig {
            platform,
            luau: None,
        },
        ..alloy::EmitOptions::default()
    };

    alloy::compile_with(src, &options).unwrap()
}

/// Each `TargetError` of a source on a platform: the text it sits on,
/// and its message.
fn target_errors(platform: Platform, src: &str) -> Vec<(String, String)> {
    compile_on(platform, src)
        .diagnostics
        .iter()
        .filter(|d| alloy::docs::kind_for(&d.message) == "TargetError")
        .map(|d| {
            (
                src[d.start as usize..d.end as usize].to_string(),
                d.message.clone(),
            )
        })
        .collect()
}

const IMPORTS: &str = "import { Fs, File as Stream, type FileInfo } from \"@alloy/std/fs\"\nimport * as process from \"@alloy/std/process\"\nimport { Stdio, HashMap } from \"@alloy/std\"\n\nlocal function show(f: Stream, info: FileInfo)\n    print(f.path, info.size)\nend\n\nprint(Fs.exists(\"a\"), process.Process.cwd(), Stdio, new HashMap(), show)\n";

/// On Lune and Lute an import of a host module requires the file of
/// the runtime that holds it. The import binds each name as a local or
/// a type. A core name of the same import still reads through the
/// runtime.
#[test]
fn an_import_of_a_host_module_requires_it_where_there_is_a_host() {
    let host = alloy::runtime::host_require(&alloy::EmitOptions::default().std_require);

    for platform in [Platform::Lune, Platform::Lute] {
        let out = compile_on(platform, IMPORTS);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        let lines: Vec<&str> = out.ship.lines().collect();
        let head = format!("local _m1 = require(\"{host}\")");
        assert!(
            lines[0].ends_with(&format!(
                "{head} local Fs = _m1.Fs type Stream = _m1.File type FileInfo = _m1.FileInfo"
            )),
            "{}",
            lines[0]
        );
        assert_eq!(lines[1], format!("local process = require(\"{host}\")"));
        assert_eq!(
            lines[2],
            format!("local _m2 = require(\"{host}\") local Stdio = _m2.Stdio")
        );
        assert!(
            out.ship.contains(
                "print(Fs.exists(\"a\"), process.Process.cwd(), Stdio, __alloy.HashMap.new(), show)"
            ),
            "{}",
            out.ship
        );
    }
}

/// Roblox and the plain VM have no host. An import of a host module is
/// a `TargetError` on its path, and through the facade on the name. The
/// message names the platforms that have the module.
#[test]
fn a_host_module_is_a_target_error_where_there_is_no_host() {
    for platform in [Platform::Roblox, Platform::Luau] {
        let rest = format!(
            "needs the lune or lute platform, and [target] platform is \"{}\"",
            platform.name()
        );

        assert_eq!(
            target_errors(platform, IMPORTS),
            [
                (
                    "\"@alloy/std/fs\"".to_string(),
                    format!("@alloy/std/fs {rest}")
                ),
                (
                    "\"@alloy/std/process\"".to_string(),
                    format!("@alloy/std/process {rest}")
                ),
                ("Stdio".to_string(), format!("Stdio {rest}")),
            ],
            "{platform:?}"
        );

        for module in ["io", "system"] {
            let src = format!("import * as m from \"@alloy/std/{module}\"\nprint(m)\n");
            let found = target_errors(platform, &src);

            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0].1, format!("@alloy/std/{module} {rest}"));
        }
    }
}

/// A name of a host module is a local of its import and no global. A
/// file with no such import keeps its own `File` and `System`, on every
/// platform, and the output reads them as it did.
#[test]
fn a_host_name_is_no_global() {
    let src = "local File = { path = \"a\" }\nlocal System = 1\ntype Process = number\nlocal p: Process = System\nprint(File.path, p)\n";

    for platform in Platform::ALL {
        let out = compile_on(platform, src);

        assert!(
            out.diagnostics.is_empty(),
            "{platform:?} {:?}",
            out.diagnostics
        );
        assert!(!out.ship.contains("__alloy"), "{platform:?} {}", out.ship);
        assert!(!out.ship.contains("std/host"), "{platform:?} {}", out.ship);
    }

    for name in ["Fs", "File", "Process", "Stdio", "System", "IoError"] {
        assert!(!alloy::desugar::AMBIENT.contains(&name), "{name}");
        assert!(!alloy::desugar::AMBIENT_TYPES.contains(&name), "{name}");
        assert!(!alloy::std_names::is_std_name(name), "{name}");
        assert!(alloy::std_names::host_module_of(name).is_some(), "{name}");
    }
}

fn project(name: &str, platform: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alloy-std-host-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("alloy.toml"),
        format!("[build]\nin = \"src\"\nout = \"build\"\n\n[target]\nplatform = \"{platform}\"\n"),
    )
    .unwrap();

    dir
}

/// A build writes the host module and the calls of its own platform. A
/// change of platform swaps the calls, and a platform with no host
/// takes neither file.
#[test]
fn a_build_writes_the_host_modules_of_its_platform() {
    let dir = project("build", "lune");
    fs::write(dir.join("src/main.aly"), "print(1)\n").unwrap();
    let build = |platform: &str| {
        fs::write(
            dir.join("alloy.toml"),
            format!(
                "[build]\nin = \"src\"\nout = \"build\"\n\n[target]\nplatform = \"{platform}\"\n"
            ),
        )
        .unwrap();
        let config = Config::load(&dir.join("alloy.toml")).unwrap();
        let report = alloy::build::run_project(&dir, &config).unwrap();
        assert!(report.is_clean(), "{report:?}");

        fs::read_to_string(dir.join("build/alloy/std/backend.luau")).ok()
    };

    let lune = build("lune").expect("the calls of Lune");
    assert!(lune.contains("require(\"@lune/fs\")") && !lune.contains("@lute/"));
    assert!(dir.join("build/alloy/std/host.luau").is_file());
    assert!(!dir.join("build/alloy/std/backend_lune.luau").exists());

    let lute = build("lute").expect("the calls of Lute");
    assert!(lute.contains("require(\"@lute/fs\")") && !lute.contains("require(\"@lune/"));

    for platform in ["luau", "roblox"] {
        assert!(build(platform).is_none(), "{platform}");
        assert!(
            !dir.join("build/alloy/std/host.luau").exists(),
            "{platform}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

/// The test build holds the host modules of a platform that has a
/// host, so a suite on the Lune or the Lute backend of lest loads a
/// test that reaches one.
#[test]
fn the_test_build_holds_the_host_modules() {
    for (platform, held) in [("lune", true), ("lute", true), ("luau", false)] {
        let dir = project(&format!("test-{platform}"), platform);
        fs::write(
            dir.join("src/main.aly"),
            "@test\nfunction adds()\n    assert(1 + 1 == 2)\nend\n",
        )
        .unwrap();
        let config = Config::load(&dir.join("alloy.toml")).unwrap();
        alloy::testbuild::run(&dir, &config, true).unwrap();
        let std = dir
            .join(alloy::testbuild::modules_dir(&config))
            .join("alloy/std");

        assert!(std.join("core.luau").is_file(), "{platform}");
        assert_eq!(std.join("host.luau").is_file(), held, "{platform}");
        assert_eq!(std.join("backend.luau").is_file(), held, "{platform}");
        let _ = fs::remove_dir_all(&dir);
    }
}

/// The calls of a runtime that keeps its files in a table. `move` and
/// the standard error stand for a call a runtime does not have.
const MEMORY_BACKEND: &str = r#"
local files = {}
local backend = { name = "test", os = "linux", arch = "x86_64" }
function backend.message(problem) return tostring(problem) end
function backend.read_file(path)
	if files[path] == nil then error(`Error opening file {path}: no such file or directory`, 0) end
	return files[path]
end
function backend.write_file(path, text) files[path] = text end
function backend.append_file(path, text) files[path] = (files[path] or "") .. text end
function backend.kind(path) return if files[path] then "file" else nil end
function backend.list() local names = {} for name in files do table.insert(names, name) end return names end
function backend.make_dir() end
function backend.remove(path) backend.read_file(path) files[path] = nil end
function backend.copy(from, to) files[to] = backend.read_file(from) end
function backend.move() error("unsupported: the test runtime has no move", 0) end
function backend.info(path) return { kind = "file", size = #backend.read_file(path), modified = 5 } end
function backend.args() return { "one", "two" } end
function backend.env(name) return if name == "SET" then "yes" else nil end
function backend.set_env() end
function backend.cwd() return "/work" end
function backend.exit(code) error(`exit {code}`, 0) end
function backend.run(program, args)
	if program ~= "echo" then error("Failed to spawn process: no such file or directory", 0) end
	return { ok = true, code = 0, stdout = table.concat(args, " ") .. "\n", stderr = "" }
end
function backend.write_out() end
function backend.write_err() error("unsupported: the test runtime has no standard error", 0) end
local input = { "first\n", "second\r\n", "last" }
function backend.read_line() return table.remove(input, 1) end
function backend.read_all() return table.concat(input) end
return backend
"#;

/// What `host.luau` does over the calls of a runtime: a raise becomes an
/// Err with a kind, and the stream reads, writes and closes.
const HOST_CHECK: &str = r#"
local host = ...
local Fs, Process, Stdio, System = host.Fs, host.Process, host.Stdio, host.System
local function ok(result) assert(result.tag == "Ok", tostring(result._1)) return result._1 end
local function kind(result) assert(result.tag == "Err", "an Err") return result._1.kind end

ok(Fs.write("b.txt", "one\ntwo\r\n\nlast"))
ok(Fs.append("b.txt", "!"))
assert(ok(Fs.read("b.txt")) == "one\ntwo\r\n\nlast!")
assert(buffer.tostring(ok(Fs.read_buffer("b.txt"))) == "one\ntwo\r\n\nlast!")
ok(Fs.write("a.bin", buffer.fromstring("\0\1")))
assert(#ok(Fs.read("a.bin")) == 2)
assert(table.concat(ok(Fs.list(".")), ",") == "a.bin,b.txt", "the names sort")
assert(Fs.exists("b.txt") and Fs.is_file("b.txt") and not Fs.is_dir("b.txt") and not Fs.exists("c"))
assert(ok(Fs.info("b.txt")).size == 15 and table.isfrozen(ok(Fs.info("b.txt"))))

-- A stream reads a count of bytes, a line, each line, and the rest.
local file = ok(Fs.open("b.txt"))
assert(file.path == "b.txt" and file.mode == "r")
assert(file:read(2) == "on" and file:read_line() == "e")
local lines = {}
for line in file:lines() do table.insert(lines, `[{line}]`) end
assert(table.concat(lines) == "[two][][last!]", table.concat(lines))
assert(file:read_line() == nil and file:read() == nil and file:read_all() == "")
assert(kind(file:write("x")) == "Other", "a stream that reads takes no write")
ok(file:close())

local whole = ok(Fs.open("b.txt"))
assert(whole:read_all() == "one\ntwo\r\n\nlast!" and whole:read_all() == "")

-- A stream that writes keeps its text until a flush or a close.
local out = ok(Fs.open("b.txt", "w"))
assert(ok(Fs.read("b.txt")) == "", "`w` starts the file over")
ok(out:write("x")) ok(out:write(buffer.fromstring("y")))
assert(ok(Fs.read("b.txt")) == "" and out:read() == nil)
ok(out:flush())
assert(ok(Fs.read("b.txt")) == "xy")
ok(out:write(string.rep("z", 70000)))
assert(#ok(Fs.read("b.txt")) == 70002, "64 KiB flush on their own")
ok(out:write("!")) ok(out:close()) ok(out:close())
assert(kind(out:write("late")) == "Closed")
local more = ok(Fs.open("b.txt", "a"))
ok(more:write("?")) ok(more:close())
assert(string.sub(ok(Fs.read("b.txt")), -2) == "!?")

-- A raise of the runtime is an Err that names its kind and its path.
local missing = Fs.read("none.txt")
assert(kind(missing) == "NotFound" and missing._1.path == "none.txt")
assert(tostring(missing._1) == "Error opening file none.txt: no such file or directory")
assert(table.isfrozen(missing._1))
assert(kind(Fs.open("none.txt")) == "NotFound" and kind(Fs.remove("none.txt")) == "NotFound")
local moved = Fs.move("b.txt", "c.txt")
assert(kind(moved) == "Unsupported" and moved._1.message == "the test runtime has no move")
assert(kind(Stdio.write_error("x")) == "Unsupported")
ok(Stdio.write("x"))
ok(Fs.copy("a.bin", "c.bin")) ok(Fs.remove("c.bin")) ok(Fs.make_dir("d"))

assert(#Process.args == 2 and table.isfrozen(Process.args))
assert(Process.env("SET") == "yes" and Process.env("UNSET") == nil and Process.cwd() == "/work")
assert(ok(Process.run("echo", { "a", "b" })).stdout == "a b\n")
assert(kind(Process.run("nope")) == "NotFound")
assert(not pcall(Process.exit, 3))

assert(Stdio.read_line() == "first" and Stdio.read_line() == "second")
assert(Stdio.read_all() == "last" )
assert(System.os == "linux" and System.arch == "x86_64" and System.host == "test")
return "checked"
"#;

/// `host.luau` over a stand-in for the calls of a runtime. The VM of
/// the test has no files, so the calls keep them in a table.
#[test]
fn the_host_module_turns_a_raise_into_an_err() {
    let lua = mlua::Lua::new();
    let core: mlua::Table = lua
        .load(alloy::runtime::chunk_for(Platform::Luau))
        .eval()
        .unwrap();
    let backend: mlua::Table = lua.load(MEMORY_BACKEND).eval().unwrap();
    let require = lua
        .create_function(move |_, name: String| {
            Ok(match name.as_str() {
                "./backend" => backend.clone(),

                _ => core.clone(),
            })
        })
        .unwrap();
    lua.globals().set("require", require).unwrap();

    let host: mlua::Table = lua.load(alloy::runtime::HOST).eval().unwrap();
    let checked: String = lua.load(HOST_CHECK).call(host).unwrap();

    assert_eq!(checked, "checked");
}

/// A program that uses each host module, as a project writes it.
const PROGRAM: &str = r#"import { Fs } from "@alloy/std/fs"
import { Process } from "@alloy/std/process"
import { Stdio } from "@alloy/std/io"
import { System } from "@alloy/std/system"

local dir = Process.args[1] ?? "work"
local path = `{dir}/deep/notes.txt`

Fs.make_dir(`{dir}/deep`):unwrap()
Fs.write(path, "first\nsecond\n"):unwrap()

local function add(line: string)
    using out = Fs.open(path, "a"):unwrap()
    out:write(line):unwrap()
end

add("third\n")

local file = Fs.open(path):unwrap()

for line in file:lines() do
    print("line", line)
end

file:close():unwrap()
Fs.copy(path, `{dir}/copy.txt`):unwrap()
Fs.move(`{dir}/copy.txt`, `{dir}/moved.txt`):unwrap()
Fs.write(`{dir}/deep/bytes.bin`, buffer.fromstring("\0\1\2")):unwrap()

local info = Fs.info(path):unwrap()
print("info", info.kind, info.size, info.modified > 1_000_000_000)
print("bytes", buffer.len(Fs.read_buffer(`{dir}/deep/bytes.bin`):unwrap()))
print("list", table.concat(Fs.list(dir):unwrap(), " "))
print("kinds", Fs.is_dir(dir), Fs.is_file(path), Fs.exists(`{dir}/none`))

match Fs.read(`{dir}/none.txt`) with
    case Ok(_) then print("missing", "read")
    case Err(e) then print("missing", e.kind, e.path == `{dir}/none.txt`)
end

print("env", Process.env("ALLOY_HOST_TEST"), Process.env("ALLOY_HOST_UNSET"))
print("arg", Process.args[2], #Process.args)
Process.set_env("ALLOY_HOST_SET", "child")

local ran = Process.run("sh", { "-c", "echo out $ALLOY_HOST_SET $EXTRA; echo err >&2; exit 3" }, { env = { EXTRA = "more" } }):unwrap()
print("run", ran.ok, ran.code, (ran.stdout:gsub("\n", "")), (ran.stderr:gsub("\n", "")))
print("echo", (Process.run("echo", { "from", "a", "child" }):unwrap().stdout:gsub("\n", "")))
print("spawn", Process.run("alloy-no-such-program"):is_err())
print("cwd", Process.cwd() == Process.env("PWD"))
print("stdin", Stdio.read_line(), Stdio.read_line(), Stdio.read_all(), Stdio.read_line())
print("host", System.host, System.os ~= "", System.arch ~= "")

-- The task library of Lute has no `cancel`, and a `delete` of a thread
-- still closes it.
local parked = coroutine.create(function()
    coroutine.yield()
end)
coroutine.resume(parked)
delete parked
print("cancel", coroutine.status(parked))
Stdio.write("to out\n"):unwrap()
Stdio.write_error("to err\n"):unwrap()
Fs.remove(dir):unwrap()
print("removed", Fs.exists(dir))
Process.exit(7)
"#;

/// The lines `PROGRAM` prints on a runtime.
fn expected(host: &str) -> String {
    format!(
        "line\tfirst\nline\tsecond\nline\tthird\ninfo\tfile\t19\ttrue\nbytes\t3\nlist\tdeep moved.txt\nkinds\ttrue\ttrue\tfalse\nmissing\tNotFound\ttrue\nenv\tset\tnil\narg\tsecond\t2\nrun\tfalse\t3\tout child more\terr\necho\tfrom a child\nspawn\ttrue\ncwd\ttrue\nstdin\tone\ttwo\tthree\nfour\tnil\nhost\t{host}\ttrue\ttrue\ncancel\tdead\nremoved\tfalse\n"
    )
}

/// The runtime binary of a platform: the path in `ALLOY_LUNE` or
/// `ALLOY_LUTE`, else the name on `PATH`. `None` when it does not run.
fn runtime_binary(platform: Platform) -> Option<String> {
    let name = platform.name();
    let binary = std::env::var(format!("ALLOY_{}", name.to_uppercase())).unwrap_or(name.into());

    Command::new(&binary)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
        .then_some(binary)
}

/// `PROGRAM` built for Lune and for Lute, and run on the runtime itself:
/// one source, the same lines. A machine with neither runtime checks
/// nothing here, and the test says so.
#[test]
fn a_program_runs_on_the_runtime_of_its_platform() {
    use std::io::Write;

    for platform in [Platform::Lune, Platform::Lute] {
        let name = platform.name();
        let Some(binary) = runtime_binary(platform) else {
            eprintln!(
                "skipped: no `{name}` on PATH and no ALLOY_{}",
                name.to_uppercase()
            );

            continue;
        };
        let dir = project(name, name);
        fs::write(dir.join("src/main.aly"), PROGRAM).unwrap();
        let config = Config::load(&dir.join("alloy.toml")).unwrap();
        let report = alloy::build::run_project(&dir, &config).unwrap();
        assert!(report.is_clean(), "{report:?}");

        // `canonicalize` gives a `\\?\` path on Windows. A runtime
        // prints the folder without that prefix.
        let pwd = fs::canonicalize(&dir).unwrap();
        let pwd = pwd.to_string_lossy();
        let pwd = pwd.strip_prefix(r"\\?\").unwrap_or(&pwd);

        let mut child = Command::new(&binary)
            .args(["run", "build/main.luau", "work", "second"])
            .current_dir(&dir)
            .env("ALLOY_HOST_TEST", "set")
            .env("PWD", pwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"one\ntwo\r\nthree\nfour")
            .unwrap();
        let done = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&done.stdout);
        let stderr = String::from_utf8_lossy(&done.stderr);

        // Lute holds the text of `print` until the process ends when a
        // pipe reads it, so the line of `Stdio.write` comes first there.
        assert!(stdout.contains("to out\n"), "{name}: {stdout}");
        let printed = stdout.replacen("to out\n", "", 1);

        // Lune prints its values with a space between, Lute with a tab.
        let lines = |text: &str| text.replace('\t', " ");
        assert_eq!(lines(&printed), lines(&expected(name)), "{name}: {stderr}");
        assert_eq!(stderr, "to err\n", "{name}");
        assert_eq!(done.status.code(), Some(7), "{name}");
        assert!(!dir.join("work").exists(), "{name}");

        let _ = fs::remove_dir_all(&dir);
    }
}
