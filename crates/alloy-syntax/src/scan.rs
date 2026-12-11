//! Finds `require("...")` call sites in a token stream, and the
//! `import` statements of a source.

use crate::lexer::{Lexed, Tok, TokKind};

#[derive(Debug, Clone, Copy)]
pub struct RequireSite {
    /// The byte range of the content of the string literal, between the quotes or brackets.
    pub inner_start: u32,
    pub inner_end: u32,
    /// The whole string token with quotes. Instance rewrites replace this span.
    pub tok_start: u32,
    pub tok_end: u32,
    /// True for require("x"). A call without parentheses needs the expression wrapped in them.
    pub has_parens: bool,
    /// The byte offset of the `require` identifier, for diagnostics.
    pub at: u32,
    /// The index of the require identifier in the token stream, for context checks.
    pub require_idx: usize,
}

/// One hop along an instance expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// `.Parent`.
    Up,
    /// `.Name`, `["Name"]`, or a FindFirstChild style call.
    Down(String),
}

/// The place where an instance expression starts to count from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// `script`, relative to the own instance of the file that requires.
    Script,
    /// `game`, absolute from the DataModel root.
    Game,
}

/*
An instance require, for example require(script.Parent.Foo).

Legacy Roblox code has many of these, and Wally link modules generate them.
The ability to read them lets an existing codebase move over. The rewrite
replaces the whole expression, not only a string. So the spans cover every
token.
*/
#[derive(Debug, Clone)]
pub struct InstanceSite {
    pub root: Root,
    pub steps: Vec<Step>,
    pub start: u32,
    pub end: u32,
    /// The byte offset of the `require` identifier, for diagnostics.
    pub at: u32,
}

impl InstanceSite {
    /// Returns the expression as it reads in the source, for diagnostics.
    pub fn render(&self) -> String {
        let mut out = match self.root {
            Root::Script => String::from("script"),

            Root::Game => String::from("game"),
        };

        for step in &self.steps {
            match step {
                Step::Up => out.push_str(".Parent"),

                Step::Down(name) => {
                    out.push('.');
                    out.push_str(name);
                }
            }
        }

        out
    }
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub sites: Vec<RequireSite>,
    /// Requires with an instance expression. Larvae resolves them through the project map.
    pub instances: Vec<InstanceSite>,
    /// The offsets of dynamic requires. Larvae does not change them, and check counts them.
    pub dynamic: Vec<u32>,
}

pub fn scan(src: &str, toks: &[Tok]) -> ScanResult {
    let mut out = ScanResult::default();

    for (i, tok) in toks.iter().enumerate() {
        if tok.kind != TokKind::Ident || tok.text(src) != "require" {
            continue;
        }

        // `foo.require(...)` and `foo:require(...)` are not the global require.
        if i > 0 && matches!(toks[i - 1].kind, TokKind::Dot | TokKind::Colon) {
            continue;
        }

        match toks.get(i + 1).map(|t| t.kind) {
            // require("path")
            Some(TokKind::LParen) => match (toks.get(i + 2), toks.get(i + 3)) {
                (
                    Some(&Tok {
                        kind:
                            TokKind::Str {
                                inner_start,
                                inner_end,
                            },

                        start,
                        end,
                    }),
                    Some(&Tok {
                        kind: TokKind::RParen,
                        ..
                    }),
                ) => out.sites.push(RequireSite {
                    inner_start,
                    inner_end,
                    tok_start: start,
                    tok_end: end,
                    has_parens: true,
                    at: tok.start,
                    require_idx: i,
                }),

                // require(<expr>) is an instance chain when the scanner can read it.
                _ => match instance_expr(src, toks, i + 2) {
                    Some((root, steps, end)) => out.instances.push(InstanceSite {
                        root,
                        steps,
                        start: toks[i + 2].start,
                        end: toks[end - 1].end,
                        at: tok.start,
                    }),

                    None => out.dynamic.push(tok.start),
                },
            },

            // require "path" is call sugar without parentheses.
            Some(TokKind::Str {
                inner_start,
                inner_end,
            }) => {
                let s = toks[i + 1];
                out.sites.push(RequireSite {
                    inner_start,
                    inner_end,
                    tok_start: s.start,
                    tok_end: s.end,
                    has_parens: false,
                    at: tok.start,
                    require_idx: i,
                });
            }

            Some(TokKind::InterpStr) => out.dynamic.push(tok.start),
            // A bare require reference. There is nothing to rewrite, but the count matters.
            _ => out.dynamic.push(tok.start),
        }
    }

    out
}

/*
Reads an instance chain from the token stream, for example script.Parent.Foo.

The function returns the root, the hops, and the token index just past the
expression. The caller checks that this index is the closing parenthesis. An
unrecognized shape returns None and stays a dynamic require. A chain that
larvae cannot read in full is a chain that larvae must not rewrite.
*/
fn instance_expr(src: &str, toks: &[Tok], start: usize) -> Option<(Root, Vec<Step>, usize)> {
    let first = toks.get(start)?;

    if first.kind != TokKind::Ident {
        return None;
    }

    let root = match first.text(src) {
        "script" => Root::Script,

        "game" => Root::Game,

        _ => return None,
    };

    let mut steps = Vec::new();
    let mut j = start + 1;

    while let Some(tok) = toks.get(j) {
        match tok.kind {
            TokKind::Dot => {
                let name = toks.get(j + 1)?;

                if name.kind != TokKind::Ident {
                    return None;
                }

                let text = name.text(src);
                steps.push(if text == "Parent" {
                    Step::Up
                } else {
                    Step::Down(text.to_string())
                });
                j += 2;
            }

            // :GetService("X"), :FindFirstChild("X"), :WaitForChild("X")
            TokKind::Colon => {
                let method = toks.get(j + 1)?;

                if method.kind != TokKind::Ident
                    || !matches!(
                        method.text(src),
                        "GetService" | "FindFirstChild" | "WaitForChild"
                    )
                    || toks.get(j + 2)?.kind != TokKind::LParen
                    || toks.get(j + 4)?.kind != TokKind::RParen
                {
                    return None;
                }

                steps.push(Step::Down(literal_name(src, toks.get(j + 3)?)?));
                j += 5;
            }

            // ["X"] is the form that Wally link modules use to index their _Index folder.
            TokKind::Symbol if tok.text(src) == "[" => {
                let closing = toks.get(j + 2)?;

                if closing.kind != TokKind::Symbol || closing.text(src) != "]" {
                    return None;
                }

                steps.push(Step::Down(literal_name(src, toks.get(j + 1)?)?));
                j += 3;
            }

            _ => break,
        }
    }

    // The caller only accepts a chain that ends exactly at the closing parenthesis.
    if steps.is_empty() || toks.get(j)?.kind != TokKind::RParen {
        return None;
    }

    Some((root, steps, j))
}

/// Returns the contents of a plain string literal. A literal with escapes
/// stays dynamic, because the scanner does not guess its value.
fn literal_name(src: &str, tok: &Tok) -> Option<String> {
    let TokKind::Str {
        inner_start,
        inner_end,
    } = tok.kind
    else {
        return None;
    };

    let text = &src[inner_start as usize..inner_end as usize];

    (!text.contains('\\')).then(|| text.to_string())
}

/// One `import ... from "path"` statement, or one `export { ... } from
/// "path"` re-export, whole. A name list can run over several lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportStatement {
    /// The byte range from the keyword through the path string.
    pub start: usize,
    pub end: usize,
    /// The zero-based line of the keyword.
    pub line: usize,
    /// The source of the range on one line: each line break and each
    /// comment byte is a space. An offset into it is an offset from
    /// `start` into the source.
    pub text: String,
    /// The path between the quotes.
    pub spec: String,
    /// Whether `with {` follows the path on its line: the import names
    /// how to read a file, and the path names no module.
    pub typed: bool,
}

/*
Every import statement and re-export of a source, in order.

A scan that reads one line at a time misses a list that runs over
several lines, and it reads a comment or a string as a statement. This
walk reads the tokens, so neither happens. The shapes are the parser's:
`import` before `*`, `{`, `type {`, or a name, and `export` before `{`
or `type {`, each through its `from` and the path.

A source the lexer refuses still yields the statements above the fault.
An editor holds a half-typed string most of the time, and the imports
sit at the top.
*/
pub fn import_statements(src: &str) -> Vec<ImportStatement> {
    let (src, lexed) = lex_prefix(src);
    let toks = &lexed.toks;
    let text = |i: usize| toks.get(i).map_or("", |t| t.text(src));
    let mut out = Vec::new();
    let mut line = 0;
    let mut counted = 0;

    for (i, tok) in toks.iter().enumerate() {
        let member = i > 0 && matches!(toks[i - 1].kind, TokKind::Dot | TokKind::Colon);

        if tok.kind != TokKind::Ident || member || !matches!(text(i), "import" | "export") {
            continue;
        }

        let Some(path) = statement_path(src, toks, i) else {
            continue;
        };
        let TokKind::Str {
            inner_start,
            inner_end,
        } = toks[path].kind
        else {
            continue;
        };
        let (start, end) = (tok.start as usize, toks[path].end as usize);
        line += src[counted..start].matches('\n').count();
        counted = start;
        let mut bytes = src.as_bytes()[start..end].to_vec();

        for &(a, b) in &lexed.comments {
            let (a, b) = ((a as usize).max(start), (b as usize).min(end));

            if a < b {
                bytes[a - start..b - start].fill(b' ');
            }
        }

        for b in bytes.iter_mut().filter(|b| matches!(b, b'\n' | b'\r')) {
            *b = b' ';
        }

        out.push(ImportStatement {
            start,
            end,
            line,
            text: String::from_utf8_lossy(&bytes).into_owned(),
            spec: src[inner_start as usize..inner_end as usize].to_string(),
            typed: clause_follows(src, toks, path),
        });
    }

    out
}

/// Whether `with {` follows the path string at `path`, on its line.
fn clause_follows(src: &str, toks: &[Tok], path: usize) -> bool {
    let text = |j: usize| toks.get(j).map_or("", |t| t.text(src));

    text(path + 1) == "with"
        && text(path + 2) == "{"
        && !src[toks[path].end as usize..toks[path + 1].start as usize].contains('\n')
}

/// One import that names how to read its file: `import x from "./f"
/// with { type = "text" }`, or `import("./f", { with = { type = "text"
/// } })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedImport {
    /// The byte where the `import` keyword starts.
    pub head: usize,
    /// The byte range of the path string, with its quotes.
    pub start: usize,
    pub end: usize,
    /// The path between the quotes.
    pub spec: String,
    /// The type the clause names. `None` for a clause of any other
    /// shape than `{ type = "<name>" }`.
    pub ty: Option<String>,
    /// The byte range of the type string, with its quotes.
    pub ty_span: Option<(usize, usize)>,
    /// `import inline`: the value goes in place of a `require`.
    pub inline: bool,
}

/// Every import of a source that carries a `with` clause, in order.
pub fn typed_imports(src: &str) -> Vec<TypedImport> {
    // The clause needs both words, so most sources stop here.
    if !src.contains("with") || !src.contains("import") {
        return Vec::new();
    }

    let (src, lexed) = lex_prefix(src);
    let toks = &lexed.toks;
    let text = |j: usize| toks.get(j).map_or("", |t| t.text(src));
    let string = |j: usize| match toks.get(j).map(|t| t.kind) {
        Some(TokKind::Str {
            inner_start,
            inner_end,
        }) => Some(&src[inner_start as usize..inner_end as usize]),

        _ => None,
    };
    // The type of the table that opens at `open`.
    let ty = |open: usize| {
        let closes = text(open + 4) == "}" || (text(open + 4) == "," && text(open + 5) == "}");

        (text(open + 1) == "type" && text(open + 2) == "=" && closes)
            .then(|| string(open + 3))
            .flatten()
            .map(str::to_string)
    };
    let mut out = Vec::new();

    for (i, tok) in toks.iter().enumerate() {
        let member = i > 0 && matches!(toks[i - 1].kind, TokKind::Dot | TokKind::Colon);

        if tok.kind != TokKind::Ident || member || text(i) != "import" {
            continue;
        }

        // `import("./f", { with = { ... } })`.
        let call = text(i + 1) == "("
            && text(i + 3) == ","
            && text(i + 4) == "{"
            && text(i + 5) == "with"
            && text(i + 6) == "="
            && text(i + 7) == "{";
        let inline = text(i + 1) == "inline" && !matches!(text(i + 2), "from" | ",");
        let (path, table) = match call {
            true => (i + 2, i + 7),

            false => match path_after(src, toks, "import", i + 1 + inline as usize) {
                Some(path) if clause_follows(src, toks, path) => (path, path + 2),

                _ => continue,
            },
        };
        let Some(spec) = string(path) else {
            continue;
        };

        let ty = ty(table);

        out.push(TypedImport {
            head: tok.start as usize,
            start: toks[path].start as usize,
            end: toks[path].end as usize,
            spec: spec.to_string(),
            ty_span: ty
                .is_some()
                .then(|| (toks[table + 3].start as usize, toks[table + 3].end as usize)),
            ty,
            inline,
        });
    }

    out
}

/// The tokens of the longest prefix of a source that lexes.
fn lex_prefix(src: &str) -> (&str, Lexed) {
    let mut src = src;

    loop {
        match crate::lexer::lex(src) {
            Ok(lexed) => return (src, lexed),

            Err(e) if e.offset < src.len() && src.is_char_boundary(e.offset) => {
                src = &src[..e.offset];
            }

            Err(_) => return (src, Lexed::default()),
        }
    }
}

/// The index of the path string of the statement whose keyword is at
/// `i`, or `None` when the tokens there make no import or re-export.
fn statement_path(src: &str, toks: &[Tok], i: usize) -> Option<usize> {
    path_after(src, toks, toks.get(i)?.text(src), i + 1)
}

/// `statement_path` from the token after the keyword, so a caller can
/// step over the `inline` of `import inline`.
fn path_after(src: &str, toks: &[Tok], keyword: &str, j: usize) -> Option<usize> {
    let text = |j: usize| toks.get(j).map_or("", |t| t.text(src));
    let name = |j: usize| toks.get(j).is_some_and(|t| t.kind == TokKind::Ident);
    let mut j = j;

    match (keyword, text(j)) {
        ("export", "type") | ("import", "type") if text(j + 1) == "{" => {
            j = past_list(src, toks, j + 1)?;
        }

        ("export", "{") | ("import", "{") => j = past_list(src, toks, j)?,

        // `import * as M` and `import * as M, { a }`.
        ("import", "*") if text(j + 1) == "as" && name(j + 2) => {
            j += 3;

            if text(j) == "," {
                j = past_list(src, toks, j + 1)?;
            }
        }

        // `import M` and `import M, { a }`.
        ("import", _) if name(j) => {
            j += 1;

            if text(j) == "," {
                j = past_list(src, toks, j + 1)?;
            }
        }

        _ => return None,
    }

    let is_path = toks
        .get(j + 1)
        .is_some_and(|t| matches!(t.kind, TokKind::Str { .. }));

    (text(j) == "from" && is_path).then_some(j + 1)
}

/// The index past the `}` of the name list that opens at `open`. A list
/// holds names, `as`, `type`, dots, commas, and `@`; any other token
/// means the list is not closed yet.
fn past_list(src: &str, toks: &[Tok], open: usize) -> Option<usize> {
    if toks.get(open)?.text(src) != "{" {
        return None;
    }

    for (j, tok) in toks.iter().enumerate().skip(open + 1) {
        match (tok.kind, tok.text(src)) {
            (TokKind::Symbol, "}") => return Some(j + 1),

            (TokKind::Ident | TokKind::Dot, _) | (TokKind::Symbol, "," | "@") => {}

            _ => return None,
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn spec(src: &str) -> Vec<String> {
        let toks = crate::lexer::lex_luau(src).unwrap().toks;
        scan(src, &toks)
            .sites
            .iter()
            .map(|s| src[s.inner_start as usize..s.inner_end as usize].to_string())
            .collect()
    }

    #[test]
    fn finds_plain_requires() {
        assert_eq!(spec(r#"local a = require("./foo")"#), vec!["./foo"]);
        assert_eq!(spec(r#"local a = require('@pkg/x')"#), vec!["@pkg/x"]);
        assert_eq!(spec(r#"local a = require "@pkg/x""#), vec!["@pkg/x"]);
        assert_eq!(spec("local a = require [[@pkg/x]]"), vec!["@pkg/x"]);
    }

    #[test]
    fn skips_members_comments_dynamic() {
        assert!(spec(r#"foo.require("./x")"#).is_empty());
        assert!(spec(r#"foo:require("./x")"#).is_empty());
        assert!(spec(r#"-- require("./x")"#).is_empty());
        assert!(spec(r#"local s = "require('./x')""#).is_empty());
        assert!(spec(r#"require(path)"#).is_empty());
    }

    #[test]
    fn counts_dynamic() {
        let src = r#"require(p) require(`@x/{y}`) local r = require"#;
        let toks = lex(src).unwrap().toks;

        assert_eq!(scan(src, &toks).dynamic.len(), 3);
    }

    /// A list over several lines is one statement. A comment or a
    /// string that holds `import` is none, and neither is a field read.
    #[test]
    fn import_statements_read_whole_statements() {
        let src = "--!strict\nimport {\n    Stats, -- the stats\n    Gear,\n} from \"./types\"\nimport * as M, { a } from '@x/m'\nimport D from \"./d\"\nimport type { T } from \"./t\"\nexport type { U } from \"./u\"\nexport { a, b }\n-- import { c } from \"./c\"\nlocal s = \"import { d } from './d'\"\nlocal import = t.import\nlocal x = import(\"./x\")\n";
        let found = import_statements(src);
        let specs: Vec<&str> = found.iter().map(|s| s.spec.as_str()).collect();

        assert_eq!(specs, ["./types", "@x/m", "./d", "./t", "./u"]);
        assert_eq!(found[0].line, 1);
        assert_eq!(found[1].line, 5);
        assert_eq!(found[4].line, 8);
        assert_eq!(
            found[0].text,
            "import {     Stats,                  Gear, } from \"./types\""
        );
        assert_eq!(found[0].text.len(), found[0].end - found[0].start);
        assert_eq!(&src[found[0].end - 1..found[0].end], "\"");
    }

    /// A string the author has not closed yet hides only what follows
    /// it, and a list with no `}` is no statement yet.
    #[test]
    fn import_statements_survive_a_half_typed_file() {
        let src = "import { a } from \"./a\"\nimport {\n    b,\nlocal s = \"open\nimport { c } from \"./c\"\n";
        let specs: Vec<String> = import_statements(src).into_iter().map(|s| s.spec).collect();

        assert_eq!(specs, ["./a"]);
    }

    /// The statement, the call, and `import inline` each carry the
    /// clause. A `with` on the next line belongs to no import.
    #[test]
    fn typed_imports_read_the_clause_of_each_form() {
        let src = "import a from \"./a.md\" with { type = \"text\" }\nimport inline { b } from './b.txt' with { type = \"json\" }\nlocal c = import(\"./c.bin\", { with = { type = \"bytes\" } })\nimport d from \"./d.md\" with { kind = 1 }\nimport e from \"./e\"\nwith { type = \"text\" }\n";
        let found: Vec<(String, Option<String>, bool)> = typed_imports(src)
            .into_iter()
            .map(|t| (t.spec, t.ty, t.inline))
            .collect();
        let some = |s: &str| Some(s.to_string());

        assert_eq!(
            found,
            [
                ("./a.md".to_string(), some("text"), false),
                ("./b.txt".to_string(), some("json"), true),
                ("./c.bin".to_string(), some("bytes"), false),
                ("./d.md".to_string(), None, false),
            ]
        );

        let statements = import_statements(src);
        assert!(statements[0].typed && !statements.last().unwrap().typed);
    }

    #[test]
    fn multiple_sites() {
        let src = r#"
            local A = require("./a") -- comment
            local B = require("../b")
        "#;
        assert_eq!(spec(src), vec!["./a", "../b"]);
    }
}
