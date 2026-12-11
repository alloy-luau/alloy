//! The ingots in the editor: hover, completion, and code actions from
//! the project's extensions, shaped into LSP values. The host side of
//! the protocol lives in the compiler crate; this file only converts
//! byte spans to positions and joins the answers into the responses.

use serde_json::{Value, json};

use crate::lsp::doc::{Doc, position_of};

fn range_of_span(source: &str, span: &Value) -> Option<Value> {
    let a = span.as_array()?;
    let start = a.first()?.as_u64()? as usize;
    let end = a.get(1)?.as_u64()? as usize;
    let (sl, sc) = position_of(source, start.min(source.len()));
    let (el, ec) = position_of(source, end.min(source.len()));

    Some(json!({
        "start": { "line": sl, "character": sc },
        "end": { "line": el, "character": ec },
    }))
}

/// A hover reply as the LSP hover. A reply that names a Roblox class or
/// member takes the host's own hover for it from `roblox`, and the
/// ingot's `note` goes under it.
pub fn hover(
    doc: &Doc,
    hover: &Value,
    roblox: impl Fn(&str, Option<&str>) -> Option<String>,
) -> Value {
    let named = hover["roblox"]["class"]
        .as_str()
        .and_then(|class| roblox(class, hover["roblox"]["member"].as_str()));
    let text: Vec<&str> = [
        named
            .as_deref()
            .or_else(|| hover["contents"].as_str().filter(|c| !c.is_empty())),
        hover["note"].as_str().filter(|n| !n.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut out = json!({
        "contents": { "kind": "markdown", "value": text.join("\n\n---\n\n") },
    });

    if let Some(range) = range_of_span(&doc.source, &hover["span"]) {
        out["range"] = range;
    }

    out
}

/// The LSP number of an item kind word.
fn kind_code(word: &str) -> u64 {
    const KINDS: &[&str] = &[
        "text",
        "method",
        "function",
        "constructor",
        "field",
        "variable",
        "class",
        "interface",
        "module",
        "property",
        "unit",
        "value",
        "enum",
        "keyword",
        "snippet",
        "color",
        "file",
        "reference",
        "folder",
        "enummember",
        "constant",
        "struct",
        "event",
        "operator",
        "typeparameter",
    ];

    KINDS
        .iter()
        .position(|k| *k == word)
        .map(|i| i as u64 + 1)
        .unwrap_or(1)
}

/// Completion items as the LSP shapes them. An item with a span becomes
/// a text edit over it; one without inserts at the cursor.
pub fn completion_items(doc: &Doc, items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .filter_map(|i| {
            let label = i["label"].as_str()?;
            let mut item = json!({ "label": label });

            if let Some(k) = i["kind"].as_str() {
                item["kind"] = json!(kind_code(k));
            }

            if let Some(d) = i["detail"].as_str() {
                item["detail"] = json!(d);
            }

            if let Some(d) = i["documentation"].as_str() {
                // A color item's documentation is its hex value, which the
                // editor draws as a swatch when it is a plain string.
                if i["kind"].as_str() == Some("color") && d.starts_with('#') {
                    item["documentation"] = json!(d);
                } else {
                    item["documentation"] = json!({ "kind": "markdown", "value": d });
                }
            }

            let insert = i["insert"].as_str().unwrap_or(label);
            let snippet = i["snippet"].as_bool() == Some(true);

            if snippet {
                item["insertTextFormat"] = json!(2);
            }

            match range_of_span(&doc.source, &i["span"]) {
                Some(range) => {
                    item["textEdit"] = json!({ "range": range, "newText": insert });
                }

                None if insert != label || snippet => {
                    item["insertText"] = json!(insert);
                }

                None => {}
            }

            // A prefix, `hover:`, is half a word: the list opens again
            // behind it for the rest.
            if insert.ends_with(':') {
                item["command"] = json!({
                    "title": "Suggest",
                    "command": "editor.action.triggerSuggest",
                });
            }

            Some(item)
        })
        .collect()
}

/// Colors as LSP color information over the source.
pub fn colors(doc: &Doc, colors: &[Value]) -> Vec<Value> {
    colors
        .iter()
        .filter_map(|c| {
            let range = range_of_span(&doc.source, &c["span"])?;

            Some(json!({
                "range": range,
                "color": {
                    "red": c["red"].as_f64().unwrap_or(0.0),
                    "green": c["green"].as_f64().unwrap_or(0.0),
                    "blue": c["blue"].as_f64().unwrap_or(0.0),
                    "alpha": c["alpha"].as_f64().unwrap_or(1.0),
                },
            }))
        })
        .collect()
}

/// The ingots' semantic tokens over the source, one on each line that a
/// span covers. A type or a modifier that the legend does not hold
/// drops the token or the modifier.
pub fn tokens(
    doc: &Doc,
    tokens: &[Value],
    types: &[String],
    modifiers: &[String],
) -> Vec<crate::lsp::tokens::Token> {
    let src = &doc.source;
    let mut out = Vec::new();

    for t in tokens {
        let Some(kind) = t["type"]
            .as_str()
            .and_then(|name| types.iter().position(|k| k == name))
        else {
            continue;
        };
        let mods = t["modifiers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                modifiers
                    .iter()
                    .position(|k| Some(k.as_str()) == m.as_str())
            })
            .fold(0u64, |bits, i| bits | 1 << i);
        let Some(span) = t["span"].as_array() else {
            continue;
        };
        let start = span.first().and_then(Value::as_u64).unwrap_or(0) as usize;
        let end = (span.get(1).and_then(Value::as_u64).unwrap_or(0) as usize).min(src.len());

        if start >= end || !src.is_char_boundary(start) || !src.is_char_boundary(end) {
            continue;
        }

        let mut at = start;

        for raw in src[start..end].split('\n') {
            let piece = raw.strip_suffix('\r').unwrap_or(raw);
            let width = piece.encode_utf16().count() as u64;

            if width > 0 {
                let (line, column) = position_of(src, at);
                out.push((line, column, width, kind as u64, mods));
            }

            at += raw.len() + 1;
        }
    }

    out
}

/// Code actions as LSP actions with a workspace edit over the source.
pub fn actions(doc: &Doc, uri: &str, actions: &[Value]) -> Vec<Value> {
    actions
        .iter()
        .filter_map(|a| {
            let title = a["title"].as_str()?;
            let edits: Vec<Value> = a["edits"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let arr = e.as_array()?;
                    let range = range_of_span(
                        &doc.source,
                        &json!([arr.first()?.as_u64()?, arr.get(1)?.as_u64()?]),
                    )?;

                    Some(json!({ "range": range, "newText": arr.get(2)?.as_str()? }))
                })
                .collect();
            let mut action = json!({
                "title": title,
                "kind": a["kind"].as_str().unwrap_or("quickfix"),
                "edit": { "changes": { uri: edits } },
            });

            if a["kind"].is_null() {
                action["kind"] = json!("quickfix");
            }

            Some(action)
        })
        .collect()
}

/// The diagnostics of the document that touch a span, for the ingot
/// that offers a fix: the lints and the compiler's messages.
pub fn diagnostics_in(doc: &Doc, span: (u32, u32)) -> Vec<Value> {
    let Some(out) = &doc.output else {
        return Vec::new();
    };
    let touches = |s: u32, e: u32| s <= span.1 && e >= span.0;
    let mut list = Vec::new();

    for l in out.lints.iter().filter(|l| touches(l.start, l.end)) {
        list.push(json!({ "span": [l.start, l.end], "message": l.message, "lint": l.name }));
    }

    for d in out.diagnostics.iter().filter(|d| touches(d.start, d.end)) {
        list.push(json!({ "span": [d.start, d.end], "message": d.message }));
    }

    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy::EmitOptions;

    /// A span over a line break gives a token on each line, a type the
    /// legend lacks drops the token, and modifiers become bits.
    #[test]
    fn ingot_tokens_split_at_line_breaks() {
        let source = "local x = 1\n{#if\r\n  x}\n".to_string();
        let start = source.find("{#if").expect("the block") as u64;
        let doc = Doc::new(
            source,
            1,
            &EmitOptions::default(),
            &alloy::luaux::Config::default(),
            None,
        );
        let types = ["variable".to_string(), "keyword".to_string()];
        let modifiers = ["readonly".to_string(), "static".to_string()];
        let tokens = tokens(
            &doc,
            &[
                json!({ "span": [start, start + 10], "type": "keyword", "modifiers": ["static"] }),
                json!({ "span": [0, 5], "type": "decorator" }),
            ],
            &types,
            &modifiers,
        );

        assert_eq!(tokens, [(1, 0, 4, 1, 2), (2, 0, 4, 1, 2)]);
    }

    #[test]
    fn a_prefix_item_opens_the_list_again() {
        let doc = Doc::new(
            "local x = <Frame ClassName=\"hov\" />\n".to_string(),
            1,
            &EmitOptions::default(),
            &alloy::luaux::Config::default(),
            None,
        );
        let items = completion_items(
            &doc,
            &[
                json!({ "label": "hover:", "insert": "hover:", "span": [28, 31] }),
                json!({ "label": "hidden", "insert": "hidden", "span": [28, 31] }),
            ],
        );
        assert_eq!(
            items[0]["command"]["command"],
            "editor.action.triggerSuggest"
        );
        assert_eq!(items[0]["textEdit"]["newText"], "hover:");
        assert!(items[1].get("command").is_none());
    }

    /// An ingot that answers the word being typed: `w-1` names `w-11`,
    /// which no fixed list holds. Each item edits the whole word, so the
    /// digits already typed do not double.
    #[test]
    fn items_built_from_a_prefix_replace_the_word() {
        let source = "local x = <Frame ClassName=\"w-1\" />\n".to_string();
        let start = source.find("w-1").expect("the class") as u64;
        let doc = Doc::new(
            source,
            1,
            &EmitOptions::default(),
            &alloy::luaux::Config::default(),
            None,
        );
        let span = json!([start, start + 3]);
        let items = completion_items(
            &doc,
            &[
                json!({ "label": "w-1", "kind": "property", "detail": "width 4 pixels", "insert": "w-1", "span": span }),
                json!({ "label": "w-11", "kind": "property", "detail": "width 44 pixels", "insert": "w-11", "span": span }),
                json!({ "label": "w-1/2", "kind": "property", "detail": "width 50% of the parent", "insert": "w-1/2", "span": span }),
            ],
        );

        assert_eq!(items.len(), 3);
        assert_eq!(items[1]["label"], "w-11");
        assert_eq!(items[1]["detail"], "width 44 pixels");
        assert_eq!(items[1]["kind"], 10);
        assert_eq!(items[1]["textEdit"]["newText"], "w-11");
        assert_eq!(items[1]["textEdit"]["range"]["start"]["character"], 28);
        assert_eq!(items[1]["textEdit"]["range"]["end"]["character"], 31);
        // A number is no half word, so no item reopens the list.
        assert!(items.iter().all(|i| i.get("command").is_none()));
    }
}
