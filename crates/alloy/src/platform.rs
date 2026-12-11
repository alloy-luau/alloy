//! The split between the core of the language and its Roblox layer.
//!
//! `[target] platform` names the runtime a project builds for. Off
//! Roblox, each form of the Roblox layer is a `TargetError` on the token
//! that writes it. A `@cfg` that names a platform is decided here, at
//! build time, and the code of another platform leaves both artifacts.
//! See the RFC `config-platform-targets`.

use alloy_syntax::ast::{
    Attr, Block, CallArgs, DefaultExport, Expr, Import, ImportKind, ImportSpec, Stmt, TokSpan,
};
use alloy_syntax::lexer::Tok;

use crate::Diagnostic;
use crate::config::Platform;
use crate::desugar::{Child, expr_children, stmt_children};

/// The report for a form of the Roblox layer on another platform.
pub fn message(form: &str, platform: Platform) -> String {
    format!(
        "{form} is Roblox syntax, and [target] platform is \"{}\"",
        platform.name()
    )
}

/// The report for a std module that needs a host, on a platform with
/// none. `form` is the module path, or a name through the facade.
pub fn host_message(form: &str, platform: Platform) -> String {
    format!(
        "{form} needs the lune or lute platform, and [target] platform is \"{}\"",
        platform.name()
    )
}

/// The attributes only a `remote` takes.
const REMOTE_ATTRIBUTES: &[&str] = &[
    "unreliable",
    "ratelimit",
    "timeout",
    "validate",
    "immediate",
    "wire",
];

/// The `@cfg` conditions that ask RunService. `test` is not one: the
/// test runner sets it on every platform.
const ROBLOX_CONDITIONS: &[&str] = &["server", "client", "studio", "edit", "running"];

/// The std modules that call Roblox services.
pub const ROBLOX_STD: &[&str] = &["net", "roblox"];

/// The parts of a file name that give a script its side or its Actor.
const ROBLOX_INFIXES: &[&str] = &["server", "client", "actor"];

/// A walk over every statement and expression of a tree. A namespace
/// member and the statement under an attribute are statements too.
trait Visit {
    /// False stops the walk under the statement.
    fn stmt(&mut self, _: &Stmt) -> bool {
        true
    }

    fn expr(&mut self, _: &Expr) {}
}

fn walk_block(v: &mut impl Visit, block: &Block) {
    for s in &block.stmts {
        walk_stmt(v, s);
    }
}

fn walk_stmt(v: &mut impl Visit, s: &Stmt) {
    if !v.stmt(s) {
        return;
    }

    match s {
        Stmt::Namespace(n) => {
            for m in &n.members {
                walk_stmt(v, &m.stmt);
            }
        }

        Stmt::Attributed { stmt, .. } => walk_stmt(v, stmt),

        Stmt::ExportDefault {
            value: DefaultExport::Decl(inner),
            ..
        } => walk_stmt(v, inner),

        _ => {
            for c in stmt_children(s) {
                walk_child(v, c);
            }
        }
    }
}

fn walk_child(v: &mut impl Visit, c: Child<'_>) {
    match c {
        Child::Expr(e) => {
            v.expr(e);

            for c in expr_children(e) {
                walk_child(v, c);
            }
        }

        Child::Block(b) => walk_block(v, b),

        Child::Function(f) => walk_block(v, &f.block),
    }
}

/// The attributes a statement carries, for the kinds `@cfg` goes on.
fn attrs_of(s: &Stmt) -> &[Attr] {
    match s {
        Stmt::Attributed { attrs, .. } => attrs,
        Stmt::Function(f) => &f.attrs,
        Stmt::LocalFunction(f) => &f.attrs,
        Stmt::Local(l) => &l.attrs,
        Stmt::Namespace(n) => &n.attributes,
        _ => &[],
    }
}

/// The one condition of a `@cfg` attribute. `None` for another
/// attribute, and for a `@cfg` the compiler reports.
fn cfg_condition<'a>(a: &'a Attr, src: &str, toks: &[Tok]) -> Option<&'a Expr> {
    match (a.name.map(|n| n.text(src, toks)), a.args.as_slice()) {
        (Some("cfg"), [arg]) => Some(arg),

        _ => None,
    }
}

/// What a `@cfg` condition is at build time. `Some` when the platform
/// names decide it. `None` when a side decides it as the code runs.
pub fn cfg_static(e: &Expr, src: &str, toks: &[Tok], platform: Platform) -> Option<bool> {
    let fold = |e: &Expr| cfg_static(e, src, toks, platform);
    // A part that is false decides an `and`. A part that is true decides
    // an `or`.
    let join = |parts: &[Option<bool>], decides: bool| match parts {
        _ if parts.contains(&Some(decides)) => Some(decides),

        _ if parts.iter().all(Option::is_some) => Some(!decides),

        _ => None,
    };

    match e {
        Expr::Name(t) => Platform::from_name(t.text(src, toks)).map(|p| p == platform),

        Expr::Paren { inner, .. } => fold(inner),

        Expr::Unary { op, operand, .. } if op.text(src, toks) == "not" => fold(operand).map(|b| !b),

        Expr::Binary { op, lhs, rhs, .. } => match op.text(src, toks) {
            "and" => join(&[fold(lhs), fold(rhs)], false),

            "or" => join(&[fold(lhs), fold(rhs)], true),

            _ => None,
        },

        Expr::Call {
            func,
            method: None,
            args: CallArgs::Paren(args),
            ..
        } => {
            let Expr::Name(f) = &**func else {
                return None;
            };
            let parts: Vec<Option<bool>> = args.iter().map(fold).collect();

            match f.text(src, toks) {
                "all" => join(&parts, false),

                "any" => join(&parts, true),

                _ => None,
            }
        }

        _ => None,
    }
}

/// Finds the code that `@cfg` drops, and the `@cfg` lines that hold on
/// this platform.
struct Drops<'a> {
    src: &'a str,
    toks: &'a [Tok],
    platform: Platform,
    /// The bytes of each statement under a condition that fails.
    dropped: Vec<(usize, usize)>,
    /// The bytes of each `@cfg` that holds.
    held: Vec<(usize, usize)>,
}

impl Visit for Drops<'_> {
    fn stmt(&mut self, s: &Stmt) -> bool {
        let attrs = attrs_of(s);
        let decided: Vec<(&Attr, bool)> = attrs
            .iter()
            .filter_map(|a| {
                let cond = cfg_condition(a, self.src, self.toks)?;

                Some((a, cfg_static(cond, self.src, self.toks, self.platform)?))
            })
            .collect();
        let bytes = |span: TokSpan| {
            (
                self.toks[span.start as usize].start as usize,
                self.toks[span.end as usize - 1].end as usize,
            )
        };

        // One condition that fails drops the statement, with every
        // attribute above it.
        if decided.iter().any(|(_, holds)| !holds) {
            let (mut start, end) = bytes(s.span());

            for a in attrs {
                start = start.min(bytes(a.span).0);
            }

            self.dropped.push((start, end));

            return false;
        }

        // A condition that holds says nothing more: the statement
        // stands as if the line were not there.
        self.held.extend(decided.iter().map(|(a, _)| bytes(a.span)));

        true
    }
}

/// The byte ranges of the statements a `@cfg` drops on this platform.
/// `text` is Alloy that parses; a text that does not gives none.
pub fn dropped(text: &str, platform: Platform) -> Vec<(usize, usize)> {
    let Ok(parsed) = alloy_syntax::parse_one(text) else {
        return Vec::new();
    };
    let mut drops = Drops {
        src: text,
        toks: &parsed.lexed.toks,
        platform,
        dropped: Vec::new(),
        held: Vec::new(),
    };
    walk_block(&mut drops, &parsed.chunk.block);

    drops.dropped
}

/// The source with the code of other platforms blanked: each statement
/// under a `@cfg` that fails here, and each `@cfg` that holds here.
/// Every byte keeps its place and every line its number. `None` when
/// the source has no such `@cfg`.
pub fn for_platform(src: &str, toks: &[Tok], block: &Block, platform: Platform) -> Option<String> {
    if !src.contains("@cfg") {
        return None;
    }

    let mut drops = Drops {
        src,
        toks,
        platform,
        dropped: Vec::new(),
        held: Vec::new(),
    };
    walk_block(&mut drops, block);

    if drops.dropped.is_empty() && drops.held.is_empty() {
        return None;
    }

    let mut text = src.as_bytes().to_vec();

    for (start, end) in drops.dropped.iter().chain(&drops.held).copied() {
        for b in &mut text[start..end] {
            if !matches!(*b, b'\n' | b'\r') {
                *b = b' ';
            }
        }
    }

    // A comment above a `@cfg` line documents the declaration under it,
    // and a blank line would part the two. The line becomes an empty
    // comment, which joins them.
    // ponytail: line comments only. A `--[[ ]]` block above a `@cfg`
    // that holds reads as no doc; widen the test if a project hits it.
    for (start, end) in drops.held {
        let line = src[..start].rfind('\n').map_or(0, |n| n + 1);
        let rest = src[end..].lines().next().unwrap_or_default();
        let alone = src[line..start].trim().is_empty() && rest.trim().is_empty();
        let commented = src[..line]
            .lines()
            .next_back()
            .is_some_and(|above| above.trim_start().starts_with("--"));

        if alone && commented {
            text[start..start + 2].copy_from_slice(b"--");
        }
    }

    Some(String::from_utf8(text).expect("a blank is one ASCII byte"))
}

/// Finds each form of the Roblox layer.
struct Layer<'a> {
    src: &'a str,
    toks: &'a [Tok],
    platform: Platform,
    out: Vec<Diagnostic>,
}

impl Layer<'_> {
    fn report(&mut self, at: TokSpan, form: &str) {
        self.out.push(Diagnostic {
            start: self.toks[at.start as usize].start,
            end: self.toks[at.end as usize - 1].end,
            message: message(form, self.platform),
        });
    }

    /// Reports the first token of `span` that reads `word`.
    fn report_word(&mut self, span: TokSpan, word: &str) {
        let found = (span.start..span.end).find(|i| self.toks[*i as usize].text(self.src) == word);

        if let Some(i) = found {
            self.report(TokSpan::new(i as usize, i as usize + 1), word);
        }
    }

    /// The Roblox conditions a `@cfg` names.
    fn condition(&mut self, e: &Expr) {
        if let Expr::Name(t) = e {
            let name = t.text(self.src, self.toks);

            if ROBLOX_CONDITIONS.contains(&name) {
                self.report(*t, &format!("@cfg({name})"));
            }
        }

        for c in expr_children(e) {
            if let Child::Expr(inner) = c {
                self.condition(inner);
            }
        }
    }

    fn import(&mut self, i: &Import) {
        let quoted = i.path.text(self.src, self.toks);
        let spec = quoted.trim_matches(['"', '\'']);

        if crate::game_import::game_path(spec).is_some()
            || spec.starts_with(crate::game_import::ALIAS)
        {
            self.report(i.path, crate::game_import::ALIAS);

            return;
        }

        match crate::std_names::module_of_spec(spec) {
            Some(module) if ROBLOX_STD.contains(&module) => self.report(i.path, spec),

            // The facade holds every module, so the name decides.
            Some("") => {
                let (ImportKind::Namespace(_, specs)
                | ImportKind::Both(_, specs)
                | ImportKind::Named(specs)
                | ImportKind::TypeOnly(specs)) = &i.kind
                else {
                    return;
                };

                for ImportSpec { name, .. } in specs {
                    let text = name.text(self.src, self.toks);

                    if crate::std_names::module_of(text).is_some_and(|m| ROBLOX_STD.contains(&m)) {
                        self.report(*name, text);
                    }
                }
            }

            _ => {}
        }
    }
}

impl Visit for Layer<'_> {
    fn stmt(&mut self, s: &Stmt) -> bool {
        for a in attrs_of(s) {
            if let Some(cond) = cfg_condition(a, self.src, self.toks) {
                self.condition(cond);
            }
        }

        match s {
            Stmt::Remote(r) => {
                self.report_word(r.span, "remote");

                for a in &r.attributes {
                    if let Some(n) = a.name
                        && REMOTE_ATTRIBUTES.contains(&n.text(self.src, self.toks))
                    {
                        let form = format!("@{}", n.text(self.src, self.toks));
                        self.report(n, &form);
                    }
                }
            }

            Stmt::Message(m) => {
                self.report_word(m.span, "message");

                if let Some((reply, _)) = &m.reply {
                    self.report(*reply, "reply");
                }

                if let Some(parallel) = m.parallel {
                    self.report(parallel, "parallel");
                }
            }

            Stmt::Parallel(p) => self.report_word(p.span, "parallel"),

            Stmt::Import(i) => self.import(i),

            _ => {}
        }

        true
    }

    fn expr(&mut self, e: &Expr) {
        if let Expr::Child {
            object, wait, span, ..
        } = e
        {
            let op = if *wait { "=>" } else { "->" };

            self.report_word(
                TokSpan::new(object.span().end as usize, span.end as usize),
                op,
            );
        }
    }
}

/// Each form of the Roblox layer in a file, as a `TargetError` on the
/// token that writes it. Empty on Roblox.
pub fn problems(
    src: &str,
    toks: &[Tok],
    block: &Block,
    file_name: &str,
    platform: Platform,
) -> Vec<Diagnostic> {
    if platform.is_roblox() {
        return Vec::new();
    }

    let mut layer = Layer {
        src,
        toks,
        platform,
        out: Vec::new(),
    };
    walk_block(&mut layer, block);

    // Off Roblox a file has no side and no Actor. The report has no
    // token to sit on, so it takes the top of the file.
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let mut parts: Vec<&str> = name.split('.').skip(1).collect();
    parts.pop();

    for part in parts {
        if ROBLOX_INFIXES.contains(&part) {
            layer.out.push(Diagnostic {
                start: 0,
                end: 0,
                message: message(&format!(".{part}. in the file name"), platform),
            });
        }
    }

    layer.out
}

/// Finds the `const` word of each declaration.
struct Consts<'a> {
    src: &'a str,
    toks: &'a [Tok],
    at: Vec<usize>,
}

impl Visit for Consts<'_> {
    fn stmt(&mut self, s: &Stmt) -> bool {
        let span = match s {
            Stmt::Local(l) if l.is_const => l.keyword,

            Stmt::LocalFunction(f) if f.is_const => f.span,

            _ => return true,
        };
        let word =
            (span.start..span.end).find(|i| self.toks[*i as usize].text(self.src) == "const");

        if let Some(i) = word {
            self.at.push(self.toks[i as usize].start as usize);
        }

        true
    }
}

/// Emitted Luau with each `const` declaration written as `local`, for a
/// Luau release that does not parse `const`. The compiler has already
/// reported each assignment to one. Both words take five bytes, so each
/// position holds. A text that does not parse comes back as it is.
pub fn const_as_local(luau: &str) -> String {
    let Ok(parsed) = alloy_syntax::parse_one(luau) else {
        return luau.to_string();
    };
    let mut consts = Consts {
        src: luau,
        toks: &parsed.lexed.toks,
        at: Vec::new(),
    };
    walk_block(&mut consts, &parsed.chunk.block);
    let mut text = luau.to_string();

    for at in consts.at {
        text.replace_range(at..at + "const".len(), "local");
    }

    text
}
