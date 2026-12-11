//! The `static` members of a type: the fields and constants a struct
//! body declares, and the `static function` of an `impl`. A static
//! lives on the class table, so the emit of a function does not change;
//! this file holds the reports and the slot a static field writes.

use alloy_syntax::ast::{Expr, Function, ImplDecl, StaticField, Stmt, StructDecl, TokSpan};
use alloy_syntax::lexer::TokKind;

use super::*;

/// The report for a function of an `impl` that takes no `self` and
/// carries no `static`. `alloy flux --fix` and the editor's quick fix
/// read the report by this part of it.
pub const NEEDS_STATIC: &str = "a function of the type is written `static function ";

/// The text of the report that a use of `static` gets with its flag off.
fn not_final() -> String {
    format!(
        "`static` is not final; set `{} = true` under `[fflags]` in alloy.toml to use it",
        crate::fflags::STATIC_MEMBERS_SYNTAX.name
    )
}

impl<'s> Desugar<'s> {
    /// Whether the first parameter of a function is `self`.
    pub(crate) fn takes_self(&self, f: &Function) -> bool {
        f.body
            .params
            .first()
            .is_some_and(|p| self.text_of(p.name) == "self")
    }

    /// The names of the `static` members of the struct an `impl` targets.
    fn statics_of(&self, target: &str) -> &[String] {
        self.struct_statics.get(target).map_or(&[], Vec::as_slice)
    }

    /*
    The reports of an `impl` under `AlloyExperimentalStaticMembersSyntax`.
    The word and the parameter list have to agree: a function with no
    `self` takes `static`, and a `static function` takes no `self`. `new`
    is the one name that needs no word.

    A source of a dependency keeps its functions as its author wrote
    them, so the two reports that ask for a rewrite stay off there.
    */
    pub(crate) fn check_impl_statics(&mut self, i: &ImplDecl, target: &str) {
        if !self.static_members {
            for word in i.methods.iter().filter_map(|m| m.is_static) {
                self.diagnose(word, &not_final());
            }

            return;
        }

        let shown = self.display_name(target);
        // A unit variant is a string when the code runs, and a string
        // carries no method. A trait impl keeps `self`: the trait
        // declares the method, and the call goes through the enum.
        let unit_enum = i.trait_name.is_none()
            && self
                .enums
                .get(target)
                .is_some_and(|vs| vs.iter().any(|(_, n)| *n == 0));

        for m in &i.methods {
            let Some(&name) = m.path.first() else {
                continue;
            };
            let mname = self.text_of(name).to_string();
            let has_self = self.takes_self(m);

            match (m.is_static, has_self) {
                (Some(_), true) => {
                    let message = format!(
                        "`static function {mname}` takes `self`; a method is written `function {mname}(self)`"
                    );
                    self.diagnose(m.body.params[0].name, &message);
                }

                (Some(_), false) => {
                    if let Some(at) = self.reads_self(m) {
                        let message = format!(
                            "`static function {mname}` takes `self`; a method is written `function {mname}(self)`"
                        );
                        self.diagnose(at, &message);
                    }
                }

                (None, false) if mname != "new" && !self.options.dependency => {
                    let message = format!("`{mname}` takes no `self`; {NEEDS_STATIC}{mname}`");
                    self.diagnose(name, &message);
                }

                (None, true) if unit_enum && !self.options.dependency => {
                    let message = format!(
                        "a unit enum is a string at runtime and carries no method; write `static function {mname}(s: {shown})`"
                    );
                    self.diagnose(name, &message);
                }

                _ => {}
            }

            if has_self {
                self.check_self_statics(m, target, &shown);
            }
        }
    }

    /// The first read of `self` in the body of a function that takes
    /// none. A body that binds the name itself, as a parameter of an
    /// inner function or a local, reads its own `self`, and the scan
    /// leaves that body alone.
    fn reads_self(&self, m: &Function) -> Option<TokSpan> {
        let block = m.body.block.span;
        let range = block.start as usize..block.end as usize;
        let word = |k: usize| self.toks.get(k).map_or("", |t| t.text(self.src));
        let binds = range.clone().any(|k| {
            word(k) == "self"
                && (matches!(word(k - 1), "(" | "," | "local" | "for")
                    && matches!(word(k + 1), ")" | "," | ":" | "=" | "in"))
        });

        if binds {
            return None;
        }

        range
            .filter(|&k| word(k) == "self" && self.toks[k].kind == TokKind::Ident)
            // `t.self`, and the key of `{ self = 1 }`.
            .find(|&k| !matches!(word(k - 1), "." | ":" | "?.") && word(k + 1) != "=")
            .map(|k| TokSpan::new(k, k + 1))
    }

    /// `self.made` in a method, where `made` is a static of the struct.
    /// A static is on the type and never on a value.
    fn check_self_statics(&mut self, m: &Function, target: &str, shown: &str) {
        if self.statics_of(target).is_empty() {
            return;
        }

        let block = m.body.block.span;
        let mut hits = Vec::new();

        for k in block.start as usize..(block.end as usize).saturating_sub(2) {
            let word = |k: usize| self.toks[k].text(self.src);

            if word(k) == "self"
                && word(k + 1) == "."
                && !matches!(word(k - 1), "." | ":" | "?.")
                && self.statics_of(target).iter().any(|s| s == word(k + 2))
            {
                hits.push((TokSpan::new(k, k + 3), word(k + 2).to_string()));
            }
        }

        for (span, name) in hits {
            let message = format!("`{name}` is a static of `{shown}`; write `{shown}.{name}`");
            self.diagnose(span, &message);
        }
    }

    /// The reports of the statics of a struct body. The result holds the
    /// statics that have a slot to write.
    pub(crate) fn check_struct_statics<'a>(&mut self, st: &'a StructDecl) -> Vec<&'a StaticField> {
        if !self.static_members {
            for s in &st.statics {
                self.diagnose(s.keyword, &not_final());
            }

            return Vec::new();
        }

        if self.options.definitions {
            for s in &st.statics {
                self.diagnose(
                    s.keyword,
                    "a definitions file declares types; a static is a value, and a `.d.aly` holds none",
                );
            }

            return Vec::new();
        }

        let sname = self.text_of(st.name).to_string();
        // The type parameters of the struct, `T` and `U` of `<T, U = number>`.
        let params: Vec<&str> = st
            .generics
            .map(|g| self.text_of(g))
            .unwrap_or_default()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .split(',')
            .filter_map(|p| p.split([':', '=']).next())
            .map(|p| p.trim().trim_end_matches("..."))
            .filter(|p| !p.is_empty())
            .collect();
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();

        for s in &st.statics {
            let name = self.text_of(s.name).to_string();
            let field = st.fields.iter().any(|f| self.text_of(f.name) == name);

            if field || seen.contains(&name) {
                let what = if field { "field" } else { "static" };
                let message = format!(
                    "`{sname}` declares `{name}` as a static and as a {what}; one name holds one of the two"
                );
                self.diagnose(s.name, &message);
            }

            seen.push(name.clone());

            if let Some(a) = s.attributes.first() {
                self.diagnose(
                    a.span,
                    "an attribute goes on a field of a value; a static takes none",
                );
            }

            if let Some(m) = s.modifier {
                let word = self.text_of(m).to_string();
                let message = format!(
                    "a static takes no `{word}`; a value that does not change is `static const {name}`"
                );
                self.diagnose(m, &message);
            }

            if let Some(ty) = s.ty
                && let Some(k) = (ty.start as usize..ty.end as usize).find(|&k| {
                    self.toks[k].kind == TokKind::Ident
                        && params.contains(&self.toks[k].text(self.src))
                })
            {
                let p = self.toks[k].text(self.src);
                let message = format!(
                    "a static has one slot for every `{p}`; give it a type that names none"
                );
                self.diagnose(TokSpan::new(k, k + 1), &message);
            }

            let Some(value) = &s.value else {
                let ty = s.ty.map(|t| self.text_of(t).trim()).unwrap_or_default();
                let zero = match ty {
                    "number" => "0",

                    "string" => "\"\"",

                    "boolean" => "false",

                    _ => "value",
                };
                let word = if s.is_const.is_some() { "const " } else { "" };
                let message = format!(
                    "a static needs a value: `static {word}{name}{} = {zero}`",
                    if ty.is_empty() {
                        String::new()
                    } else {
                        format!(": {ty}")
                    }
                );
                self.diagnose(s.name, &message);

                continue;
            };

            // A `static const` with no type takes it from a literal, as
            // a file `const` does.
            if s.ty.is_none() && !is_literal(value) {
                let message = format!(
                    "`static const {name}` needs a type: `static const {name}: T = value`; a literal alone gives its own"
                );
                self.diagnose(s.name, &message);
            }

            out.push(s);
        }

        out
    }

    /// The right side of a static's slot. The check artifact checks the
    /// value against the declared type, and gives the slot that type.
    /// Without the analysis flag the checker reads the slot as `any`.
    fn static_value_wrap(&mut self, s: &StaticField) -> (String, String) {
        if !self.options.check {
            return (String::new(), String::new());
        }

        if !self
            .options
            .fflags
            .on(&crate::fflags::STATIC_MEMBERS_ANALYSIS)
        {
            return ("(".to_string(), ") :: any".to_string());
        }

        match s.ty {
            Some(ty) => {
                let ty = self.copy_type_to_string(ty);
                let ty = ty.trim();

                (
                    format!("(function(v: {ty}): {ty} return v end)("),
                    ")".to_string(),
                )
            }

            None => (String::new(), String::new()),
        }
    }

    /// The slot of a static as text, for the line the type closes on.
    /// `None` when the value spans lines: generated text holds one line.
    pub(crate) fn static_slot_text(&mut self, owner: &str, s: &StaticField) -> Option<String> {
        let value = s.value.as_ref()?;
        let (open, close) = self.static_value_wrap(s);
        let text = self
            .render_side(|d| d.expr_in_place(value, |d| d.expr(value)))
            .finish()
            .0;

        if text.contains('\n') {
            let name = self.text_of(s.name).to_string();
            let message = format!(
                "the value of `{name}` spans lines, and a static above a field writes its slot on one line; move `{name}` below the fields"
            );
            self.diagnose(s.name, &message);

            return None;
        }

        Some(format!(
            "{owner}.{} = {open}{text}{close}",
            self.text_of(s.name)
        ))
    }

    /// Writes the slot of a static on the lines of its source. The name
    /// and the value are copies, so the map reaches both.
    pub(crate) fn static_slot(&mut self, owner: &str, s: &StaticField, lead: &str) {
        let Some(value) = &s.value else {
            return;
        };
        let (open, close) = self.static_value_wrap(s);
        let (ns, ne) = (self.byte_start(s.name), self.byte_end(s.name));
        let (vs, ve) = (self.byte_start(value.span()), self.byte_end(value.span()));
        self.generate(ns, &format!("{lead}{owner}."));
        self.r.copy(ns, ne);
        self.blank_lines(ne, vs);
        self.generate(vs, &format!(" = {open}"));
        self.expr_in_place(value, |d| d.expr(value));
        self.generate(ve, &close);
        self.r.end_stmt();
    }
}

/// The rewrites that write `static` in front of each function of an
/// `impl` that takes no `self` and has no word, in source order. `new`
/// needs none. `alloy flux --fix` and the editor's quick fix apply
/// these.
pub fn static_word_fixes(src: &str) -> Vec<crate::lint::Fix> {
    let Ok(parsed) = alloy_syntax::parse_lenient(src, Default::default()) else {
        return Vec::new();
    };
    let toks = &parsed.lexed.toks;
    let text = |span: TokSpan| span.text_or_empty(src, toks);
    let mut out = Vec::new();

    for (_, stmt) in crate::extensions::flat_stmts(&parsed.chunk.block.stmts, &text) {
        let Stmt::Impl(i) = stmt else {
            continue;
        };

        for m in &i.methods {
            let takes_self = m
                .body
                .params
                .first()
                .is_some_and(|p| text(p.name) == "self");
            let is_new = m.path.first().is_some_and(|n| text(*n) == "new");

            if m.is_static.is_some() || takes_self || is_new {
                continue;
            }

            // The word goes in front of `function`, past `private` and
            // `async`.
            if let Some(f) = (m.span.start as usize..m.span.end as usize)
                .find(|&k| toks[k].text(src) == "function")
            {
                let at = toks[f].start;
                out.push(crate::lint::Fix::new(src, at, at, "static "));
            }
        }
    }

    out
}

/// Whether an expression is a literal: a number, a string, a boolean, or
/// `nil`, with a sign in front of a number.
fn is_literal(e: &Expr) -> bool {
    match e {
        Expr::Number(_) | Expr::String(_) | Expr::True(_) | Expr::False(_) | Expr::Nil(_) => true,

        Expr::Unary { operand, .. } => matches!(operand.as_ref(), Expr::Number(_)),

        _ => false,
    }
}
