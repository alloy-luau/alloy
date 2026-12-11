//! Import types: how an import with a `with` clause reads its file.
//!
//! `import notes from "./notes.md" with { type = "text" }` names a
//! built-in type, see [`crate::data::Read`]. A `declare module` of a
//! `.d.aly` adds a type of the project.
//!
//! This module reads those declarations and picks the one that applies
//! to a file. It writes the module the build makes of the file. It
//! says what is wrong with an import before the emit writes a
//! `require`.

use std::path::{Path, PathBuf};

use crate::data::{Format, Read};

/// One `declare module` of a `.d.aly`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// The `.d.aly` that holds the declaration.
    pub file: PathBuf,
    /// The byte range of the declaration in that file.
    pub start: u32,
    pub end: u32,
    /// The pattern, matched against the path of a file from the root.
    pub pattern: String,
    /// The import type the clause names.
    pub ty: String,
    /// `from "<module>"`: the module whose `load` reads the file.
    pub decoder: Option<Decoder>,
    /// The members of a body, each with the text of its type.
    pub members: Vec<(String, String)>,
    /// Why the declaration applies to no import. The compile of the
    /// `.d.aly` reports it on the declaration.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoder {
    /// The spec as the declaration writes it.
    pub spec: String,
    /// The file the spec names.
    pub module: Option<PathBuf>,
    /// How `load` takes the file: `Text` for a `string` parameter and
    /// `Bytes` for a `buffer`.
    pub read: Read,
}

/// What the compiler knows of one import with a `with` clause, by the
/// spec and the type the source writes.
#[derive(Debug, Clone, PartialEq)]
pub struct FileImport {
    pub spec: String,
    pub ty: String,
    /// The file the spec names, when one is there.
    pub file: Option<PathBuf>,
    /// How the import reads the file.
    pub read: Option<Read>,
    /// The declaration that applies.
    pub declared: Option<Declared>,
    /// What is wrong with the import, and whether the type value
    /// caused it. The path caused any other problem.
    pub problem: Option<(bool, String)>,
    /// The value an `import inline` writes in place of a `require`.
    pub inline: Option<crate::data::Inline>,
}

/// Whether a pattern matches a path. `*` matches any run of
/// characters, `/` included, and a pattern holds at most one.
pub fn matches(pattern: &str, path: &str) -> bool {
    match pattern.split_once('*') {
        Some((head, tail)) => {
            path.len() >= head.len() + tail.len() && path.starts_with(head) && path.ends_with(tail)
        }

        None => pattern == path,
    }
}

/// Whether one path can match both patterns.
fn overlap(a: &str, b: &str) -> bool {
    let each_way = |x: &str, y: &str, f: fn(&str, &str) -> bool| f(x, y) || f(y, x);

    match (a.split_once('*'), b.split_once('*')) {
        (Some((ah, at)), Some((bh, bt))) => {
            each_way(ah, bh, |x, y| x.starts_with(y)) && each_way(at, bt, |x, y| x.ends_with(y))
        }

        (Some(_), None) => matches(a, b),

        (None, _) => matches(b, a),
    }
}

/// How much of a path a pattern names: its characters other than `*`.
fn length(pattern: &str) -> usize {
    pattern.chars().filter(|c| *c != '*').count()
}

/// The declaration that applies to a file read with a type: of the
/// ones whose pattern matches, the one that names the most of the
/// path. `path` is the path of the file from the project root.
pub fn pick<'a>(declared: &'a [Declared], path: &str, ty: &str) -> Option<&'a Declared> {
    declared
        .iter()
        .filter(|d| d.problem.is_none() && d.ty == ty && matches(&d.pattern, path))
        // `max_by_key` keeps the last of two equal keys, and the first
        // declaration is the one with no report.
        .rev()
        .max_by_key(|d| length(&d.pattern))
}

/// A path from the root of the file system, with `.` and `..` folded.
/// A build takes its root as the command line writes it, and the
/// declarations hold whole paths.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    crate::modules::normalize(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// A path as a message and a pattern read it: from `root`, with `/`
/// between the folders.
pub fn shown(root: Option<&Path>, path: &Path) -> String {
    let whole = absolute(path);
    let rel = root
        .and_then(|root| whole.strip_prefix(root).ok())
        .unwrap_or(path);

    rel.to_string_lossy().replace('\\', "/")
}

/// The first parameter type of the function `load` in a module:
/// `None` when the module declares no such function, and an empty
/// text for a parameter with no type.
fn load_parameter(source: &str) -> Option<String> {
    use alloy_syntax::ast::Stmt;

    let parsed = alloy_syntax::parse_lenient(source, Default::default()).ok()?;
    let toks = &parsed.lexed.toks;
    let text = |span: alloy_syntax::ast::TokSpan| span.text(source, toks);

    parsed.chunk.block.stmts.iter().find_map(|stmt| {
        let mut stmt = stmt.under_default();

        while let Stmt::Attributed { stmt: inner, .. } = stmt {
            stmt = inner.under_default();
        }

        let body = match stmt {
            Stmt::Function(f)
                if !f.is_method && f.path.last().map(|n| text(*n)) == Some("load") =>
            {
                &f.body
            }

            Stmt::LocalFunction(f) if text(f.name) == "load" => &f.body,

            _ => return None,
        };

        Some(
            body.params
                .first()
                .and_then(|p| p.ty)
                .map_or(String::new(), |ty| text(ty).trim().to_string()),
        )
    })
}

/// The decoder a `from "<spec>"` names, or why no import can use it.
fn decoder(spec: &str, file: &Path, aliases: &[(String, PathBuf)]) -> (Decoder, Option<String>) {
    let module = crate::modules::resolve(spec, file, aliases);
    let none = |problem: String| {
        (
            Decoder {
                spec: spec.to_string(),
                module: module.clone(),
                read: Read::Text,
            },
            Some(problem),
        )
    };
    let Some(source) = module
        .as_deref()
        .and_then(|m| crate::modules::module_text(m).ok())
    else {
        return none(format!(
            "`declare module` reads a file with a decoder, and \"{spec}\" names no file"
        ));
    };
    let alloy = module
        .as_deref()
        .and_then(Path::extension)
        .is_some_and(|e| e == "aly" || e == "alx");
    let exported = !alloy || crate::modules::exported_names(&source).contains(&"load".to_string());

    let read = match (exported, load_parameter(&source).as_deref()) {
        (true, Some("string")) => Read::Text,

        (true, Some("buffer")) => Read::Bytes,

        (true, Some(other)) => {
            let found = match other {
                "" => "has no type".to_string(),

                ty => format!("is `{ty}`"),
            };

            return none(format!(
                "`declare module` reads a file as `string` or `buffer`, and the first parameter of `load` in \"{spec}\" {found}"
            ));
        }

        _ => {
            return none(format!(
                "`declare module` needs a decoder that exports `load`, and \"{spec}\" exports none"
            ));
        }
    };

    (
        Decoder {
            spec: spec.to_string(),
            module,
            read,
        },
        None,
    )
}

/// Every `declare module` of one `.d.aly`, each with what is wrong
/// with it alone. [`project`] adds the report that takes two files.
pub fn declared_in(file: &Path, source: &str, aliases: &[(String, PathBuf)]) -> Vec<Declared> {
    use alloy_syntax::ast::Stmt;

    if !source.contains("declare module") {
        return Vec::new();
    }

    let options = alloy_syntax::parser::ParseOptions {
        definitions: true,
        ..Default::default()
    };
    let Ok(parsed) = alloy_syntax::parse_lenient(source, options) else {
        return Vec::new();
    };
    let toks = &parsed.lexed.toks;
    let text = |span: alloy_syntax::ast::TokSpan| span.text(source, toks);
    let inner = |span: alloy_syntax::ast::TokSpan| text(span).trim_matches(['"', '\'']).to_string();
    let mut out = Vec::new();

    for stmt in &parsed.chunk.block.stmts {
        let Stmt::Declare(d) = stmt else {
            continue;
        };
        let Some(module) = &d.module else {
            continue;
        };
        let pattern = inner(module.pattern);
        let ty = alloy_syntax::ast::import_type(&module.with, source, toks).map(inner);
        let mut problem = None;
        let mut decoder_of = None;

        if ty.is_none() {
            problem = Some(WITH_KEYS.to_string());
        } else if pattern.matches('*').count() > 1 {
            problem = Some(format!(
                "`declare module` takes a pattern with one `*` at most, and \"{pattern}\" holds {}",
                pattern.matches('*').count()
            ));
        }

        let ty = ty.unwrap_or_default();

        match module.from {
            Some(from) => {
                let (found, wrong) = decoder(&inner(from), file, aliases);
                decoder_of = Some(found);

                // A built-in type keeps its name.
                if Read::of(&ty).is_some() {
                    problem = problem.or(Some(format!(
                        "`declare module` cannot give a decoder to \"{ty}\", a built-in type; name a type of your own"
                    )));
                }

                problem = problem.or(wrong);
            }

            None if !matches!(Read::of(&ty), Some(Read::Data(_))) => {
                problem = problem.or(Some(format!(
                    "`declare module` with a body types a `json` or `toml` file, and \"{ty}\" is neither; a type of your own takes `from \"<decoder>\"`"
                )));
            }

            None => {}
        }

        out.push(Declared {
            file: file.to_path_buf(),
            start: toks[d.span.start as usize].start,
            end: toks[(d.span.end as usize).saturating_sub(1)].end,
            pattern,
            ty,
            decoder: decoder_of,
            members: module
                .members
                .iter()
                .map(|(name, ty)| (text(*name).to_string(), text(*ty).trim().to_string()))
                .collect(),
            problem,
        });
    }

    out
}

/// The report for a clause that is not `{ type = "<name>" }`.
pub const WITH_KEYS: &str = "with takes one key, type";

/// Every `declare module` of a project: the ones in each `.d.aly`
/// under `[build] in`, then in each `[flux] definitions` file. `over`
/// gives the text of one file in place of the text on disk, for a
/// buffer the editor holds.
///
/// Two declarations of one type whose patterns have one length and can
/// match one file are a report on the second. The order of two
/// `.d.aly` files means nothing, so neither can go first.
pub fn project(
    root: &Path,
    config: &crate::config::Config,
    aliases: &[(String, PathBuf)],
    over: Option<(&Path, &str)>,
) -> Vec<Declared> {
    let mut out: Vec<Declared> = Vec::new();

    for file in crate::build::definition_files(root, config) {
        let file = crate::modules::normalize(&file);
        let source = match over {
            Some((path, text)) if path == file => text.to_string(),

            _ => match crate::modules::module_text(&file) {
                Ok(text) => text,

                Err(_) => continue,
            },
        };

        out.extend(declared_in(&file, &source, aliases));
    }

    for i in 1..out.len() {
        let (before, rest) = out.split_at_mut(i);
        let d = &mut rest[0];

        if d.problem.is_some() {
            continue;
        }

        let twin = before.iter().find(|b| {
            b.problem.is_none()
                && b.ty == d.ty
                && length(&b.pattern) == length(&d.pattern)
                && overlap(&b.pattern, &d.pattern)
        });

        if let Some(twin) = twin {
            let line = crate::modules::module_text(&twin.file)
                .map(|t| crate::directives::line_col(&t, twin.start as usize).0)
                .unwrap_or(1);
            d.problem = Some(format!(
                "`declare module` \"{}\" and \"{}\" at {}:{line} both match one file as \"{}\", and the patterns have one length; make one pattern longer",
                d.pattern,
                twin.pattern,
                shown(Some(root), &twin.file),
                d.ty
            ));
        }
    }

    out
}

impl crate::EmitOptions {
    /// The options with the import types of a project, which
    /// `imports` reads for each source. `root` is the project root.
    /// With the syntax flag off the project declares none.
    pub fn import_types_of(
        self,
        root: &Path,
        config: &crate::config::Config,
        aliases: &[(String, PathBuf)],
    ) -> Self {
        if !config.fflags.on(&crate::fflags::IMPORT_ATTRIBUTES_SYNTAX) {
            return self;
        }

        let root = absolute(root);

        Self {
            import_declarations: std::sync::Arc::new(project(&root, config, aliases, None)),
            project_root: Some(root),
            ..self
        }
    }
}

/// The type a body gives the document of a file: the type of
/// `default`, with a table of the other members.
pub fn body_type(members: &[(String, String)]) -> String {
    let default = members.iter().find(|(name, _)| name == "default");
    let named: Vec<String> = members
        .iter()
        .filter(|(name, _)| name != "default")
        .map(|(name, ty)| format!("{name}: {ty}"))
        .collect();
    let table = format!("{{ {} }}", named.join(", "));

    match (default, named.is_empty()) {
        (Some((_, ty)), true) => ty.clone(),

        (Some((_, ty)), false) => format!("({ty}) & {table}"),

        (None, _) => table,
    }
}

/// What a decoder module takes beside the file: the path its
/// `require` names, and the path of the file from the root.
#[derive(Debug, Clone, Copy)]
pub struct Decode<'a> {
    pub require: &'a str,
    pub path: &'a str,
}

/// The module the build writes for a file, or why it cannot: the text
/// that goes on after the name of the file. `std_require` is the path of the
/// runtime, which a module of bytes reads `from_base64` from.
pub fn ship_module(
    bytes: &[u8],
    read: Read,
    decode: Option<Decode<'_>>,
    std_require: &str,
) -> Result<String, String> {
    let (head, value) = match read {
        Read::Text => (String::new(), crate::data::long_string(&text_of(bytes)?)),

        Read::Bytes => (
            format!(
                "local __alloy = require({})\n",
                crate::data::luau_string(std_require)
            ),
            crate::data::bytes_call(bytes),
        ),

        Read::Data(format) => return document(bytes, format),
    };

    Ok(match decode {
        Some(d) => format!(
            "{head}return require({}).load({value}, {})\n",
            crate::data::luau_string(d.require),
            crate::data::luau_string(d.path)
        ),

        None => format!("{head}return {value}\n"),
    })
}

/// The module the type check reads for a file. It gives the type the
/// ship module gives, and it requires no runtime. `members` is the
/// body of the declaration that types a document.
pub fn check_module(
    bytes: &[u8],
    read: Read,
    decode: Option<Decode<'_>>,
    members: &[(String, String)],
) -> Result<String, String> {
    let value = match read {
        Read::Text => crate::data::long_string(&text_of(bytes)?),

        // The checker reads the type alone, so the bytes stay out.
        Read::Bytes => format!("buffer.create({})", bytes.len()),

        Read::Data(format) => {
            let luau = document(bytes, format)?;

            return Ok(match members.is_empty() {
                true => luau,

                // An annotated local checks the table against the
                // type. A cast would pass a document that lacks a key.
                false => format!(
                    "local document: {} = {}return document\n",
                    body_type(members),
                    luau.strip_prefix("return ").unwrap_or(&luau)
                ),
            });
        }
    };

    Ok(match decode {
        Some(d) => format!(
            "return require({}).load({value}, {})\n",
            crate::data::luau_string(d.require),
            crate::data::luau_string(d.path)
        ),

        None => format!("return {value}\n"),
    })
}

fn text_of(bytes: &[u8]) -> Result<String, String> {
    crate::data::read_text(bytes).map_err(|at| {
        format!(" is not UTF-8 at byte {at}; import it with with {{ type = \"bytes\" }}")
    })
}

/// A document as its module. The text is the file's own, with no
/// change to a line end, as a data import with no clause reads it. The
/// message for a file that is no UTF-8 is the one a read gives.
fn document(bytes: &[u8], format: Format) -> Result<String, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ": stream did not contain valid UTF-8".to_string())?;

    crate::data::convert(text, format)
        .map_err(|e| format!(" does not parse as {}: {e}", format.name()))
}

/// The file a spec names for an import type: beside the source for a
/// relative spec, else through an alias.
pub fn file_of(spec: &str, from: &Path, aliases: &[(String, PathBuf)]) -> Option<PathBuf> {
    let file = match spec.starts_with("./") || spec.starts_with("../") {
        true => crate::modules::normalize(&from.parent()?.join(spec)),

        false => crate::modules::resolve(spec, from, aliases)?,
    };

    file.is_file().then_some(file)
}

/// Each import of a source that carries a `with` clause: the file it
/// names, how it reads the file, and what is wrong with it. `root` is
/// the project root, and `declared` the declarations of the project.
pub fn file_imports(
    source: &str,
    from: &Path,
    aliases: &[(String, PathBuf)],
    root: Option<&Path>,
    declared: &[Declared],
) -> Vec<FileImport> {
    let mut out: Vec<FileImport> = Vec::new();

    for import in alloy_syntax::scan::typed_imports(source) {
        let Some(ty) = import.ty else {
            continue;
        };

        // An `import inline` of the same file and type adds its value.
        if let Some(held) = out.iter().find(|f| f.spec == import.spec && f.ty == ty)
            && (held.inline.is_some() || !import.inline)
        {
            continue;
        }

        let found = file_import(
            &import.spec,
            &ty,
            import.inline,
            from,
            aliases,
            root,
            declared,
        );

        out.retain(|f| f.spec != found.spec || f.ty != found.ty);
        out.push(found);
    }

    // A data import with no clause reads as the type of its extension,
    // and a body of the project may type its document. The editor
    // reads the entry, and the emit reads no entry without a clause.
    if declared.iter().any(|d| !d.members.is_empty()) {
        for reference in crate::data::references(source) {
            let Some(format) = Format::of(&reference.path) else {
                continue;
            };
            let ty = Read::Data(format).name();

            if out.iter().any(|f| f.spec == reference.path && f.ty == ty) {
                continue;
            }

            let found = file_import(&reference.path, ty, false, from, aliases, root, declared);

            if found.declared.is_some() {
                out.push(found);
            }
        }
    }

    out
}

/// The module the mirror of an editor holds for the file of an import,
/// from the bytes of the file. `typed` puts the body of a declaration
/// on a document. The mirror lays each file out as the source tree
/// does, so the decoder goes by its path from the file.
pub fn mirror_module(import: &FileImport, bytes: &[u8], typed: bool) -> Option<String> {
    let file = import.file.as_deref()?;
    let found = import.declared.as_ref();
    let require = match found.and_then(|d| d.decoder.as_ref()) {
        Some(decoder) => {
            let module = decoder.module.as_deref()?;
            let stem = match module.file_stem().is_some_and(|s| s == "init") {
                true => module.parent()?.to_path_buf(),

                false => module.with_extension(""),
            };

            Some(crate::build::relative_require(file, &stem))
        }

        None => None,
    };
    let decode = require.as_deref().map(|require| Decode {
        require,
        path: &import.spec,
    });
    let members = match found {
        Some(d) if typed => &d.members[..],

        _ => &[],
    };

    check_module(bytes, import.read?, decode, members).ok()
}

fn file_import(
    spec: &str,
    ty: &str,
    inline: bool,
    from: &Path,
    aliases: &[(String, PathBuf)],
    root: Option<&Path>,
    declared: &[Declared],
) -> FileImport {
    let mut out = FileImport {
        spec: spec.to_string(),
        ty: ty.to_string(),
        file: file_of(spec, from, aliases),
        read: None,
        declared: None,
        problem: None,
        inline: None,
    };
    let module = |path: &Path| {
        path.extension()
            .and_then(|e| e.to_str())
            .filter(|e| matches!(*e, "aly" | "alx" | "luau" | "lua"))
            .map(|e| match e {
                "aly" | "alx" => "an Alloy",

                _ => "a Luau",
            })
    };

    // A spec with no extension names a module, as `./gun` names
    // `gun.aly`, and so does the file of a module itself.
    let as_module = out.file.clone().or_else(|| {
        Path::new(spec)
            .extension()
            .is_none()
            .then(|| crate::modules::resolve(spec, from, aliases))
            .flatten()
    });

    if let Some(kind) = as_module.as_deref().and_then(module) {
        out.file = None;
        out.problem = Some((
            false,
            format!("\"{spec}\" is {kind} module; an import type reads a file"),
        ));

        return out;
    }

    let Some(file) = out.file.clone() else {
        out.problem = Some((
            false,
            format!("\"{spec}\" names no file; an import type reads a file"),
        ));

        return out;
    };
    let name = shown(root, &file);
    let found = pick(declared, &name, ty);
    out.declared = found.cloned();
    out.read = match found.and_then(|d| d.decoder.as_ref()) {
        Some(decoder) => Some(decoder.read),

        None => Read::of(ty),
    };

    let Some(read) = out.read else {
        out.problem = Some((
            true,
            format!(
                "no import type \"{ty}\"; declare it in a .d.aly: declare module \"*\" with {{ type = \"{ty}\" }} from \"<decoder>\""
            ),
        ));

        return out;
    };
    let base = file.file_name().unwrap_or_default().to_string_lossy();

    // The stem rule of data files: a module of the same stem builds
    // the same `.luau`. An `import inline` builds no module.
    if !inline && let Some(twin) = crate::data::module_beside(&file) {
        out.problem = Some((
            false,
            format!(
                "data file {name} and {} both build {}; rename one",
                shown(root, &twin),
                shown(root, &file.with_extension("luau"))
            ),
        ));

        return out;
    }

    // `x.json.md` builds `x.json.luau`, and the emit reads a require
    // of `./x.json` as a data file and drops the extension.
    if !inline && Format::of(crate::data::stem_spec(&base)).is_some() && Format::of(&base).is_none()
    {
        out.problem = Some((
            false,
            format!(
                "data file {name} builds {}, and a require of that name reads as a data file; rename it",
                shown(root, &file.with_extension("luau"))
            ),
        ));

        return out;
    }

    let Ok(bytes) = crate::modules::file_bytes(&file) else {
        return out;
    };
    let text = match read {
        Read::Bytes => None,

        _ => match crate::data::read_text(&bytes) {
            Ok(text) => Some(text),

            Err(at) => {
                let fix = match found {
                    Some(_) => format!("the decoder of \"{ty}\" reads text"),

                    None => "import it with with { type = \"bytes\" }".to_string(),
                };
                out.problem = Some((false, format!("{base} is not UTF-8 at byte {at}; {fix}")));

                return out;
            }
        },
    };

    if !inline {
        return out;
    }

    if found.is_some_and(|d| d.decoder.is_some()) {
        out.problem = Some((
            true,
            format!(
                "`import inline` writes the value of a built-in type, and a decoder reads \"{ty}\"; drop `inline`"
            ),
        ));

        return out;
    }

    let whole = |whole: String| crate::data::Inline {
        whole,
        keys: Vec::new(),
    };

    match (read, text) {
        (Read::Data(format), Some(text)) => match crate::data::inline(&text, format) {
            Ok(doc) => out.inline = Some(doc),

            Err(e) => {
                out.problem = Some((
                    false,
                    format!(
                        "data file `{spec}` does not parse as {}: {e}",
                        format.name()
                    ),
                ));
            }
        },

        (_, Some(text)) => out.inline = Some(whole(crate::data::luau_string(&text))),

        (_, None) => out.inline = Some(whole(crate::data::bytes_call(&bytes))),
    }

    out
}

/// Whether an import with a clause requires a module of its type.
/// False for a `.json` or `.toml` file whose clause says what the
/// extension says, with no decoder: that import is a data import, and
/// every rule it has holds as with no clause.
pub fn own_module(found: &[FileImport], spec: &str, ty: &str) -> bool {
    let decoded = found
        .iter()
        .find(|f| f.spec == spec && f.ty == ty)
        .and_then(|f| f.declared.as_ref())
        .is_some_and(|d| d.decoder.is_some());

    decoded
        || !matches!(
            (Read::of(ty), Format::of(spec)),
            (Some(Read::Data(a)), Some(b)) if a == b
        )
}

/// Each import of a source with no `with` clause whose path names a
/// file that is no module, with the type that reads the file: `text`
/// for UTF-8 and `bytes` for any other file.
pub fn non_modules(
    source: &str,
    from: &Path,
    aliases: &[(String, PathBuf)],
) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();

    for statement in alloy_syntax::scan::import_statements(source) {
        let spec = statement.spec;
        let known = Path::new(&spec)
            .extension()
            .and_then(|e| e.to_str())
            .is_none_or(|e| matches!(e, "aly" | "alx" | "luau" | "lua" | "json" | "toml"));

        if statement.typed || known || out.iter().any(|(s, _)| *s == spec) {
            continue;
        }

        let Some(bytes) =
            file_of(&spec, from, aliases).and_then(|f| crate::modules::file_bytes(&f).ok())
        else {
            continue;
        };
        let ty = match std::str::from_utf8(&bytes) {
            Ok(_) => "text",

            Err(_) => "bytes",
        };

        out.push((spec, ty));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(pattern: &str, ty: &str) -> Declared {
        Declared {
            file: PathBuf::from("types.d.aly"),
            start: 0,
            end: 0,
            pattern: pattern.to_string(),
            ty: ty.to_string(),
            decoder: None,
            members: Vec::new(),
            problem: None,
        }
    }

    #[test]
    fn a_star_matches_any_run_with_the_slashes() {
        assert!(matches("*", "src/a/b.csv"));
        assert!(matches("*.csv", "src/a/b.csv"));
        assert!(matches("src/levels/*.json", "src/levels/deep/one.json"));
        assert!(!matches("src/levels/*.json", "src/level.json"));
        assert!(matches("src/a.json", "src/a.json"));
        // The head and the tail do not share a character.
        assert!(!matches("ab*bc", "abc"));
    }

    #[test]
    fn the_pattern_that_names_the_most_of_the_path_applies() {
        let all = [
            declared("*.json", "json"),
            declared("src/levels/*.json", "json"),
            declared("*", "csv"),
        ];

        assert_eq!(
            pick(&all, "src/levels/one.json", "json").map(|d| d.pattern.as_str()),
            Some("src/levels/*.json")
        );
        assert_eq!(
            pick(&all, "src/one.json", "json").map(|d| d.pattern.as_str()),
            Some("*.json")
        );
        assert_eq!(pick(&all, "src/one.json", "toml"), None);
    }

    #[test]
    fn two_patterns_overlap_when_one_path_matches_both() {
        assert!(overlap("*.csv", "a*csv"));
        assert!(overlap("src/a.csv", "*.csv"));
        assert!(!overlap("src/a/*.json", "src/b/*.json"));
        assert!(!overlap("a.csv", "b.csv"));
    }

    #[test]
    fn a_body_types_the_default_and_the_names() {
        let member = |n: &str, t: &str| (n.to_string(), t.to_string());

        assert_eq!(body_type(&[member("default", "Level")]), "Level");
        assert_eq!(
            body_type(&[member("default", "Level"), member("name", "string")]),
            "(Level) & { name: string }"
        );
        assert_eq!(body_type(&[member("name", "string")]), "{ name: string }");
    }

    #[test]
    fn a_module_holds_the_file_as_its_type_reads_it() {
        assert_eq!(
            ship_module(b"a\r\nb", Read::Text, None, "@alloy").as_deref(),
            Ok("return [==[\na\nb]==]\n")
        );
        assert_eq!(
            ship_module(b"\x00\xff", Read::Bytes, None, "../alloy").as_deref(),
            Ok("local __alloy = require(\"../alloy\")\nreturn __alloy.from_base64(\"AP8=\")\n")
        );
        assert_eq!(
            check_module(b"\x00\xff", Read::Bytes, None, &[]).as_deref(),
            Ok("return buffer.create(2)\n")
        );

        let decode = Some(Decode {
            require: "../shared/csv",
            path: "src/data/prices.csv",
        });
        assert_eq!(
            ship_module(b"a,1\n", Read::Text, decode, "@alloy").as_deref(),
            Ok(
                "return require(\"../shared/csv\").load([==[\na,1\n]==], \"src/data/prices.csv\")\n"
            )
        );
        assert_eq!(
            ship_module(b"\xff", Read::Text, None, "@alloy"),
            Err(" is not UTF-8 at byte 0; import it with with { type = \"bytes\" }".to_string())
        );
        assert_eq!(
            check_module(
                b"{\"name\": \"one\"}",
                Read::Data(Format::Json),
                None,
                &[("default".to_string(), "Level".to_string())]
            )
            .as_deref(),
            Ok("local document: Level = {\n    name = \"one\",\n}\nreturn document\n")
        );
    }
}
