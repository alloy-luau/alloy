//! The `:` items that open a type: the annotation of a binding, a
//! parameter, a field, or a return type, and every `:` inside a type,
//! a generic list, a trait signature, or a type alias. `a:b()` and
//! `a: b` lex the same, so the spacing reads the tree for the answer.
//! The same walk finds each `if` that opens an expression, the
//! condition of each `if` statement, and each chain of binary operators
//! the layout may break.

use std::collections::{HashMap, HashSet};

use alloy_syntax::ast::{
    Block, Chunk, ClassMember, Cond, DefaultExport, Expr, FunctionBody, Stmt, TokSpan,
};
use alloy_syntax::lexer::Tok;

use crate::desugar::{Child, expr_children, stmt_children};

/// The byte offsets of every annotation colon in the chunk.
pub(crate) fn annotation_colons(src: &str, toks: &[Tok], chunk: &Chunk) -> HashSet<usize> {
    let walk = Walk::new(src, toks, chunk);
    let mut out = HashSet::new();

    for span in walk.spans {
        // The colon in front of the type, `x: T`. A return type after
        // `->`, a generic list, and a trait signature have none.
        if let Some(before) = (span.start as usize).checked_sub(1)
            && toks[before].text(src) == ":"
        {
            out.insert(toks[before].start as usize);
        }

        for t in &toks[span.start as usize..span.end as usize] {
            if t.text(src) == ":" {
                out.insert(t.start as usize);
            }
        }
    }

    out
}

/// The byte offsets of the words of every comprehension that would
/// open a block in a statement: its `for`, and the `if` or the `where`
/// of its filter.
pub(crate) fn comprehension_words(src: &str, toks: &[Tok], chunk: &Chunk) -> HashSet<usize> {
    let walk = Walk::new(src, toks, chunk);

    walk.comprehension_words
        .iter()
        .map(|&i| toks[i].start as usize)
        .collect()
}

/// The bars of every lambda, `|a, b| value`, by byte offset: the one
/// that opens the parameters, and the one that closes them. A `|` is
/// an operator of a type everywhere else, so only the tree tells.
pub(crate) fn lambda_bars(
    src: &str,
    toks: &[Tok],
    chunk: &Chunk,
) -> (HashSet<usize>, HashSet<usize>) {
    let walk = Walk::new(src, toks, chunk);
    let at = |i: &usize| toks[*i].start as usize;

    (
        walk.lambda_bars.iter().map(|(open, _)| at(open)).collect(),
        walk.lambda_bars
            .iter()
            .map(|(_, close)| at(close))
            .collect(),
    )
}

/// The byte offsets of the `if` of every `if` expression in the chunk.
/// The tail of a macro opens its line like a statement does, so only
/// the tree tells that `if` from a statement.
pub(crate) fn expr_ifs(src: &str, toks: &[Tok], chunk: &Chunk) -> HashSet<usize> {
    let walk = Walk::new(src, toks, chunk);

    walk.ifs.iter().map(|&i| toks[i].start as usize).collect()
}

/// A run of binary operators of one precedence, `a * 2 + b - c`, by
/// the byte of each token: its first and its last, and each operator
/// between the operands. The layout breaks a long one before each
/// operator. `then` is the `then` after it when the run is the whole
/// condition of an `if` or an `elseif` statement.
///
/// The values of a statement, `return a, b` or `x, y = a, b`, are a
/// chain too. There `list` is true and `ops` holds the first token of
/// each value after the first, so a long list breaks after its commas.
#[derive(Debug)]
pub(crate) struct Chain {
    pub first: usize,
    pub last: usize,
    pub ops: Vec<usize>,
    pub then: Option<usize>,
    pub list: bool,
    /// A pipe of three stages or more: it breaks before each `|>`
    /// whatever its width, one stage to a line.
    pub always: bool,
}

/// The precedence of a binary operator, as the parser reads it. `??`
/// spans two tokens, and `!=` reads as `~=`.
fn precedence(op: &str) -> Option<u8> {
    match op {
        "??" => Some(3),

        "!=" => Some(4),

        _ => alloy_syntax::contextual::binop_priority(op).map(|p| p.0),
    }
}

/// Every binary chain and list of values of the chunk, outer before
/// inner, so a list breaks at its commas before a value breaks at its
/// operators. A chain breaks only before an operator that can open a
/// line: a word operator, `bor` or `shl`, stays on the line of its left
/// operand. A `-` in a value arm of a `match` opens the next value when
/// it opens a line, so a chain with one there never breaks either.
pub(crate) fn binary_chains(src: &str, toks: &[Tok], chunk: &Chunk) -> Vec<Chain> {
    let walk = Walk::new(src, toks, chunk);
    let arms = super::structure::structure(src, toks).value_arm;
    let byte = |i: usize| toks[i].start as usize;
    let text = |i: usize| TokSpan::new(i, i + 1).text(src, toks);
    let mut out: Vec<Chain> = walk
        .chains
        .into_iter()
        .filter(|(_, ops)| {
            ops.iter().all(|&o| {
                let op = if text(o) == "?" { "??" } else { text(o) };

                super::continues(op) && !(arms[o] && op == "-")
            })
        })
        .map(|(span, ops)| Chain {
            first: byte(span.start as usize),
            last: byte(span.end as usize - 1),
            ops: ops.into_iter().map(byte).collect(),
            then: walk.conds.get(&(span.start, span.end)).map(|&t| byte(t)),
            list: false,
            always: false,
        })
        .collect();
    out.extend(walk.pipes.into_iter().map(|(span, ops)| Chain {
        first: byte(span.start as usize),
        last: byte(span.end as usize - 1),
        always: ops.len() > 1,
        ops: ops.into_iter().map(byte).collect(),
        then: None,
        list: false,
    }));
    out.extend(walk.lists.into_iter().map(|(span, starts)| Chain {
        first: byte(span.start as usize),
        last: byte(span.end as usize - 1),
        ops: starts.into_iter().map(byte).collect(),
        then: None,
        list: true,
        always: false,
    }));
    out.sort_by_key(|c| (c.first, std::cmp::Reverse(c.last)));

    out
}

/// The `if` or `elseif` and the `then` of each condition of an `if`
/// statement, and the `while` and the `do` of each `while` loop, by
/// byte.
pub(crate) fn if_conditions(src: &str, toks: &[Tok], chunk: &Chunk) -> Vec<(usize, usize)> {
    let walk = Walk::new(src, toks, chunk);

    walk.conds
        .iter()
        .map(|(&(start, _), &then)| (start, then))
        .chain(walk.whiles.iter().copied())
        .map(|(start, then)| {
            (
                toks[start as usize - 1].start as usize,
                toks[then].start as usize,
            )
        })
        .collect()
}

/// The token of each `:` of a ternary, `c ? a : b()`. It lexes as the
/// `:` of the method call `a:b()`, so only the tree tells them apart.
pub(crate) fn ternary_colons(src: &str, toks: &[Tok], chunk: &Chunk) -> Vec<usize> {
    Walk::new(src, toks, chunk)
        .chains
        .into_iter()
        .flat_map(|(_, ops)| ops)
        .filter(|&o| toks[o].text(src) == ":")
        .collect()
}

/// The type spans of a tree, in source order, the token of each `if`
/// expression, each binary chain with its operators, each list of
/// values with the first token of each value after the first, the
/// span of each `if` condition with its `then`, and each `while`
/// condition with its `do`.
struct Walk<'a> {
    src: &'a str,
    toks: &'a [Tok],
    spans: Vec<TokSpan>,
    ifs: Vec<usize>,
    /// The `for` and the filter word of each comprehension.
    comprehension_words: Vec<usize>,
    /// The two bars of each lambda, by token.
    lambda_bars: Vec<(usize, usize)>,
    chains: Vec<(TokSpan, Vec<usize>)>,
    /// Each pipe with the `|` of each `|>` it holds, first to last.
    pipes: Vec<(TokSpan, Vec<usize>)>,
    lists: Vec<(TokSpan, Vec<usize>)>,
    conds: HashMap<(u32, u32), usize>,
    /// The first token of each `while` condition, with its `do`. A long
    /// `while` condition breaks at its operators, so these are not in
    /// `conds`, which chains read.
    whiles: Vec<(u32, usize)>,
    /// The operators a chain holds already, so an operand of the same
    /// precedence opens no chain of its own.
    in_chain: HashSet<u32>,
}

impl<'a> Walk<'a> {
    fn new(src: &'a str, toks: &'a [Tok], chunk: &Chunk) -> Self {
        let mut walk = Walk {
            src,
            toks,
            spans: Vec::new(),
            ifs: Vec::new(),
            comprehension_words: Vec::new(),
            lambda_bars: Vec::new(),
            chains: Vec::new(),
            pipes: Vec::new(),
            lists: Vec::new(),
            conds: HashMap::new(),
            whiles: Vec::new(),
            in_chain: HashSet::new(),
        };
        walk.block(&chunk.block);

        walk
    }

    /// The operators of the chain under `e`, each of precedence `prec`.
    /// A parenthesized operand is one operand.
    fn chain_ops(&mut self, e: &Expr, prec: u8, ops: &mut Vec<usize>) {
        if let Expr::Binary { op, lhs, rhs, .. } = e
            && precedence(op.text(self.src, self.toks)) == Some(prec)
        {
            self.in_chain.insert(op.start);
            self.chain_ops(lhs, prec, ops);
            ops.push(op.start as usize);
            self.chain_ops(rhs, prec, ops);
        }
    }

    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        let values = match s {
            Stmt::Return(r) => &r.values[..],

            Stmt::Assign(a) => &a.values,

            Stmt::Local(l) => &l.values,

            _ => &[],
        };

        if let [first, .., last] = values {
            let span = TokSpan::new(first.span().start as usize, last.span().end as usize);
            let starts = values[1..].iter().map(|v| v.span().start as usize);
            self.lists.push((span, starts.collect()));
        }

        let out = &mut self.spans;

        match s {
            Stmt::Local(l) => out.extend(l.names.iter().filter_map(|b| b.ty)),

            Stmt::GenericFor(f) => out.extend(f.vars.iter().filter_map(|b| b.ty)),

            Stmt::NumericFor(f) => out.extend(f.var.ty),

            Stmt::Struct(st) => {
                out.extend(st.generics);
                out.extend(st.fields.iter().map(|f| f.ty));
                out.extend(st.statics.iter().filter_map(|s| s.ty));
            }

            Stmt::Interface(i) => {
                out.extend(i.generics);
                out.extend(i.extends.iter().copied());
                out.extend(i.fields.iter().map(|f| f.ty));
            }

            Stmt::Trait(t) => out.extend(t.methods.iter().map(|m| m.signature)),

            Stmt::Enum(e) => out.extend(e.generics),

            Stmt::Impl(i) => out.extend(i.generics),

            Stmt::Remote(r) => {
                out.extend(r.params.iter().filter_map(|p| p.ty));
                out.extend(r.ret_type);
            }

            Stmt::Attribute(a) => out.extend(a.params.iter().filter_map(|p| p.ty)),

            Stmt::Message(m) => out.extend(
                m.params
                    .iter()
                    .chain(m.reply.iter().flat_map(|(_, ps)| ps))
                    .filter_map(|p| p.ty),
            ),

            Stmt::Macro(m) => out.extend(m.params.iter().filter_map(|p| p.ty)),

            Stmt::Class(c) => {
                for m in &c.members {
                    if let ClassMember::Field { ty, .. } = m {
                        out.extend(*ty);
                    }
                }
            }

            // `type function f() ... end` is a body of Luau, not a type;
            // its method calls keep their colons.
            Stmt::TypeAlias(t) => {
                let head = TokSpan::new(t.span.start as usize, t.name.start as usize);

                if !head.text(self.src, self.toks).contains("function") {
                    out.push(t.span);
                }
            }

            Stmt::Declare(d) => out.push(d.span),

            Stmt::If(i) => {
                for (c, _) in &i.branches {
                    self.cond(c);

                    let span = c.span();

                    if matches!(c, Cond::Expr(_))
                        && self
                            .toks
                            .get(span.end as usize)
                            .is_some_and(|t| t.text(self.src) == "then")
                    {
                        self.conds.insert((span.start, span.end), span.end as usize);
                    }
                }
            }

            Stmt::While(w) => {
                self.cond(&w.cond);

                let span = w.cond.span();

                if matches!(w.cond, Cond::Expr(_))
                    && self
                        .toks
                        .get(span.end as usize)
                        .is_some_and(|t| t.text(self.src) == "do")
                {
                    self.whiles.push((span.start, span.end as usize));
                }
            }

            // The walker leaves a namespace's members to the namespace.
            Stmt::Namespace(ns) => {
                for m in &ns.members {
                    self.stmt(&m.stmt);
                }

                return;
            }

            // The walker hands out the declaration's children, not the
            // declaration, so its own slots are read here.
            Stmt::ExportDefault {
                value: DefaultExport::Decl(inner),
                ..
            } => {
                self.stmt(inner);

                return;
            }

            _ => {}
        }

        for c in stmt_children(s) {
            self.child(c);
        }
    }

    fn child(&mut self, c: Child<'_>) {
        match c {
            Child::Expr(e) => self.expr(e),

            Child::Block(b) => self.block(b),

            Child::Function(f) => self.function(f),
        }
    }

    fn function(&mut self, f: &FunctionBody) {
        self.spans.extend(f.generics);
        self.spans.extend(f.params.iter().filter_map(|p| p.ty));
        self.spans.extend(f.ret_type);
        self.block(&f.block);
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::TypeAssert { ty, .. } | Expr::Satisfies { ty, .. } => self.spans.push(*ty),

            Expr::Function { body, .. } if body.lambda => {
                self.lambda_bars
                    .push((body.span.start as usize, body.block.span.start as usize - 1));
            }

            Expr::Comprehension(c) => {
                self.comprehension_words.push(c.value.span().end as usize);

                if let Some(f) = &c.filter {
                    self.comprehension_words.push(f.span().start as usize - 1);
                }
            }

            Expr::IfElse { branches, span, .. } => {
                self.ifs.push(span.start as usize);

                for (c, _) in branches {
                    self.cond(c);
                }
            }

            Expr::Binary { op, span, .. } if !self.in_chain.contains(&op.start) => {
                if let Some(prec) = precedence(op.text(self.src, self.toks)) {
                    let mut ops = Vec::new();
                    self.chain_ops(e, prec, &mut ops);
                    self.chains.push((*span, ops));
                }
            }

            // `a |> f(_) |> g(_)` is one chain of its `|>`. It joins to
            // the left, so the stages before the last sit under `value`.
            Expr::Pipe { op, span, .. } if !self.in_chain.contains(&op.start) => {
                let mut ops = Vec::new();
                let mut at = e;

                while let Expr::Pipe { value, op, .. } = at {
                    self.in_chain.insert(op.start);
                    ops.push(op.start as usize);
                    at = value;
                }

                ops.reverse();
                self.pipes.push((*span, ops));
            }

            // `c ? a : b` is a chain of its `?` and its `:`, so a long one
            // breaks there, one branch a line, and not inside a branch.
            Expr::Ternary {
                cond,
                then_value,
                span,
                ..
            } => {
                let (q, colon) = (cond.span().end as usize, then_value.span().end as usize);
                let text = |i: usize| TokSpan::new(i, i + 1).text(self.src, self.toks);

                if text(q) == "?" && text(colon) == ":" {
                    self.chains.push((*span, vec![q, colon]));
                }
            }

            _ => {}
        }

        for c in expr_children(e) {
            self.child(c);
        }
    }

    fn cond(&mut self, c: &Cond) {
        if let Cond::Local { bindings, .. } = c {
            self.spans.extend(bindings.iter().filter_map(|b| b.ty));
        }
    }
}
