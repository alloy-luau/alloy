//! `enum` and `impl`.

use super::super::*;

impl<'a> Parser<'a> {
    // --- enum and impl -----------------------------------------------------

    pub(super) fn enum_decl(&mut self, start: usize, exported: bool) -> Result<Stmt, ParseError> {
        let open = self.pos;
        self.expect("enum")?;
        let name = self.expect_name()?;
        let generics = if self.at("<") {
            Some(self.angle_span()?)
        } else {
            None
        };
        self.header_as(open);
        let mut variants = Vec::new();

        while !self.at("end") {
            if self.at_end() {
                return Err(self.err("unterminated enum, expected `end`"));
            }

            // A body with no `end`: the file goes on and this is not a
            // variant. `expect_end` reports the missing `end` once, the
            // variants read so far stay, and the rest of the file parses.
            if self.body_ends_early() {
                break;
            }

            let v_start = self.pos;
            let attributes = if self.at("@") {
                self.attrs()?
            } else {
                Vec::new()
            };

            // An enum's constants are its variants: it takes no static.
            if self.options.static_members && self.at("static") && self.name_at(1) {
                let at = self.toks[self.pos].start as usize;
                self.report_at(at, STATIC_IN_STRUCT);
                self.bump();

                while !self.at_end() && !self.at("end") && !self.newline_before_pos() {
                    self.bump();
                }

                continue;
            }

            let vname = self.expect_name()?;
            let mut payload = Vec::new();

            if self.eat("(") {
                // The Rust habit, `Playing(round: number)`. An enum
                // payload is a type; the name has no place. The parse
                // takes the type, so the rest of the enum still reads,
                // and one report at the first name covers the variant.
                let mut named = None;

                while !self.at(")") {
                    if self.at_name() && self.text_at(1) == ":" {
                        named = named.or(Some(self.toks[self.pos + 1].start as usize));
                        self.bump();
                        self.bump();
                    }

                    payload.push(self.type_()?);

                    if !self.eat(",") {
                        break;
                    }
                }

                self.expect(")")?;

                if let Some(at) = named {
                    let head = self.span_text(vname).to_string();
                    let types: Vec<&str> = payload.iter().map(|t| self.span_text(*t)).collect();
                    self.report_at(
                        at,
                        &format!(
                            "an enum payload is a type, not a name; write `{head}({})`",
                            types.join(", ")
                        ),
                    );
                }
            } else if self.at("{") {
                // The struct habit, `Grunt { hp: number }`. A payload is
                // a list of types in parentheses. The parse takes each
                // type, so one report covers the variant and the rest of
                // the enum still reads.
                let at = self.toks[self.pos].start as usize;
                self.bump();

                while !self.at("}") && !self.at_end() {
                    if self.at_name() && self.text_at(1) == ":" {
                        self.bump();
                        self.bump();
                    }

                    payload.push(self.type_()?);

                    if !self.eat(",") && !self.eat(";") {
                        break;
                    }
                }

                self.expect("}")?;
                let head = self.span_text(vname).to_string();
                let types: Vec<&str> = payload.iter().map(|t| self.span_text(*t)).collect();
                self.report_at(
                    at,
                    &format!(
                        "a variant takes its payload in parentheses, as types: `{head}({})`",
                        types.join(", ")
                    ),
                );
            }

            let value = if self.eat("=") {
                Some(self.expr()?)
            } else {
                None
            };

            variants.push(Variant {
                attributes,
                name: vname,
                payload,
                value,
                span: TokSpan::new(v_start, self.pos),
            });

            let _ = self.eat(",") || self.eat(";");
        }

        self.expect_end(open)?;

        Ok(Stmt::Enum(EnumDecl {
            attributes: Vec::new(),
            exported,
            name,
            generics,
            variants,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /// `as` closes a declaration header when the body shares its line,
    /// `enum Color as Red, Green end`. A body on the next line needs
    /// none, the way Luau's block headers read. A body on the header's
    /// line without it reports, and the parse goes on.
    pub(super) fn header_as(&mut self, head_start: usize) {
        if self.eat("as") || self.newline_before_pos() || self.at("end") {
            return;
        }

        let head = &self.src[self.toks[head_start].start as usize
            ..self.toks[self.pos.max(head_start + 1) - 1].end as usize];
        let at = self.toks[head_start].start as usize;
        self.report_at(at, &format!("`{head}` {}", super::NEEDS_AS));
    }

    pub(super) fn impl_decl(&mut self, start: usize, exported: bool) -> Result<Stmt, ParseError> {
        self.impl_decl_with(start, Vec::new(), exported)
    }

    pub(super) fn impl_decl_with(
        &mut self,
        start: usize,
        attributes: Vec<Attr>,
        exported: bool,
    ) -> Result<Stmt, ParseError> {
        let head_start = self.pos;
        self.expect("impl")?;
        let first_start = self.pos;
        self.expect_name()?;

        while self.at(".") && self.name_at(1) {
            self.pos += 2;
        }

        let first = TokSpan::new(first_start, self.pos);
        // `impl Box<T>`: the parameters the methods name.
        let mut generics = if self.at("<") {
            Some(self.angle_span()?)
        } else {
            None
        };

        let (trait_name, target) = if self.eat("for") {
            let t_start = self.pos;
            self.expect_name()?;

            while self.at(".") && self.name_at(1) {
                self.pos += 2;
            }

            let target = TokSpan::new(t_start, self.pos);

            if self.at("<") {
                generics = Some(self.angle_span()?);
            }

            (Some(first), target)
        } else {
            (None, first)
        };

        self.header_as(head_start);
        let mut methods = Vec::new();

        loop {
            if self.eat("end") {
                break;
            }

            if self.at_end() {
                return Err(self.err("unterminated impl, expected `end`"));
            }

            if self.eat(";") {
                continue;
            }

            // A statement at or left of the `impl` that opens no method is
            // the file going on: the body has no `end`.
            if self.body_ends_early()
                && !matches!(self.text(), "function" | "async")
                && !self.static_function_follows()
                && self.column_at(self.pos) <= self.column_at(head_start)
            {
                self.expect_end(head_start)?;

                break;
            }

            let m_start = self.pos;
            // `@route("/x")` takes arguments, as it does on a function.
            let attrs = if self.at("@") {
                self.attrs()?
            } else {
                Vec::new()
            };
            let attributes: Vec<TokSpan> = attrs.iter().map(|a| a.span).collect();

            // `private function f`, `public async function g`,
            // `private static function h`.
            let visibility = if matches!(self.text(), "private" | "public")
                && matches!(self.text_at(1), "function" | "async" | "static")
            {
                Some(TokSpan::new(self.bump(), self.pos))
            } else {
                None
            };

            let mut is_async = if self.at("async")
                && (self.text_at(1) == "function"
                    || (self.text_at(1) == "static" && self.text_at(2) == "function"))
            {
                Some(TokSpan::new(self.bump(), self.pos))
            } else {
                None
            };

            let is_static = if self.static_function_follows() {
                Some(TokSpan::new(self.bump(), self.pos))
            } else {
                None
            };

            // The words have one order: `async static function`.
            if is_static.is_some() && self.at("async") && self.text_at(1) == "function" {
                let at = self.toks[self.pos - 1].start as usize;
                self.report_at(at, "`async` goes first: write `async static function`");
                is_async = Some(TokSpan::new(self.bump(), self.pos));
            }

            self.method_context += 1;
            let parsed = self.function_stmt(m_start, attributes);
            self.method_context -= 1;

            let Stmt::Function(mut f) = parsed? else {
                unreachable!("function_stmt parses a function");
            };
            f.body.is_async = is_async;
            f.is_static = is_static;
            f.visibility = visibility;
            f.attrs = attrs;
            methods.push(f);
        }

        Ok(Stmt::Impl(ImplDecl {
            attributes,
            exported,
            trait_name,
            target,
            generics,
            methods,
            span: TokSpan::new(start, self.pos),
        }))
    }

    /// `static function` at the cursor, or the `static async function`
    /// the parse reports. An `impl` body holds functions alone, so no
    /// other use of the word starts a member there.
    fn static_function_follows(&self) -> bool {
        self.at("static")
            && (self.text_at(1) == "function"
                || (self.text_at(1) == "async" && self.text_at(2) == "function"))
    }

    pub(in super::super) fn expr_list(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut out = vec![self.expr()?];

        while self.eat(",") {
            out.push(self.expr()?);
        }

        Ok(out)
    }
}
