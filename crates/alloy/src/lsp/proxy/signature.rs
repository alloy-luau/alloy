//! Signature help after the child's answer. The receiver of a method
//! call leaves the label, and each generic takes the type of the
//! argument that fixes it.
//!
//! luau-lsp filled the generics itself with the old solver. With the
//! new solver it prints `<T>(first: T)` for a call that holds `1`.

use serde_json::{Value, json};

use super::completion::{hover_type, open_brackets};
use super::dispatch::label_entries;

/// The key of one signature question: the answers about its arguments
/// come under it (`State::arguments`).
pub(crate) fn call_key(uri: &str, line: u32, character: u32) -> String {
    format!("{line}:{character}:{uri}")
}

/// The id of the hover that asks for the type of one argument.
pub(crate) fn argument_id(index: usize, key: &str) -> String {
    format!("alloy:arg:{index}:{key}")
}

/// The index and the key an [`argument_id`] holds.
pub(crate) fn argument_of(id: &str) -> Option<(usize, &str)> {
    let (index, key) = id.strip_prefix("alloy:arg:")?.split_once(':')?;

    Some((index.parse().ok()?, key))
}

/// Whether the call open at `offset` is `x:m(`.
pub(crate) fn is_method_call(src: &str, offset: usize) -> bool {
    super::completion::open_paren_word(src, offset)
        .is_some_and(|(start, _, _)| src[..start].ends_with(':') && !src[..start].ends_with("::"))
}

/// The byte range of each argument of the call open at `offset` that a
/// comma ends. The argument under the caret is not one of them.
pub(crate) fn finished_arguments(src: &str, offset: usize) -> Vec<(usize, usize)> {
    let Some(&(open, _, _)) = open_brackets(src, offset)
        .iter()
        .rev()
        .find(|(_, c, _)| *c == '(')
    else {
        return Vec::new();
    };
    let list = &src[open + 1..offset.min(src.len())];
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0;
    let mut chars = list.char_indices();

    while let Some((i, c)) = chars.next() {
        match quote {
            Some(_) if c == '\\' => {
                chars.next();
            }

            Some(q) if c == q => quote = None,

            Some(_) => {}

            None => match c {
                '"' | '\'' | '`' => quote = Some(c),

                '(' | '[' | '{' => depth += 1,

                ')' | ']' | '}' => depth -= 1,

                ',' if depth == 0 => {
                    let text = &list[start..i];
                    let from = start + (text.len() - text.trim_start().len());

                    out.push((open + 1 + from, open + 1 + from + text.trim().len()));
                    start = i + 1;
                }

                _ => {}
            },
        }
    }

    out
}

/// The type an argument has, from the child's hover of it, on one line.
pub(crate) fn argument_type(hover: &str) -> Option<String> {
    let written = hover_type(hover);
    let written = match written.rsplit_once(" (") {
        // `string (5 bytes)`, the hover of a string literal.
        Some((head, tail)) if tail.ends_with(" bytes)") => head,

        _ => written,
    };
    let line = written.split_whitespace().collect::<Vec<_>>().join(" ");
    let unknown = ["", "nil", "any", "unknown", "never"].contains(&line.as_str())
        || line.contains("*error-type*")
        || line.contains(" where ")
        || line.starts_with("function ");

    match line.as_str() {
        _ if unknown => None,

        "true" | "false" => Some("boolean".to_string()),

        _ if line.starts_with('"') => Some("string".to_string()),

        _ => Some(line),
    }
}

/// `x:m(` passes the receiver, so the label starts at the first value
/// the author writes. `x.m(` keeps `self`: the author passes it there.
pub(crate) fn drop_receiver_entry(result: &mut Value) {
    for sig in signatures(result) {
        let label = sig["label"].as_str().unwrap_or("").to_string();
        let entries = label_entries(&label);
        let Some(&(start, end)) = entries.first() else {
            continue;
        };
        let first = &label[start..end];
        let listed = |text: &str| {
            sig["parameters"]
                .as_array()
                .is_some_and(|ps| ps.iter().any(|p| p["label"].as_str() == Some(text)))
        };
        // An overload names no parameter, `(World, Entity<T>)`: the
        // child's own list starts after the receiver.
        let unnamed = sig["parameters"]
            .as_array()
            .is_some_and(|ps| ps.len() + 1 == entries.len())
            && !listed(first);

        if first != "self" && !first.starts_with("self:") && !unnamed {
            continue;
        }

        let rest = entries.get(1).map_or(end, |next| next.0);
        sig["label"] = json!(format!("{}{}", &label[..start], &label[rest..]));

        if let Some(parameters) = sig.get_mut("parameters").and_then(Value::as_array_mut) {
            parameters.retain(|p| p["label"].as_str() != Some(first));
        }
    }
}

/// Each generic of a label takes the type of the argument that fixes
/// it: `pick<T>(first: T, second: T)` with `1` given reads
/// `pick(first: number, second: number)`. `given` holds one type for
/// each entry of the label, in order.
pub(crate) fn bind_generics(result: &mut Value, given: &[Option<String>]) {
    for sig in signatures(result) {
        let label = sig["label"].as_str().unwrap_or("").to_string();
        let Some(bound) = with_generics(&label, given) else {
            continue;
        };
        let before: Vec<&str> = label_entries(&label)
            .into_iter()
            .map(|(s, e)| &label[s..e])
            .collect();
        let after: Vec<&str> = label_entries(&bound)
            .into_iter()
            .map(|(s, e)| &bound[s..e])
            .collect();

        // A parameter is the text of its entry, so it follows the entry.
        for p in sig
            .get_mut("parameters")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let at = p["label"]
                .as_str()
                .and_then(|text| before.iter().position(|entry| *entry == text));

            if let Some(text) = at.and_then(|k| after.get(k)) {
                p["label"] = json!(text);
            }
        }

        sig["label"] = json!(bound);
    }
}

fn signatures(result: &mut Value) -> impl Iterator<Item = &mut Value> {
    result
        .get_mut("signatures")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// The label with each generic an argument fixes written as the type,
/// and out of the `<...>` list. `None` when no argument fixes one.
fn with_generics(label: &str, given: &[Option<String>]) -> Option<String> {
    let open = label.find('(')?;
    let head = label[..open].strip_suffix('>')?;
    let lt = head.rfind('<')?;
    let names: Vec<&str> = head[lt + 1..].split(',').map(str::trim).collect();
    let mut bound: Vec<(&str, &str)> = Vec::new();

    for (&(start, end), given) in label_entries(label).iter().zip(given) {
        let entry = &label[start..end];
        // `name: Type`, or the type alone.
        let written = match entry.split_once(": ") {
            Some((name, ty)) if name.chars().all(|c| c.is_alphanumeric() || c == '_') => ty,

            _ => entry,
        };

        if let Some(given) = given {
            bind(written, given, &names, &mut bound);
        }
    }

    if bound.is_empty() {
        return None;
    }

    let kept: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| bound.iter().all(|(b, _)| b != name))
        .collect();
    let generics = match kept.is_empty() {
        true => String::new(),

        false => format!("<{}>", kept.join(", ")),
    };

    Some(format!(
        "{}{generics}{}",
        &head[..lt],
        with_words(&label[open..], &bound)
    ))
}

/// Reads what the generics of `written` are, from the type of the
/// value given for it. The first argument that fixes a generic wins.
///
/// ponytail: this compares the text of two types. `Component<a>`
/// against `{ __T: number }` fixes nothing, because the text of the
/// argument does not name the alias. The child holds the real answer
/// and has no request for it.
fn bind<'a>(written: &'a str, given: &'a str, names: &[&str], bound: &mut Vec<(&'a str, &'a str)>) {
    let (written, given) = (written.trim(), given.trim());

    if names.contains(&written) {
        // ponytail: a type over 160 characters fills no generic, so the
        // label stays a few lines. Print it short if a label needs it.
        let fits = given.len() <= 160 && !["any", "unknown", "never"].contains(&given);

        if fits && bound.iter().all(|(name, _)| *name != written) {
            bound.push((written, given));
        }

        return;
    }

    if let Some(inner) = written.strip_suffix('?') {
        return bind(
            inner,
            given.strip_suffix('?').unwrap_or(given),
            names,
            bound,
        );
    }

    // `{ T }` against `{ number }`.
    let element = |ty: &'a str| {
        let inner = ty.strip_prefix('{')?.strip_suffix('}')?;

        (split_types(inner).len() == 1 && !inner.contains(':')).then_some(inner)
    };

    if let (Some(a), Some(b)) = (element(written), element(given)) {
        return bind(a, b, names, bound);
    }

    // `Box<T>` against `Box<number>`.
    let applied = |ty: &'a str| {
        let (head, rest) = ty.split_once('<')?;

        Some((head, split_types(rest.strip_suffix('>')?)))
    };

    if let (Some((a, left)), Some((b, right))) = (applied(written), applied(given))
        && a == b
        && left.len() == right.len()
    {
        for (l, r) in left.into_iter().zip(right) {
            bind(l, r, names, bound);
        }

        return;
    }

    // `Entity<T>` against `{ __T: number }`. The child prints an alias
    // of jecs as the table it names, and that table holds the argument
    // of the alias in one phantom field.
    //
    // ponytail: this reads the `__` of the field as "phantom". An alias
    // that wraps its argument in such a field, `{ __T: { T } }`, reads
    // wrong. Ask the child for the alias if one turns up.
    if let Some((_, arguments)) = applied(written)
        && let [argument] = arguments[..]
        && let Some(inner) = given.strip_prefix('{').and_then(|g| g.strip_suffix('}'))
        && let [field] = split_types(inner)[..]
        && let Some((name, ty)) = field.trim().split_once(": ")
        && name.starts_with("__")
    {
        bind(argument, ty, names, bound);
    }
}

/// The types of a list, split at the commas outside every bracket.
fn split_types(list: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let mut prev = ' ';

    for (i, c) in list.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,

            '>' if prev == '-' => {}

            ')' | ']' | '}' | '>' => depth -= 1,

            ',' if depth == 0 => {
                out.push(&list[start..i]);
                start = i + 1;
            }

            _ => {}
        }

        prev = c;
    }

    out.push(&list[start..]);

    out
}

/// The text with each whole word that is a bound generic written as
/// its type. A word before a `:` names a parameter or a field.
fn with_words(text: &str, bound: &[(&str, &str)]) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;

    while !rest.is_empty() {
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());

        if end == 0 {
            let c = rest.chars().next().unwrap_or(' ');
            out.push(c);
            rest = &rest[c.len_utf8()..];

            continue;
        }

        let word = &rest[..end];
        let names = rest[end..].starts_with(':') || out.ends_with('.');

        match bound.iter().find(|(name, _)| *name == word && !names) {
            Some((_, ty)) => out.push_str(ty),

            None => out.push_str(word),
        }

        rest = &rest[end..];
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn help(label: &str, parameters: &[&str]) -> Value {
        json!({ "signatures": [{
            "label": label,
            "parameters": parameters.iter().map(|p| json!({ "label": p })).collect::<Vec<_>>(),
        }] })
    }

    #[test]
    fn a_method_call_shows_no_receiver() {
        let mut got = help(
            "function World:add<a>(self: World, id: Entity, component: Component<a>) -> ()",
            &["id: Entity", "component: Component<a>"],
        );
        drop_receiver_entry(&mut got);

        assert_eq!(
            got,
            help(
                "function World:add<a>(id: Entity, component: Component<a>) -> ()",
                &["id: Entity", "component: Component<a>"],
            )
        );

        // A list that still holds the receiver loses it, and a label
        // with no receiver stays.
        let mut alone = help("function obj:m(self)", &["self"]);
        drop_receiver_entry(&mut alone);
        assert_eq!(alone, help("function obj:m()", &[]));

        // An overload with no names: the first entry is the receiver.
        let mut overload = help(
            "function World:get<a>(World, Entity, Component<a>) -> a?",
            &["Entity", "Component<a>"],
        );
        drop_receiver_entry(&mut overload);
        assert_eq!(
            overload,
            help(
                "function World:get<a>(Entity, Component<a>) -> a?",
                &["Entity", "Component<a>"],
            )
        );

        let mut plain = help("function f(a: number)", &["a: number"]);
        drop_receiver_entry(&mut plain);
        assert_eq!(plain, help("function f(a: number)", &["a: number"]));
    }

    #[test]
    fn a_colon_tells_a_method_call_from_a_dot_call() {
        assert!(is_method_call("world:add(", 10));
        assert!(is_method_call("world:add(e, ", 13));
        assert!(!is_method_call("world.add(", 10));
        assert!(!is_method_call("add(", 4));
    }

    #[test]
    fn the_finished_arguments_stop_at_the_caret() {
        let src = "pick(1, 'a, b', { 2, 3 }, f(x, y), ";
        let got: Vec<&str> = finished_arguments(src, src.len())
            .into_iter()
            .map(|(s, e)| &src[s..e])
            .collect();

        assert_eq!(got, ["1", "'a, b'", "{ 2, 3 }", "f(x, y)"]);
        assert!(finished_arguments("pick(1", 6).is_empty());
        assert!(finished_arguments("local x = 1", 11).is_empty());
    }

    #[test]
    fn a_hover_gives_the_type_of_an_argument() {
        let block = |text: &str| format!("```luau\n{text}\n```");

        assert_eq!(argument_type(&block("number")).as_deref(), Some("number"));
        assert_eq!(
            argument_type(&block("string (1 bytes)")).as_deref(),
            Some("string")
        );
        assert_eq!(
            argument_type(&block("local xs: {number}")).as_deref(),
            Some("{number}")
        );
        assert_eq!(argument_type(&block("true")).as_deref(), Some("boolean"));
        assert_eq!(
            argument_type(&block("local me: {\n    __T: nil\n}")).as_deref(),
            Some("{ __T: nil }")
        );

        for none in [
            "nil",
            "any",
            "local t: unknown",
            "type missing = *error-type*",
            "function f(a: number): ()",
        ] {
            assert_eq!(argument_type(&block(none)), None, "{none}");
        }
    }

    #[test]
    fn a_generic_takes_the_type_of_its_argument() {
        let some = |text: &str| Some(text.to_string());
        let mut got = help(
            "function pick<T>(first: T, second: T, third: { T }) -> T",
            &["first: T", "second: T", "third: { T }"],
        );
        bind_generics(&mut got, &[some("number")]);

        assert_eq!(
            got,
            help(
                "function pick(first: number, second: number, third: { number }) -> number",
                &["first: number", "second: number", "third: { number }"],
            )
        );

        // One of two generics: the other stays in the list. A field
        // named as a generic keeps its name.
        let mut two = help(
            "function set<T, a>(id: Box<T>, value: { a: a }, data: a?) -> ()",
            &["id: Box<T>", "value: { a: a }", "data: a?"],
        );
        bind_generics(&mut two, &[some("Box<string>")]);

        assert_eq!(
            two,
            help(
                "function set<a>(id: Box<string>, value: { a: a }, data: a?) -> ()",
                &["id: Box<string>", "value: { a: a }", "data: a?"],
            )
        );

        bind_generics(&mut two, &[None, None, some("number?")]);

        assert_eq!(
            two,
            help(
                "function set(id: Box<string>, value: { a: number }, data: number?) -> ()",
                &["id: Box<string>", "value: { a: number }", "data: number?"],
            )
        );

        // The child prints a jecs alias as its table. The phantom field
        // holds the argument of the alias.
        let mut jecs = help(
            "function World:set<T, a>(id: Entity<T>, component: Component<a>, data: a) -> ()",
            &["id: Entity<T>", "component: Component<a>", "data: a"],
        );
        bind_generics(&mut jecs, &[some("{ __T: nil }"), some("{ __T: number }")]);

        assert_eq!(
            jecs,
            help(
                "function World:set(id: Entity<nil>, component: Component<number>, data: number) -> ()",
                &[
                    "id: Entity<nil>",
                    "component: Component<number>",
                    "data: number"
                ],
            )
        );

        // A table with a plain field names no alias, an unknown type
        // says nothing, and a long type stays out of the label.
        let label = "function add<a>(id: Entity, component: Component<a>, data: a) -> ()";
        let long = format!("{{ __T: {{ {} }} }}", "field: number, ".repeat(12));

        for given in ["{ value: number }", "{ __T: unknown }", long.as_str()] {
            let mut none = help(label, &["id: Entity", "component: Component<a>", "data: a"]);
            bind_generics(&mut none, &[None, some(given)]);

            assert_eq!(none["signatures"][0]["label"], json!(label), "{given}");
        }
    }
}
