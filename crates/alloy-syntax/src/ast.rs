/*!
The Luau syntax tree. Nodes hold token index ranges, not owned strings. So a
print of a node is a replay of its tokens and the source between them. The
tree keeps types as spans on purpose. Larvae parses types but does not
interpret them until a rule needs to.
*/

/// A half-open range of token indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokSpan {
    pub start: u32,
    pub end: u32,
}

impl TokSpan {
    pub fn new(start: usize, end: usize) -> Self {
        Self {
            start: start as u32,
            end: end as u32,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// The source the span covers, as written. An empty span reads the
    /// token at `start`, so a zero-width span still names a place. A
    /// span past the end of the token list reads "".
    pub fn text<'s>(self, src: &'s str, toks: &[crate::lexer::Tok]) -> &'s str {
        let last = (self.end as usize)
            .saturating_sub(1)
            .max(self.start as usize);
        let (Some(first), Some(last)) = (toks.get(self.start as usize), toks.get(last)) else {
            return "";
        };

        &src[first.start as usize..last.end as usize]
    }

    /// The source the span covers, or "" when the span is empty. A
    /// caller that reads "no tokens" as "no text" takes this one.
    pub fn text_or_empty<'s>(self, src: &'s str, toks: &[crate::lexer::Tok]) -> &'s str {
        match self.end <= self.start {
            true => "",

            false => self.text(src, toks),
        }
    }
}

#[derive(Debug)]
pub struct Chunk {
    pub block: Block,
    /// Alloy type syntax found inside type spans, for emit to rewrite.
    pub type_edits: Vec<TypeEdit>,
    /// Every bare type name a type span holds, in order. A type is a
    /// span, not a tree, so the parser records the names it read.
    pub type_names: Vec<TokSpan>,
    /// The `global` keyword of each declaration that wrote one. The
    /// word left the language, so the declaration parses as an `export`
    /// and the compiler reports here. See the globals-removal RFC.
    pub global_keywords: Vec<TokSpan>,
    /// Each table key that is a reserved word, `{ in = 1 }`. Only a
    /// parse with `reserved_keys` reads one, and emit quotes it.
    pub reserved_keys: Vec<TokSpan>,
    /// Each call that writes its type arguments in one `<...>` where the
    /// tokens also read as Luau comparisons, `id<number>(5)`: the span
    /// from the `<` to its `>`, with the report. The parse keeps the
    /// comparisons, and the `single_angle_call` lint names the call.
    pub angle_calls: Vec<(TokSpan, String)>,
    /// The first token of each statement that follows another statement
    /// in its block. Luau takes a `;` in front of such a token and
    /// nowhere else, since a block cannot open with one.
    pub stmt_breaks: Vec<usize>,
}

/// A piece of Alloy syntax inside a type span. Types stay spans, so the
/// parser records what emit must rewrite instead of building a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeEdit {
    /// `T[]`: `operand` is the type before the brackets, `brackets` the
    /// `[` `]` pair. With a modifier, `read T[]` or `write T[]`.
    ArraySuffix {
        modifier: Option<TokSpan>,
        operand: TokSpan,
        brackets: TokSpan,
    },
    /// A std type name used bare in a type: `Result<T, E>`, `Future<T>`,
    /// `Array<T>`, `HashMap<K, V>`, `Set<T>`. Emit qualifies it.
    AmbientName(TokSpan),
    /// `~T`: the leading `~` tokens and the type they negate. More than
    /// one `~` is a double negation, which the compiler reports.
    Negation { tildes: TokSpan, operand: TokSpan },
    /// `{ [K in keyof T]: V }`: the whole table type span, the key name,
    /// the source type name, the value shape, and the value's modifier.
    Mapped {
        table: TokSpan,
        key: TokSpan,
        source: TokSpan,
        modifier: Option<TokSpan>,
        /// `T[K]` alone, or `T[K]?`.
        optional: bool,
    },
    /// `typeof(...)` that calls `import`: emit writes the call as the
    /// `require` Luau reads.
    TypeOf(TokSpan),
}

#[derive(Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub enum Stmt {
    /// A stray `;`.
    Empty(TokSpan),
    Local(Local),
    Assign(Assign),
    /// A call used as a statement.
    Call(Expr, TokSpan),
    Do(DoBlock),
    While(While),
    Repeat(Repeat),
    If(If),
    NumericFor(NumericFor),
    GenericFor(GenericFor),
    Function(Function),
    LocalFunction(LocalFunction),
    Return(Return),
    Break(TokSpan),
    Continue(TokSpan),
    TypeAlias(TypeAlias),
    /// A `declare` statement of a definitions file; the span is the whole statement
    Declare(Declare),
    Class(Class),
    /// `import ... from "path"`.
    Import(Import),
    /// `export { a, b as c }` and `export { a } from "path"`.
    ExportList(ExportList),
    /// `export default expr` and `export default <declaration>`.
    ExportDefault {
        value: DefaultExport,
        span: TokSpan,
    },
    /// `enum Name as ... end`.
    Enum(EnumDecl),
    /// `impl Name ... end` and `impl Trait for Name ... end`.
    Impl(ImplDecl),
    /// `match e with case ... default ... end` as a statement.
    Match(MatchStmt),
    /// `local Pat(x) = e` and its let-else form.
    PatternLocal(PatternLocal),
    /// `struct Name as fields end`.
    Struct(StructDecl),
    /// `trait Name ... end`.
    Trait(TraitDecl),
    /// `interface Name extends A as fields end`.
    Interface(InterfaceDecl),
    /// `remote Name(params) from client`.
    Remote(RemoteDecl),
    /// `attribute name(params) on targets`.
    Attribute(AttributeDecl),
    /// `macro name(params) ... end`.
    Macro(MacroDecl),
    /// `namespace Name as members end`.
    Namespace(NamespaceDecl),
    /// `delete expr`, which is `expr:Destroy()`.
    Delete {
        expr: Expr,
        span: TokSpan,
    },
    /// `yield expr` in the body of a `function*`.
    Yield {
        value: Expr,
        span: TokSpan,
    },
    /// `defer call()` and `defer do ... end`: the block runs when the
    /// function it stands in ends. A call alone is a block of one
    /// statement.
    Defer {
        block: Block,
        span: TokSpan,
    },
    /// `destroy expr` and `destroy expr after seconds`.
    Destroy {
        expr: Expr,
        /// The seconds of `after`, when the statement carries one.
        delay: Option<Expr>,
        span: TokSpan,
    },
    /// `after seconds do ... end`, with an optional `where` filter.
    After(After),
    /// `parallel do ... end`: the block runs in the parallel phase.
    Parallel(ParallelBlock),
    /// `message Name(params)`, a typed channel between actors.
    Message(MessageDecl),
    /// `@cfg(server) f()`: an attribute on a plain statement. Only
    /// `@cfg` has a meaning here, and it runs the statement where the
    /// condition holds. The compiler reports any other attribute.
    Attributed {
        attrs: Vec<Attr>,
        stmt: Box<Stmt>,
        span: TokSpan,
    },
    /// Tokens the lenient parser could not read. The span tiles the block
    /// like any statement, so the printer still reproduces the source.
    Error(TokSpan),
}

impl Stmt {
    /// The declaration an `export default` carries, or the statement
    /// itself. A pass that reads the top level of a module reads
    /// through the wrapper, so `export default struct S` declares `S`.
    pub fn under_default(&self) -> &Stmt {
        match self {
            Stmt::ExportDefault {
                value: DefaultExport::Decl(inner),
                ..
            } => inner,

            other => other,
        }
    }

    /// The name a declaration binds, for the one under an
    /// `export default`.
    pub fn declared_name(&self) -> Option<TokSpan> {
        match self {
            // `function M.f()` names a field of `M`, not a binding.
            Stmt::Function(f) if f.path.len() == 1 => f.path.first().copied(),
            Stmt::LocalFunction(f) => Some(f.name),
            Stmt::Local(l) => l.names.first().map(|b| b.name),
            Stmt::Struct(s) => Some(s.name),
            Stmt::Enum(e) => Some(e.name),
            Stmt::Trait(t) => Some(t.name),
            Stmt::Interface(i) => Some(i.name),
            Stmt::Class(c) => Some(c.name),
            Stmt::TypeAlias(t) => Some(t.name),
            Stmt::Remote(r) => Some(r.name),
            Stmt::Message(m) => Some(m.name),
            Stmt::Macro(m) => Some(m.name),
            Stmt::Namespace(n) => Some(n.name),

            _ => None,
        }
    }

    pub fn span(&self) -> TokSpan {
        match self {
            Stmt::Empty(s)
            | Stmt::Break(s)
            | Stmt::Continue(s)
            | Stmt::Error(s)
            | Stmt::Call(_, s)
            | Stmt::Delete { span: s, .. }
            | Stmt::Yield { span: s, .. }
            | Stmt::Defer { span: s, .. }
            | Stmt::Destroy { span: s, .. }
            | Stmt::Attributed { span: s, .. }
            | Stmt::ExportDefault { span: s, .. } => *s,

            Stmt::Import(n) => n.span,

            Stmt::ExportList(n) => n.span,

            Stmt::Enum(n) => n.span,

            Stmt::Impl(n) => n.span,

            Stmt::Match(n) => n.span,

            Stmt::PatternLocal(n) => n.span,

            Stmt::Struct(n) => n.span,

            Stmt::Trait(n) => n.span,

            Stmt::Interface(n) => n.span,

            Stmt::Remote(n) => n.span,

            Stmt::Message(n) => n.span,

            Stmt::Parallel(n) => n.span,

            Stmt::Attribute(n) => n.span,

            Stmt::Macro(n) => n.span,

            Stmt::Namespace(n) => n.span,

            Stmt::Local(n) => n.span,

            Stmt::Assign(n) => n.span,

            Stmt::Do(n) => n.span,

            Stmt::After(n) => n.span,

            Stmt::Class(n) => n.span,

            Stmt::While(n) => n.span,

            Stmt::Repeat(n) => n.span,

            Stmt::If(n) => n.span,

            Stmt::NumericFor(n) => n.span,

            Stmt::GenericFor(n) => n.span,

            Stmt::Function(n) => n.span,

            Stmt::LocalFunction(n) => n.span,

            Stmt::Return(n) => n.span,

            Stmt::TypeAlias(n) => n.span,

            Stmt::Declare(n) => n.span,
        }
    }
}

/// One `@name` or `@name(args)` attribute, parsed. Upstream's `@[...]`
/// group keeps only its span.
#[derive(Debug)]
pub struct Attr {
    pub name: Option<TokSpan>,
    pub args: Vec<Expr>,
    pub span: TokSpan,
}

/// `struct Name<T> as read x: number = 1 end`.
#[derive(Debug)]
pub struct StructDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub generics: Option<TokSpan>,
    pub fields: Vec<Field>,
    /// The `static` members of the body, in source order.
    pub statics: Vec<StaticField>,
    /// `struct UserId(number)`: the type between the parens. The
    /// struct has no field and no `end`.
    pub newtype: Option<TokSpan>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct Field {
    pub attributes: Vec<Attr>,
    /// `private` or `public`; a field is public without one.
    pub visibility: Option<TokSpan>,
    /// `read` or `write`.
    pub modifier: Option<TokSpan>,
    pub name: TokSpan,
    pub ty: TokSpan,
    pub default: Option<Expr>,
    pub span: TokSpan,
}

/// `static made: number = 0` or `static const MAX = 1000` in a struct
/// body: a member of the type, not of a value.
#[derive(Debug)]
pub struct StaticField {
    pub attributes: Vec<Attr>,
    /// `private` or `public`.
    pub visibility: Option<TokSpan>,
    /// The `static` token.
    pub keyword: TokSpan,
    /// The `const` token of `static const`.
    pub is_const: Option<TokSpan>,
    /// `read` or `write`. A static takes neither, and the emit reports it.
    pub modifier: Option<TokSpan>,
    pub name: TokSpan,
    pub ty: Option<TokSpan>,
    pub value: Option<Expr>,
    pub span: TokSpan,
}

/// `trait Name ... end`: signatures, some with default bodies.
#[derive(Debug)]
pub struct TraitDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub methods: Vec<TraitMethod>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct TraitMethod {
    /// `@allow(...)` above the signature, the one attribute a trait
    /// method takes.
    pub attributes: Vec<Attr>,
    pub name: TokSpan,
    /// The `async` word in front of `function`. The signature then
    /// declares `Future<T>`, the same as an `async function` does.
    pub is_async: Option<TokSpan>,
    /// The parameter list and return type, as a span from `(`.
    pub signature: TokSpan,
    pub params: Vec<Param>,
    /// A default implementation.
    pub body: Option<FunctionBody>,
    pub span: TokSpan,
}

/// `interface Name extends A, B as fields end`.
#[derive(Debug)]
pub struct InterfaceDecl {
    /// Parsed attributes, `@name(args)`, on the declaration. The emit
    /// drops them; the checks read them, so `attribute X on interface`
    /// holds.
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub generics: Option<TokSpan>,
    pub extends: Vec<TokSpan>,
    pub fields: Vec<Field>,
    pub span: TokSpan,
}

/// `remote Name(params) from client`, `remote function Name(params) -> T
/// from server`.
#[derive(Debug)]
pub struct RemoteDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub is_function: bool,
    pub name: TokSpan,
    pub params: Vec<Param>,
    pub ret_type: Option<TokSpan>,
    pub from_client: bool,
    pub from_server: bool,
    pub span: TokSpan,
}

/// `message Name(params)` and `message Name(params) as parallel`: a
/// typed channel between actors. The topic is the name.
#[derive(Debug)]
pub struct MessageDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub params: Vec<Param>,
    /// `reply(params)`: the `reply` word and the parameters of the
    /// answer. The handler then takes a `respond` after the parameters,
    /// and `replied` binds the answers on the side that fires.
    pub reply: Option<(TokSpan, Vec<Param>)>,
    /// The `parallel` of `as parallel`. The handler then binds with
    /// `BindToMessageParallel` and runs in the parallel phase.
    pub parallel: Option<TokSpan>,
    pub span: TokSpan,
}

/// `parallel do ... end`. The emit wraps the block in
/// `task.desynchronize()` and `task.synchronize()`.
#[derive(Debug)]
pub struct ParallelBlock {
    pub block: Block,
    pub span: TokSpan,
}

/// `attribute name(params) on targets`, with the contract body the
/// `as ... end` form adds.
#[derive(Debug)]
pub struct AttributeDecl {
    /// The attributes above the declaration: `@allow` alone means
    /// anything here.
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub params: Vec<Param>,
    pub targets: Vec<TokSpan>,
    /// The `requires` clauses. Empty for the short form, which is every
    /// declaration that states no contract.
    pub requires: Vec<RequireClause>,
    pub span: TokSpan,
}

/*
One `requires` clause of an attribute contract:

    requires <visibility>? <kind> <name> <shape> (where <condition>)?

A clause says what the thing the attribute sits on must carry. The
compiler checks it where the attribute is used, and emits nothing: a
contract is a check.
*/
#[derive(Debug)]
pub struct RequireClause {
    /// `public` or `private`. Absent accepts either.
    pub visibility: Option<TokSpan>,
    /// `function` or `field`.
    pub kind: TokSpan,
    pub member: RequireMember,
    /// A function's parameter list, as a span from `(`, with the return
    /// type when the clause writes one. A field's type, after the `:`.
    pub shape: Option<TokSpan>,
    /// The condition after `where`. The clause applies at a use only
    /// when it holds for the arguments of that use.
    pub condition: Option<Expr>,
    pub span: TokSpan,
}

/// The member a clause names: one name, or one per entry of a list
/// argument.
#[derive(Debug)]
pub enum RequireMember {
    /// `requires public function Start(self)`.
    Name(TokSpan),
    /// `requires private function each lifecycles (self)`: the token is
    /// the parameter whose entries name the members.
    Each(TokSpan),
}

/// `macro name(params) ... end`: a template with expression parameters.
#[derive(Debug)]
pub struct MacroDecl {
    pub exported: bool,
    pub name: TokSpan,
    pub params: Vec<Param>,
    pub body: Block,
    /// A trailing expression after the statements.
    pub tail: Option<Expr>,
    pub span: TokSpan,
}

/// `namespace Name as members end`: one name over a group of
/// declarations. Members bind on the namespace table, not in the file.
#[derive(Debug)]
pub struct NamespaceDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    pub members: Vec<NamespaceMember>,
    pub span: TokSpan,
}

/// One declaration inside a namespace, with the visibility word that
/// sits before it.
#[derive(Debug)]
pub struct NamespaceMember {
    /// `private` or `public`; a member is public without one.
    pub visibility: Option<TokSpan>,
    pub stmt: Stmt,
    pub span: TokSpan,
}

impl NamespaceMember {
    /// Whether the member is visible outside the namespace.
    pub fn is_private(&self, src: &str, toks: &[crate::lexer::Tok]) -> bool {
        let Some(v) = self.visibility else {
            return false;
        };
        let Some(tok) = toks.get(v.start as usize) else {
            return false;
        };

        &src[tok.start as usize..tok.end as usize] == "private"
    }
}

/// `import * as M from "p"`, `import M from "p"`, `import { a, type T,
/// b as c } from "p"`, `import type { T } from "p"`, and the two forms
/// that take a whole module and names from it: `import M, { a }` and
/// `import * as M, { a }`. An attribute in braces carries its `@`.
#[derive(Debug)]
pub struct Import {
    pub kind: ImportKind,
    /// The `inline` of `import inline data from "./data.json"`: the
    /// emit writes the document in place of a `require`.
    pub inline: Option<TokSpan>,
    /// The string token of the path.
    pub path: TokSpan,
    /// The table of `with { type = "text" }` after the path. The token
    /// before it is the `with`.
    pub with: Option<Expr>,
    pub span: TokSpan,
}

/// The string token of `type` in the table of a `with` clause,
/// `{ type = "text" }`. `None` for a table of any other shape: the
/// clause takes one key, `type`, and its value is a string.
pub fn import_type(table: &Expr, src: &str, toks: &[crate::lexer::Tok]) -> Option<TokSpan> {
    match table {
        Expr::Table { fields, .. } => match &fields[..] {
            [
                TableField::Named {
                    name,
                    value: Expr::String(value),
                },
            ] if name.text(src, toks) == "type" => Some(*value),

            _ => None,
        },

        _ => None,
    }
}

#[derive(Debug)]
pub enum ImportKind {
    /// `* as M`: the whole module, its default under `M.default`. A
    /// `, { a, b }` after the alias picks names from it too, the way
    /// `import M, { a }` does.
    Namespace(TokSpan, Vec<ImportSpec>),
    /// `M`: the module's `export default`, under any name.
    Default(TokSpan),
    /// `M, { a, b as c }`: the default and names picked from the module.
    Both(TokSpan, Vec<ImportSpec>),
    /// `{ a, b as c, type T }`.
    Named(Vec<ImportSpec>),
    /// `type { T, U }`: erased in the ship artifact.
    TypeOnly(Vec<ImportSpec>),
}

#[derive(Debug, Clone, Copy)]
pub struct ImportSpec {
    pub name: TokSpan,
    pub alias: Option<TokSpan>,
    pub is_type: bool,
    /// `@name`: the list names an attribute. The `@` is how an
    /// attribute is written everywhere else, so the import writes it
    /// too. `name` spans the name alone, without the sigil.
    pub is_attribute: bool,
}

/// What `export default` carries: an expression, or a declaration that
/// also binds its name in the module.
#[derive(Debug)]
pub enum DefaultExport {
    /// `export default expr`.
    Value(Expr),
    /// `export default function make() end`, and the other
    /// declarations. The inner statement's span starts at its own
    /// keyword, so it renders as a plain declaration.
    Decl(Box<Stmt>),
}

#[derive(Debug)]
pub struct ExportList {
    pub specs: Vec<ImportSpec>,
    /// `export { a } from "p"`.
    pub from: Option<TokSpan>,
    /// `export type { T } from "p"`.
    pub type_only: bool,
    pub span: TokSpan,
}

/// `enum Name<T> as Variant(T, U) Other = 1 Unit end`.
#[derive(Debug)]
pub struct EnumDecl {
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub name: TokSpan,
    /// `enum Opt<T>`: the parameters a payload may name.
    pub generics: Option<TokSpan>,
    pub variants: Vec<Variant>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct Variant {
    /// The attributes above the variant, `@icon("...")`.
    pub attributes: Vec<Attr>,
    pub name: TokSpan,
    /// The payload types, as spans.
    pub payload: Vec<TokSpan>,
    /// `Foo = 1`, upstream's explicit value.
    pub value: Option<Expr>,
    pub span: TokSpan,
}

/// `impl Name ... end`, `impl Trait for Name ... end`.
#[derive(Debug)]
pub struct ImplDecl {
    /// Parsed attributes, `@name(args)`, on the block. The emit drops
    /// them; the checks read them, so `attribute X on impl` holds.
    pub attributes: Vec<Attr>,
    pub exported: bool,
    pub trait_name: Option<TokSpan>,
    /// The dotted target name.
    pub target: TokSpan,
    /// `impl Box<T>`: the parameters the methods may name.
    pub generics: Option<TokSpan>,
    pub methods: Vec<Function>,
    pub span: TokSpan,
}

/// `match a, b with case p, q and guard then ... default ... end`.
#[derive(Debug)]
pub struct MatchStmt {
    pub scrutinees: Vec<Expr>,
    /// The `as name` of each scrutinee, one entry per scrutinee. `None`
    /// where the head wrote no alias.
    pub aliases: Vec<Option<TokSpan>>,
    pub arms: Vec<MatchArm>,
    pub default: Option<Block>,
    /// A lenient parse met a mistake inside the match and read on. An
    /// arm it dropped leaves the list short, so it proves no coverage.
    pub recovered: bool,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct MatchArm {
    pub patterns: Vec<Pattern>,
    pub guard: Option<Expr>,
    pub block: Block,
    pub span: TokSpan,
}

/// The expression form: an arm is one expression, or an [`Expr::Block`]
/// that ends in the value.
#[derive(Debug)]
pub struct MatchExpr {
    pub scrutinees: Vec<Expr>,
    /// The `as name` of each scrutinee; see [`MatchStmt::aliases`].
    pub aliases: Vec<Option<TokSpan>>,
    pub arms: Vec<MatchExprArm>,
    pub default: Option<Box<Expr>>,
    /// See [`MatchStmt::recovered`].
    pub recovered: bool,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct MatchExprArm {
    pub patterns: Vec<Pattern>,
    pub guard: Option<Expr>,
    pub value: Expr,
    pub span: TokSpan,
}

#[derive(Debug)]
pub enum Pattern {
    /// `_`.
    Wildcard(TokSpan),
    /// A bare name: binds, unless it names a unit variant in scope.
    Bind(TokSpan),
    /// A number, string, boolean, nil, or negative number.
    Literal(Box<Expr>),
    /// `Enum.KeyCode.W`, `Color.Red`: compared with `==`.
    Path(TokSpan),
    /// `Variant(p, q)`.
    Variant {
        name: TokSpan,
        args: Vec<Pattern>,
        span: TokSpan,
    },
    /// `Struct { a, b = p }` or `{ a, b = p }`.
    Struct {
        name: Option<TokSpan>,
        fields: Vec<FieldPattern>,
        span: TokSpan,
    },
    /// `[ a, b, ...rest ]`.
    Array {
        items: Vec<Pattern>,
        rest: Option<TokSpan>,
        span: TokSpan,
    },
    /// `p or q`.
    Or(Box<Pattern>, Box<Pattern>, TokSpan),
}

impl Pattern {
    pub fn span(&self) -> TokSpan {
        match self {
            Pattern::Wildcard(s) | Pattern::Bind(s) | Pattern::Path(s) => *s,

            Pattern::Literal(e) => e.span(),

            Pattern::Variant { span, .. }
            | Pattern::Struct { span, .. }
            | Pattern::Array { span, .. }
            | Pattern::Or(_, _, span) => *span,
        }
    }
}

#[derive(Debug)]
pub struct FieldPattern {
    pub field: TokSpan,
    /// `field = pattern`; a bare field binds itself.
    pub pattern: Option<Pattern>,
}

/// `local Ok(v) = expr` and `local Ok(v) = expr else ... end`.
#[derive(Debug)]
pub struct PatternLocal {
    pub keyword: TokSpan,
    pub pattern: Pattern,
    pub value: Expr,
    pub else_block: Option<Block>,
    pub span: TokSpan,
}

/// The condition of an `if`, `elseif`, `while`, or `if` expression.
#[derive(Debug)]
pub enum Cond {
    Expr(Expr),
    /// `local x = e`, `not local x = e`, `local p = f(); local q = g(p)`,
    /// `local x = e where c`, and pattern forms like `local Ok(v) = e`.
    Local {
        negated: bool,
        bindings: Vec<CondBinding>,
        filter: Option<Expr>,
        span: TokSpan,
    },
}

impl Cond {
    pub fn span(&self) -> TokSpan {
        match self {
            Cond::Expr(e) => e.span(),

            Cond::Local { span, .. } => *span,
        }
    }
}

#[derive(Debug)]
pub struct CondBinding {
    pub is_const: bool,
    pub pattern: Pattern,
    pub ty: Option<TokSpan>,
    /// `if const a, b = f()`: the names after the first, each with its
    /// type. Each takes the next value of `f()`, as in `local a, b =
    /// f()`, and the test reads the first alone.
    pub rest: Vec<(TokSpan, Option<TokSpan>)>,
    pub value: Expr,
    /// `if const a = x where a is Frame; const b = a.B then`: the test
    /// of this binding, which runs before the next binding. The `where`
    /// of the last binding is the filter of the whole condition.
    pub filter: Option<Expr>,
}

/// `local a, b: T = x, y` or its `const` form.
#[derive(Debug)]
pub struct Local {
    /// Parsed attributes, `@name(args)`, on the declaration.
    pub attrs: Vec<Attr>,
    /// The `local` or `const` keyword.
    pub keyword: TokSpan,
    pub is_const: bool,
    /// `export local x = 1`; the module exposes the binding by value.
    pub exported: bool,
    /// `using x = open()`: the keyword is `using`, and the value is
    /// dropped when the function ends.
    pub using: bool,
    pub names: Vec<Binding>,
    pub values: Vec<Expr>,
    pub span: TokSpan,
}

/// The parts of `[ value for vars in exprs if filter ]`.
#[derive(Debug)]
pub struct Comprehension {
    pub value: Expr,
    pub vars: Vec<Binding>,
    /// The iterator expressions of `in`. With `numeric`, the start,
    /// the limit, and the step when the loop gives one.
    pub exprs: Vec<Expr>,
    /// `for i = a, b` and not `for x in xs`.
    pub numeric: bool,
    pub filter: Option<Expr>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct Binding {
    /// The name token, or the whole `{ ... }` / `[ ... ]` of a destructure.
    pub name: TokSpan,
    pub ty: Option<TokSpan>,
    /// `local { a, b = c } = t` or `local [ x, ...rest ] = t`.
    pub destructure: Option<Destructure>,
}

#[derive(Debug)]
pub enum Destructure {
    /// `{ a, b = c, d: T, ...rest }`: field `a` binds `a`; field `b`
    /// binds `c`; `d` binds with a type; `rest` takes the other fields.
    Table(Vec<FieldBinding>),
    /// `[ a, b, ...rest ]`.
    Array {
        items: Vec<TokSpan>,
        rest: Option<TokSpan>,
    },
}

#[derive(Debug)]
pub struct FieldBinding {
    /// The field, or the name of a `...rest` entry.
    pub field: TokSpan,
    /// The local name when it differs from the field.
    pub rename: Option<TokSpan>,
    /// `name: Type`: the field's type. In a parameter pattern the typed
    /// fields state the parameter's type.
    pub ty: Option<TokSpan>,
    /// `...rest`: the entry binds a table of the fields the pattern
    /// does not name. It comes last.
    pub rest: bool,
}

/// `a, b = x, y` and the compound forms, for example `a += 1`.
#[derive(Debug)]
pub struct Assign {
    pub targets: Vec<Expr>,
    /// The `=` or compound operator.
    pub op: TokSpan,
    pub values: Vec<Expr>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct DoBlock {
    pub block: Block,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct While {
    pub cond: Cond,
    pub block: Block,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct Repeat {
    pub block: Block,
    pub cond: Expr,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct If {
    /// The `if` and every `elseif`. Each entry is a condition and a body.
    pub branches: Vec<(Cond, Block)>,
    pub else_block: Option<Block>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct NumericFor {
    pub var: Binding,
    pub start: Expr,
    pub limit: Expr,
    pub step: Option<Expr>,
    pub block: Block,
    pub span: TokSpan,
}

/// `after 3 do ... end`: a block a timer runs later.
#[derive(Debug)]
pub struct After {
    /// The seconds to wait.
    pub delay: Expr,
    /// `after 3 where ready do`: the block runs only when the condition
    /// holds at the moment the timer fires.
    pub filter: Option<Expr>,
    pub block: Block,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct GenericFor {
    pub vars: Vec<Binding>,
    pub exprs: Vec<Expr>,
    /// `for ... in t where cond do`: skip an iteration when false.
    pub filter: Option<Expr>,
    pub block: Block,
    pub span: TokSpan,
}

/// `function a.b:c() end`.
#[derive(Debug)]
pub struct Function {
    pub attributes: Vec<TokSpan>,
    /// The same attributes, parsed.
    pub attrs: Vec<Attr>,
    /// `export function f()`; the module exposes the function by value.
    pub exported: bool,
    /// `private function` or `public function` in an `impl`.
    pub visibility: Option<TokSpan>,
    /// `static function` in an `impl`: the `static` token.
    pub is_static: Option<TokSpan>,
    /// Every name token in the dotted path, with the `:` method name included.
    pub path: Vec<TokSpan>,
    pub is_method: bool,
    pub body: FunctionBody,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct LocalFunction {
    pub attributes: Vec<TokSpan>,
    /// The same attributes, parsed.
    pub attrs: Vec<Attr>,
    /// `export local function f()`; accepted beside `export local`.
    pub exported: bool,
    /// `const function f()` instead of `local function f()`.
    pub is_const: bool,
    pub name: TokSpan,
    pub body: FunctionBody,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct FunctionBody {
    /// `async function`: the `async` token.
    pub is_async: Option<TokSpan>,
    /// `function*`: the `*` token. The function is a generator.
    pub generator: Option<TokSpan>,
    /// `|x| x * 2`. The span opens at the first `|`, the block holds
    /// the value as one `return` with `value_only`, and no `end`
    /// closes the function.
    pub lambda: bool,
    /// A `defer` stands in the body, outside every function under it.
    pub defers: bool,
    pub generics: Option<TokSpan>,
    /// A generic carries a bound, `<T: Shape>`; emit rewrites it.
    pub has_bounds: bool,
    pub params: Vec<Param>,
    pub ret_type: Option<TokSpan>,
    /// The return type came after `->` instead of `:`.
    pub ret_arrow: Option<TokSpan>,
    pub block: Block,
    pub span: TokSpan,
}

#[derive(Debug)]
pub struct Param {
    /// The attributes in front of the name, `@u8 hp: number`.
    pub attributes: Vec<Attr>,
    /// The name token, or the `...` token for a vararg param.
    pub name: TokSpan,
    pub is_vararg: bool,
    pub ty: Option<TokSpan>,
    /// `x: number = 1`.
    pub default: Option<Expr>,
    /// `{ a, b }` or `[ a, b ]` in parameter position.
    pub destructure: Option<Destructure>,
}

#[derive(Debug)]
pub struct Return {
    pub values: Vec<Expr>,
    /// True for the trailing expression of a value block, `try do ... x
    /// end`. The source writes no `return`, so the span covers the
    /// expression alone and the emit writes the word in.
    pub value_only: bool,
    pub span: TokSpan,
}

/*
A class declaration, `[export] class Name ... end`.

The RFC keeps the body to two member forms: a field, `[public] name [: T]`,
and a method, an ordinary function with one name. Inheritance is deferred
there, so no `extends` exists here either.
*/
#[derive(Debug)]
pub struct Class {
    pub exported: bool,
    /// `open class`; the inheritance RFC lets an open class be extended.
    pub open: bool,
    pub name: TokSpan,
    /// The base class name in `class Name extends Base`.
    pub extends: Option<TokSpan>,
    pub members: Vec<ClassMember>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub enum ClassMember {
    Field {
        public: bool,
        name: TokSpan,
        ty: Option<TokSpan>,
        span: TokSpan,
    },
    Method(Box<Function>),
}

/*
One declaration of a `.d.luau` definitions file.

`declare function`, `declare name: T`, and `declare class ... end` all
land here. The parser validates the inner structure; the tree keeps the
span whole, because a declaration is meta code that larvae reads and
never rewrites.
*/
#[derive(Debug)]
pub struct Declare {
    /// The pattern parameters of every signature the declaration
    /// holds, `{ x, y }: Point`, in source order.
    pub patterns: Vec<Binding>,
    /// The parts of a `declare module`. Luau has no such declaration,
    /// so the compiler reads the parts and the emit writes nothing.
    pub module: Option<Box<DeclareModule>>,
    pub span: TokSpan,
}

/// `declare module "*.csv" with { type = "csv" } from "@shared/csv"`:
/// an import type of the project. A body in place of `from` puts a
/// type on the files the pattern matches.
#[derive(Debug)]
pub struct DeclareModule {
    /// The string token of the pattern.
    pub pattern: TokSpan,
    /// The table of the `with` clause.
    pub with: Expr,
    /// The string token of the decoder module.
    pub from: Option<TokSpan>,
    /// Each member of a body: its name and its type.
    pub members: Vec<(TokSpan, TokSpan)>,
}

/// `type X<T> = ...`, `export type ...`, `type function f() ... end`.
#[derive(Debug)]
pub struct TypeAlias {
    pub exported: bool,
    pub name: TokSpan,
    /// `@name` lines above the alias. `attribute X on type` declares
    /// one, so the alias carries them and the check reads the target.
    pub attributes: Vec<Attr>,
    /// The body of a `type function`. The emit copies it as written,
    /// so no walk of statements reads it; the compiler checks that it
    /// holds Luau alone.
    pub function: Option<Box<FunctionBody>>,
    pub span: TokSpan,
}

#[derive(Debug)]
pub enum Expr {
    Nil(TokSpan),
    True(TokSpan),
    False(TokSpan),
    Vararg(TokSpan),
    /// The body of a match arm that runs statements before its value,
    /// `case Err(e) then warn(e) 0`. Its last statement is the value, a
    /// value-only `return`, or leaves: `return`, `break`, `continue`.
    /// It stands only as an arm of a `match` that `local x =`, `x =`,
    /// or `return` holds.
    Block {
        block: Block,
        span: TokSpan,
    },
    Number(TokSpan),
    String(TokSpan),
    /// A backtick string with no hole.
    InterpString(TokSpan),
    /// A backtick string with holes; `parts` are the hole expressions in
    /// order, and the text segments sit in the tokens between them.
    Interp {
        parts: Vec<Expr>,
        span: TokSpan,
    },
    Name(TokSpan),
    Function {
        attributes: Vec<TokSpan>,
        body: Box<FunctionBody>,
        span: TokSpan,
    },

    Table {
        fields: Vec<TableField>,
        span: TokSpan,
    },

    Binary {
        op: TokSpan,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: TokSpan,
    },

    Unary {
        op: TokSpan,
        operand: Box<Expr>,
        span: TokSpan,
    },

    Paren {
        inner: Box<Expr>,
        span: TokSpan,
    },

    /// `obj.field` or `obj[key]`; `obj?.field` and `obj?[key]` when optional.
    Index {
        object: Box<Expr>,
        key: IndexKey,
        /// The `?` before the link: nil when the object is nil.
        optional: bool,
        span: TokSpan,
    },

    /// `f(args)`, `obj:method(args)`, `f<<T>>(args)`; `f?(args)` and
    /// `obj?:method(args)` when optional.
    Call {
        func: Box<Expr>,
        method: Option<TokSpan>,
        /// The `?` before the link: nil when the callee is nil.
        optional: bool,
        /*
        An explicit type instantiation: the `<<T>>` in `f<<T>>()`.

        The tree holds it instead of a discard, because each rebuild of
        source from the tree must put it back. A discard turned
        `charm.atom<<number>>()` into `charm.atom()`. That result still
        parses, but it no longer means the same thing. So the loss stayed
        invisible until some code printed the tree.
        */
        type_args: Option<TokSpan>,
        args: CallArgs,
        span: TokSpan,
    },

    /// `if c then a else b` as an expression.
    IfElse {
        branches: Vec<(Cond, Expr)>,
        else_value: Box<Expr>,
        span: TokSpan,
    },

    /// `match e with case p then v default d end` as an expression.
    Match(Box<MatchExpr>),

    /// `expr :: T`.
    TypeAssert {
        expr: Box<Expr>,
        ty: TokSpan,
        span: TokSpan,
    },

    /// `obj->Name` is `FindFirstChild`; `obj=>Name` is `WaitForChild`.
    Child {
        object: Box<Expr>,
        name: ChildName,
        /// `=>` waits; `->` finds and is nil-guarded.
        wait: bool,
        span: TokSpan,
    },

    /// `expr!`: the value must not be nil.
    NonNil {
        operand: Box<Expr>,
        span: TokSpan,
    },

    /// `value |> body`. Inside `body`, the name `_` reads `value`.
    Pipe {
        value: Box<Expr>,
        /// The `|` and the `>` of the operator.
        op: TokSpan,
        body: Box<Expr>,
        span: TokSpan,
    },

    /// `c ? a : b`.
    Ternary {
        cond: Box<Expr>,
        then_value: Box<Expr>,
        else_value: Box<Expr>,
        span: TokSpan,
    },

    /// `x is T`, `x is not T`. The type is a dotted name.
    Is {
        expr: Box<Expr>,
        negated: bool,
        name: TokSpan,
        span: TokSpan,
    },

    /// `expr satisfies T`.
    Satisfies {
        expr: Box<Expr>,
        ty: TokSpan,
        span: TokSpan,
    },

    /// `[ a, b, c ]`.
    Array {
        items: Vec<Expr>,
        span: TokSpan,
    },

    /// `[ value for x in xs if cond ]` and `[ value for i = 1, n ]`: an
    /// Array of `value`, one for each pass of the loop that `filter`
    /// keeps.
    /// The parts sit behind one pointer: inline, they would be the
    /// largest variant, and every frame of the parser would grow.
    Comprehension(Box<Comprehension>),

    /// The `return ...`, `break`, or `continue` after a `??`: `local x
    /// = find() ?? return 0`. The first token is the word.
    Bail {
        values: Vec<Expr>,
        span: TokSpan,
    },

    /// `obj:name` with no call: a bound method reference.
    MethodRef {
        object: Box<Expr>,
        name: TokSpan,
        span: TokSpan,
    },

    /// `new Name<<T>>(args) { init }`.
    New {
        /// The dotted name after `new`.
        name: Box<Expr>,
        type_args: Option<TokSpan>,
        args: Option<CallArgs>,
        /// The initializer table.
        init: Option<Box<Expr>>,
        span: TokSpan,
    },

    /// `await expr`.
    Await {
        operand: Box<Expr>,
        span: TokSpan,
    },

    /// `try expr`.
    Try {
        operand: Box<Expr>,
        span: TokSpan,
    },

    /// `async do ... end`.
    AsyncBlock {
        block: Block,
        span: TokSpan,
    },

    /// `try do ... end`.
    TryBlock {
        block: Block,
        span: TokSpan,
    },

    /// `$name(args)` or `$M.name(args)`: an intrinsic or macro call.
    Macro {
        /// The dotted name after `$`.
        name: TokSpan,
        args: Vec<Expr>,
        span: TokSpan,
    },
}

/// What follows `->` or `=>`.
#[derive(Debug)]
pub enum ChildName {
    /// `->Map`.
    Name(TokSpan),
    /// `->"Spawn Points"` or an interpolated string.
    Str(TokSpan),
    /// `->[expr]`.
    Computed(Box<Expr>),
}

impl Expr {
    pub fn span(&self) -> TokSpan {
        match self {
            Expr::Nil(s)
            | Expr::True(s)
            | Expr::False(s)
            | Expr::Vararg(s)
            | Expr::Number(s)
            | Expr::String(s)
            | Expr::InterpString(s)
            | Expr::Name(s) => *s,
            Expr::Block { span, .. }
            | Expr::Function { span, .. }
            | Expr::Table { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Interp { span, .. }
            | Expr::Paren { span, .. }
            | Expr::Index { span, .. }
            | Expr::Call { span, .. }
            | Expr::IfElse { span, .. }
            | Expr::TypeAssert { span, .. }
            | Expr::Child { span, .. }
            | Expr::NonNil { span, .. }
            | Expr::Ternary { span, .. }
            | Expr::Pipe { span, .. }
            | Expr::Is { span, .. }
            | Expr::Satisfies { span, .. }
            | Expr::Array { span, .. }
            | Expr::MethodRef { span, .. }
            | Expr::Bail { span, .. }
            | Expr::New { span, .. }
            | Expr::Await { span, .. }
            | Expr::Try { span, .. }
            | Expr::AsyncBlock { span, .. }
            | Expr::TryBlock { span, .. }
            | Expr::Macro { span, .. } => *span,

            Expr::Comprehension(c) => c.span,

            Expr::Match(m) => m.span,
        }
    }
}

#[derive(Debug)]
pub enum IndexKey {
    /// `.name`.
    Field(TokSpan),
    /// `[expr]`.
    Computed(Box<Expr>),
}

#[derive(Debug)]
pub enum CallArgs {
    Paren(Vec<Expr>),
    /// `f "str"`.
    Str(TokSpan),
    /// `f {table}`.
    Table(Box<Expr>),
}

#[derive(Debug)]
pub enum TableField {
    /// `value`.
    Positional(Expr),
    /// `name = value`.
    Named { name: TokSpan, value: Expr },
    /// `[key] = value`.
    Computed { key: Expr, value: Expr },
    /// `...base`.
    Spread(Expr),
}
