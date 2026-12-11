//! Import types: the mirror module of a file an import reads by a `with` clause, and the completion, hover, and definition of the clause.

use super::*;

use alloy::import_types::{Declared, FileImport};
use alloy_syntax::scan::TypedImport;

/// The extensions the project watcher reports already.
const WATCHED: [&str; 7] = ["aly", "alx", "luau", "lua", "json", "toml", "luaurc"];

/// The built-in types, each with the value an import of it binds.
const BUILT_IN: [(&str, &str); 4] = [
    ("text", "The file as a `string`."),
    ("bytes", "The file as a `buffer`."),
    ("json", "The JSON document as a table."),
    ("toml", "The TOML document as a table."),
];

impl State {
    /// The module of a file an import reads by a type, when the mirror
    /// holds one.
    pub(crate) fn typed_module_of(&self, real: &Path) -> Option<PathBuf> {
        self.typed_files
            .borrow()
            .contains_key(&normalize(real))
            .then(|| real.with_extension("luau"))
    }

    /// The file behind a mirror module: the child answers about
    /// `README.luau`, and the editor has `README.md`.
    pub(crate) fn typed_source_of(&self, path: PathBuf) -> PathBuf {
        if path.extension().is_none_or(|e| e != "luau") || path.exists() {
            return path;
        }

        self.typed_files
            .borrow()
            .keys()
            .find(|file| file.with_extension("luau") == path)
            .cloned()
            .unwrap_or(path)
    }

    /// Writes the module of a file an import reads by a type. `bytes`
    /// is the text the editor holds; without it the file reads from a
    /// buffer the editor holds open, else from the disk. A file its
    /// type cannot read keeps the last good module, as a data file
    /// does. Returns whether the module changed.
    pub(crate) fn mirror_typed(&self, real: &Path, bytes: Option<&[u8]>) -> bool {
        let Some((import, typed)) = self.typed_files.borrow().get(&normalize(real)).cloned() else {
            return false;
        };
        let held = self.plain.get(&path_to_uri(real)).map(|t| t.as_bytes());
        let read;
        let bytes = match bytes.or(held) {
            Some(bytes) => bytes,

            None => match std::fs::read(real) {
                Ok(bytes) => {
                    read = bytes;

                    &read
                }

                Err(_) => return false,
            },
        };

        match alloy::import_types::mirror_module(&import, bytes, typed) {
            Some(module) => self.write_mirror(&real.with_extension("luau"), &module),

            None => false,
        }
    }

    /// The typed import under an offset, with what the compile read of
    /// it. The import covers its line from the keyword on.
    fn import_type_at(&self, doc: &Doc, offset: usize) -> Option<(TypedImport, FileImport)> {
        let line_end = |at: usize| {
            doc.source[at..]
                .find('\n')
                .map_or(doc.source.len(), |n| at + n)
        };
        let import = alloy_syntax::scan::typed_imports(&doc.source)
            .into_iter()
            .find(|i| i.head <= offset && offset <= line_end(i.end))?;
        let ty = import.ty.as_deref()?;
        let found = doc
            .file_imports
            .iter()
            .find(|f| f.spec == import.spec && f.ty == ty)?
            .clone();

        Some((import, found))
    }

    /// The line a hover of the bound name ends in: what the file is
    /// read as, the file, and its size.
    pub(crate) fn import_type_note(&self, doc: &Doc, offset: usize) -> Option<String> {
        let (import, found) = self.import_type_at(doc, offset)?;
        let file = found.file.as_deref()?;

        // The names stand between the keyword and the path.
        if !(import.head < offset && offset < import.start)
            || !keywords::is_word_caret(&doc.source, offset)
        {
            return None;
        }

        let (start, end) = keywords::word_range(&doc.source, offset);

        if matches!(
            &doc.source[start..end],
            "import" | "inline" | "from" | "as" | "type"
        ) {
            return None;
        }

        let size = self
            .plain
            .get(&path_to_uri(file))
            .map(|t| t.len() as u64)
            .or_else(|| std::fs::metadata(file).ok().map(|m| m.len()))?;
        let reader = found
            .declared
            .as_ref()
            .and_then(|d| d.decoder.as_ref())
            .map(|d| format!(", read by `{}`", d.spec))
            .unwrap_or_default();

        Some(format!(
            "The {} of `{}`, {}{reader}.",
            found.ty,
            file.file_name()?.to_string_lossy(),
            size_text(size)
        ))
    }

    /// A hover the proxy answers alone: the bound name of a `text` or
    /// a `bytes` import, whose type the clause gives, and the type
    /// value, which shows the declaration it found.
    pub(crate) fn import_type_hover(&self, uri: &str, offset: usize) -> Option<Value> {
        let doc = self.docs.get(uri)?;
        let (import, found) = self.import_type_at(doc, offset)?;
        let markdown =
            |value: String| json!({ "contents": { "kind": "markdown", "value": value } });

        if import
            .ty_span
            .is_some_and(|(s, e)| s <= offset && offset <= e)
        {
            let head = format!("```alloy\nwith {{ type = \"{}\" }}\n```\n", found.ty);

            return Some(markdown(match &found.declared {
                Some(d) => format!(
                    "```alloy\n{}\n```\nDeclared in `{}`.",
                    declaration_text(d),
                    self.friendly_path(&d.file)
                ),

                None => {
                    let about = BUILT_IN.iter().find(|(name, _)| *name == found.ty)?.1;

                    format!("{head}A built-in import type. {about}")
                }
            }));
        }

        let note = self.import_type_note(doc, offset)?;
        let decoded = found.declared.as_ref().is_some_and(|d| d.decoder.is_some());
        let ty = match found.read? {
            alloy::data::Read::Text if !decoded => "string",

            alloy::data::Read::Bytes if !decoded => "buffer",

            // The child knows the type of a document and of a decoder.
            _ => return None,
        };
        let (start, end) = keywords::word_range(&doc.source, offset);

        Some(markdown(format!(
            "```alloy\n{}: {ty}\n```\n{note}",
            &doc.source[start..end]
        )))
    }

    /// Go to definition on the type value opens the declaration, and
    /// on the path it opens the file.
    pub(crate) fn import_type_definition(&self, uri: &str, offset: usize) -> Option<Value> {
        let doc = self.docs.get(uri)?;
        let (import, found) = self.import_type_at(doc, offset)?;
        let location = |file: &Path, line: u32, character: u32| {
            let position = json!({ "line": line, "character": character });

            json!([{
                "uri": path_to_uri(file),
                "range": { "start": position, "end": position },
            }])
        };

        if import
            .ty_span
            .is_some_and(|(s, e)| s <= offset && offset <= e)
        {
            let d = found.declared.as_ref()?;
            let text = match self.docs.get(&path_to_uri(&d.file)) {
                Some(doc) => doc.source.clone(),

                None => std::fs::read_to_string(&d.file).ok()?,
            };
            let (line, character) = position_of(&text, d.start as usize);

            return Some(location(&d.file, line, character));
        }

        found
            .file
            .as_deref()
            .filter(|_| import.start <= offset && offset <= import.end)
            .map(|file| location(file, 0, 0))
    }

    /// After `with { type = "`: the built-in types, then each declared
    /// type whose pattern matches the file, with the pattern and the
    /// decoder beside it.
    pub(crate) fn import_type_completion(&self, uri: &str, offset: usize) -> Option<Vec<Value>> {
        let doc = self.docs.get(uri)?;
        let line_start = doc.source[..offset].rfind('\n').map_or(0, |i| i + 1);
        let spec = type_slot(&doc.source[line_start..offset])?;
        let item = |n: usize, name: &str, detail: String, about: String| {
            json!({
                "label": name,
                "kind": 21,
                "detail": detail,
                "documentation": { "kind": "markdown", "value": about },
                "sortText": format!("{n:03}{name}"),
            })
        };
        let mut items: Vec<Value> = BUILT_IN
            .iter()
            .enumerate()
            .map(|(n, (name, about))| {
                item(
                    n,
                    name,
                    "built-in import type".to_string(),
                    about.to_string(),
                )
            })
            .collect();
        // The file as a pattern reads it: its path from the root.
        let file = match spec.starts_with('.') {
            true => uri_to_path(uri)
                .and_then(|p| p.parent().map(|dir| imports::lexical(dir, &spec)))
                .map(|p| normalize(&p)),

            false => self.resolve_spec(uri, &spec),
        }
        .map(|file| alloy::import_types::shown(doc.project_root.as_deref(), &file));

        for d in doc.import_declarations.iter() {
            let fits = file
                .as_deref()
                .is_none_or(|file| alloy::import_types::matches(&d.pattern, file));

            if d.problem.is_some() || !fits || items.iter().any(|i| i["label"] == d.ty.as_str()) {
                continue;
            }

            let detail = match &d.decoder {
                Some(decoder) => format!("\"{}\" from \"{}\"", d.pattern, decoder.spec),

                None => format!("\"{}\"", d.pattern),
            };
            items.push(item(
                items.len(),
                &d.ty,
                detail,
                format!(
                    "```alloy\n{}\n```\nDeclared in `{}`.",
                    declaration_text(d),
                    self.friendly_path(&d.file)
                ),
            ));
        }

        Some(items)
    }
}

impl Server {
    /// Writes the module of each file a document imports by a type
    /// into the mirror, and keeps the import: a change to the file
    /// writes the module again. The child hears of each module that
    /// changed, and the editor is asked to report changes to files of
    /// each new extension.
    pub(crate) fn mirror_imports(&self, uri: &str, options: &EmitOptions) {
        if options.file_imports.is_empty() {
            return;
        }

        let mut changed: Vec<Value> = Vec::new();
        let mut watch: Vec<(String, String)> = Vec::new();

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());

            if !st.flag_on(uri, &alloy::fflags::IMPORT_ATTRIBUTES_SYNTAX) {
                return;
            }

            let typed = st.flag_on(uri, &alloy::fflags::IMPORT_ATTRIBUTES_ANALYSIS);

            for import in &options.file_imports {
                let Some(file) = import.file.as_deref() else {
                    continue;
                };

                if import.problem.is_some() || import.read.is_none() {
                    continue;
                }

                st.typed_files
                    .borrow_mut()
                    .insert(normalize(file), (import.clone(), typed));

                if st.mirror_typed(file, None) {
                    let module = st.mirror_path(&file.with_extension("luau"));
                    changed.push(json!({ "uri": path_to_uri(&module), "type": 2 }));
                }

                let ext = file
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default();

                if !ext.is_empty()
                    && !WATCHED.contains(&ext.as_str())
                    && st.watch_registration
                    && st.typed_watch.borrow_mut().insert(ext.clone())
                {
                    let id = st.fresh_id();
                    st.asked.insert(id.clone(), Asked::Watch);
                    watch.push((id, ext));
                }
            }
        }

        if !changed.is_empty() {
            self.to_child(&json!({
                "jsonrpc": "2.0",
                "method": "workspace/didChangeWatchedFiles",
                "params": { "changes": changed }
            }));
        }

        for (id, ext) in watch {
            self.to_client(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "client/registerCapability",
                "params": {
                    "registrations": [{
                        "id": format!("alloy-import-type-{ext}"),
                        "method": "workspace/didChangeWatchedFiles",
                        "registerOptions": {
                            "watchers": [{ "globPattern": format!("**/*.{ext}") }]
                        }
                    }]
                }
            }));
        }
    }

    /// Answers a completion, a hover, or a definition inside an import
    /// with a `with` clause. Returns false when the place is not one
    /// the clause decides, or the analysis flag is off.
    pub(crate) fn import_type_answer(
        &self,
        method: &str,
        uri: &str,
        message: &Value,
        id: &Value,
    ) -> bool {
        if !is_alloy_uri(uri) {
            return false;
        }

        let Some((line, character)) = position_of_message(message) else {
            return false;
        };
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());

        if !st.flag_on(uri, &alloy::fflags::IMPORT_ATTRIBUTES_SYNTAX)
            || !st.flag_on(uri, &alloy::fflags::IMPORT_ATTRIBUTES_ANALYSIS)
        {
            return false;
        }

        let Some(offset) = st
            .docs
            .get(uri)
            .and_then(|d| offset_of(&d.source, line, character))
        else {
            return false;
        };
        let result = match method {
            "textDocument/completion" => st.import_type_completion(uri, offset).map(Value::Array),

            "textDocument/hover" => st.import_type_hover(uri, offset),

            _ => st.import_type_definition(uri, offset),
        };
        drop(st);

        match result {
            Some(r) => {
                self.respond(id, r);

                true
            }

            None => false,
        }
    }
}

/// A declaration as its `.d.aly` writes it.
fn declaration_text(d: &Declared) -> String {
    let head = format!(
        "declare module \"{}\" with {{ type = \"{}\" }}",
        d.pattern, d.ty
    );

    match &d.decoder {
        Some(decoder) => format!("{head} from \"{}\"", decoder.spec),

        None => {
            let members: String = d
                .members
                .iter()
                .map(|(name, ty)| format!("    {name}: {ty}\n"))
                .collect();

            format!("{head}\n{members}end")
        }
    }
}

/// A size as a reader says it: `812 B`, `4.1 KB`, `2.0 MB`.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),

        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),

        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// The path of the import whose type value the caret is in: the line
/// up to the caret ends in `"<path>" with { type = "<letters>`, or in
/// the same inside the table of an `import(` call.
fn type_slot(before: &str) -> Option<String> {
    let quote = before.rfind(['"', '\''])?;

    if !before.contains("import") || before[quote + 1..].contains(|c: char| c.is_whitespace()) {
        return None;
    }

    let drop = |text: &'_ str, word: &str| -> Option<String> {
        text.trim_end()
            .strip_suffix(word)
            .map(|rest| rest.trim_end().to_string())
    };
    let head = drop(&before[..quote], "=")?;
    let head = drop(&head, "type")?;
    let head = drop(&head, "{")?;
    // `import("./f", { with = { type = "`.
    let call = drop(&head, "=");
    let head = drop(call.as_deref().unwrap_or(&head), "with")?;
    let head = match call {
        Some(_) => drop(&drop(&head, "{")?, ",")?,

        None => head,
    };
    let close = head.chars().last().filter(|c| matches!(c, '"' | '\''))?;
    let body = &head[..head.len() - 1];

    Some(body[body.rfind(close)? + 1..].to_string())
}

#[cfg(test)]
mod tests {
    use super::type_slot;

    #[test]
    fn the_type_slot_is_the_string_after_type_in_a_clause() {
        for (before, spec) in [
            (
                "import readme from \"./README.md\" with { type = \"",
                Some("./README.md"),
            ),
            ("import a from './a.bin' with {type='by", Some("./a.bin")),
            (
                "local x = import(\"./x.csv\", { with = { type = \"c",
                Some("./x.csv"),
            ),
            // A string of any other key, and the path itself.
            ("import a from \"./a.md\" with { kind = \"", None),
            ("import a from \"./a", None),
            ("local t = { type = \"", None),
        ] {
            assert_eq!(type_slot(before).as_deref(), spec, "{before}");
        }
    }
}
