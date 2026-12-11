/*!
Attribute contracts: the `requires` clauses of an `attribute ... as ...
end`, checked where the attribute is used.

A clause says what the thing the attribute sits on must carry: a member
of a given kind, name, visibility, and shape. The check is the whole
feature. Nothing here reaches the emit, and `Attributes.get` reads the
attribute at run time the way it always did.

`each <param>` writes one clause per entry of that argument. An attribute
argument is already a literal the compiler reads, which is what makes
`Attributes.get` and `@ratelimit(5)` work, so the expansion is a read of
a constant. It runs no user code.

`where <condition>` keeps a clause for the uses the condition holds at.
The condition reads the parameters of the attribute and literals, so the
compiler folds it from the arguments of each use the same way.
*/

use alloy_syntax::ast::{
    Attr, AttributeDecl, Expr, Field, FunctionBody, ImplDecl, IndexKey, NamespaceDecl,
    RequireClause, RequireMember, Stmt, TableField, TokSpan, TraitDecl,
};

use super::*;

/// What a literal, or a parameter at one use, gives a contract condition.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    /// A list argument, by its count of entries. `#list` reads it.
    List(usize),
}

impl Value {
    /// The kind of the value, in the word a parameter type writes.
    fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "boolean",

            Self::Number(_) => "number",

            Self::Text(_) => "string",

            Self::List(_) => "list",
        }
    }
}

/*
The condition of a `where`, as the fold reads it.

The grammar is these five nodes and no other, so the fold is one match
and no interpreter. `and`, `or`, and the six comparisons share a node.
*/
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    /// A parameter of the attribute, by its name.
    Param(String),
    /// `#list`: the count of a list parameter.
    Count(String),
    Literal(Value),
    Not(Box<Condition>),
    Binary(Box<Condition>, String, Box<Condition>),
}

impl Condition {
    /// The value of the condition, with `value` for what the use gives
    /// each parameter. `None` when a parameter has no literal there, or
    /// when an operator does not take the kind it gets.
    fn fold(&self, value: &impl Fn(&str) -> Option<Value>) -> Option<Value> {
        let truth = |c: &Self| match c.fold(value)? {
            Value::Bool(b) => Some(b),

            _ => None,
        };

        Some(match self {
            Self::Param(p) => value(p)?,

            Self::Count(p) => match value(p)? {
                Value::List(n) => Value::Number(n as f64),

                _ => return None,
            },

            Self::Literal(v) => v.clone(),

            Self::Not(c) => Value::Bool(!truth(c)?),

            Self::Binary(l, op, r) => Value::Bool(match op.as_str() {
                "and" => truth(l)? && truth(r)?,

                "or" => truth(l)? || truth(r)?,

                "==" => l.fold(value)? == r.fold(value)?,

                "~=" => l.fold(value)? != r.fold(value)?,

                op => {
                    let (l, r) = (l.fold(value)?, r.fold(value)?);
                    // A number orders against a number and a string
                    // against a string, as in Luau.
                    let order = (l.kind() == r.kind())
                        .then(|| l.partial_cmp(&r))
                        .flatten()?;

                    match op {
                        "<" => order.is_lt(),

                        "<=" => order.is_le(),

                        ">" => order.is_gt(),

                        _ => order.is_ge(),
                    }
                }
            }),
        })
    }

    /// Each parameter the condition reads, with the kind it reads it
    /// as: `boolean` for a name alone, `list` under `#`, and the kind
    /// of the literal a comparison sets beside the name.
    pub(crate) fn reads<'c>(&'c self, out: &mut Vec<(&'c str, &'static str)>) {
        match self {
            Self::Param(p) => out.push((p, "boolean")),

            Self::Count(p) => out.push((p, "list")),

            Self::Literal(_) => {}

            Self::Not(c) => c.reads(out),

            Self::Binary(l, _, r) => match (&**l, &**r) {
                (Self::Param(p), Self::Literal(v)) | (Self::Literal(v), Self::Param(p)) => {
                    out.push((p, v.kind()));
                }

                _ => {
                    l.reads(out);
                    r.reads(out);
                }
            },
        }
    }
}

/// A report on one node of a condition: where, and what it says.
type Unread = (TokSpan, String);

/*
The condition one `where` writes, or the report for a form the fold does
not read.

A condition is a boolean parameter, a comparison, or `not`, `and`, `or`,
and parentheses over those. Every other expression is an error at the
declaration, so no use of the attribute meets a clause it cannot fold.
*/
pub(crate) fn condition_of<'a, F: Fn(TokSpan) -> &'a str>(
    e: &Expr,
    params: &[&str],
    text: &F,
) -> Result<Condition, Unread> {
    match e {
        Expr::Paren { inner, .. } => condition_of(inner, params, text),

        Expr::Unary { op, operand, .. } if text(*op) == "not" => Ok(Condition::Not(Box::new(
            condition_of(operand, params, text)?,
        ))),

        Expr::Binary { op, lhs, rhs, .. } if matches!(text(*op), "and" | "or") => {
            Ok(Condition::Binary(
                Box::new(condition_of(lhs, params, text)?),
                text(*op).to_string(),
                Box::new(condition_of(rhs, params, text)?),
            ))
        }

        Expr::Binary { op, lhs, rhs, .. }
            if matches!(text(*op), "==" | "~=" | "<" | "<=" | ">" | ">=") =>
        {
            let l = operand_of(lhs, params, text)?;
            let r = operand_of(rhs, params, text)?;
            // One side is the literal. A count is a number, so the
            // literal beside it is one too.
            let fits = match (&l, &r) {
                (Condition::Literal(_), Condition::Literal(_)) => false,

                (Condition::Count(_), Condition::Literal(v))
                | (Condition::Literal(v), Condition::Count(_)) => v.kind() == "number",

                (Condition::Literal(_), _) | (_, Condition::Literal(_)) => true,

                _ => false,
            };

            match fits {
                true => Ok(Condition::Binary(
                    Box::new(l),
                    text(*op).to_string(),
                    Box::new(r),
                )),

                false => Err((
                    e.span(),
                    format!(
                        "a contract condition compares a parameter with a literal of its kind; `{}` does not",
                        text(e.span())
                    ),
                )),
            }
        }

        _ => match operand_of(e, params, text)? {
            param @ Condition::Param(_) => Ok(param),

            _ => Err((
                e.span(),
                format!(
                    "a contract condition takes a boolean parameter or a comparison; `{}` is neither",
                    text(e.span())
                ),
            )),
        },
    }
}

/// One side of a comparison: a parameter, the count of one, or a
/// literal. The report for any other expression says what it is.
fn operand_of<'a, F: Fn(TokSpan) -> &'a str>(
    e: &Expr,
    params: &[&str],
    text: &F,
) -> Result<Condition, Unread> {
    let what = match e {
        Expr::Paren { inner, .. } => return operand_of(inner, params, text),

        Expr::Name(n) if params.contains(&text(*n)) => {
            return Ok(Condition::Param(text(*n).to_string()));
        }

        Expr::Name(_) => "no parameter",

        Expr::Unary { op, operand, .. } if text(*op) == "#" => {
            match operand_of(operand, params, text)? {
                Condition::Param(p) => return Ok(Condition::Count(p)),

                _ => "neither",
            }
        }

        Expr::Call { .. } => "a call",

        Expr::Index { .. } => "an index",

        Expr::Table { .. } | Expr::Array { .. } => "a table",

        _ => match literal_value(e, text) {
            Some(v) => return Ok(Condition::Literal(v)),

            None => "neither",
        },
    };

    Err((
        e.span(),
        format!(
            "a contract condition reads the attribute's parameters and literals; `{}` is {what}",
            text(e.span())
        ),
    ))
}

/// The value of a literal: `true`, `10`, `-1`, `"server"`, or a list,
/// which a condition reads by its count. `None` for every other
/// expression.
pub(crate) fn literal_value<'a>(e: &Expr, text: &impl Fn(TokSpan) -> &'a str) -> Option<Value> {
    match e {
        Expr::True(_) => Some(Value::Bool(true)),

        Expr::False(_) => Some(Value::Bool(false)),

        Expr::Number(n) => {
            let digits = text(*n).replace('_', "").to_ascii_lowercase();
            let whole = |digits: &str, radix| u64::from_str_radix(digits, radix).ok();

            match (digits.strip_prefix("0x"), digits.strip_prefix("0b")) {
                (Some(hex), _) => whole(hex, 16).map(|n| n as f64),

                (_, Some(bits)) => whole(bits, 2).map(|n| n as f64),

                _ => digits.parse().ok(),
            }
            .map(Value::Number)
        }

        Expr::String(s) => crate::data::literal_text(text(*s)).map(Value::Text),

        Expr::Unary { op, operand, .. } if text(*op) == "-" => {
            match literal_value(operand, text)? {
                Value::Number(n) => Some(Value::Number(-n)),

                _ => None,
            }
        }

        Expr::Array { items, .. } => Some(Value::List(items.len())),

        _ => None,
    }
}

/// The kind of value a parameter of one type holds, in the word
/// [`Value::kind`] gives. Empty for a type the fold cannot read, an
/// enum among them.
pub(crate) fn kind_of_type(ty: &str) -> &'static str {
    match ty.trim() {
        "boolean" => "boolean",

        "number" => "number",

        "string" => "string",

        t if is_list_type(t) => "list",

        t if is_string_union(t) => "string",

        _ => "",
    }
}

/*
One `requires` clause of an attribute declaration, as the check keeps
it. `text` reads a span of the file that declares the attribute, which
is this file or a module an import names.

`None` for a clause whose condition the fold cannot read. The
declaration reports it, and the clause asks for nothing.
*/
pub(crate) fn require_of<'a>(
    a: &AttributeDecl,
    c: &RequireClause,
    text: &impl Fn(TokSpan) -> &'a str,
) -> Option<Require> {
    let (member, each) = match c.member {
        RequireMember::Name(n) => (text(n).to_string(), false),

        RequireMember::Each(n) => (text(n).to_string(), true),
    };
    let params: Vec<&str> = a.params.iter().map(|p| text(p.name)).collect();
    let condition = match &c.condition {
        Some(e) => Some((
            text(e.span()).to_string(),
            condition_of(e, &params, text).ok()?,
        )),

        None => None,
    };

    Some(Require {
        private: c.visibility.map(|v| text(v) == "private"),
        kind: text(c.kind).to_string(),
        member,
        each,
        shape: c
            .shape
            .map(|s| text(s).trim().to_string())
            .unwrap_or_default(),
        condition,
    })
}

/// One member of the thing an attribute sits on, as the check reads it.
#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub name: String,
    /// `function` or `field`.
    pub kind: &'static str,
    pub private: bool,
    /// A function's parameter list as written, `(self, dt: number)`, or a
    /// field's type. Empty when the source writes none.
    pub shape: String,
    /// The byte the member's name starts at.
    pub at: u32,
}

/// The declaration a contract is checked against: the target word the
/// attribute names, the owner's name, and the span the members of that
/// declaration sit in.
#[derive(Clone, Copy)]
pub(crate) struct Owner<'a> {
    pub target: &'a str,
    /// The name the tables use: `Probe_B` for a member of `Probe`. A
    /// report shows the path, `Probe.B`.
    pub name: &'a str,
    pub body: TokSpan,
}

/// The targets whose members a contract can read. A `requires` clause on
/// any other target has nothing to check, and the declaration says so.
pub(crate) const CONTRACT_TARGETS: &[&str] = &[
    "struct",
    "impl",
    "namespace",
    "enum",
    "interface",
    "trait",
    "message",
];

impl<'s> Desugar<'s> {
    /*
    The `requires` clauses of one `attribute` declaration, against the
    declaration itself.

    Two things are wrong at the declaration and not at a use: a contract
    on a target that carries no members, and an `each` over a parameter
    that is not a list. Both report here, so the author of the attribute
    reads them and the users of it do not.
    */
    pub(crate) fn check_attribute_decl(&mut self, a: &AttributeDecl) {
        if a.requires.is_empty() {
            return;
        }

        for t in &a.targets {
            let target = self.text_of(*t);

            if !CONTRACT_TARGETS.contains(&target) {
                let message = format!(
                    "a `requires` clause reads the members of what the attribute sits on, and {} {target} has none; the targets that carry members are {}",
                    super::article(target),
                    list_names(CONTRACT_TARGETS)
                );
                self.diagnose(*t, &message);
            }
        }

        let params: Vec<(String, Option<String>)> = a
            .params
            .iter()
            .map(|p| {
                (
                    self.text_of(p.name).to_string(),
                    p.ty.map(|t| self.text_of(t).trim().to_string()),
                )
            })
            .collect();

        for c in &a.requires {
            let RequireMember::Each(n) = c.member else {
                continue;
            };
            let name = self.text_of(n).to_string();
            let Some((_, ty)) = params.iter().find(|(p, _)| *p == name) else {
                let message = format!(
                    "`each {name}` needs a parameter named `{name}`; this attribute declares {}",
                    match params.is_empty() {
                        true => "none".to_string(),

                        false =>
                            list_names(&params.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>()),
                    }
                );
                self.diagnose(n, &message);

                continue;
            };

            match ty.as_deref() {
                // A parameter with no type says nothing either way, so
                // the use reads the entries it finds.
                None => {}

                Some(t) if is_list_type(t) => {}

                Some(t) => {
                    let a = super::article(t);
                    let message =
                        format!("`each {name}` needs a list parameter; `{name}` is {a} `{t}`");
                    self.diagnose(n, &message);
                }
            }
        }

        let names: Vec<&str> = params.iter().map(|(p, _)| p.as_str()).collect();

        for c in &a.requires {
            let Some(e) = &c.condition else {
                continue;
            };

            if !self.conditions_on() {
                let message = format!(
                    "`where` on a `requires` clause is not final; set `{} = true` under `[fflags]` in alloy.toml to use it",
                    crate::fflags::CONDITIONAL_CONTRACTS_SYNTAX.name
                );
                // The `where` is the token in front of the condition.
                let at = e.span().start as usize - 1;
                self.diagnose(TokSpan::new(at, at + 1), &message);

                continue;
            }

            let condition = match condition_of(e, &names, &|s| self.text_of(s)) {
                Ok(condition) => condition,

                Err((at, message)) => {
                    self.diagnose(at, &message);

                    continue;
                }
            };
            let mut reads = Vec::new();
            condition.reads(&mut reads);

            // A parameter with a type holds one kind of value, and the
            // condition has to read it as that kind. A mismatch folds to
            // no answer at every use, so the declaration reports it.
            for (name, want) in reads {
                let Some(ty) = params
                    .iter()
                    .find(|(p, _)| p == name)
                    .and_then(|(_, t)| t.as_deref())
                else {
                    continue;
                };
                let read = through_aliases(ty, |n| self.alias_values.get(n).map(String::as_str));

                if kind_of_type(&read) != want {
                    let message = format!(
                        "a contract condition reads `{name}` as a {want}; `{name}` is {} `{ty}`",
                        super::article(ty)
                    );
                    self.diagnose(e.span(), &message);
                }
            }
        }
    }

    /// Whether the flag of the contract condition is on.
    pub(crate) fn conditions_on(&self) -> bool {
        self.options
            .fflags
            .on(&crate::fflags::CONDITIONAL_CONTRACTS_SYNTAX)
    }

    /*
    The contract of every attribute on one declaration.

    `members` is what the declaration carries. A clause that the member
    list does not answer lands on the attribute, because the attribute is
    the promise the file made.
    */
    pub(crate) fn check_contracts(&mut self, attrs: &[Attr], owner: Owner<'_>, members: &[Member]) {
        for a in attrs {
            let Some(n) = a.name else { continue };
            let name = self.text_of(n).to_string();
            let Some(decl) = self.attr_decl_of(&name).cloned() else {
                continue;
            };

            // An attribute on a target it does not take is already a
            // report on that line. Checking its contract there would say
            // one mistake twice.
            if decl.requires.is_empty() || !self.attr_reaches(&name, owner.target) {
                continue;
            }

            let clauses = self.contract_clauses(a, &decl);

            if self.conditions_on() && decl.requires.iter().any(|c| c.condition.is_some()) {
                self.contract_uses.push(ContractUse {
                    start: self.byte_start(a.span),
                    end: self.byte_end(a.span),
                    clauses: clauses.iter().map(clause_text).collect(),
                });
            }

            for want in clauses {
                self.check_one_clause(a.span, &name, owner, members, &want);
            }
        }
    }

    /// Records what the editor writes for a member the declaration does
    /// not carry: the member, and the `end` it goes in front of.
    fn note_gap(&mut self, at: TokSpan, attr: &str, owner: Owner<'_>, want: &Require) {
        // A message has no body to write a member into: its fields are
        // the parameters on its one line.
        if owner.target == "message" {
            return;
        }

        /*
        A field belongs in the struct and a method in an `impl`, even
        where the contract sits on the other half of the same type.

        The declaration the attribute sits on wins when it holds that
        kind: a method gap on `@service impl S` goes in that block, not
        in another `impl S` the file also writes.
        */
        let body = match (want.kind.as_str(), owner.target) {
            ("field", "struct" | "interface" | "namespace") => owner.body,

            ("field", _) => self
                .field_body
                .get(owner.name)
                .copied()
                .unwrap_or(owner.body),

            (_, "impl" | "trait" | "namespace") => owner.body,

            _ => self
                .method_body
                .get(owner.name)
                .copied()
                .unwrap_or(owner.body),
        };
        let last = (body.end as usize).saturating_sub(1);
        let Some(tok) = self.toks.get(last) else {
            return;
        };
        let insert_at = tok.start;
        let before = &self.src[..insert_at as usize];
        let indent = insert_at - before.rfind('\n').map_or(0, |i| i as u32 + 1);
        self.contract_gaps.push(ContractGap {
            attr: attr.to_string(),
            start: self.byte_start(at),
            end: self.byte_end(at),
            member: want.member.clone(),
            kind: want.kind.clone(),
            visibility: match want.private {
                Some(true) => "private".to_string(),

                Some(false) => "public".to_string(),

                None => String::new(),
            },
            shape: want.shape.clone(),
            insert_at,
            indent,
        });
    }

    /*
    The clauses one use of an attribute asks for, with `each` expanded
    against the arguments the use writes.

    A clause over a parameter the use leaves empty asks for nothing. That
    is the point of `each`: `lifecycles = [ Start ]` asks for one member
    and `lifecycles = []` asks for none.

    A clause with a `where` stays only when its condition folds to true
    for this use. With `each` the condition covers every entry.
    */
    fn contract_clauses(&self, a: &Attr, decl: &AttrDecl) -> Vec<Require> {
        let mut out = Vec::new();
        let conditions = self.conditions_on();

        for c in &decl.requires {
            // With the flag off the declaration reports the `where`,
            // and its clause asks for nothing.
            if let Some((_, condition)) = &c.condition
                && (!conditions
                    || condition.fold(&|p| self.param_value(a, decl, p)) != Some(Value::Bool(true)))
            {
                continue;
            }

            if !c.each {
                out.push(c.clone());

                continue;
            }

            for member in self.each_entries(a, decl, &c.member) {
                out.push(Require {
                    member,
                    each: false,
                    ..c.clone()
                });
            }
        }

        out
    }

    /*
    The value one use gives a parameter: the literal it writes, or the
    default of the declaration when it writes none.

    `None` for an argument that is no literal, and for a parameter with
    no argument and no default. The argument check reports both.
    */
    fn param_value(&self, a: &Attr, decl: &AttrDecl, param: &str) -> Option<Value> {
        let at = decl.params.iter().position(|(p, _)| p == param)?;

        if let Some(arg) = self.attr_slots(a, Some(decl)).get(at).copied().flatten() {
            return literal_value(arg, &|s| self.text_of(s));
        }

        // The default is source text, and may come from another file,
        // so it parses on its own.
        let source = format!("return {}", decl.defaults.get(at)?.as_ref()?);
        let parsed = alloy_syntax::parse_one(&source).ok()?;
        let Some(Stmt::Return(r)) = parsed.chunk.block.stmts.first() else {
            return None;
        };

        literal_value(r.values.first()?, &|s| s.text(&source, &parsed.lexed.toks))
    }

    /*
    The names an `each <param>` reads from one use of the attribute.

    The argument is a list literal, and a parameter is named two ways: by
    position, `@provider([ Lifecycle.Init ])`, and by key inside a table,
    `@provider({ lifecycles = [ Lifecycle.Init ] })`, which is the form
    the RFC writes. Both read the same list.

    An entry is a string, which names the member by its text, or a path,
    `Lifecycle.Init`, which names it by its last segment. Anything else
    is no name and the entry is skipped: the argument type check reports
    it on the argument, and a second report here would say it twice.
    */
    fn each_entries(&self, a: &Attr, decl: &AttrDecl, param: &str) -> Vec<String> {
        let at = decl.params.iter().position(|(p, _)| p == param);
        let slots = self.attr_slots(a, Some(decl));
        let Some(Expr::Array { items, .. }) = at.and_then(|i| slots.get(i).copied().flatten())
        else {
            return Vec::new();
        };
        let mut names: Vec<String> = items.iter().filter_map(|e| self.entry_name(e)).collect();
        // An entry the parameter's type does not admit is already a
        // report on that entry. Asking for a member named after it would
        // say one mistake twice.
        let admitted = at
            .and_then(|i| decl.params.get(i))
            .and_then(|(_, t)| t.as_deref())
            .map(|t| self.admitted_values(t))
            .unwrap_or_default();

        if !admitted.is_empty() {
            names.retain(|n| admitted.contains(n));
        }

        names
    }

    /*
    The argument of each parameter of one use, in declaration order, with
    `None` where the use gives none.

    A use names its arguments by position, `@options([ Init ], 10)`, or
    by key in one table, `@options({ steps = [ Init ], priority = 10 })`.
    The table is the record form when each of its keys names a parameter.
    The emit, the argument check and `each` all read the slots, so the
    runtime value and the contract agree on each form.
    */
    pub(crate) fn attr_slots<'e>(
        &self,
        a: &'e Attr,
        decl: Option<&AttrDecl>,
    ) -> Vec<Option<&'e Expr>> {
        if let Some(slots) = decl.and_then(|d| self.keyed_slots(a, d)) {
            return slots;
        }

        let params = decl.map_or(0, |d| d.params.len());
        let mut slots: Vec<Option<&Expr>> = a.args.iter().map(Some).collect();
        slots.resize(slots.len().max(params), None);

        slots
    }

    /// The slots of a use in the record form, or `None` for a use by
    /// position.
    pub(crate) fn keyed_slots<'e>(
        &self,
        a: &'e Attr,
        decl: &AttrDecl,
    ) -> Option<Vec<Option<&'e Expr>>> {
        let [Expr::Table { fields, .. }] = a.args.as_slice() else {
            return None;
        };

        if fields.is_empty() {
            return None;
        }

        let mut slots = vec![None; decl.params.len()];

        for f in fields {
            let TableField::Named { name, value } = f else {
                return None;
            };
            let key = self.text_of(*name);
            let i = decl.params.iter().position(|(p, _)| p == key)?;
            slots[i] = Some(value);
        }

        Some(slots)
    }

    /// The member name one entry of an `each` list carries.
    pub(crate) fn entry_name(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::String(s) => {
                let text = self.text_of(*s);

                Some(text.trim_matches(['"', '\'']).to_string())
            }

            // `Lifecycle.Init`: the variant names the member.
            Expr::Index {
                key: IndexKey::Field(f),
                ..
            } => Some(self.text_of(*f).to_string()),

            Expr::Name(n) => Some(self.text_of(*n).to_string()),

            _ => None,
        }
    }

    /*
    The entries of one attribute argument, against the values its declared
    type admits.

    A list parameter, `lifecycles: Lifecycle[]`, is written as a list
    literal, by position or under its key in a record. A parameter with a
    narrowed type of its own, `stage: "a" | "b"`, is one value. Both read
    the same way here: every entry names a value, and a value the type
    does not admit reports on the entry the file wrote.
    */
    pub(crate) fn check_argument_entries(&mut self, attr: &str, param: &str, ty: &str, arg: &Expr) {
        let element = element_type(ty);
        let admitted = self.admitted_values(&element);

        if admitted.is_empty() {
            return;
        }

        let strings = is_string_union(&element);
        let entries: Vec<&Expr> = match arg {
            Expr::Array { items, .. } => items.iter().collect(),

            // A single value stands for itself; a list type written with
            // one entry and no brackets is that entry.
            other => vec![other],
        };

        for e in entries {
            let (Some(name), quoted) = (self.entry_name(e), matches!(e, Expr::String(_))) else {
                continue;
            };

            // A union of string literals takes a string. A variant path
            // is a value, not one of those strings.
            if strings && !quoted {
                let message = format!(
                    "the attribute `{attr}` takes {element} for `{param}`, `{}` given",
                    self.text_of(e.span()).trim()
                );
                self.diagnose(e.span(), &message);

                continue;
            }

            if admitted.contains(&name) {
                continue;
            }

            let names: Vec<&str> = admitted.iter().map(String::as_str).collect();
            let message = match strings {
                true => format!(
                    "the attribute `{attr}` takes {element} for `{param}`, `{}` given",
                    self.text_of(e.span()).trim()
                ),

                false => format!(
                    "`{element}` has no variant `{name}`; its variants are {}",
                    list_names(&names)
                ),
            };
            self.diagnose(e.span(), &message);
        }
    }

    /*
    The values a type admits by name: the members of a union of string
    literals, or the variants of an enum this file reaches.

    Empty for every other type, and the argument check then compares the
    literal's kind the way it always did.
    */
    pub(crate) fn admitted_values(&self, ty: &str) -> Vec<String> {
        let ty = element_type(ty);

        if is_string_union(&ty) {
            return ty
                .split('|')
                .map(|p| p.trim().trim_matches(['"', '\'']).to_string())
                .filter(|p| !p.is_empty())
                .collect();
        }

        match self.enum_decls.get(&ty) {
            Some(variants) => variants.iter().map(|(v, _)| v.clone()).collect(),

            None => Vec::new(),
        }
    }

    /// One clause against the members of the declaration under it.
    fn check_one_clause(
        &mut self,
        at: TokSpan,
        attr: &str,
        owner: Owner<'_>,
        members: &[Member],
        want: &Require,
    ) {
        let found: Vec<&Member> = members
            .iter()
            .filter(|m| m.name == want.member && m.kind == want.kind)
            .collect();
        // The contract fixes the name of each member that answers it. A
        // member of another type that shares the name keeps the lint.
        self.contract_names.extend(found.iter().map(|m| m.at));

        let shown = self.display_name(owner.name);

        let Some(m) = found.first() else {
            let visibility = match want.private {
                Some(true) => "private ",

                Some(false) => "public ",

                None => "",
            };
            let message = match &want.condition {
                Some((condition, _)) => format!(
                    "`@{attr}` asks for `{}` when `{condition}` is true; `{shown}` has no `{}`",
                    clause_text(want),
                    want.member
                ),

                None => format!(
                    "`@{attr}` requires a {visibility}{} `{}`; `{}` declares none",
                    want.kind,
                    member_sketch(want),
                    shown
                ),
            };
            self.diagnose(at, &message);
            self.note_gap(at, attr, owner, want);

            return;
        };

        if let Some(private) = want.private
            && m.private != private
        {
            let (asked, has) = match private {
                true => ("private", "public"),

                false => ("public", "private"),
            };
            let message = format!(
                "`@{attr}` requires `{}` to be {asked}; `{}` declares it {has}",
                want.member, shown
            );
            self.diagnose(at, &message);

            return;
        }

        // A clause with no shape asks for the member alone.
        if want.shape.is_empty() {
            return;
        }

        if normalize_shape(m.kind, &want.shape) != normalize_shape(m.kind, &m.shape) {
            let message = format!(
                "`@{attr}` requires `{}`; `{}` declares `{}`",
                member_sketch(want),
                shown,
                match m.shape.is_empty() {
                    true => want.member.clone(),

                    false => format!("{}{}", want.member, shape_text(m)),
                }
            );
            self.diagnose(at, &message);
        }
    }

    /*
    Every member the file declares for one type: the fields of its
    `struct` or `interface` and the methods of every `impl` over it.

    A contract on a `struct` reads its impl blocks, and a contract on an
    `impl` reads the struct's fields. Both directions name the same type,
    and the type is what a user means by `@service impl S`. The RFC left
    this open; reading both is the reading that matches the example it
    writes, where `requires private field state: number` sits in an
    `on impl` contract.
    */
    pub(crate) fn type_members_of(&self, name: &str) -> Vec<Member> {
        match self.type_members.get(name) {
            Some(m) => m.clone(),

            None => Vec::new(),
        }
    }

    /// The fields of a struct or an interface, as the check reads them.
    /// An interface field takes no visibility, so `visible` is false
    /// there and every field is public.
    pub(crate) fn field_members(&self, fields: &[Field], visible: bool) -> Vec<Member> {
        fields
            .iter()
            .map(|f| Member {
                name: self.text_of(f.name).to_string(),
                kind: "field",
                private: visible && f.visibility.is_some_and(|v| self.text_of(v) == "private"),
                shape: self.text_of(f.ty).trim().to_string(),
                at: self.byte_start(f.name),
            })
            .collect()
    }

    /// The members of one `impl` block: its methods, with the visibility
    /// and the parameter list each one writes.
    pub(crate) fn impl_block_members(&self, i: &ImplDecl) -> Vec<Member> {
        i.methods
            .iter()
            .filter_map(|m| {
                let first = *m.path.first()?;

                Some(Member {
                    name: self.text_of(first).to_string(),
                    kind: "function",
                    private: m.visibility.is_some_and(|v| self.text_of(v) == "private"),
                    shape: self.params_text(&m.body),
                    at: self.byte_start(first),
                })
            })
            .collect()
    }

    /// The parameter list of a function body, as the source writes it.
    fn params_text(&self, body: &FunctionBody) -> String {
        let parts: Vec<String> = body
            .params
            .iter()
            .map(|p| match p.ty {
                Some(t) => format!("{}: {}", self.text_of(p.name), self.text_of(t).trim()),

                None => self.text_of(p.name).to_string(),
            })
            .collect();

        format!("({})", parts.join(", "))
    }

    /// The members of a trait: one per signature it declares. A trait
    /// member is public, which is what a trait is for.
    pub(crate) fn trait_members(&self, t: &TraitDecl) -> Vec<Member> {
        t.methods
            .iter()
            .map(|m| Member {
                name: self.text_of(m.name).to_string(),
                kind: "function",
                private: false,
                shape: signature_params(self.text_of(m.signature)).to_string(),
                at: self.byte_start(m.name),
            })
            .collect()
    }

    /// The members of a namespace: a function, or a `local` or `const`
    /// binding as a field.
    pub(crate) fn namespace_members(&self, ns: &NamespaceDecl) -> Vec<Member> {
        let mut out = Vec::new();

        for m in &ns.members {
            let private = m.visibility.is_some_and(|v| self.text_of(v) == "private");

            match &m.stmt {
                Stmt::Function(f) => {
                    if let Some(n) = f.path.first() {
                        out.push(Member {
                            name: self.text_of(*n).to_string(),
                            kind: "function",
                            private,
                            shape: self.params_text(&f.body),
                            at: self.byte_start(*n),
                        });
                    }
                }

                Stmt::LocalFunction(f) => out.push(Member {
                    name: self.text_of(f.name).to_string(),
                    kind: "function",
                    private,
                    shape: self.params_text(&f.body),
                    at: self.byte_start(f.name),
                }),

                Stmt::Local(l) => {
                    for b in &l.names {
                        out.push(Member {
                            name: self.text_of(b.name).to_string(),
                            kind: "field",
                            private,
                            shape: b
                                .ty
                                .map(|t| self.text_of(t).trim().to_string())
                                .unwrap_or_default(),
                            at: self.byte_start(b.name),
                        });
                    }
                }

                _ => {}
            }
        }

        out
    }
}

/// The member a clause asks for, as a sentence names it: `Start(self)`
/// for a function, `state: number` for a field.
fn member_sketch(want: &Require) -> String {
    match (want.kind.as_str(), want.shape.is_empty()) {
        (_, true) => want.member.clone(),

        ("function", false) => format!("{}{}", want.member, want.shape),

        _ => format!("{}: {}", want.member, want.shape),
    }
}

/// One clause as a hover and a report write it: `private field test:
/// number`, the clause with no `requires` and no `where`.
fn clause_text(want: &Require) -> String {
    let visibility = match want.private {
        Some(true) => "private ",

        Some(false) => "public ",

        None => "",
    };

    format!("{visibility}{} {}", want.kind, member_sketch(want))
}

/// The shape of a member, spelled the way its kind writes it.
fn shape_text(m: &Member) -> String {
    match m.kind {
        "function" => m.shape.clone(),

        _ => format!(": {}", m.shape),
    }
}

/// The parameter list of a signature: the text up to the matching `)`,
/// so a return type does not join the comparison.
fn signature_params(sig: &str) -> &str {
    let mut depth = 0i32;

    for (i, c) in sig.char_indices() {
        match c {
            '(' => depth += 1,

            ')' => {
                depth -= 1;

                if depth == 0 {
                    return &sig[..i + 1];
                }
            }

            _ => {}
        }
    }

    sig
}

/// A shape with its spacing dropped, so `(self, dt: number)` and
/// `(self,dt : number)` compare equal. A function keeps the type of
/// each parameter and drops its name. The name is no part of the type,
/// so `run(self, x: number, _y: number)` meets `run(self, x: number, y:
/// number)`.
fn normalize_shape(kind: &str, s: &str) -> String {
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let params = signature_params(s);
    let inner = params.strip_prefix('(').and_then(|p| p.strip_suffix(')'));

    let (Some(inner), "function") = (inner, kind) else {
        return squash(params);
    };

    if inner.trim().is_empty() {
        return "()".to_string();
    }
    let mut types = Vec::new();
    let mut depth = 0i32;
    let mut from = 0;
    let mut prev = ' ';

    for (i, c) in inner.char_indices().chain([(inner.len(), ',')]) {
        match c {
            '(' | '{' | '[' | '<' => depth += 1,

            // The `>` of `->` closes nothing.
            '>' if prev == '-' => {}

            ')' | '}' | ']' | '>' => depth -= 1,

            ',' if depth == 0 => {
                let param = &inner[from..i];
                types.push(squash(param.split_once(':').map_or("", |(_, t)| t)));
                from = i + 1;
            }

            _ => {}
        }
        prev = c;
    }

    format!("({})", types.join(","))
}

/*
The element of a list type: `Lifecycle[]` and `Array<Lifecycle>` both give
`Lifecycle`, and the parentheses a union needs come off with it.

A type that is no list is its own element, so a parameter that takes one
value reads the same way.
*/
pub fn element_type(ty: &str) -> String {
    let ty = ty.trim();
    let inner = ty
        .strip_suffix("[]")
        .or_else(|| ty.strip_prefix("Array<").and_then(|r| r.strip_suffix('>')))
        .unwrap_or(ty)
        .trim();
    let inner = inner
        .strip_prefix('(')
        .and_then(|r| r.strip_suffix(')'))
        .unwrap_or(inner);

    inner.trim().to_string()
}

/// Reports if a type is a union of string literals, ex: `"a" | "b"`. A
/// single quoted literal counts: it admits one value.
pub fn is_string_union(ty: &str) -> bool {
    let ty = ty.trim();

    !ty.is_empty()
        && ty
            .split('|')
            .all(|p| matches!(p.trim().chars().next(), Some('"' | '\'')))
}

/// A parameter type with its type aliases read through: `p: P` under
/// `type P = 'x' | 'y'` takes the two strings, and `ps: P[]` a list of
/// them. `value` gives what an alias names. The count stops a cycle.
pub(crate) fn through_aliases<'a>(ty: &str, value: impl Fn(&str) -> Option<&'a str>) -> String {
    let mut ty = ty.trim().to_string();

    for _ in 0..8 {
        let Some(v) = value(&element_type(&ty)) else {
            break;
        };
        // `type P =` on its own line, then `| 'x'` on each line below.
        let v = v.split_whitespace().collect::<Vec<_>>().join(" ");
        let v = v.trim_start_matches('|').trim();

        ty = match is_list_type(&ty) {
            true => format!("({v})[]"),

            false => v.to_string(),
        };
    }

    ty
}

/// Reports if a type is a list: `T[]`, `Array<T>`, or `{ T }`.
pub(crate) fn is_list_type(t: &str) -> bool {
    let t = t.trim();

    t.ends_with("[]")
        || t.starts_with("Array<")
        || (t.starts_with('{') && t.ends_with('}') && !t.contains(':'))
}
