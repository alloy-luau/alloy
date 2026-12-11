use super::*;

impl State {
    /// `self:` inside a trait's default method. A trait has no table in
    /// the emit, so the child has no type for `self` there; the trait's
    /// own signatures are the list. A default on an enum types `self`,
    /// and the child lists those methods itself; each one stays once.
    pub(crate) fn trait_self_members(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &Value,
    ) -> Vec<Value> {
        let Some(doc) = self.docs.get(uri) else {
            return Vec::new();
        };
        let Some(offset) = offset_of(&doc.source, line, character) else {
            return Vec::new();
        };
        if !takes_a_self_member(&doc.source, offset) {
            return Vec::new();
        }

        let Some((name, methods)) = enclosing_trait(&doc.source, line) else {
            return Vec::new();
        };
        let snippets = self.snippets;
        let taken = labels_of(result);

        methods
            .into_iter()
            .filter(|(label, _)| !taken.contains(label))
            .map(|(label, signature)| {
                let mut item = json!({
                    "label": label,
                    "kind": 2,
                    "detail": format!("function {label}{signature}"),
                    "sortText": format!("0{label}"),
                    "documentation": {
                        "kind": "markdown",
                        "value": format!("A method of `trait {name}`."),
                    },
                });
                set_call(&mut item, &label, &as_type(&signature), snippets);

                item
            })
            .collect()
    }

    /// The functions of the `table` library as methods, after `t:`,
    /// under `AlloyExperimentalTableStdInheritance`. The child knows no
    /// such method, so the proxy lists them.
    pub(crate) fn table_method_completions(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &Value,
    ) -> Vec<Value> {
        let Some(doc) = self.docs.get(uri) else {
            return Vec::new();
        };
        let Some(offset) = offset_of(&doc.source, line, character) else {
            return Vec::new();
        };
        let taken = labels_of(result);
        // The child lists no method after `x:` for an array, and none
        // for a dictionary, a record, `nil`, or a name it does not
        // know. Its hover of `x` tells them apart (`ask_receiver`).
        let id = receiver_id(uri, line, character);
        let receiver = match &self.receiver {
            // An Array has members of its own, and takes the rest.
            _ if taken.iter().any(|t| t == "swap_remove") => Receiver::Array,

            Some((asked, receiver)) if *asked == id => *receiver,

            _ => Receiver::Other,
        };
        let table = receiver != Receiver::Other
            && after_colon(&doc.source, offset)
            && self.flag_on(uri, &alloy::fflags::TABLE_STD_INHERITANCE);
        let string = string_receiver(&doc.source, offset, &taken)
            && self.flag_on(uri, &alloy::fflags::STRING_METHODS);
        let methods: &[(&str, &str, &str)] = match (table, string) {
            (true, _) => TABLE_METHODS,

            (_, true) => STRING_METHODS,

            _ => return Vec::new(),
        };
        let snippets = self.snippets;
        let shuffle = table && self.flag_on(uri, &alloy::fflags::TABLE_SHUFFLE);

        methods
            .iter()
            .chain(shuffle.then_some(&SHUFFLE_METHOD))
            .filter(|(label, _, _)| !taken.iter().any(|t| t == label))
            // `insert` and `sort` read the items of an array. A
            // dictionary has none.
            .filter(|(label, _, _)| {
                !table || receiver == Receiver::Array || ANY_TABLE.contains(label)
            })
            .map(|(label, signature, doc)| {
                let mut item = json!({
                    "label": label,
                    "kind": 2,
                    "detail": format!("function {label}{signature}"),
                    "sortText": format!("1{label}"),
                    "documentation": {
                        "kind": "markdown",
                        "value": format!("{doc}{}", library_note(table, label)),
                    },
                });
                set_call(&mut item, label, &as_type(signature), snippets);

                item
            })
            .collect()
    }

    /// `shuffle` after `table.`, under `AlloyExperimentalTableShuffle`.
    /// The std has the function, so the child's list of the library has
    /// no such name. A local named `table` lists no `insert`, and takes
    /// no `shuffle`.
    pub(crate) fn table_shuffle_completion(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &Value,
    ) -> Option<Value> {
        let doc = self.docs.get(uri)?;
        let offset = offset_of(&doc.source, line, character)?;
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let head = doc.source[..offset].trim_end_matches(is_word);
        let before = head.strip_suffix("table.")?;
        let taken = labels_of(result);

        if before.ends_with(|c: char| is_word(c) || c == '.' || c == ':')
            || !taken.iter().any(|t| t == "insert")
            || taken.iter().any(|t| t == "shuffle")
            || !self.flag_on(uri, &alloy::fflags::TABLE_SHUFFLE)
        {
            return None;
        }

        let mut item = json!({
            "label": "shuffle",
            "kind": 3,
            "detail": "<T>(t: {T}, seed: number?) -> ()",
            "documentation": {
                "kind": "markdown",
                "value": "Puts the items of an array in a random order, in place. The same seed gives the same order on every platform.",
            },
        });
        set_call(
            &mut item,
            "shuffle",
            "<T>(t: {T}, seed: number?) -> ()",
            self.snippets,
        );

        Some(item)
    }

    /// The hover of a method the `table` library gives a table. The
    /// check artifact types it with no name for the receiver, so the
    /// child prints `(any, number) -> ()`; the list here has the words.
    /// A method of the value's own names its `self`, and stays.
    pub(crate) fn table_method_hover(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        child: &str,
    ) -> Option<String> {
        let doc = self.docs.get(uri)?;
        let src = &doc.source;
        let offset = offset_of(src, line, character)?;
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let start = src[..offset].trim_end_matches(is_word).len();
        let rest = &src[offset..];
        let end = offset + rest.len() - rest.trim_start_matches(is_word).len();
        let word = &src[start..end];
        let find = |list: &'static [(&str, &str, &str)]| list.iter().find(|m| m.0 == word);
        let (table, (label, signature, about)) = match find(TABLE_METHODS) {
            Some(m) => (true, m),

            None if word == SHUFFLE_METHOD.0
                && self.flag_on(uri, &alloy::fflags::TABLE_SHUFFLE) =>
            {
                (true, &SHUFFLE_METHOD)
            }

            None => (false, find(STRING_METHODS)?),
        };
        let flag = match table {
            true => &alloy::fflags::TABLE_STD_INHERITANCE,

            false => &alloy::fflags::STRING_METHODS,
        };

        if !src[..start].ends_with(':')
            || !(child.contains("(any,") || child.contains("(any)"))
            || !self.flag_on(uri, flag)
        {
            return None;
        }

        Some(format!(
            "```alloy\nfunction {label}{signature}\n```\n{about}{}",
            library_note(table, label)
        ))
    }

    /// The methods of every `impl` of the struct `self` stands for.
    ///
    /// `impl Point` in a file that imports `Point` writes the methods on
    /// the table the module exports, and the checker types that table
    /// from the module alone: the child then lists the fields and no
    /// method. The source says which methods the struct has.
    pub(crate) fn impl_self_members(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &Value,
    ) -> Vec<Value> {
        let Some((target, methods)) = self.self_impl_methods(uri, line, character) else {
            return Vec::new();
        };
        let methods: Vec<(String, String)> = methods
            .into_iter()
            .filter(|(_, _, takes_self)| *takes_self)
            .map(|(label, detail, _)| (label, detail))
            .collect();
        let mut taken = labels_of(result);
        let mut items = Vec::new();

        for (label, detail) in methods {
            if taken.contains(&label) {
                continue;
            }

            let mut item = json!({
                "label": label,
                "kind": 2,
                "detail": detail,
                "sortText": format!("0{label}"),
                "documentation": {
                    "kind": "markdown",
                    "value": format!("A method of `impl {target}`."),
                },
            });
            set_call(&mut item, &label, &detail, self.snippets);
            taken.push(label);
            items.push(item);
        }

        items
    }

    /// The methods of every `impl` of the struct the `self.` at a
    /// position belongs to, with whether each takes a receiver. `None`
    /// when the position follows no `self.` or `self:`.
    fn self_impl_methods(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Option<(String, Vec<ImplMethod>)> {
        let doc = self.docs.get(uri)?;
        let offset = offset_of(&doc.source, line, character)?;

        if !takes_a_self_member(&doc.source, offset) {
            return None;
        }

        // A static function has no `self`, so no member reads through
        // the word there.
        if self.flag_on(uri, &alloy::fflags::STATIC_MEMBERS_ANALYSIS)
            && in_static_function(&doc.source, offset)
        {
            return None;
        }

        let target = context::impl_target(&doc.source, offset)?;
        // A private method belongs to the impl alone, so it comes from
        // this file and no other.
        let mut methods = impl_methods(&doc.source, &target, true);

        // Another file's `impl` of the same struct writes on the same
        // table, and an exported one reaches every file.
        for (u, other) in &self.docs {
            if u != uri {
                methods.extend(impl_methods(&other.source, &target, false));
            }
        }

        Some((target, methods))
    }

    /// Keeps the members of a type and the members of its values apart,
    /// under `AlloyExperimentalStaticMembersAnalysis`. The emit writes a
    /// static, a function of the type, and a method on one table, so the
    /// child offers each of them after the type and after a value.
    ///
    /// After `Wallet.` the list holds the statics: the fields as
    /// `field`, the constants as `constant`, and the functions that
    /// take no `self`. After a value it holds no static. A private
    /// static stays inside the `impl` of its type.
    pub(crate) fn split_statics(&self, uri: &str, line: u32, character: u32, result: &mut Value) {
        if !self.flag_on(uri, &alloy::fflags::STATIC_MEMBERS_ANALYSIS) {
            return;
        }

        let Some(doc) = self.docs.get(uri) else {
            return;
        };
        let Some(offset) = offset_of(&doc.source, line, character) else {
            return;
        };
        let Some((receiver, _, sep, typed)) = context::member_at(&doc.source, offset) else {
            return;
        };
        let type_named = receiver.rsplit('.').next().unwrap_or(&receiver);
        let on_type = self.names_a_type(doc, type_named)
            && !context::locals_in_scope(&doc.source, offset)
                .iter()
                .any(|l| l.name == receiver);
        let owner = match on_type {
            true => type_named.to_string(),

            // ponytail: a value with no name to read, `f().`, keeps the
            // child's list. Ask the child for its type if that matters.
            false => {
                let sigil = offset - typed - sep.len_utf8();

                match super::hover::receiver_type(self, doc, sigil) {
                    Some(owner) => owner.rsplit('.').next().unwrap_or(&owner).to_string(),

                    None => return,
                }
            }
        };
        let inside = context::impl_target(&doc.source, offset)
            .is_some_and(|t| t.rsplit('.').next() == Some(owner.as_str()));
        // Each static of the struct: its name, its kind, and whether it
        // is private.
        let fields: Vec<(&str, u64, bool)> = super::hover::struct_statics(self, doc, &owner)
            .into_iter()
            .filter_map(|l| {
                let kind = match l.contains("static const ") {
                    true => 21,

                    false => 5,
                };

                Some((
                    super::hover::static_key(l)?,
                    kind,
                    l.starts_with("private "),
                ))
            })
            .collect();
        let sources = || {
            std::iter::once(doc.source.as_str())
                .chain(doc.import_sources.iter().map(String::as_str))
                .chain(self.docs.values().map(|d| d.source.as_str()))
        };
        let methods = |private_too: bool| -> Vec<ImplMethod> {
            sources()
                .flat_map(|src| impl_methods(src, &owner, private_too))
                .collect()
        };
        let all = methods(true);
        let public = methods(false);
        let is_private = |label: &str| !public.iter().any(|(l, _, _)| l == label);
        let Some(items) = items_of(result) else {
            return;
        };

        items.retain_mut(|item| {
            let Some(label) = item.get("label").and_then(Value::as_str) else {
                return true;
            };
            let field = fields.iter().find(|(name, _, _)| *name == label);
            let function = all.iter().find(|(l, _, _)| l == label);

            match (field, function) {
                (Some((_, kind, private)), _) => {
                    let keep = on_type && sep == '.' && (inside || !private);

                    if keep {
                        item["kind"] = json!(kind);
                    }

                    keep
                }

                // A method is called on a value, and a function of the
                // type on the type, with a dot.
                (None, Some((_, _, true))) => !on_type,

                (None, Some((_, _, false))) => {
                    on_type && sep == '.' && (inside || !is_private(label))
                }

                (None, None) => true,
            }
        });
    }

    /// Whether a name is a struct or an enum in reach of a file.
    fn names_a_type(&self, doc: &Doc, name: &str) -> bool {
        doc.decls
            .iter()
            .chain(doc.import_decls.iter())
            .chain(self.docs.values().flat_map(|d| d.decls.iter()))
            .any(|d| {
                (d.name == name || d.name.rsplit('.').next() == Some(name))
                    && d.hover.lines().nth(1).is_some_and(|l| {
                        let l = l.trim_start().trim_start_matches("export ");

                        l.starts_with("struct ") || l.starts_with("enum ")
                    })
            })
    }

    /// Drops the statics of an `impl` from a list after `self.`. The emit
    /// writes a method with no receiver on the same table as the rest, so
    /// the child offers it where no `self` can call it.
    pub(crate) fn drop_impl_statics(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &mut Value,
    ) {
        let Some((_, methods)) = self.self_impl_methods(uri, line, character) else {
            return;
        };
        let statics: Vec<String> = methods
            .into_iter()
            .filter(|(_, _, takes_self)| !takes_self)
            .map(|(label, _, _)| label)
            .collect();

        if statics.is_empty() {
            return;
        }

        let items = match result {
            Value::Array(v) => v,

            Value::Object(o) => match o.get_mut("items").and_then(Value::as_array_mut) {
                Some(v) => v,

                None => return,
            },

            _ => return,
        };
        items.retain(|i| {
            !i.get("label")
                .and_then(Value::as_str)
                .is_some_and(|l| statics.iter().any(|s| s == l))
        });
    }

    /// The details of a list after `->`. The name lowers to the string
    /// of a `FindFirstChild("`, so the child details each child as
    /// `string`. The sourcemap gives the class, when it has one.
    pub(crate) fn child_name_details(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &mut Value,
    ) {
        let Some(doc) = self.docs.get(uri) else {
            return;
        };
        let asks_a_child = offset_of(&doc.source, line, character)
            .and_then(|at| context::child_name_start(&doc.source, at))
            .and_then(|start| child_call(doc, start))
            .is_some();

        if !asks_a_child {
            return;
        }

        let sourcemap = self
            .settings
            .pointer("/sourcemap/sourcemapFile")
            .and_then(Value::as_str)
            .unwrap_or("sourcemap.json");
        let tree = self
            .root
            .as_deref()
            .and_then(|root| std::fs::read_to_string(root.join(sourcemap)).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null);
        let items = match result {
            Value::Array(v) => v,

            Value::Object(o) => match o.get_mut("items").and_then(Value::as_array_mut) {
                Some(v) => v,

                None => return,
            },

            _ => return,
        };

        child_details(&tree, items);
    }

    /// The members a dotted value path reaches, for a path the child
    /// could not follow. `import M from "./m"` on a module with an
    /// export table binds the `default` field, and the child has no
    /// type for that name: it answers with the scope of an expression
    /// instead, a list of globals under a `.`.
    ///
    /// The walk over the imports and the namespaces says what the path
    /// holds, and that list stands alone. A path the child did follow
    /// keeps the child's answer: its types come from the solver, which
    /// reads more than the source text.
    pub(crate) fn value_path_members(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &Value,
    ) -> Option<Vec<Value>> {
        let doc = self.docs.get(uri)?;

        if member_position(doc, line, character) != Some('.') {
            return None;
        }

        if !answered_the_scope(result) {
            return None;
        }

        let offset = offset_of(&doc.source, line, character)?;
        let path = namespace_before(&doc.source, offset)?;
        let segments: Vec<&str> = path.split('.').collect();
        let head = segments.first().copied()?;

        // Only a path Alloy owns. A name the source binds some other
        // way is the child's to answer, and a list built here would
        // stand in for an answer it may yet give.
        if !components::containers(&doc.source)
            .iter()
            .any(|m| m.name == head && m.detail != "table")
        {
            return None;
        }

        let load = |spec: &str| self.module_source(uri, spec);
        let found = components::members(&doc.source, &segments, &load);
        let mut items = Vec::new();

        for m in &found {
            let mut item = json!({
                "label": m.name,
                "kind": m.kind,
                "detail": format!("{} {path}.{}", m.detail, m.name),
                "sortText": m.sort_key(),
            });

            if let Some(text) = &m.signature {
                item["documentation"] = json!({
                    "kind": "markdown",
                    "value": format!("```alloy\n{text}\n```"),
                });
            }

            items.push(item);
        }

        // The walk reaching nothing is an answer too: the path names
        // no member, and the scope of the file is not what stands
        // under a `.`.
        Some(items)
    }

    /// Narrows a remote's member list to what the file may reach. The
    /// emit types one surface for both sides, so `Toast.fire` is in the
    /// list of a `.client.aly` file that cannot reach it; the
    /// declaration and the file's side say which members stand.
    pub(crate) fn filter_remote_members(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        result: &mut Value,
    ) {
        let items = match result {
            Value::Array(items) => items,

            Value::Object(obj) => match obj.get_mut("items").and_then(Value::as_array_mut) {
                Some(items) => items,

                None => return,
            },

            _ => return,
        };
        let labels: HashSet<&str> = items.iter().filter_map(|i| i["label"].as_str()).collect();

        // A message carries these four. `on` and `once` bind on the
        // Actor of the script, so a file with no `.actor.` infix has
        // `fire` alone to call.
        if ["topic", "fire", "on", "once"]
            .iter()
            .all(|l| labels.contains(l))
        {
            if !alloy::directives::is_actor(uri) {
                items.retain(|i| !matches!(i["label"].as_str(), Some("on" | "once")));
            }

            return;
        }

        // Every remote carries these two; no other value in the
        // language does.
        if !(labels.contains("spec") && labels.contains("instance")) {
            return;
        }

        let Some(doc) = self.docs.get(uri) else {
            return;
        };
        let Some(offset) = offset_of(&doc.source, line, character) else {
            return;
        };
        let Some((base, _, '.', _)) = context::member_at(&doc.source, offset) else {
            return;
        };

        // `Net.Up` is the remote `Up` in a namespace or a star import:
        // the file binds the head, and the declaration names the last.
        // ponytail: the last name alone picks the declaration, so two
        // namespaces with a remote of one name read the first.
        let spec_of = |base: &str| {
            let head = base.split('.').next().unwrap_or(base);
            let name = base.rsplit('.').next().unwrap_or(base);

            match remote_spec(&doc.source, name) {
                Some(spec) => Some(spec),

                // The declaration sits in the module the file imports it
                // from; a name no import bound is not this remote.
                None => imports::bound_names(&doc.source)
                    .iter()
                    .any(|b| b == head)
                    .then(|| {
                        self.docs
                            .values()
                            .find_map(|d| remote_spec(&d.source, name))
                    })
                    .flatten(),
            }
        };
        // `const vote = Net.Vote` makes `vote.` the list of `Net.Vote`.
        let head = base.split('.').next().unwrap_or(&base);
        let spec = spec_of(&base).or_else(|| {
            let path = aliased_path(&doc.source, offset, head)?;

            spec_of(&format!("{path}{}", &base[head.len()..]))
        });
        let Some(spec) = spec else {
            return;
        };
        let side = self.side_at(uri);

        items.retain(|i| {
            i["label"]
                .as_str()
                .is_none_or(|label| spec.holds(label, side))
        });
    }
}

/// The dotted path a local holds, when a line before `offset` writes
/// `local name = Net.Vote` or `const name = Net.Vote`.
// ponytail: the nearest such line wins and no scope is read, so a local
// of the name in another function can answer; the compiler's side check
// reads the scopes.
fn aliased_path(source: &str, offset: usize, name: &str) -> Option<String> {
    source.get(..offset)?.lines().rev().find_map(|line| {
        let t = line.trim();
        let t = t.strip_prefix("export ").unwrap_or(t);
        let rest = t
            .strip_prefix("local ")
            .or_else(|| t.strip_prefix("const "))?;
        let (lhs, rhs) = rest.split_once('=')?;
        let rhs = rhs.trim();
        let path = rhs.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && rhs
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.');

        (lhs.trim() == name && path).then(|| rhs.to_string())
    })
}

/// Whether a completion answer is the scope of an expression and not a
/// member list. The child offers `nil`, `true`, and `if` where an
/// expression may start and never after a `.`, so one of those words in
/// the list says it could not type the receiver and answered with the
/// scope of the file instead.
fn answered_the_scope(result: &Value) -> bool {
    let items = result
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| result.as_array());

    items.is_some_and(|items| {
        items.iter().any(|i| {
            matches!(
                i.get("label").and_then(Value::as_str),
                Some("nil" | "true" | "false" | "if" | "function" | "not")
            )
        })
    })
}

/// Gives an item the call its signature describes, when it carries no
/// insert of its own: `earn(${1:amount})$0`, or `alive()` for a
/// signature with no argument.
pub(crate) fn set_call(item: &mut Value, label: &str, detail: &str, snippets: bool) {
    if item.get("insertText").is_some() || item.pointer("/textEdit/newText").is_some() {
        return;
    }

    let Some(insert) = call_snippet(label, detail) else {
        return;
    };

    match snippets {
        true => {
            item["insertText"] = json!(insert);
            item["insertTextFormat"] = json!(2);
        }

        // With no snippet support the placeholders would land as
        // literal text; an empty pair is what the editor can take.
        false => item["insertText"] = json!(format!("{label}()")),
    }
}

/// The snippet a signature calls for: one placeholder per parameter,
/// named the way the signature names it.
pub(crate) fn call_snippet(label: &str, detail: &str) -> Option<String> {
    let rest = match detail.strip_prefix('<') {
        Some(after) => &detail[after.find('>')? + 2..],

        None => detail,
    };
    let inner = rest.strip_prefix('(')?;
    let mut depth = 0i32;
    let mut prev = ' ';
    let mut end = None;

    for (i, c) in inner.char_indices() {
        if c == '>' && prev == '-' {
            prev = c;

            continue;
        }

        prev = c;

        match c {
            '(' | '{' | '[' | '<' => depth += 1,
            ')' if depth == 0 => {
                end = Some(i);

                break;
            }
            ')' | '}' | ']' | '>' => depth -= 1,
            _ => {}
        }
    }

    let params = &inner[..end?];

    if params.trim().is_empty() {
        return Some(format!("{label}()"));
    }

    let mut slots = Vec::new();
    let mut depth = 0i32;
    let mut prev = ' ';
    let mut part = String::new();

    for c in params.chars().chain(std::iter::once(',')) {
        if c == '>' && prev == '-' {
            prev = c;
            part.push(c);

            continue;
        }

        prev = c;

        match c {
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' | '>' => depth -= 1,
            ',' if depth == 0 => {
                // A vararg takes as many arguments as the caller has,
                // so it fills no slot of its own.
                if part.trim_start().starts_with("...") {
                    part.clear();

                    continue;
                }

                let name = part
                    .split(':')
                    .next()
                    .unwrap_or(&part)
                    .trim()
                    .trim_end_matches('?')
                    .to_string();
                let name = match name.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && !name.is_empty()
                {
                    true => name,

                    false => format!("v{}", slots.len() + 1),
                };
                slots.push(format!("${{{}:{name}}}", slots.len() + 1));
                part.clear();

                continue;
            }
            _ => {}
        }

        part.push(c);
    }

    match slots.is_empty() {
        true => Some(format!("{label}()")),

        false => Some(format!("{label}({})$0", slots.join(", "))),
    }
}

/// A record type without the fields the struct keeps private: the
/// detail of `to_table` prints every one, which names what the type
/// hides from a reader outside the impl.
pub(crate) fn hide_record(detail: &str, private: &HashSet<String>) -> String {
    let Some(open) = detail.find("{ ") else {
        return detail.to_string();
    };
    let Some(close) = detail[open..].find(" }") else {
        return detail.to_string();
    };
    let body = &detail[open + 2..open + close];
    let kept: Vec<&str> = body
        .split(", ")
        .filter(|part| {
            let name = part.split(':').next().unwrap_or(part).trim();

            !private.contains(name.trim_end_matches('?'))
        })
        .collect();

    format!(
        "{}{{ {} }}{}",
        &detail[..open],
        kept.join(", "),
        &detail[open + close + 2..]
    )
}

/// Whether the child's own mapping already puts the caret after the
/// same access. The emit copies most of them, and moving one that
/// landed right would cost the member list it already answers.
pub(crate) fn lands_on_member(
    doc: &Doc,
    line: u32,
    character: u32,
    base: &str,
    sep: char,
    prefix: usize,
) -> bool {
    let (sl, sc) = doc.to_shadow(line, character);
    let Some(text) = doc.shadow.lines().nth(sl as usize) else {
        return false;
    };
    let Some(at) = offset_of(text, 0, sc) else {
        return false;
    };
    let head = &text[..at.min(text.len())];
    let head = &head[..head.len() - prefix.min(head.len())];
    let receiver = base.rsplit('.').next().unwrap_or(base);

    head.strip_suffix(sep)
        .is_some_and(|h| h.ends_with(receiver))
}

/// The separator right before the word at `offset`, when one is there.
pub(crate) fn sep_of(source: &str, offset: usize) -> Option<char> {
    let head = &source[..offset.min(source.len())];
    let word = head.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');

    word.chars().next_back().filter(|c| matches!(c, '.' | ':'))
}

/// The separator a member access at the caret uses, `.` or `:`, when
/// the caret sits in a member name. `None` anywhere else.
pub(crate) fn member_position(doc: &Doc, line: u32, character: u32) -> Option<char> {
    let text = doc.source.lines().nth(line as usize)?;
    let head: String = text.chars().take(character as usize).collect();
    let word = head.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    let sep = word.chars().next_back()?;

    (matches!(sep, '.' | ':') && !word.ends_with("::")).then_some(sep)
}

/// A signature without the receiver a colon passes: `(Account, number)
/// -> number` reads `(number) -> number`.
pub(crate) fn drop_receiver(detail: &str) -> Option<String> {
    // `<U>(read T[], f: ...) -> U[]` keeps its type parameters.
    let (head, rest) = match detail.strip_prefix('<') {
        Some(after) => {
            let close = after.find('>')? + 2;

            (&detail[..close], &detail[close..])
        }

        None => ("", detail),
    };
    let inner = rest.strip_prefix('(')?;
    let mut depth = 0i32;
    let mut cut = None;
    let mut prev = ' ';

    for (k, c) in inner.char_indices() {
        // The `>` of a `->` closes nothing; reading it as a bracket
        // walks the depth below zero and cuts the wrong parameter.
        if c == '>' && prev == '-' {
            prev = c;

            continue;
        }

        prev = c;

        match c {
            '(' | '{' | '[' | '<' => depth += 1,
            ')' if depth == 0 => {
                cut = Some((k, k));

                break;
            }
            ')' | '}' | ']' | '>' => depth -= 1,
            ',' if depth == 0 => {
                cut = Some((k, k + 1));

                break;
            }
            _ => {}
        }
    }

    let (_, end) = cut?;
    let tail = inner[end..].trim_start();

    Some(format!("{head}({tail}"))
}

/// The private fields of every struct the file declares.
pub(crate) fn private_fields(doc: &Doc) -> HashSet<String> {
    doc.shapes
        .iter()
        .chain(doc.import_shapes.iter())
        .filter_map(|s| match s {
            alloy::declarations::Shape::Struct { fields, .. } => Some(fields),

            _ => None,
        })
        .flatten()
        .filter(|(_, private)| *private)
        .map(|(f, _)| f.clone())
        .collect()
}

/// A constructor signature without the fields the struct keeps private:
/// they have a default, so no caller writes them.
pub(crate) fn hide_private(detail: &str, private: &HashSet<String>) -> String {
    let Some(open) = detail.find("({ ") else {
        return detail.to_string();
    };
    let Some(close) = detail[open..].find(" }) -> ") else {
        return detail.to_string();
    };
    let body = &detail[open + 3..open + close];
    let kept: Vec<&str> = body
        .split(", ")
        .filter(|part| {
            let name = part.split(':').next().unwrap_or(part).trim();

            !private.contains(name.trim_end_matches('?'))
        })
        .collect();

    format!(
        "{}({{ {} }}{}",
        &detail[..open],
        kept.join(", "),
        &detail[open + close + 2..]
    )
}

/// Sets the detail of each child name to its class in the sourcemap.
/// The list names every child of one instance, so each node whose
/// children hold all the names may be that instance. A name takes a
/// class when those nodes agree on it, and else shows no detail.
pub(crate) fn child_details(tree: &Value, items: &mut [Value]) {
    fn walk<'a>(node: &'a Value, names: &[&str], out: &mut HashMap<&'a str, HashSet<&'a str>>) {
        let children = node
            .get("children")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let holds_all = names
            .iter()
            .all(|n| children.iter().any(|c| c["name"] == *n));

        for child in children {
            if holds_all
                && let Some(name) = child["name"].as_str()
                && let Some(class) = child["className"].as_str()
            {
                out.entry(name).or_default().insert(class);
            }

            walk(child, names, out);
        }
    }

    let names: Vec<String> = items
        .iter()
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut classes = HashMap::new();

    if !names.is_empty() {
        walk(tree, &names, &mut classes);
    }

    for item in items {
        let class = item["label"]
            .as_str()
            .and_then(|l| classes.get(l))
            .filter(|c| c.len() == 1)
            .and_then(|c| c.iter().next().map(|c| c.to_string()));
        let Some(obj) = item.as_object_mut() else {
            continue;
        };

        match class {
            Some(class) => {
                obj.insert("detail".to_string(), json!(class));
            }

            None => {
                obj.remove("detail");
            }
        }
    }
}

/// The entries a module path can continue with: the project's aliases
/// when nothing is typed, and `@self` in an `init` file, the children of
/// the sourcemap under `@game/`, and otherwise the directories and the
/// modules of the resolved directory. Each is `(label, kind, detail)`.
pub(crate) fn module_entries(
    dir: &Path,
    root: Option<&Path>,
    head: &str,
    sourcemap: &str,
    own: Option<&Path>,
) -> Vec<(String, u64, String)> {
    let mut out = Vec::new();
    // The compiler reads `@self` only in an `init` file.
    let has_self = own.is_some_and(alloy::build::is_init);

    if head.is_empty() {
        if has_self {
            out.push((
                "@self/".to_string(),
                19,
                "this file's directory".to_string(),
            ));
        }
        out.push(("../".to_string(), 19, "the parent directory".to_string()));

        for (name, target) in project_aliases(dir, root) {
            out.push((
                format!("@{name}/"),
                19,
                format!("alias: {}", target.display()),
            ));
        }

        // The Roblox services: `@game` takes a list in braces, and
        // `@game/X` names one. A path past a service is an instance
        // path, which the sourcemap answers for.
        out.push((
            "@game".to_string(),
            9,
            "the Roblox services, in braces".to_string(),
        ));
        out.push((
            "@game/".to_string(),
            19,
            match root.is_some_and(|r| r.join(sourcemap).is_file()) {
                true => format!("one Roblox service, or the DataModel from {sourcemap}"),

                false => "one Roblox service".to_string(),
            },
        ));
    }

    if let Some(rest) = head.strip_prefix("@game/") {
        // The first segment is a service, and `context_items` lists
        // those with their class summaries. From the second segment on
        // the path names an instance, so the sourcemap answers.
        if rest.is_empty() {
            return out;
        }

        if let Some(root) = root
            && let Ok(text) = std::fs::read_to_string(root.join(sourcemap))
            && let Ok(tree) = serde_json::from_str::<Value>(&text)
        {
            let mut node = &tree;

            for part in rest.split('/').filter(|p| !p.is_empty()) {
                let Some(next) = node
                    .get("children")
                    .and_then(Value::as_array)
                    .and_then(|c| c.iter().find(|c| c["name"] == part))
                else {
                    return out;
                };
                node = next;
            }

            for child in node
                .get("children")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(name) = child["name"].as_str() {
                    let class = child["className"].as_str().unwrap_or("Instance");
                    let has_children = child
                        .get("children")
                        .and_then(Value::as_array)
                        .is_some_and(|c| !c.is_empty());
                    let label = if has_children {
                        format!("{name}/")
                    } else {
                        name.to_string()
                    };
                    out.push((label, 19, class.to_string()));
                }
            }
        }

        return out;
    }

    // A directory to list: relative, `@self`, or an alias.
    let base = if let Some(rest) = head.strip_prefix("@self/") {
        has_self.then(|| imports::lexical(dir, rest))
    } else if let Some(rest) = head.strip_prefix('@') {
        let (alias, tail) = rest.split_once('/').unwrap_or((rest, ""));

        project_aliases(dir, root)
            .into_iter()
            .find(|(n, _)| n == alias)
            .map(|(_, target)| imports::lexical(&target, tail))
    } else {
        Some(imports::lexical(dir, head))
    };

    let Some(base) = base else {
        return out;
    };
    let Ok(entries) = std::fs::read_dir(&base) else {
        return out;
    };
    let mut seen = HashSet::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();

        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }

        // A module never imports itself.
        if own.is_some_and(|own| normalize(&path) == normalize(own)) {
            continue;
        }

        if path.is_dir() {
            if seen.insert(name.clone()) {
                out.push((format!("{name}/"), 19, "directory".to_string()));
            }

            continue;
        }

        // A data file keeps its extension: the path names the file, and
        // the emit drops the extension itself.
        if let Some(format) = alloy::data::Format::of(&name) {
            if seen.insert(name.clone()) {
                out.push((name.clone(), 17, format!("{} data", format.name())));
            }

            continue;
        }

        let stem = ["d.aly", "aly", "alx", "luau", "lua"]
            .iter()
            .find_map(|ext| name.strip_suffix(&format!(".{ext}")));

        // A `.server` or `.client` file is a script, not a module: it
        // returns nothing, and Roblox runs it on its own.
        if let Some(stem) = stem
            && stem != "init"
            && !alloy::modules::is_script(&name)
            && seen.insert(stem.to_string())
        {
            out.push((stem.to_string(), 9, name.clone()));
        }
    }

    out.sort_by(|a, b| a.0.cmp(&b.0));

    out
}

/// A snippet without its placeholders, for an editor that takes none.
pub(crate) fn plain_snippet(insert: &str) -> String {
    let mut out = String::new();
    let mut rest = insert;

    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];

        // `\$` is a `$` of the text, as a macro name writes it.
        if out.ends_with('\\') {
            out.pop();
            out.push('$');
            rest = after;
        } else if let Some(body) = after.strip_prefix('{') {
            let end = body.find('}').unwrap_or(body.len());
            out.push_str(body[..end].split_once(':').map_or("", |(_, name)| name));
            rest = &body[(end + 1).min(body.len())..];
        } else {
            let end = after
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after.len());
            rest = &after[end..];
        }
    }

    out.push_str(rest);

    collapse_empty_arguments(&out)
}

/// `Score($1, $2)` loses both placeholders in a plain insert; the
/// separators they stood between would read as empty arguments.
pub(crate) fn collapse_empty_arguments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;

    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|i| open + i) else {
            break;
        };
        let inner = &rest[open + 1..close];
        out.push_str(&rest[..=open]);

        if !inner
            .trim_matches(|c: char| c == ',' || c.is_whitespace())
            .is_empty()
        {
            out.push_str(inner);
        }

        out.push(')');
        rest = &rest[close + 1..];
    }

    out.push_str(rest);

    out
}

pub(crate) fn payload_types(signature: &str) -> Vec<String> {
    let Some(open) = signature.find('(') else {
        return Vec::new();
    };
    // The `)` that closes the list: a return type `()` has one too.
    let mut depth = 0i32;
    let Some(close) = signature[open..].char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }

        (depth == 0).then_some(open + i)
    }) else {
        return Vec::new();
    };
    let inner = &signature[open + 1..close];
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;

    for (i, c) in inner.char_indices() {
        match c {
            '(' | '{' | '<' | '[' => depth += 1,
            // The `>` of `->` closes nothing.
            '>' if inner[..i].ends_with('-') => {}
            ')' | '}' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }

    let last = inner[start..].trim();

    if !last.is_empty() {
        out.push(last.to_string());
    }

    out
}

/// The trait whose body holds `line`, with each method's name and the
/// signature the trait writes. A trait stands at the margin, so its
/// `end` is the first `end` in column zero under it.
pub(crate) fn enclosing_trait(source: &str, line: u32) -> Option<(String, Vec<(String, String)>)> {
    let lines: Vec<&str> = source.lines().collect();
    let at = line as usize;
    let head = (0..=at.min(lines.len().saturating_sub(1)))
        .rev()
        .find(|i| {
            let text = lines[*i];

            text.starts_with("trait ")
                || text.starts_with("export trait ")
                || text.starts_with("global trait ")
        })?;
    let name: String = lines[head]
        .trim_start_matches("export ")
        .trim_start_matches("global ")
        .trim_start_matches("trait ")
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    // The caret has to sit inside the body.
    let close = (head + 1..lines.len()).find(|i| lines[*i] == "end")?;

    if at <= head || at > close {
        return None;
    }

    let mut methods = Vec::new();

    for text in &lines[head + 1..close] {
        let body = text.trim();
        let body = body.strip_prefix("private ").unwrap_or(body);
        let body = body.strip_prefix("public ").unwrap_or(body);
        let Some(rest) = body.strip_prefix("function ") else {
            continue;
        };
        let label: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();

        if label.is_empty() || !rest[label.len()..].starts_with(['(', '<']) {
            continue;
        }

        let signature = rest[label.len()..].to_string();
        methods.push((label, signature));
    }

    (!methods.is_empty()).then_some((name, methods))
}

/// The labels a completion answer already holds.
fn labels_of(result: &Value) -> Vec<String> {
    result
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| result.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i["label"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the caret takes a member of `self`, after a `.` or a `:`.
/// The methods a table takes from the `table` library: the name, the
/// signature with no receiver, and what the method does. The names are
/// `alloy::desugar::TABLE_METHODS`; a test holds the two lists equal.
const TABLE_METHODS: &[(&str, &str, &str)] = &[
    (
        "insert",
        "(value: T)",
        "Adds a value at the end. `t:insert(index, value)` puts it at `index` and moves the rest up.",
    ),
    (
        "remove",
        "(index: number?): T?",
        "Takes out the value at `index`, the last one with no index, and returns it.",
    ),
    (
        "find",
        "(value: T, init: number?): number?",
        "The index of the first item equal to `value`, from `init` on, or nil.",
    ),
    (
        "sort",
        "(less: ((T, T) -> boolean)?)",
        "Sorts the items in place, by `<` or by `less`.",
    ),
    (
        "concat",
        "(sep: string?, i: number?, j: number?): string",
        "Joins the items `i` to `j` into one string, with `sep` between them.",
    ),
    (
        "clear",
        "()",
        "Removes every key. The table keeps its capacity.",
    ),
    (
        "clone",
        "(): { T }",
        "A copy of the table one level deep, not frozen.",
    ),
    (
        "freeze",
        "(): { T }",
        "Makes the table read only, and returns it.",
    ),
    ("isfrozen", "(): boolean", "Whether the table is read only."),
    (
        "unpack",
        "(i: number?, j: number?): ...T",
        "The items `i` to `j` as separate values.",
    ),
    (
        "move",
        "(from: number, to: number, at: number, into: { T }?): { T }",
        "Copies the items `from` to `to` to index `at`, of this table or of `into`.",
    ),
    (
        "maxn",
        "(): number",
        "The largest positive number key of the table.",
    ),
];

/// The methods a string takes on top of the `string` library: the name,
/// the signature with no receiver, and what the method does. The names
/// are `alloy::desugar::STRING_METHODS`; a test holds the two lists
/// equal.
const STRING_METHODS: &[(&str, &str, &str)] = &[
    (
        "trim",
        "(): string",
        "The string with no whitespace at its start or its end.",
    ),
    (
        "trim_start",
        "(): string",
        "The string with no whitespace at its start.",
    ),
    (
        "trim_end",
        "(): string",
        "The string with no whitespace at its end.",
    ),
    (
        "starts_with",
        "(prefix: string): boolean",
        "Whether the string starts with `prefix`.",
    ),
    (
        "ends_with",
        "(suffix: string): boolean",
        "Whether the string ends with `suffix`.",
    ),
    (
        "contains",
        "(part: string): boolean",
        "Whether the string holds `part`. `part` is plain text, not a pattern.",
    ),
    (
        "pad_start",
        "(width: number, fill: string?): string",
        "The string with `fill` in front, a space with no `fill`, until it is `width` bytes long.",
    ),
    (
        "pad_end",
        "(width: number, fill: string?): string",
        "The string with `fill` after it, a space with no `fill`, until it is `width` bytes long.",
    ),
];

/// The last line of the documentation of a method: where a method of
/// the `table` library comes from.
fn library_note(table: bool, label: &str) -> String {
    match table {
        true => format!("\n\nFrom the `table` library: `table.{label}`."),

        false => String::new(),
    }
}

/// Whether the caret follows a `:` on a string. The child lists the
/// functions of the `string` library there.
fn string_receiver(source: &str, offset: usize, taken: &[String]) -> bool {
    after_colon(source, offset)
        && ["upper", "gsub"]
            .iter()
            .all(|m| taken.iter().any(|t| t == m))
}

/// `t:shuffle()`, which an array has when `AlloyExperimentalTableShuffle`
/// is on too. Luau's `table` has no such function, so the name stays
/// out of `TABLE_METHODS`.
const SHUFFLE_METHOD: (&str, &str, &str) = (
    "shuffle",
    "(seed: number?)",
    "Puts the items in a random order, in place. The same seed gives the same order on every platform.",
);

/// The methods of the `table` library that read no item: a dictionary
/// takes them too.
const ANY_TABLE: [&str; 4] = ["clear", "clone", "freeze", "isfrozen"];

/// What the value before a `:` is, for the methods of the `table`
/// library. A record, a class, `nil`, `any`, and a name that does not
/// resolve are `Other`, and take none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Receiver {
    /// `{T}`, and `{}` before it has an item.
    Array,
    /// `{ [K]: V }` with no field of its own.
    Dictionary,
    Other,
}

/// The id of the hover that asks the child for the receiver of the
/// completion at this place. No editor sends an id of this form.
pub(crate) fn receiver_id(uri: &str, line: u32, character: u32) -> String {
    format!("alloy:receiver:{line}:{character}:{uri}")
}

/// The offset of the last character of the name before the `:` the
/// caret follows: the `d` of `world:`, and of `self.world:`.
///
/// ponytail: `f():` and `xs[1]:` have no name to hover, so they take
/// no method of the library. Hover the `)` or the `]` if that matters.
pub(crate) fn receiver_end(source: &str, offset: usize) -> Option<usize> {
    if !after_colon(source, offset) {
        return None;
    }

    let word = |c: char| c.is_alphanumeric() || c == '_';
    let before = source[..offset].trim_end_matches(word).strip_suffix(':')?;
    let (at, last) = before.char_indices().next_back()?;

    word(last).then_some(at)
}

/// The type the child's hover of a value writes: the code block holds
/// `local xs: {number}`, `const xs: {number}`, `type world =
/// *error-type*`, or the type alone for a field.
pub(crate) fn hover_type(hover: &str) -> &str {
    let block = hover.split("```").nth(1).unwrap_or(hover);
    let block = block.strip_prefix("luau").unwrap_or(block).trim();
    let written = match block {
        _ if block.starts_with("local ") || block.starts_with("const ") => {
            block.split_once(": ").map_or("", |(_, t)| t)
        }

        _ if block.starts_with("type ") => block.split_once(" = ").map_or("", |(_, t)| t),

        _ => block,
    };

    written.trim()
}

/// What a written type is. An alias the file declares reads as the
/// type it names, `type List = { number }`.
///
/// ponytail: an alias another module exports is `Other`, so a value of
/// it takes no method. Ask the child for the hover of the alias if
/// that matters.
pub(crate) fn receiver_of(written: &str, source: &str) -> Receiver {
    let alias = source.lines().find_map(|line| {
        let line = line.trim_start();
        let rest = line.strip_prefix("export ").unwrap_or(line);

        rest.strip_prefix("type ")?
            .strip_prefix(written)?
            .trim_start()
            .strip_prefix('=')
    });
    let written = alias.filter(|_| !written.is_empty()).unwrap_or(written);
    let Some(inner) = written
        .trim()
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
    else {
        return Receiver::Other;
    };
    let inner = inner.trim();

    // A table with a metatable is an object, whatever its items are.
    if inner.contains("@metatable") {
        return Receiver::Other;
    }

    // A `:` outside every bracket names a field or closes an indexer.
    let (mut depth, mut colon, mut comma, mut last) = (0i32, false, false, ' ');

    for c in inner.chars() {
        match c {
            '{' | '(' | '[' | '<' => depth += 1,

            '}' | ')' | ']' => depth -= 1,

            // Not the `>` of `->`.
            '>' if last != '-' => depth -= 1,

            ':' if depth == 0 => colon = true,

            ',' if depth == 0 => comma = true,

            _ => {}
        }

        last = c;
    }

    match (colon, inner.starts_with('[') && !comma) {
        (false, _) => Receiver::Array,

        (true, true) => Receiver::Dictionary,

        (true, false) => Receiver::Other,
    }
}

/// Whether the caret follows the `:` of a method call, and not the `:`
/// of a type, a cast, or a ternary.
fn after_colon(source: &str, offset: usize) -> bool {
    let head = source[..offset].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');

    // A `::` is a cast, and a `:` after a space starts a type.
    let Some(before) = head.strip_suffix(':') else {
        return false;
    };
    if !before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ')' | ']')) {
        return false;
    }

    // `local x:` and `function f(a:` name a type next, with or without
    // the space.
    let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    let words = line.trim_start();
    let declares =
        (words.starts_with("local ") || words.starts_with("const ")) && !words.contains('=');
    let in_params =
        words.contains("function") && words.matches('(').count() > words.matches(')').count();

    !(declares || in_params)
}

/// The items of a completion result, a list or the `items` of one.
fn items_of(result: &mut Value) -> Option<&mut Vec<Value>> {
    match result {
        Value::Array(v) => Some(v),

        Value::Object(o) => o.get_mut("items").and_then(Value::as_array_mut),

        _ => None,
    }
}

/// Whether the function of an `impl` that holds the caret takes no
/// `self`.
///
/// ponytail: the nearest member head above the caret decides, so a
/// `function` statement at the start of a line inside a method reads as
/// a member. Walk the block structure if that matters.
fn in_static_function(source: &str, offset: usize) -> bool {
    source[..offset.min(source.len())]
        .lines()
        .rev()
        .filter(|l| l.starts_with([' ', '\t']))
        .find_map(context::method_rest)
        .is_some_and(|rest| {
            !rest
                .split_once('(')
                .is_some_and(|(_, params)| params.trim_start().starts_with("self"))
        })
}

fn takes_a_self_member(source: &str, offset: usize) -> bool {
    let head = source[..offset].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');

    if !head.ends_with(['.', ':']) {
        return false;
    }

    let sigil = head.len() - 1;
    let from = head[..sigil]
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(|i| i + 1)
        .unwrap_or(0);

    &head[from..sigil] == "self"
}

/// One method of an `impl`: its label, the signature the source wrote,
/// and whether it takes a receiver.
pub(crate) type ImplMethod = (String, String, bool);

/// The methods every `impl` of a struct writes, each as its label, the
/// signature the source wrote, and whether it takes a receiver. A method
/// with no receiver is a static, which no `self.` reaches.
pub(crate) fn impl_methods(source: &str, target: &str, private_too: bool) -> Vec<ImplMethod> {
    let mut out = Vec::new();
    let mut inside = false;

    for line in source.lines() {
        let text = line.trim();
        let head = text.strip_prefix("export ").unwrap_or(text);
        let head = head.strip_prefix("global ").unwrap_or(head);

        if let Some(rest) = head.strip_prefix("impl ") {
            // `impl Shape for Sq` writes on the type after `for`.
            let named = rest.split(" for ").last().unwrap_or(rest).trim();
            inside = named
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .eq(target.chars());

            continue;
        }

        // An impl body is indented; a line at the margin closes it. A
        // blank line has no margin and closes nothing.
        if !text.is_empty() && !line.starts_with([' ', '\t']) && text != "end" {
            inside = false;
        }

        if !inside {
            continue;
        }

        let private = text.starts_with("private ");
        let Some(rest) = context::method_rest(text) else {
            continue;
        };
        let label: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();

        if label.is_empty() || !rest[label.len()..].starts_with(['(', '<']) {
            continue;
        }

        let signature = &rest[label.len()..];

        if private && !private_too {
            continue;
        }

        out.push((label, as_type(signature), signature.contains("(self")));
    }

    out
}

/// A header the source wrote, as the type of the function it declares:
/// `(self, n: number): T` reads `(self, n: number) -> T`.
fn as_type(signature: &str) -> String {
    let mut depth = 0i32;

    for (at, c) in signature.char_indices() {
        match c {
            '(' => depth += 1,

            ')' => {
                depth -= 1;

                if depth > 0 {
                    continue;
                }

                let tail = signature[at + 1..].trim_start();

                return match tail.strip_prefix(':') {
                    Some(ret) => format!("{}) -> {}", &signature[..at], ret.trim()),

                    None => signature[..=at].to_string(),
                };
            }

            _ => {}
        }
    }

    signature.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The emit routes a call by the names of one list, and the editor
    /// lists the names of the other.
    #[test]
    fn the_table_methods_are_the_ones_the_emit_routes() {
        let listed: Vec<&str> = TABLE_METHODS.iter().map(|(label, _, _)| *label).collect();
        assert_eq!(listed, alloy::desugar::TABLE_METHODS);
    }

    #[test]
    fn the_string_methods_are_the_ones_the_emit_routes() {
        let listed: Vec<&str> = STRING_METHODS.iter().map(|(label, _, _)| *label).collect();
        assert_eq!(listed, alloy::desugar::STRING_METHODS);
    }

    #[test]
    fn a_colon_on_a_string_takes_the_string_methods() {
        let string = ["upper".to_string(), "gsub".to_string()];
        let array = ["push".to_string(), "swap_remove".to_string()];

        assert!(string_receiver("name:", 5, &string));
        assert!(!string_receiver("name:", 5, &array));
        assert!(!string_receiver("local name:", 11, &string));
    }

    #[test]
    fn a_method_call_colon_is_told_from_a_type_colon() {
        let at = |src: &str| after_colon(src, src.len());

        assert!(at("xs:"));
        assert!(at("local n = t.items:ins"));
        assert!(at("f():"));
        // A type goes here, and a field, and a cast.
        assert!(!at("local x:"));
        assert!(!at("local function f(a:"));
        assert!(!at("xs."));
        assert!(!at("x ::"));
        assert!(!at("c ? a :"));
    }
}
