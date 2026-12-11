//! `declare`, `local`, `function`, `class`, `type`, and the plain
//! expression statement.

use crate::lexer::TokKind;

use super::super::*;

impl<'a> Parser<'a> {
    /*
    One `declare` statement, in its four forms:

    `declare function name<T>(a: T, ...: any): R`
    `declare name: T`
    `declare class Name extends Base ... end`
    `declare module "*.csv" with { type = "csv" } from "@shared/csv"`

    A class body holds properties (`name: T`, `["a b"]: T`), methods
    (`function name(self): R`), and indexers (`[T]: U`), each with an
    optional `read` or `write` in front. The tree keeps the span and the
    pattern parameters: the emit writes a pattern as a name, since Luau's
    definitions take one per parameter.
    */
    pub(super) fn declare_stmt(&mut self, start: usize) -> Result<Stmt, ParseError> {
        self.bump(); // declare
        let mut patterns = Vec::new();

        match self.text() {
            "module" if self.declare_module_follows_at(0) => {
                let module = self.declare_module()?;

                return Ok(Stmt::Declare(Declare {
                    patterns,
                    module: Some(Box::new(module)),
                    span: TokSpan::new(start, self.pos),
                }));
            }

            "function" => {
                self.bump();
                self.expect_name()?;
                self.declare_signature(&mut patterns)?;
            }

            /*
            The new solver's spelling: `declare extern type Name with ...
            end`. The members are the members of a class declaration, so
            both forms share the loop below.
            */
            "extern" => {
                self.bump();
                self.expect("type")?;
                self.expect_name()?;

                if self.at("extends") {
                    self.bump();
                    self.expect_name()?;
                }

                self.expect("with")?;
                self.declare_members(&mut patterns)?;
                self.expect("end")?;

                return Ok(Stmt::Declare(Declare {
                    patterns,
                    module: None,
                    span: TokSpan::new(start, self.pos),
                }));
            }

            "class" => {
                self.bump();
                self.expect_name()?;

                if self.at("extends") {
                    self.bump();
                    self.expect_name()?;
                }

                self.declare_members(&mut patterns)?;
                self.expect("end")?;

                return Ok(Stmt::Declare(Declare {
                    patterns,
                    module: None,
                    span: TokSpan::new(start, self.pos),
                }));
            }

            _ => {
                self.expect_name()?;
                self.expect(":")?;
                self.type_()?;
            }
        }

        Ok(Stmt::Declare(Declare {
            patterns,
            module: None,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /// Whether `module` and a pattern string follow the `declare` at
    /// the cursor. `declare module: T` declares a value by that name.
    pub(super) fn declare_module_follows(&self) -> bool {
        self.text_at(1) == "module" && self.declare_module_follows_at(1)
    }

    fn declare_module_follows_at(&self, n: usize) -> bool {
        matches!(self.kind_at(n + 1), Some(TokKind::Str { .. }))
    }

    /// `module "<pattern>" with { type = "<name>" }`, then a decoder,
    /// `from "<module>"`, or a body of members that ends in `end`.
    fn declare_module(&mut self) -> Result<DeclareModule, ParseError> {
        self.bump(); // module
        let pattern = TokSpan::new(self.pos, self.pos + 1);
        self.bump();
        self.expect("with")?;
        let with = self.table_expr()?;
        let mut from = None;
        let mut members = Vec::new();

        if self.at("from") && matches!(self.kind_at(1), Some(TokKind::Str { .. })) {
            self.bump();
            from = Some(TokSpan::new(self.pos, self.pos + 1));
            self.bump();
        } else if self.name_at(0) && self.text_at(1) == ":" {
            while !self.at("end") {
                if self.at_end() {
                    return Err(self.err("this declaration never ends"));
                }

                let name = self.expect_name()?;
                self.expect(":")?;
                let ty = self.pos;
                self.type_()?;
                members.push((name, TokSpan::new(ty, self.pos)));
            }

            self.bump();
        } else {
            return Err(self.err(
                "`declare module` takes a decoder, `from \"<module>\"`, or a body of members that ends in `end`",
            ));
        }

        Ok(DeclareModule {
            pattern,
            with,
            from,
            members,
        })
    }

    /// The members of a class or extern type declaration, up to its `end`
    fn declare_members(&mut self, patterns: &mut Vec<Binding>) -> Result<(), ParseError> {
        while !self.at("end") {
            if self.at_end() {
                return Err(self.err("this declaration never ends"));
            }

            // A member takes attributes, ex: `@deprecated` above a method.
            if self.at("@") {
                self.attributes()?;
            }

            // The modifier changes nothing about the shape that follows.
            if self.at("read") || self.at("write") {
                self.bump();
            }

            if self.at("function") {
                self.bump();
                self.expect_name()?;
                self.declare_signature(patterns)?;
            } else if self.at("[") {
                self.bump();

                // A quoted name is a property; a type is an indexer.
                if matches!(self.kind_at(0), Some(TokKind::Str { .. })) {
                    self.bump();
                } else {
                    self.type_()?;
                }

                self.expect("]")?;
                self.expect(":")?;
                self.type_()?;
            } else {
                self.expect_name()?;
                self.expect(":")?;
                self.type_()?;
            }
        }

        Ok(())
    }

    /// The parameter list and return type of a declared function, no
    /// body. Each pattern parameter joins `patterns`.
    fn declare_signature(&mut self, patterns: &mut Vec<Binding>) -> Result<(), ParseError> {
        if self.at("<") {
            self.angle_span()?;
        }

        self.expect("(")?;

        while !self.at(")") {
            if self.at_end() {
                return Err(self.err("this parameter list never closes"));
            }

            if self.at("...") {
                self.bump();

                if self.at(":") {
                    self.bump();
                    self.type_()?;
                }

                break;
            }

            // A name or a pattern, with its type: `{ x, y }: Point`.
            let b = self.binding("parameter")?;

            if b.destructure.is_some() {
                patterns.push(b);
            }

            if self.at(",") {
                self.bump();
            } else {
                break;
            }
        }

        self.expect(")")?;

        if self.at(":") {
            self.bump();
            self.type_ret()?;
        }

        Ok(())
    }

    /// `continue` is contextual. It is the keyword only when no token that
    /// would continue an expression follows it.
    /// Reports if the token `n` ahead can begin the operand of `delete`.
    pub(super) fn delete_operand_at(&self, n: usize) -> bool {
        // `delete(x)` stays a call: plain Luau reads it that way, and a
        // file that binds `delete` as a name still parses.
        self.name_at(n)
            || matches!(
                self.kind_at(n),
                Some(TokKind::Str { .. } | TokKind::Number | TokKind::InterpStr)
            )
    }

    pub(super) fn continue_is_keyword(&self) -> bool {
        !matches!(
            self.text_at(1),
            "=" | "," | "." | "(" | "[" | ":" | "+=" | "-=" | "*=" | "/=" | "%=" | "^=" | "..="
        )
    }

    /// `type` is also contextual: `type X =`, `type X<`, `type function f`.
    pub(super) fn type_is_alias(&self) -> bool {
        if self.text_at(1) == "function" {
            return true;
        }

        matches!(self.kind_at(1), Some(TokKind::Ident))
            && !is_reserved(self.text_at(1))
            && matches!(self.text_at(2), "=" | "<")
    }

    pub(super) fn local_stmt(&mut self, start: usize) -> Result<Stmt, ParseError> {
        let is_const = self.at("const");
        // `start` can sit on `export`; the keyword is the token here.
        let keyword_at = self.bump();

        if self.at("function") {
            return self.local_function(start, Vec::new(), is_const);
        }

        if self.at("async") && self.text_at(1) == "function" {
            let is_async = Some(TokSpan::new(self.bump(), self.pos));
            let mut stmt = self.local_function(start, Vec::new(), is_const)?;

            if let Stmt::LocalFunction(f) = &mut stmt {
                f.body.is_async = is_async;
            }

            return Ok(stmt);
        }

        if self.at("@") {
            let attributes = self.attributes()?;

            return self.local_function(start, attributes, is_const);
        }

        // `local mut x = 0` is Rust's binding. Luau reads a local named
        // `mut`, then an assignment to a global `x`.
        if self.at("mut") && self.name_at(1) && !self.newline_after(0) {
            return Err(self.err("Alloy has no `mut`; a `local` can change, a `const` cannot"));
        }

        // `local Ok(v) = e [else ... end]` and `local P { x } = e`: a
        // pattern binding.
        if self.pattern_local_follows() {
            let keyword = TokSpan::new(keyword_at, keyword_at + 1);
            let pattern = self.pattern()?;
            self.expect("=")?;
            let value = self.expr()?;
            let else_block = if self.at("else") {
                let open = self.pos;
                self.bump();
                let block = self.block()?;
                self.expect_end(open)?;

                Some(block)
            } else {
                None
            };

            return Ok(Stmt::PatternLocal(PatternLocal {
                keyword,
                pattern,
                value,
                else_block,
                span: TokSpan::new(start, self.pos),
            }));
        }

        let keyword = TokSpan::new(keyword_at, keyword_at + 1);
        let mut names = vec![self.binding("local")?];

        while self.eat(",") {
            names.push(self.binding("local")?);
        }

        let values = if self.eat("=") {
            self.expr_list()?
        } else {
            Vec::new()
        };

        Ok(Stmt::Local(Local {
            attrs: Vec::new(),
            keyword,
            exported: false,
            using: false,
            is_const,
            names,
            values,
            span: TokSpan::new(start, self.pos),
        }))
    }

    pub(super) fn local_function(
        &mut self,
        start: usize,
        attributes: Vec<TokSpan>,
        is_const: bool,
    ) -> Result<Stmt, ParseError> {
        // A missing `end` names `function`, the word the `end` closes,
        // not the `local` or `const` in front of it.
        let keyword = self.expect("function")?;
        let star = self.generator_star();

        let name = self.expect_name()?;
        let body = self.generator_body(keyword, star)?;

        Ok(Stmt::LocalFunction(LocalFunction {
            attributes,
            attrs: Vec::new(),
            exported: false,
            is_const,
            name,
            body,
            span: TokSpan::new(start, self.pos),
        }))
    }

    pub(super) fn function_stmt(
        &mut self,
        start: usize,
        attributes: Vec<TokSpan>,
    ) -> Result<Stmt, ParseError> {
        // A missing `end` names `function`, not the `export` in front.
        let keyword = self.expect("function")?;
        let star = self.generator_star();

        let mut path = vec![self.expect_name()?];
        let mut is_method = false;

        loop {
            if self.eat(".") {
                path.push(self.expect_name()?);
            } else if self.at(":") {
                self.bump();
                path.push(self.expect_name()?);
                is_method = true;
                break;
            } else {
                break;
            }
        }

        let body = self.generator_body(keyword, star)?;
        Ok(Stmt::Function(Function {
            attributes,
            attrs: Vec::new(),
            exported: false,
            visibility: None,
            is_static: None,
            path,
            is_method,
            body,
            span: TokSpan::new(start, self.pos),
        }))
    }

    pub(in super::super) fn function_body(
        &mut self,
        opener: usize,
    ) -> Result<FunctionBody, ParseError> {
        self.generator_body(opener, None)
    }

    /// The `*` of `function*`, when the cursor is at one.
    pub(in super::super) fn generator_star(&mut self) -> Option<TokSpan> {
        self.at("*").then(|| {
            let star = self.bump();

            TokSpan::new(star, star + 1)
        })
    }

    /// A function body from its generics on. `star` is the `*` of a
    /// `function*`, which makes `yield` a statement in the block.
    pub(in super::super) fn generator_body(
        &mut self,
        opener: usize,
        star: Option<TokSpan>,
    ) -> Result<FunctionBody, ParseError> {
        let start = self.pos;
        let generics = if self.at("<") {
            Some(self.angle_span()?)
        } else {
            None
        };

        let params = self.param_list()?;
        let (ret_type, ret_arrow) = if self.eat(":") {
            (Some(self.type_ret()?), None)
        } else if self.at("->") {
            let arrow = self.bump();

            (Some(self.type_ret()?), Some(TokSpan::new(arrow, arrow + 1)))
        } else {
            (None, None)
        };

        // A plain function inside a generator runs on the thread of its
        // caller, so a `yield` there has no generator to hand a value to.
        let inner = match (star, self.yield_spot) {
            (Some(_), _) => YieldSpot::Generator,

            (None, YieldSpot::Outside) => YieldSpot::Outside,

            (None, _) => YieldSpot::Nested,
        };
        let outer = std::mem::replace(&mut self.yield_spot, inner);
        let outer_defer = std::mem::replace(&mut self.defer_seen, false);
        let block = self.block();
        self.yield_spot = outer;
        let defers = std::mem::replace(&mut self.defer_seen, outer_defer);
        let block = block?;
        self.expect_end(opener)?;
        // A `:` inside the list is a bound; `<T: Shape>` has no Luau form.
        let has_bounds = generics
            .is_some_and(|g| (g.start..g.end).any(|i| self.toks[i as usize].text(self.src) == ":"));
        Ok(FunctionBody {
            is_async: None,
            generator: star,
            lambda: false,
            defers,
            generics,
            has_bounds,
            params,
            ret_type,
            ret_arrow,
            block,
            span: TokSpan::new(start, self.pos),
        })
    }

    /*
    `[export] class Name ... end`, per the classes RFC.

    The body holds two member forms. A field is `[public] name [: type]`,
    and a method is an ordinary function with exactly one name. A method
    whose name starts with `__` must be one of the metamethods the RFC
    lists, and everything else with that prefix is a syntax error there.
    Inheritance is deferred in the RFC, so no clause follows the name.
    */
    pub(super) fn class_stmt(&mut self, start: usize, exported: bool) -> Result<Stmt, ParseError> {
        let open = self.eat("open");
        self.expect("class")?;
        let name = self.expect_name()?;

        // `extends Base`, from the inheritance RFC; an open class allows it.
        let extends = match self.eat("extends") {
            true => Some(self.expect_name()?),

            false => None,
        };

        let mut members = Vec::new();

        loop {
            if self.eat("end") {
                break;
            }

            if self.at_end() {
                return Err(self.err("unterminated class, expected `end`"));
            }

            if self.eat(";") {
                continue;
            }

            if self.at("function") || self.at("@") {
                let m_start = self.pos;
                let attributes = match self.at("@") {
                    true => self.attributes()?,

                    false => Vec::new(),
                };

                // The name sits after `function`; the checks read it there.
                let method_name = self.text_at(1);

                if let Some(bare) = method_name.strip_prefix("__")
                    && !CLASS_METAMETHODS.contains(&bare)
                {
                    return Err(
                        self.err(&format!("__{bare} is not a metamethod a class can define"))
                    );
                }

                if matches!(self.text_at(2), "." | ":") {
                    return Err(self.err("a class method takes one name, without `.` or `:`"));
                }

                self.method_context += 1;
                let parsed = self.function_stmt(m_start, attributes);
                self.method_context -= 1;

                let Stmt::Function(f) = parsed? else {
                    unreachable!("function_stmt parses a function");
                };

                members.push(ClassMember::Method(Box::new(f)));

                continue;
            }

            let m_start = self.pos;
            let public = self.eat("public");
            let field = self.expect_name()?;
            let ty = match self.eat(":") {
                true => Some(self.type_()?),

                false => None,
            };

            // A default, `belt: number = 8`, as a struct field takes one.
            // Without the read the class failed to parse, and the report
            // that a class does not compile yet was lost.
            if self.eat("=") {
                self.expr()?;
            }

            members.push(ClassMember::Field {
                public,
                name: field,
                ty,
                span: TokSpan::new(m_start, self.pos),
            });
        }

        Ok(Stmt::Class(Class {
            exported,
            open,
            name,
            extends,
            members,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /*
    One bound name, with its optional type: a parameter, a `local`
    name, or a `for` variable. `noun` names the place, for the report a
    reserved word draws there.
    */
    pub(in crate::parser) fn binding(&mut self, noun: &str) -> Result<Binding, ParseError> {
        let start = self.pos;

        let destructure = if self.at("{") {
            self.bump();
            let mut fields = Vec::new();

            while !self.at("}") {
                if self.at_end() {
                    return Err(self.err("unterminated destructuring pattern"));
                }

                if self.eat("...") {
                    let field = self.expect_name()?;
                    fields.push(FieldBinding {
                        field,
                        rename: None,
                        ty: None,
                        rest: true,
                    });

                    let message = match self.at(":") {
                        true => {
                            Some("`...rest` takes no type; the annotation's index type is its type")
                        }

                        false => {
                            self.eat(",");

                            (!self.at("}")).then_some(
                                "`...rest` takes the fields that are left; no name follows it",
                            )
                        }
                    };

                    if let Some(message) = message {
                        if !self.lenient {
                            return Err(self.err(message));
                        }

                        // The report is the whole answer: the rest of the
                        // pattern skips to its brace, over any braces of a
                        // type, so no line after it reports again.
                        let offset = self.err(message).offset;
                        self.report_at(offset, message);
                        let mut depth = 0;

                        while !(depth == 0 && self.at("}")) && !self.at_end() {
                            match self.text() {
                                "{" => depth += 1,

                                "}" => depth -= 1,

                                _ => {}
                            }

                            self.bump();
                        }
                    }

                    break;
                }

                let field = self.expect_name()?;
                let rename = if self.eat("=") {
                    Some(self.expect_name()?)
                } else {
                    None
                };
                let ty = match self.eat(":") {
                    true => Some(self.type_()?),

                    false => None,
                };
                fields.push(FieldBinding {
                    field,
                    rename,
                    ty,
                    rest: false,
                });

                if !self.eat(",") {
                    break;
                }
            }

            self.expect("}")?;

            Some(Destructure::Table(fields))
        } else if self.at("[") {
            self.bump();
            let mut items = Vec::new();
            let mut rest = None;

            while !self.at("]") {
                if self.at_end() {
                    return Err(self.err("unterminated destructuring pattern"));
                }

                if self.eat("...") {
                    rest = Some(self.expect_name()?);

                    break;
                }

                items.push(self.expect_name()?);

                if !self.eat(",") {
                    break;
                }
            }

            self.expect("]")?;

            Some(Destructure::Array { items, rest })
        } else {
            None
        };

        let name = match destructure {
            Some(_) => TokSpan::new(start, self.pos),

            None => {
                // A word the language keeps, where a name goes:
                // `function f(end: number, start: number)` read the
                // `end` as the body's own, so the type and every line
                // behind it reported against a function that had
                // already ended. The word is the mistake; the read
                // takes it and goes on to the next binding.
                match self.reserved_binding() {
                    true => {
                        let tok = self.toks[self.pos];
                        let word = &self.src[tok.start as usize..tok.end as usize];
                        self.diagnostics.push(ParseError {
                            offset: tok.start as usize,
                            message: format!(
                                "`{word}` is a reserved word and cannot name a {noun}"
                            ),
                        });
                        let i = self.bump();

                        TokSpan::new(i, i + 1)
                    }

                    false => self.expect_name()?,
                }
            }
        };

        let ty = if self.eat(":") {
            Some(self.type_()?)
        } else {
            None
        };

        Ok(Binding {
            name,
            ty,
            destructure,
        })
    }

    pub(super) fn type_alias(&mut self, start: usize) -> Result<Stmt, ParseError> {
        // `global type X = T` is an `export type` with a report on the
        // word; see `Chunk::global_keywords`.
        let was_global = self.at("global");

        if was_global {
            let at = self.bump();
            self.removed_global(at);
        }

        let exported = self.eat("export") || was_global;
        self.expect("type")?;

        if self.at("function") {
            // `type function f() ... end` is a user-defined type function.
            let keyword = self.bump();
            let name = self.expect_name()?;
            let body = self.function_body(keyword)?;

            return Ok(Stmt::TypeAlias(TypeAlias {
                exported,
                name,
                attributes: Vec::new(),
                function: Some(Box::new(body)),
                span: TokSpan::new(start, self.pos),
            }));
        }

        let name = self.expect_name()?;

        if self.at("<") {
            self.angle_span()?;
        }

        self.expect("=")?;
        self.type_()?;
        Ok(Stmt::TypeAlias(TypeAlias {
            exported,
            name,
            attributes: Vec::new(),
            function: None,
            span: TokSpan::new(start, self.pos),
        }))
    }

    pub(super) fn expr_stmt(&mut self, start: usize) -> Result<Stmt, ParseError> {
        // `new X(...) { }`, `try f()`, and `await f()` stand alone as
        // statements: their value is dropped, the way a call's is.
        // `local n = v as number` leaves `as number` behind: the parser
        // reaches it as a statement of its own.
        if self.at("as") {
            return Err(self.err(super::super::AS_CAST));
        }

        if matches!(self.text(), "new" | "try" | "await") && self.prefix_word_here() {
            let e = self.expr()?;

            return match &e {
                // `new Thing():method()` is a call, so it stands alone the
                // way `obj:method()` does. `new Thing().field` is an index
                // and Luau refuses that as a statement, as it does `t.x`.
                Expr::New { .. } | Expr::Try { .. } | Expr::Await { .. } | Expr::Call { .. } => {
                    Ok(Stmt::Call(e, TokSpan::new(start, self.pos)))
                }

                _ => Err(self.err("this expression is not a statement")),
            };
        }

        let first = self.suffixed_expr()?;

        // `x++` is another language's increment. Luau has neither `++`
        // nor `--`, and its `+=` writes the same thing in one step.
        if self.at("+") && self.text_at(1) == "+" && self.adjacent(0) {
            let target = self.span_text(first.span());

            return Err(self.err(&format!(
                "Luau has no `++`; write `{target} = {target} + 1`"
            )));
        }

        // This is an assignment, in the plain or the compound form.
        if self.at("=") || self.at(",") || self.compound_op_at().is_some() {
            let mut targets = vec![first];

            while self.eat(",") {
                targets.push(self.suffixed_expr()?);
            }

            let (op_idx, width) = if let Some(width) = self.compound_op_at() {
                let i = self.pos;
                self.pos += width;

                (i, width)
            } else {
                (self.expect("=")?, 1)
            };

            let values = self.expr_list()?;

            return Ok(Stmt::Assign(Assign {
                targets,
                op: TokSpan::new(op_idx, op_idx + width),
                values,
                span: TokSpan::new(start, self.pos),
            }));
        }

        // `let x = 5` is another language's declaration. The report sits
        // on `let` and writes the line out the Luau way.
        if let Expr::Name(word) = &first
            && self.span_text(*word) == "let"
            && self.at_name()
        {
            let end = self.toks[self.pos..]
                .iter()
                .take_while(|t| {
                    !self.src[self.toks[start].end as usize..t.start as usize].contains('\n')
                })
                .last()
                .map_or(self.toks[self.pos].end, |t| t.end);
            // `let mut x`: a `local` can change, so the `mut` goes. Kept,
            // `local mut x` declares `mut` and assigns a global `x`.
            let from = self.pos + usize::from(self.at("mut") && self.name_at(1));
            // A line can hold more than the one statement, as in `do let
            // y = v * 2 print(y) end`. The quote ends where a `local` in
            // the place of `let` ends, and never past the line.
            let saved = (
                self.pos,
                self.diagnostics.len(),
                self.type_edits.len(),
                self.type_names.len(),
                self.reserved_keys.len(),
            );
            self.pos = from - 1;
            let local_end = self
                .local_stmt(start)
                .ok()
                .map(|_| self.toks[self.pos - 1].end);
            self.pos = saved.0;
            self.diagnostics.truncate(saved.1);
            self.type_edits.truncate(saved.2);
            self.type_names.truncate(saved.3);
            self.reserved_keys.truncate(saved.4);
            let end = local_end.map_or(end, |at| at.min(end));
            let rest = &self.src[self.toks[from].start as usize..end as usize];

            return Err(ParseError {
                offset: self.toks[start].start as usize,
                message: format!("Alloy has no `let`; write `local {rest}` or `const {rest}`"),
            });
        }

        // `id<number>(5)` as a statement reads as no Luau either: a
        // comparison is no statement. The call form is the report.
        if let Some(i) = self
            .angle_calls
            .iter()
            .position(|(s, _)| s.start as usize == self.pos)
        {
            let (_, message) = self.angle_calls.remove(i);

            return Err(ParseError {
                offset: self.toks[self.pos].start as usize,
                message,
            });
        }

        match &first {
            Expr::Call { .. } => Ok(Stmt::Call(first, TokSpan::new(start, self.pos))),

            _ => Err(self.err("this expression is not a statement")),
        }
    }
}

/// The metamethods a class can define: the classes RFC list, and `__init`
/// from the constructors RFC that followed it
const CLASS_METAMETHODS: [&str; 17] = [
    "add", "sub", "mul", "div", "mod", "pow", "tostring", "eq", "lt", "le", "iter", "len", "idiv",
    "concat", "unm", "call", "init",
];
