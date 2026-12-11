//! `struct`, `interface`, `trait`, `remote`, and `macro`.

use super::super::*;

impl<'a> Parser<'a> {
    // --- struct, trait, interface, remote, attribute, macro ----------------

    /*
    A Luau reserved word where a field name goes: the word, then `:`.

    `end: number` closed the body, so the type and every line after it
    reported against a declaration that had already ended. The word is a
    field the language cannot spell, and the body reads on to the next
    one.
    */
    fn reserved_field(&self) -> bool {
        self.at_reserved() && self.text_at(1) == ":"
    }

    /// The `const` at the cursor is a member line of the body that
    /// `open` starts, and not the file going on after a body with no
    /// `end`: it sits right of the header, on a line of its own.
    fn const_member_at(&self, open: usize) -> bool {
        let header = self.line_start(open);
        let indent = self.src[header..]
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();

        self.at("const")
            && self.name_at(1)
            && self.text_at(2) != ":"
            && self.newline_before_pos()
            && self.column_at(self.pos) > indent + 1
    }

    /// Whether a `static` member opens here in a trait body, under the
    /// flag: `static name` or `static function`. `static = 1` is a
    /// statement of the file.
    fn trait_static_at(&self) -> bool {
        self.options.static_members
            && self.at("static")
            && (self.name_at(1) || matches!(self.text_at(1), "function" | "async"))
    }

    /// Skips to the end of the line, and past one token at least.
    fn skip_line(&mut self, from: usize) {
        if self.pos == from && !self.at_end() {
            self.bump();
        }

        while !self.at_end() && !self.at("end") && !self.newline_before_pos() {
            self.bump();
        }
    }

    /// The fields of a struct or interface, up to `end`, and the
    /// `static` members among them. `open` is the token that opens the
    /// declaration. A struct reads `static` under every flag, so the
    /// emit can say when the word is not final.
    fn fields(
        &mut self,
        open: usize,
        in_struct: bool,
    ) -> Result<(Vec<Field>, Vec<StaticField>), ParseError> {
        let mut fields = Vec::new();
        let mut statics = Vec::new();
        let reads_static = in_struct || self.options.static_members;

        while !self.at("end") || self.reserved_field() {
            if self.at_end() {
                return Err(self.err("unterminated declaration, expected `end`"));
            }

            // `const MAX = 1000` in a struct body: a constant of the type
            // takes `static` in front.
            if in_struct && self.options.static_members && self.const_member_at(open) {
                let from = self.pos;
                let at = self.toks[from].start as usize;
                self.skip_line(from);
                let line = &self.src[at..self.toks[self.pos - 1].end as usize];
                self.report_at(
                    at,
                    &format!("a constant of the type is written `static {line}`"),
                );

                continue;
            }

            // A body with no `end`: the file goes on and this is not a
            // field. The caller reports the missing `end` once, and the
            // statements after the body still parse. A reserved word
            // with a type behind it is a field, not the file going on.
            if self.body_ends_early() && !self.reserved_field() {
                break;
            }

            let f_start = self.pos;
            let attributes = if self.at("@") {
                self.attrs()?
            } else {
                Vec::new()
            };
            // `private: number` is a field named private.
            let visibility =
                if matches!(self.text(), "private" | "public") && self.text_at(1) != ":" {
                    let i = self.bump();

                    Some(TokSpan::new(i, i + 1))
                } else {
                    None
                };
            // `static: number` is a field named static.
            let keyword = if reads_static && self.at("static") && self.name_at(1) {
                let i = self.bump();

                Some(TokSpan::new(i, i + 1))
            } else {
                None
            };
            // `static const: number = 1` is a static named const.
            let is_const = if keyword.is_some() && self.at("const") && self.name_at(1) {
                let i = self.bump();

                Some(TokSpan::new(i, i + 1))
            } else {
                None
            };
            let modifier = if matches!(self.text(), "read" | "write") && self.name_at(1) {
                let i = self.bump();

                Some(TokSpan::new(i, i + 1))
            } else {
                None
            };

            if let Some(keyword) = keyword {
                match self.static_rest(is_const.is_some()) {
                    Ok((name, ty, value)) if in_struct => {
                        statics.push(StaticField {
                            attributes,
                            visibility,
                            keyword,
                            is_const,
                            modifier,
                            name,
                            ty,
                            value,
                            span: TokSpan::new(f_start, self.pos),
                        });
                    }

                    Ok(_) => self.report_at(
                        self.toks[keyword.start as usize].start as usize,
                        STATIC_IN_STRUCT,
                    ),

                    Err((offset, message)) => {
                        self.report_at(offset, &message);
                        self.skip_line(f_start);

                        continue;
                    }
                }

                let _ = self.eat(",") || self.eat(";");

                continue;
            }

            // A field still being typed, a modifier alone or a name with
            // no type, gets one diagnostic that names what is missing.
            // The rest of the line is skipped and the declaration goes
            // on, so the file around it still parses.
            match self.field_rest() {
                Ok((name, ty, default)) => {
                    fields.push(Field {
                        attributes,
                        visibility,
                        modifier,
                        name,
                        ty,
                        default,
                        span: TokSpan::new(f_start, self.pos),
                    });

                    let _ = self.eat(",") || self.eat(";");
                }

                Err((offset, message)) => {
                    self.report_at(offset, &message);
                    // Past the rest of the line, and past at least one
                    // token, so a broken field that starts a line cannot
                    // hold the loop in place.
                    self.skip_line(f_start);
                }
            }
        }

        Ok((fields, statics))
    }

    /// `name: T = value` of a static, after its words. A `static const`
    /// may leave the type out. A static with no value still parses, and
    /// the emit reports it.
    #[allow(clippy::type_complexity)]
    fn static_rest(
        &mut self,
        is_const: bool,
    ) -> Result<(TokSpan, Option<TokSpan>, Option<Expr>), (usize, String)> {
        let name_at = self.toks[self.pos].start as usize;
        let name = TokSpan::new(self.pos, self.pos + 1);
        let word = self.text().to_string();
        self.bump();
        let ty = match self.eat(":") {
            true => Some(self.type_().map_err(|e| {
                (
                    e.offset,
                    format!("static `{word}` needs a type after `:`; {}", e.message),
                )
            })?),

            false if is_const => None,

            false => {
                return Err((
                    name_at,
                    format!("static `{word}` needs a type: `static {word}: T = value`"),
                ));
            }
        };
        let value = match self.eat("=") {
            true => Some(self.expr().map_err(|e| (e.offset, e.message))?),

            false => None,
        };

        Ok((name, ty, value))
    }

    /// `name: T = default` of a field, after its attributes and
    /// modifiers. An error carries the offset to report at and what the
    /// field lacks.
    fn field_rest(&mut self) -> Result<(TokSpan, TokSpan, Option<Expr>), (usize, String)> {
        let prev = self
            .pos
            .checked_sub(1)
            .and_then(|i| self.toks.get(i))
            .map(|t| {
                (
                    t.start as usize,
                    &self.src[t.start as usize..t.end as usize],
                )
            });
        let here = self.toks.get(self.pos).map(|t| t.start as usize);

        if !self.name_at(0) {
            // A word the language keeps, with a type behind it: the
            // word is the mistake, not the token the parse stopped at.
            // Without the type it is the `end` of the body, and a
            // modifier alone keeps its own report.
            if self.reserved_field() {
                let tok = self.toks[self.pos];
                let word = &self.src[tok.start as usize..tok.end as usize];

                return Err((
                    tok.start as usize,
                    format!("`{word}` is a reserved word and cannot name a field"),
                ));
            }

            return Err(match prev {
                Some((at, word @ ("private" | "public" | "read" | "write"))) => (
                    at,
                    format!("`{word}` needs a field name after it: `{word} name: T`"),
                ),

                _ => (
                    here.unwrap_or(self.src.len()),
                    format!("expected a field name, found {}", self.found()),
                ),
            });
        }

        let name_at = self.toks[self.pos].start as usize;
        let name = TokSpan::new(self.pos, self.pos + 1);
        let word = self.text().to_string();
        self.bump();

        if !self.eat(":") {
            return Err((name_at, format!("field `{word}` needs a type: `{word}: T`")));
        }

        let ty = self.type_().map_err(|e| {
            (
                e.offset,
                format!("field `{word}` needs a type after `:`; {}", e.message),
            )
        })?;
        let default = if self.eat("=") {
            Some(self.expr().map_err(|e| (e.offset, e.message))?)
        } else {
            None
        };

        Ok((name, ty, default))
    }

    pub(super) fn struct_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let open = self.pos;
        self.expect("struct")?;
        let name = self.expect_name()?;
        let generics = if self.at("<") {
            Some(self.angle_span()?)
        } else {
            None
        };

        // `struct UserId(number)`: a name of its own for one type.
        if self.at("(") && !self.newline_before_pos() {
            if generics.is_some() {
                return Err(self.err("a struct over one type takes no type parameter"));
            }

            self.bump();
            let inner = self.type_()?;
            self.expect(")")?;

            return Ok(Stmt::Struct(StructDecl {
                attributes,
                exported,
                name,
                generics,
                fields: Vec::new(),
                statics: Vec::new(),
                newtype: Some(inner),
                span: TokSpan::new(start, self.pos),
            }));
        }

        self.header_as(open);
        let (fields, statics) = self.fields(open, true)?;
        self.expect_end(open)?;

        Ok(Stmt::Struct(StructDecl {
            attributes,
            exported,
            name,
            generics,
            fields,
            statics,
            newtype: None,
            span: TokSpan::new(start, self.pos),
        }))
    }

    pub(super) fn interface_decl(
        &mut self,
        start: usize,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        self.interface_decl_with(start, Vec::new(), exported)
    }

    pub(super) fn interface_decl_with(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let open = self.pos;
        self.expect("interface")?;
        let name = self.expect_name()?;
        let generics = if self.at("<") {
            Some(self.angle_span()?)
        } else {
            None
        };
        let mut extends = Vec::new();

        if self.eat("extends") {
            extends.push(self.expect_name()?);

            while self.eat(",") {
                extends.push(self.expect_name()?);
            }
        }

        self.header_as(open);
        let (fields, _) = self.fields(open, false)?;
        self.expect_end(open)?;

        // An interface is a shape other code sees whole: a field of it
        // has no visibility.
        for v in fields.iter().filter_map(|f| f.visibility) {
            self.report_at(
                self.toks[v.start as usize].start as usize,
                "an interface field has no visibility; `private` and `public` belong to a struct",
            );
        }

        Ok(Stmt::Interface(InterfaceDecl {
            attributes,
            exported,
            name,
            generics,
            extends,
            fields,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /*
    A trait holds signatures. A signature followed by a statement is a
    default method: a body exists iff the next token is not `function`,
    `end`, `@`, or the end of the file. An empty default is `do end`.
    */
    pub(super) fn trait_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let open = self.pos;
        let head_start = self.pos;
        self.expect("trait")?;
        let name = self.expect_name()?;

        // A trait is not generic: it is one shape, and a bound names it,
        // `<T: Trait>`. Reading the list keeps the rest of the file.
        if self.at("<") {
            let at = self.toks[self.pos].start as usize;
            self.report_at(
                at,
                "a trait takes no type parameters; put `<T>` on the method",
            );
            self.angle_span()?;
        }

        self.header_as(head_start);
        let mut methods = Vec::new();
        // The column of the first signature. A trait body holds
        // `function` members, so the opener's column alone cannot say
        // where the body stops: a body with no indent starts at the same
        // column as the `trait`. A `function` left of the first signature
        // is the file going on.
        let mut member_column = None;

        while !self.at("end") {
            if self.at_end() {
                return Err(self.err("unterminated trait, expected `end`"));
            }

            // A body with no `end`: `expect_end` reports it once, the
            // signatures read so far stay, and the rest of the file parses.
            let dedents = member_column.is_some_and(|c| self.column_at(self.pos) < c);

            // `async function f(self): T` is a signature too: the
            // answer it declares is `Future<T>`.
            let heads = self.at("function")
                || self.at("@")
                || (self.at("async") && self.text_at(1) == "function")
                || self.trait_static_at();

            // A line left of the members that opens no member, `print(1)`,
            // is the file going on too.
            if (self.body_ends_early() || dedents) && (dedents || !heads) {
                break;
            }

            let m_start = self.pos;
            member_column.get_or_insert_with(|| self.column_at(m_start));
            let attributes = if self.at("@") {
                self.attrs()?
            } else {
                Vec::new()
            };

            // A trait takes no static. `static function` reads on as the
            // signature, so the trait reports one time.
            if self.trait_static_at() {
                let at = self.toks[self.pos].start as usize;

                if matches!(self.text_at(1), "function" | "async") {
                    self.report_at(at, "a trait declares methods; a static has no receiver");
                    self.bump();
                } else {
                    self.report_at(at, STATIC_IN_STRUCT);
                    self.skip_line(m_start);

                    continue;
                }
            }

            let is_async = if self.at("async") && self.text_at(1) == "function" {
                Some(TokSpan::new(self.bump(), self.pos))
            } else {
                None
            };
            let keyword = self.expect("function")?;
            let mname = self.expect_name()?;
            let sig_start = self.pos;
            let params = self.param_list()?;
            let mut ret = None;

            if self.eat(":") || self.eat("->") {
                ret = Some(self.type_ret()?);
            }

            let _ = ret;
            let signature = TokSpan::new(sig_start, self.pos);

            // A signature followed by a statement at or left of its own
            // column is a trait with no `end`, not a default body: a
            // default body sits one level in from its `function`.
            let has_body = !self.at_end()
                && !matches!(self.text(), "function" | "end" | "@")
                // A `static` line is a member the trait reports, and no
                // default body.
                && !self.trait_static_at()
                && !(self.body_ends_early() && self.column_at(self.pos) <= self.column_at(m_start));
            let body = if has_body {
                let b_start = self.pos;
                let outer_defer = std::mem::replace(&mut self.defer_seen, false);
                let block = self.block();
                let defers = std::mem::replace(&mut self.defer_seen, outer_defer);
                let block = block?;
                self.expect_end(keyword)?;

                Some(FunctionBody {
                    is_async,
                    generator: None,
                    lambda: false,
                    defers,
                    generics: None,
                    has_bounds: false,
                    params: Vec::new(),
                    ret_type: None,
                    ret_arrow: None,
                    block,
                    span: TokSpan::new(b_start, self.pos),
                })
            } else {
                None
            };

            methods.push(TraitMethod {
                attributes,
                name: mname,
                is_async,
                signature,
                params,
                body,
                span: TokSpan::new(m_start, self.pos),
            });
        }

        self.expect_end(open)?;

        Ok(Stmt::Trait(TraitDecl {
            attributes,
            exported,
            name,
            methods,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /// `(a: T = 1, @u8 b: number, ...)` with attributes on parameters.
    pub(super) fn param_list(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect("(")?;
        let mut params = Vec::new();

        if !self.at(")") {
            loop {
                let attributes = match self.at("@") {
                    true => self.attrs()?,

                    false => Vec::new(),
                };

                if self.at("...") {
                    let i = self.bump();
                    let ty = if self.eat(":") {
                        Some(self.type_()?)
                    } else {
                        None
                    };
                    params.push(Param {
                        attributes,
                        name: TokSpan::new(i, i + 1),
                        is_vararg: true,
                        ty,
                        default: None,
                        destructure: None,
                    });

                    break;
                }

                let b = self.binding("parameter")?;
                let default = if self.eat("=") {
                    Some(self.expr()?)
                } else {
                    None
                };
                params.push(Param {
                    attributes,
                    name: b.name,
                    is_vararg: false,
                    ty: b.ty,
                    default,
                    destructure: b.destructure,
                });

                if !self.eat(",") {
                    break;
                }
            }
        }

        self.expect(")")?;

        Ok(params)
    }

    /*
    `remote Name(params) from side`, and the `remote function` form.

    The word `remote` opens a remote to the end of its line. A failed
    header stops there instead of unwinding: the recovery would take the
    `function` of `remote function f()` for a plain function and ask that
    header for an `end` a remote never has.
    */
    pub(super) fn remote_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        self.expect("remote")?;

        match self.remote_tail(start, attributes, exported) {
            Err(e) if self.lenient => {
                self.report_at(e.offset, &e.message);

                while !self.at_end() && !self.newline_before_pos() {
                    self.bump();
                }

                Ok(Stmt::Error(TokSpan::new(start, self.pos)))
            }

            other => other,
        }
    }

    /// The remote after its keyword: the name, the parameters, the return
    /// type, and the side the declaration names.
    fn remote_tail(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let is_function = self.eat("function");
        let name = self.expect_name()?;
        let params = self.param_list()?;
        let ret_type = if self.eat("->") || self.eat(":") {
            Some(self.type_ret()?)
        } else {
            None
        };
        self.expect("from")?;
        let mut from_client = false;
        let mut from_server = false;

        loop {
            match self.text() {
                "client" => from_client = true,

                "server" => from_server = true,

                _ => return Err(self.err("expected `client` or `server` after `from`")),
            }

            self.bump();

            if !self.eat("or") {
                break;
            }
        }

        Ok(Stmt::Remote(RemoteDecl {
            attributes,
            exported,
            is_function,
            name,
            params,
            ret_type,
            from_client,
            from_server,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /*
    `message Name(params)`, then `reply(params)`, then `as parallel`,
    each optional, in that order. The declaration ends on its line, as a
    remote does, so a failed header skips to the end of the line.
    */
    pub(super) fn message_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        self.expect("message")?;

        match self.message_tail(start, attributes, exported) {
            Err(e) if self.lenient => {
                self.report_at(e.offset, &e.message);

                while !self.at_end() && !self.newline_before_pos() {
                    self.bump();
                }

                Ok(Stmt::Error(TokSpan::new(start, self.pos)))
            }

            other => other,
        }
    }

    /// The message after its keyword: the name, the parameters, the
    /// `reply(...)` of the answer, and the `as parallel` that binds the
    /// handler in the parallel phase.
    fn message_tail(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let name = self.expect_name()?;
        let params = self.param_list()?;
        let reply = match self.reply_follows() {
            true => {
                let word = TokSpan::new(self.bump(), self.pos);

                Some((word, self.param_list()?))
            }

            false => None,
        };
        let parallel = match self.at("as") && !self.newline_before_pos() {
            true => {
                self.bump();

                if !self.at("parallel") {
                    return Err(self.err(
                        "a message takes `reply(...)` and then `as parallel` after its parameters, or nothing",
                    ));
                }

                Some(TokSpan::new(self.bump(), self.pos))
            }

            false => None,
        };

        // `as parallel` binds the handler, and `reply` belongs to the
        // channel, so the header reads params, reply, phase.
        if parallel.is_some() && self.reply_follows() {
            return Err(self.err("a message writes `reply(...)` before `as parallel`"));
        }

        Ok(Stmt::Message(MessageDecl {
            attributes,
            exported,
            name,
            params,
            reply,
            parallel,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /// Reports if `reply(` follows on the line of a message header.
    fn reply_follows(&self) -> bool {
        self.at("reply") && !self.newline_before_pos() && self.text_at(1) == "("
    }

    /// `macro name(params) {stat} [exp] end`.
    pub(super) fn macro_decl(&mut self, start: usize, exported: bool) -> Result<Stmt, ParseError> {
        let open = self.pos;
        self.expect("macro")?;
        let name = self.expect_name()?;
        let params = self.param_list()?;
        let b_start = self.pos;
        let mut stmts = Vec::new();
        let mut tail = None;

        while !self.at_end() && !self.at("end") {
            // A trailing expression: try a statement first; when the
            // statement parser refuses, the rest is the tail.
            let save = self.pos;
            let reports = self.diagnostics.len();
            // `if c then a else b` is an if-expression, and the lenient
            // statement parser reads it as an if-statement: it reports
            // each branch, recovers, and takes the macro's `end` as its
            // own. A statement that had to recover is no statement
            // here; the first report stands for it when the expression
            // parser refuses too.
            let parsed = match self.stmt() {
                Ok(s) if self.diagnostics.len() == reports => Ok(s),

                Ok(_) => {
                    let first = self.diagnostics.remove(reports);
                    self.diagnostics.truncate(reports);

                    Err(first)
                }

                Err(e) => Err(e),
            };

            match parsed {
                Ok(s) => stmts.push(s),

                Err(e) => {
                    self.pos = save;

                    let found = match self.expr() {
                        Ok(t) if self.at("end") => Ok(t),

                        Ok(_) => Err(self.err("a macro's trailing expression must be last")),

                        Err(_) => Err(e),
                    };

                    match found {
                        Ok(t) => tail = Some(t),

                        // The body reports once. Statement recovery would
                        // read the body again from the top and report
                        // each line of it.
                        Err(e) if self.lenient => {
                            self.report_at(e.offset, &e.message);
                            self.skip_declaration(start)?;

                            return Ok(Stmt::Error(TokSpan::new(start, self.pos)));
                        }

                        Err(e) => return Err(e),
                    }
                }
            }
        }

        let body = Block {
            stmts,
            span: TokSpan::new(
                b_start,
                tail.as_ref()
                    .map(|t| t.span().start as usize)
                    .unwrap_or(self.pos),
            ),
        };
        self.expect_end(open)?;

        Ok(Stmt::Macro(MacroDecl {
            exported,
            name,
            params,
            body,
            tail,
            span: TokSpan::new(start, self.pos),
        }))
    }
}
