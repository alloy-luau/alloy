//! Bracket-group breaking: the block depth of each item, the tree of
//! bracket groups, which groups must break, and the rendering of the
//! tree into lines.

use alloy_syntax::lexer::TokKind;

use super::{Formatter, ItemKind, Node, closer_of, closes, expression_context, opens};

impl<'s> Formatter<'s> {
    // --- block depth -------------------------------------------------------------

    /// +1 for an item that opens a block, -1 for one that closes it.
    fn block_delta(&self, i: usize) -> i32 {
        let it = &self.items[i];

        if it.is_comment() {
            return 0;
        }

        if (it.opens_block_here() && self.starts_block(i)) || self.is_loop_head(i) {
            1
        } else if it.is("end") || it.is("until") {
            -1
        } else {
            0
        }
    }

    /// Whether the `if` at `i` opens a line as a statement, after a
    /// token that can also stand before an expression.
    pub(crate) fn line_if_is_statement(&self, i: usize) -> bool {
        let prev = self.prev_code(i);
        let text = |p: usize| self.items[p].text.as_str();

        self.first_on_line(i)
            && prev
                .is_some_and(|p| super::line_if_is_statement(text(p), self.prev_code(p).map(text)))
    }

    /// Whether the keyword at `i` opens a block: `function` always but
    /// for a signature; `if`, `do`, `match` when they start a statement.
    pub(crate) fn starts_block(&self, i: usize) -> bool {
        let text = self.items[i].text.as_str();
        let prev = self.prev_code(i).map(|p| self.items[p].text.as_str());

        match text {
            // `attribute X on struct` closes on its own line; the `as`
            // form opens a body of `requires` clauses. The `as` may sit
            // lines below, after a parameter list fmt broke.
            "attribute" => self.header_has_after(i, "as"),

            // `x is function` and `x is not function` name a type;
            // nothing opens.
            "function" => {
                let before_not = prev
                    .filter(|p| *p == "not")
                    .and_then(|_| self.prev_code(self.prev_code(i)?))
                    .map(|p| self.items[p].text.as_str());

                !self.line_declares(i, "declare")
                    && !self.line_declares(i, "attribute")
                    && prev != Some("remote")
                    && prev != Some("is")
                    && before_not != Some("is")
                    && self.signature.get(i) != Some(&true)
            }

            "if" => {
                !self.expr_ifs.contains(&self.items[i].start)
                    && (!prev.is_some_and(expression_context) || self.line_if_is_statement(i))
            }

            "do" => !self.for_header_before(i),

            // A local named match opens nothing; `match x with` does.
            "match" => !self.items[i].name_here && !matches!(prev, Some(".") | Some(":")),

            // `trait = 1` writes the word as a name, and opens nothing.
            "struct" | "enum" | "trait" | "impl" | "interface" | "macro" | "namespace" => {
                !self.items[i].name_here
                    // `struct UserId(number)` has no body.
                    && !(self.items[i].is("struct")
                        && self.items.get(i + 2).is_some_and(|it| it.is("(")))
                    && (self.items[i].newlines_before > 0
                        || i == 0
                        || matches!(prev, Some("export" | "global" | "public" | "private"))
                        || (prev == Some("default")
                            && self
                                .prev_code(i)
                                .and_then(|p| self.prev_code(p))
                                .is_some_and(|p| self.items[p].text == "export"))
                        || self.attributes_open_line(i))
            }

            // `class Name` opens a body where a statement starts, as the
            // parser reads it. A class used as a name opens nothing:
            // `class = 1`, or `if of ~= class then` (LANG_BUGS 153).
            "class" => {
                prev == Some("declare")
                    || (self.first_on_line(i)
                        || matches!(prev, Some("export" | "open" | "public" | "private"))
                        || self.attributes_open_line(i))
                        && self.next_code(i).is_some_and(|n| {
                            self.items[n].is_ident()
                                && !self.items[n].is_keyword_here()
                                && !self.next_code(n).is_some_and(|m| {
                                    matches!(
                                        self.items[m].text.as_str(),
                                        "=" | "(" | "." | ":" | "[" | ","
                                    )
                                })
                        })
            }

            "with" => self.line_has_before(i, "declare") && !self.names_a_decoder(i),

            _ => true,
        }
    }

    /// Whether the `do` at `i` ends the header of a `for` or a `while`.
    ///
    /// A line break does not end a header. The condition can open its
    /// own line, a line can end at `in`, a `where` test can break at its
    /// `and`, and a bracket group can break. The walk stopped at a line
    /// break before, so the `do` opened a second block, and each line
    /// below the loop moved one step in (LANG_BUGS 106, 121, 132). Now
    /// only a token that ends a header or a block stops the walk.
    fn for_header_before(&self, i: usize) -> bool {
        let mut j = i;
        let mut depth = 0usize;

        while j > 0 {
            j -= 1;
            let t = &self.items[j];

            if t.is_comment() {
                continue;
            }

            if closes(&t.text) {
                depth += 1;
            } else if opens(&t.text) {
                // The `do` is inside this group, so a loop outside the
                // group does not own it.
                if depth == 0 {
                    return false;
                }

                depth -= 1;
            }

            if depth > 0 {
                continue;
            }

            if self.is_loop_head(j) {
                return true;
            }

            if t.is("do") || t.is("then") || t.is("end") {
                return false;
            }
        }

        false
    }

    /// A `for` or `while` that opens a loop; `impl X for Y` has none.
    fn is_loop_head(&self, i: usize) -> bool {
        let t = &self.items[i];

        t.is("while") || (t.is("for") && !t.name_here && !self.line_has_before(i, "impl"))
    }

    /// Whether the item opens its line.
    fn first_on_line(&self, i: usize) -> bool {
        i == 0 || self.items[i].newlines_before > 0
    }

    /// Reports if `word` stands later in the header item `i` opens. A
    /// long header breaks its parameter list over several lines, so a
    /// line break inside brackets does not end the header.
    fn header_has_after(&self, i: usize, word: &str) -> bool {
        let mut depth = 0i32;

        for it in &self.items[i + 1..] {
            if depth == 0 && it.newlines_before > 0 {
                return false;
            }

            if it.is_comment() {
                continue;
            }

            if depth == 0 && it.is(word) {
                return true;
            }

            match it.text.as_str() {
                ")" | "]" | "}" => depth -= 1,

                t if t.ends_with('(') || t.ends_with('[') || t.ends_with('{') => depth += 1,

                _ => {}
            }
        }

        false
    }

    /// Whether `word` opens a declaration before `i` on the line: a
    /// word follows it. `declare.f = function() end` holds a value of
    /// that name, and the function there has a body.
    fn line_declares(&self, i: usize, word: &str) -> bool {
        let mut j = i;

        while j > 0 && self.items[j].newlines_before == 0 {
            j -= 1;

            if self.items[j].is(word) && self.items[j + 1].is_ident() {
                return true;
            }
        }

        false
    }

    pub(crate) fn line_has_before(&self, i: usize, word: &str) -> bool {
        let mut j = i;

        // An item that opens its line has nothing before it there.
        while j > 0 && self.items[j].newlines_before == 0 {
            j -= 1;

            if self.items[j].is(word) {
                return true;
            }
        }

        false
    }

    /// Inside a trait, a `function` with no body: the next line of code
    /// starts another signature, an attribute, or the trait's `end`. A
    /// default with a body that starts with a comment reads as a
    /// signature; write the comment above the function instead.
    fn next_line_starts_signature(&self, i: usize) -> bool {
        let mut k = i + 1;
        // A newline inside the parameter list is the list's, so a broken
        // list still reads as a signature.
        let mut depth = 0usize;

        while k < self.items.len() {
            let t = &self.items[k];

            if t.is_comment() {
                k += 1;

                continue;
            }

            if depth == 0 && t.newlines_before > 0 {
                break;
            }

            if opens(&t.text) {
                depth += 1;
            } else if closes(&t.text) {
                depth = depth.saturating_sub(1);
            }

            k += 1;
        }

        k >= self.items.len() || {
            let t = &self.items[k];
            t.is("function") || t.is("end") || t.is("@")
        }
    }

    /// The indentation level of each item from the blocks alone: the
    /// depth before the item, less what the item closes. Brackets do not
    /// count; the layout of a group is the renderer's. Fills `signature`
    /// on the way.
    pub(crate) fn block_depths(&mut self) -> Vec<usize> {
        #[derive(PartialEq, Clone, Copy)]
        enum Frame {
            Block,
            Trait,
            /// The body of an `attribute ... as ... end`. Its `function`
            /// and `field` words belong to a `requires` clause, so
            /// neither opens a block of its own.
            Contract,
            Match,
            Arm,
            /// An `if` expression, with the bracket depth it opened at and
            /// whether its `else` came yet.
            ExprIf(usize, bool),
            /// The body of a `declare class` or of an extern type's
            /// `with`. Its methods are signatures and open nothing.
            Class,
        }

        let mut stack: Vec<Frame> = Vec::new();
        let mut depths = vec![0usize; self.items.len()];
        let mut signature = vec![false; self.items.len()];
        let level = |stack: &Vec<Frame>| {
            stack
                .iter()
                .filter(|f| !matches!(f, Frame::ExprIf(..)))
                .count()
        };
        let in_expr_if = |stack: &Vec<Frame>| matches!(stack.last(), Some(Frame::ExprIf(..)));
        // A line that continues an `if` expression sits one level in per
        // open `if` expression, so a nested one indents under its parent.
        let expr_ifs = |stack: &Vec<Frame>| {
            stack
                .iter()
                .filter(|f| matches!(f, Frame::ExprIf(..)))
                .count()
        };
        // The open brackets before the item. A closer ends only an `if`
        // expression that opened inside its group, so the `)` of a call
        // in a branch leaves the `if` open.
        let mut brackets = 0usize;
        // The item that opened each open body, and each body with its
        // opener and its closer once it closes.
        let mut owners: Vec<usize> = Vec::new();
        let mut bodies: Vec<(usize, usize)> = Vec::new();

        for i in 0..self.items.len() {
            let it = &self.items[i];

            if it.is_comment() {
                depths[i] = level(&stack);

                continue;
            }

            let text = it.text.as_str();
            let prev = self.prev_code(i).map(|p| self.items[p].text.as_str());

            // A line that opens the body of a branch continues the `if`
            // expression, so it sits one level in like the `else` does. So
            // does a line of a chain inside it, which then takes its step:
            // `elseif a` and `~= b then c`. That line ended the `if`, and
            // the `else` fell to the statement's level (LANG_BUGS 149).
            let opens_expr_branch = it.newlines_before > 0
                && in_expr_if(&stack)
                && (matches!(prev, Some("then") | Some("else")) || self.continues_at(i));

            // A `then`, `else`, or `elseif` that opens a line continues
            // the `if` expression above it; any other token ends it.
            let continues_expr_if = matches!(text, "else" | "elseif")
                || (text == "then" && in_expr_if(&stack))
                || opens_expr_branch;

            // A newline inside a group that opened in the `if` expression
            // is the group's, so it ends no `if` outside the group.
            if it.newlines_before > 0 && !continues_expr_if {
                while matches!(stack.last(), Some(Frame::ExprIf(b, _)) if *b >= brackets) {
                    stack.pop();
                }
            }

            // An `if` expression whose `else` came is whole, so the next
            // `else` or `elseif` at its depth belongs to the one around it.
            if matches!(text, "else" | "elseif") {
                while matches!(stack.last(), Some(Frame::ExprIf(b, true)) if *b == brackets) {
                    stack.pop();
                }
            }

            if opens(text) {
                brackets += 1;
            }

            // An `end` or an `until` closes a block, so an `if` expression
            // before it on its line is whole.
            if matches!(text, "end" | "until") {
                while in_expr_if(&stack) {
                    stack.pop();
                }
            }

            match text {
                "end" => {
                    if stack.last() == Some(&Frame::Arm) {
                        stack.pop();
                    }

                    if matches!(
                        stack.last(),
                        Some(
                            Frame::Block
                                | Frame::Match
                                | Frame::Trait
                                | Frame::Contract
                                | Frame::Class
                        )
                    ) {
                        stack.pop();
                        bodies.extend(owners.pop().map(|k| (k, i)));
                    }

                    depths[i] = level(&stack);
                }

                "until" => {
                    if stack.last() == Some(&Frame::Block) {
                        stack.pop();
                        bodies.extend(owners.pop().map(|k| (k, i)));
                    }

                    depths[i] = level(&stack);
                }

                "else" | "elseif" => {
                    let mid_line = it.newlines_before == 0;
                    let let_else = text == "else"
                        && mid_line
                        && !self.line_has_before(i, "if")
                        && (self.line_has_before(i, "local") || self.line_has_before(i, "const"));

                    if let_else {
                        depths[i] = level(&stack);
                        stack.push(Frame::Block);
                        owners.push(i);
                    } else if in_expr_if(&stack) || (mid_line && self.line_has_before(i, "if")) {
                        // A `then` or `else` that opens a line inside an
                        // `if` expression continues it, one level in for
                        // each open `if` expression.
                        depths[i] = level(&stack) + if mid_line { 0 } else { expr_ifs(&stack) };

                        if let Some(Frame::ExprIf(_, has_else)) = stack.last_mut() {
                            *has_else |= text == "else";
                        }
                    } else if stack.last() == Some(&Frame::Block) {
                        depths[i] = level(&stack).saturating_sub(1);
                    } else {
                        depths[i] = level(&stack);
                    }
                }

                "case" | "default" => {
                    if stack.last() == Some(&Frame::Arm) {
                        stack.pop();
                    }

                    depths[i] = level(&stack);

                    if stack.last() == Some(&Frame::Match) {
                        stack.push(Frame::Arm);
                    }
                }

                ")" | "]" | "}" | ">>" => {
                    depths[i] = level(&stack);
                    brackets = brackets.saturating_sub(1);

                    // An expression `if` ends at the closer of its group.
                    while matches!(stack.last(), Some(Frame::ExprIf(b, _)) if *b > brackets) {
                        stack.pop();
                    }
                }

                "then" if in_expr_if(&stack) && it.newlines_before > 0 => {
                    depths[i] = level(&stack) + expr_ifs(&stack);
                }

                _ => {
                    depths[i] = level(&stack)
                        + if opens_expr_branch {
                            expr_ifs(&stack)
                        } else {
                            0
                        };

                    // A loop's `do` that opens a line goes back under its
                    // `for` or `while`, as `then` goes back under `if`.
                    if text == "do" && it.newlines_before > 0 && !self.starts_block(i) {
                        depths[i] = depths[i].saturating_sub(1);
                    }

                    if text == "if"
                        && ((prev.is_some_and(expression_context) && !self.line_if_is_statement(i))
                            || (matches!(prev, Some("then") | Some("else")) && in_expr_if(&stack))
                            || self.expr_ifs.contains(&it.start))
                    {
                        stack.push(Frame::ExprIf(brackets, false));
                    } else if text == "match" && !it.name_here && self.starts_block(i) {
                        stack.push(Frame::Match);
                        owners.push(i);
                    } else if text == "trait" && self.starts_block(i) {
                        stack.push(Frame::Trait);
                        owners.push(i);
                    } else if text == "attribute" && self.starts_block(i) {
                        stack.push(Frame::Contract);
                        owners.push(i);
                    } else if stack.last() == Some(&Frame::Contract) {
                        // Every word of a `requires` clause sits on one
                        // line, so nothing inside a contract body opens.
                    } else if text == "function" && stack.last() == Some(&Frame::Class) {
                        signature[i] = true;
                    } else if text == "function"
                        && stack.last() == Some(&Frame::Trait)
                        && it.newlines_before > 0
                    {
                        if self.next_line_starts_signature(i) {
                            signature[i] = true;
                        } else {
                            stack.push(Frame::Block);
                            owners.push(i);
                        }
                    } else {
                        let opens_block = self.is_loop_head(i)
                            || ((it.opens_block_here() && text != "with" || text == "class")
                                && self.starts_block(i))
                            || (text == "with"
                                && self.starts_block(i)
                                && stack.last() != Some(&Frame::Match));

                        let declared =
                            text == "with" || (text == "class" && prev == Some("declare"));

                        if opens_block && declared {
                            stack.push(Frame::Class);
                            owners.push(i);
                        } else if opens_block {
                            stack.push(Frame::Block);
                            owners.push(i);
                        }
                    }
                }
            }
        }

        /*
        A body that opens on a line that continues the one above, as the
        `function` of `: run(function(...)` in a broken ternary, takes
        that line's extra level. Without it the body sat at the level of
        the continuation line and its `end` at the statement's, so each
        read as a line of something else (LANG_BUGS 101).
        */
        for (k, end) in bodies {
            let mut first = k;

            while !self.first_on_line(first) {
                first -= 1;
            }

            let split_condition = self.cond_line.get(first).copied().unwrap_or(false);

            if self.continues_at(first) && !split_condition {
                for d in &mut depths[k + 1..=end] {
                    *d += 1;
                }
            }
        }

        // A comment takes the level of the code after it. Before an `end`
        // or an `until`, it ends the body of the block and keeps the
        // body's level. It took the level of the `end` before, so it read
        // as a comment after the block (LANG_BUGS 122).
        for i in 0..self.items.len() {
            if self.items[i].is_comment()
                && let Some(n) = self.next_code(i)
                && !self.items[n].is("end")
                && !self.items[n].is("until")
            {
                depths[i] = depths[n];
            }
        }

        self.signature = signature;
        depths
    }

    /// `Result<number, string>` and `<T: Display>`: a `<` right after a
    /// name, with no space in the source, opens type arguments; `a < b`
    /// compares. The matching `>` or `>>` closes it. So does the `<` of
    /// a generic function type, `= <A>(A) -> A`.
    pub(crate) fn generic_brackets(&self) -> Vec<bool> {
        let mut generic = vec![false; self.items.len()];

        for i in 0..self.items.len() {
            let it = &self.items[i];

            // `a < b` compares, so a `<` with a space before it opens no
            // type arguments. `<<` is the bracket wherever it stands.
            if !(it.is("<") || it.is("<<"))
                || (it.space_before && !it.is("<<") && !self.opens_function_type(i))
            {
                continue;
            }

            let opens_generic = self.prev_code(i).is_some_and(|p| {
                let t = &self.items[p];
                // `Signal.new` and `Result.ok` end in a word the lexer
                // also uses as a keyword. After a `.` or a `:` the word
                // is a field name, so `<<` there opens type arguments.
                let field = self.prev_code(p).is_some_and(|q| {
                    let before = &self.items[q];

                    before.is(".") || before.is(":") || before.is("?.") || before.is("?:")
                });

                (t.is_ident() && (field || !t.is_keyword_here())) || t.is(">")
            }) || self.opens_function_type(i);

            if !opens_generic {
                continue;
            }

            let mut depth = 0i32;
            let mut marks = Vec::new();
            // `<<` is a bracket group, and a group that broke holds
            // newlines. A plain `<` still ends at the line, but not in a
            // bracket inside it: `Map<K, {` breaks its table when the line
            // runs past the width, and the next run must read it again.
            let group = it.is("<<");
            let mut nest = 0i32;

            for (j, t) in self.items.iter().enumerate().skip(i) {
                if (t.newlines_before > 0 && j != i && !group && nest <= 0)
                    || t.is("then")
                    || t.is("do")
                    || (t.is("=") && depth == 0)
                {
                    break;
                }

                if t.is("(") || t.is("{") || t.is("[") {
                    nest += 1;
                } else if t.is(")") || t.is("}") || t.is("]") {
                    nest -= 1;
                }

                if t.is("<") || t.is("<<") {
                    depth += if t.is("<<") { 2 } else { 1 };
                    marks.push(j);
                } else if t.is(">") || t.is(">>") {
                    depth -= if t.is(">>") { 2 } else { 1 };
                    marks.push(j);

                    if depth <= 0 {
                        for m in marks {
                            generic[m] = true;
                        }

                        break;
                    }
                }
            }
        }

        generic
    }

    /// Whether the `<` at `i` opens the type parameters of a function
    /// type: `(<A>(A) -> A)`, `= <A>(A) -> A`, `get: <A>(A) -> A`. The
    /// token before it can end no operand, so the `<` compares nothing.
    pub(crate) fn opens_function_type(&self, i: usize) -> bool {
        self.prev_code(i).is_some_and(|p| {
            matches!(
                self.items[p].text.as_str(),
                "=" | "(" | "," | ":" | "->" | "|" | "&" | "{"
            )
        })
    }

    // --- the tree ------------------------------------------------------------------

    pub(crate) fn tree(&self) -> Vec<Node> {
        let mut pos = 0;

        self.nodes(&mut pos, None)
    }

    /// Parses items into nodes until `until` closes them, a separator at
    /// this level, or the end. Neither the closer nor the separator is
    /// consumed.
    fn nodes(&self, pos: &mut usize, until: Option<&str>) -> Vec<Node> {
        let mut out = Vec::new();
        let mut block_depth = 0i32;
        // The open `<` of type arguments. A comma inside them, as in
        // `Result<T, E>`, separates no elements of the group.
        let mut angle = 0usize;
        // The open parameter bars of a lambda. A comma between them, as
        // in `|a, b| a + b`, separates no elements of the group either.
        let mut bars = 0usize;
        // The head of a comprehension. A comma between its `for` and its
        // `in`, as in `[x for _, x in t]`, separates no elements either.
        let mut head = false;

        while *pos < self.items.len() {
            let it = &self.items[*pos];

            if !it.is_comment() {
                bars += usize::from(self.lambda_open.contains(&it.start));
                bars = bars.saturating_sub(usize::from(self.lambda_close.contains(&it.start)));

                if block_depth <= 0 {
                    head = (head || it.is("for")) && !it.is("in") && !it.is("do");
                }
            }

            if until.is_some() && !it.is_comment() {
                let separator = (it.is(",") || it.is(";"))
                    && block_depth <= 0
                    && angle == 0
                    && bars == 0
                    && !head;

                if separator || Some(it.text.as_str()) == until {
                    return out;
                }
            }

            if !it.is_comment() && opens(&it.text) {
                out.push(self.group(pos));

                continue;
            }

            if self.generic[*pos] {
                match it.text.as_str() {
                    "<" => angle += 1,

                    ">" => angle = angle.saturating_sub(1),

                    _ => {}
                }
            }

            block_depth += self.block_delta(*pos);
            out.push(Node::Item(*pos));
            *pos += 1;
        }

        out
    }

    fn group(&self, pos: &mut usize) -> Node {
        let open = *pos;
        let closer = closer_of(&self.items[open].text);
        *pos += 1;
        let mut elements: Vec<(Vec<Node>, Option<usize>)> = Vec::new();
        let mut magic = false;

        loop {
            let element = self.nodes(pos, Some(closer));

            if *pos >= self.items.len() {
                if !element.is_empty() {
                    elements.push((element, None));
                }

                break;
            }

            let t = &self.items[*pos];

            if t.is(",") || t.is(";") {
                let sep = *pos;
                *pos += 1;
                elements.push((element, Some(sep)));

                // A trailing comma before the closer keeps the group
                // expanded when the closer already sat on its own line;
                // an import list keeps it either way, so `{ a, b, }`
                // is how a file asks for one name per line.
                if self.items.get(*pos).is_some_and(|nx| nx.is(closer)) {
                    magic = self.items[*pos].newlines_before > 0 || self.is_import_list(open);
                }

                continue;
            }

            // The closer.
            if !element.is_empty() {
                elements.push((element, None));
            }

            break;
        }

        let close = (*pos).min(self.items.len() - 1);
        *pos += 1;

        Node::Group {
            open,
            close,
            elements,
            magic_comma: magic,
        }
    }

    // --- hard breaks ------------------------------------------------------------------

    /// Which items start a new line no matter what: a newline in the
    /// source outside any bracket group, a comment on its own line, the
    /// code on the line after a comment, or a newline inside a block that
    /// opened inside the group, which is a callback's body.
    pub(crate) fn hard_breaks(&self, tree: &[Node]) -> Vec<bool> {
        let mut hard = vec![false; self.items.len()];
        self.mark_hard(tree, &mut hard, false, 0);

        // An interpolation hole keeps its line, so a newline in one joins.
        for (h, inside) in hard.iter_mut().zip(&self.hole) {
            *h &= !inside;
        }

        hard
    }

    fn mark_hard(&self, nodes: &[Node], hard: &mut [bool], in_group: bool, mut block_depth: i32) {
        // A block comment ends on a line of its own too, so the field
        // under one joined its `]]` (LANG_BUGS 93, 138).
        let after_comment = |i: usize| i > 0 && self.items[i - 1].is_comment();

        for n in nodes {
            match n {
                Node::Item(i) => {
                    let it = &self.items[*i];

                    if self.forced[*i]
                        || (it.newlines_before > 0
                            && (!in_group
                                || block_depth > 0
                                || it.is_comment()
                                || after_comment(*i)))
                    {
                        hard[*i] = true;
                    }

                    block_depth += self.block_delta(*i);
                }

                Node::Group { open, elements, .. } => {
                    let it = &self.items[*open];

                    if self.forced[*open]
                        || (it.newlines_before > 0
                            && (!in_group || block_depth > 0 || after_comment(*open)))
                    {
                        hard[*open] = true;
                    }

                    // The separators and the closer belong to the group, not
                    // to the statements of a callback body around it, so a
                    // newline before one is no break: the group breaks by
                    // its width, as it does outside a callback. The closer
                    // kept its line, and `(` hugged the value with `)` below.
                    for (el, _) in elements {
                        self.mark_hard(el, hard, true, 0);
                    }
                }
            }
        }
    }

    // --- rendering ---------------------------------------------------------------------

    pub(crate) fn render_nodes(&mut self, nodes: &[Node], hard: &[bool], extra: usize) {
        for node in nodes {
            match node {
                Node::Item(i) => self.render_item(*i, hard, extra),

                Node::Group { .. } => self.render_group(node, hard, extra),
            }
        }
    }

    /// Where item `i` starts: a new line, or a space on this one. A
    /// line comment runs to the end of its line, so an item that would
    /// land after one breaks whatever the layout asked; the token would
    /// otherwise sit inside the comment and the file would lose it.
    fn open_place(&mut self, i: usize, hard: &[bool], extra: usize) {
        if hard[i] || self.after_line_comment(i) {
            self.newline_before(i, extra);
        } else {
            self.space_before_item(i);
        }
    }

    /// Whether the item before `i` is a line comment on the line under
    /// construction.
    fn after_line_comment(&self, i: usize) -> bool {
        i > 0
            && self.items[i - 1].kind == ItemKind::LineComment
            && self.at_line[i - 1] == self.lines.len()
    }

    fn render_item(&mut self, i: usize, hard: &[bool], extra: usize) {
        self.open_place(i, hard, extra);

        // The line this item lands on, for the `if` expression rule: it
        // reads the width the render came out with.
        self.at_line[i] = self.lines.len();
        let text = self.items[i].text.clone();
        self.line.push_str(&text);
    }

    fn render_group(&mut self, node: &Node, hard: &[bool], extra: usize) {
        let Node::Group {
            open,
            close,
            elements,
            magic_comma,
        } = node
        else {
            return;
        };
        let (open, close) = (*open, *close);

        self.open_place(open, hard, extra);
        self.at_line[open] = self.lines.len();

        let opener = self.items[open].text.clone();
        let closer = self.items[close].text.clone();
        let expand = !elements.is_empty()
            && !self.hugs(open, close)
            && !self.hugs_last_table(open, elements, hard)
            && self.should_expand(
                elements,
                *magic_comma,
                hard,
                open,
                close,
                self.line.chars().count(),
            );
        self.line.push_str(&opener);

        if !expand {
            for (el, sep) in elements {
                self.render_nodes(el, hard, extra);

                if let Some(s) = sep {
                    self.render_item(*s, hard, extra);
                }
            }

            self.render_item(close, hard, extra);
        } else {
            let base = self.line_level;
            let trailing = self.trailing_comma(open);

            for (k, (el, sep)) in elements.iter().enumerate() {
                // A comment the source wrote on the separator's line
                // trails the element before it, so it keeps that line
                // and the rest of this element starts a new one.
                let lead = el
                    .iter()
                    .take_while(|n| match n {
                        Node::Item(i) => {
                            let it = &self.items[*i];

                            it.is_comment() && it.newlines_before == 0
                        }

                        Node::Group { .. } => false,
                    })
                    .count();
                self.render_nodes(&el[..lead], hard, extra);

                // The element was only a trailing comment.
                if lead == el.len() {
                    continue;
                }

                self.flush();
                self.line_level = base + 1;
                self.line = self.indent(base + 1);
                // The comma follows the code: after a comment it would
                // be part of the comment, and each run would add one.
                let body = &el[lead..];
                let code = body
                    .iter()
                    .rposition(|n| !matches!(n, Node::Item(i) if self.items[*i].is_comment()))
                    .map_or(0, |p| p + 1);
                self.render_nodes(&body[..code], hard, extra + 1);
                let last = k + 1 == elements.len();

                if code > 0 && (!last || trailing) {
                    let t = sep
                        .map(|s| self.items[s].text.clone())
                        .unwrap_or_else(|| ",".to_string());
                    self.line.push_str(&t);
                }

                self.render_nodes(&body[code..], hard, extra + 1);
            }

            self.flush();
            self.line_level = base;
            self.line = self.indent(base);
            self.at_line[close] = self.lines.len();
            self.line.push_str(&closer);
        }
    }

    /// Whether the parentheses from `open` to `close` hug what they hold:
    /// one table, `f({ ... })`, a parameter typed by one, `(props: { ...
    /// })`, one array, `f([ ... ])`, or one parenthesized value,
    /// `push((<Frame />))`. The inner group breaks inside them, so they
    /// take no lines of brackets of their own.
    fn hugs(&self, open: usize, close: usize) -> bool {
        if !matches!(self.items[open].text.as_str(), "(" | "?(") || close <= open + 1 {
            return false;
        }

        let inner = &self.items[close - 1];
        let Some(inner_open) = self.opener_of(close - 1).filter(|o| *o > open) else {
            return false;
        };

        match inner.text.as_str() {
            "}" if !inner.is_comment() => (open + 1..inner_open).all(|k| {
                let t = &self.items[k];

                !t.is_comment() && !opens(&t.text) && !closes(&t.text) && !t.is(",") && !t.is(";")
            }),

            ")" if !inner.is_comment() => inner_open == open + 1 && self.items[inner_open].is("("),

            // An index closes with `]` too, `f(t[k])`, but its `[` never
            // follows the `(` directly.
            "]" if !inner.is_comment() => inner_open == open + 1 && self.items[inner_open].is("["),

            _ => false,
        }
    }

    /// Whether the call at `open` hugs its last argument, a table that
    /// breaks anyway: `register('fly', {`, the fields, then `})`. fmt put
    /// each argument on a line of its own (LANG_BUGS 96). StyLua hugs a
    /// table it keeps open. A table that fits on a line of its own keeps
    /// that line, so a second run reads the same layout. The line must
    /// hold the call up to the `{`, and a preserving run keeps a call
    /// the author opened.
    fn hugs_last_table(
        &self,
        open: usize,
        elements: &[(Vec<Node>, Option<usize>)],
        hard: &[bool],
    ) -> bool {
        let [_, .., (last, _)] = elements else {
            return false;
        };
        let [
            Node::Group {
                open: table,
                close: table_close,
                elements: fields,
                magic_comma,
            },
        ] = last.as_slice()
        else {
            return false;
        };
        let table = *table;
        let head: usize = (open + 1..=table).map(|k| self.spaced_width(k)).sum();
        let own_line = self.indent(self.line_level + 1).chars().count();

        matches!(self.items[open].text.as_str(), "(" | "?(")
            && self.items[table].is("{")
            && (self.options.recommended || self.items[open + 1].newlines_before == 0)
            && !(open + 1..table).any(|k| hard[k] || self.items[k].is_comment())
            && self.line.chars().count() + self.items[open].width() + head
                <= self.options.column_width
            && self.should_expand(fields, *magic_comma, hard, table, *table_close, own_line)
    }

    /// Whether a group breaks: a magic trailing comma, a comment among
    /// its elements, or a flat rendering that runs past the width. The
    /// opener lands at `column`.
    fn should_expand(
        &self,
        elements: &[(Vec<Node>, Option<usize>)],
        magic: bool,
        hard: &[bool],
        open: usize,
        close: usize,
        column: usize,
    ) -> bool {
        if self.hole[open] {
            return false;
        }

        // The `with` clause of an import stays on the line of the
        // path. A comment inside it still ends its line.
        if self.is_with_clause(open) && !(open..close).any(|k| self.items[k].is_comment()) {
            return false;
        }

        if magic && self.options.magic_trailing_comma {
            return true;
        }

        // A preserving run reflows no line: a group the author opened
        // onto its own lines stays open.
        if !self.options.recommended
            && self
                .items
                .get(open + 1)
                .is_some_and(|i| i.newlines_before > 0)
        {
            return true;
        }

        if self.options.expand_imports && elements.len() > 1 && self.is_import_list(open) {
            return true;
        }

        let has_comment = elements.iter().any(|(el, _)| {
            let mut block_depth = 0i32;

            el.iter().any(|n| match n {
                Node::Item(i) => {
                    block_depth += self.block_delta(*i);

                    self.items[*i].is_comment() && block_depth <= 0
                }

                Node::Group { .. } => false,
            })
        });

        if has_comment {
            return true;
        }

        // A branch of an `if` expression the width forced onto its own
        // line: the group holds a break, so it cannot stay flat.
        let has_forced = elements.iter().any(|(el, _)| {
            let mut block_depth = 0i32;

            el.iter().any(|n| match n {
                Node::Item(i) => {
                    block_depth += self.block_delta(*i);

                    self.forced[*i] && block_depth <= 0
                }

                Node::Group { open, .. } => self.forced[*open],
            })
        });

        if has_forced {
            return true;
        }

        // The `if` expression around the group breaks at its keywords
        // before the group breaks, the way StyLua lays one out, and the
        // chain around it breaks at its operators.
        if self.held[open] || self.held_chain[open] {
            return false;
        }

        // The line already holds the opener's space, so the width starts
        // at the opener itself.
        let mut width = self.items[open].width();
        let mut stopped = false;
        self.measure_inside(elements, close, hard, &mut width, &mut stopped);

        if !stopped {
            width += self.tail_width(close, hard);
        }

        column + width > self.options.column_width
    }

    /// The width the line holds past the closer at `close`, up to the
    /// next place it can break: a separator, the closer of the group
    /// around, the opener of a group that is not empty, a comment, or a
    /// hard break. Without it, `): Part` ran past the column.
    fn tail_width(&self, close: usize, hard: &[bool]) -> usize {
        let mut w = 0;
        let mut j = close + 1;
        // A return type, `): { number }` or `): (number, string?)`, is no
        // place to break: the parameters break first, as they do before
        // `): Result<A, B>`. Its groups count whole.
        let returns_after = |close: usize| {
            self.items[close].is(")")
                && self.items.get(close + 1).is_some_and(|c| {
                    (c.is(":") && self.annotation.contains(&c.start)) || c.is("->")
                })
        };
        let mut returns = returns_after(close);

        while j < self.items.len() {
            let it = &self.items[j];

            if hard[j] || it.is_comment() {
                break;
            }

            let text = it.text.as_str();

            // Parentheses that hug the group break with it, so the line
            // goes on past their closer.
            if closes(text) && self.opener_of(j).is_some_and(|o| self.hugs(o, j)) {
                w += self.spaced_width(j);
                returns = returns_after(j);
                j += 1;

                continue;
            }

            let closer = match text {
                "," | ";" => self.next_code(j).filter(|n| closes(&self.items[*n].text)),

                _ => closes(text).then_some(j),
            };

            // An expanded list writes a comma after its last element,
            // so the width counts one whether the source had it or not.
            if let Some(c) = closer {
                let comma = matches!(self.items[c].text.as_str(), "}" | "]")
                    && self.opener_of(c).is_some_and(|o| self.trailing_comma(o));

                return w + usize::from(comma);
            }

            w += self.spaced_width(j);

            if matches!(text, "," | ";") {
                break;
            }

            if opens(text) && returns {
                // The whole group, then the type goes on only through
                // `?`, `|`, `&` or `->`.
                let Some(end) = self.closer_at(j) else {
                    break;
                };
                w += (j + 1..=end).map(|k| self.spaced_width(k)).sum::<usize>();
                j = end + 1;

                match self.items.get(j) {
                    Some(n) if !hard[j] && matches!(n.text.as_str(), "?" | "|" | "&" | "->") => {
                        continue;
                    }

                    _ => break,
                }
            }

            if opens(text) {
                // An empty group cannot break, so the line goes on.
                match self.items.get(j + 1).is_some_and(|n| closes(&n.text)) {
                    true => {
                        w += self.spaced_width(j + 1);
                        j += 1;
                    }

                    false => break,
                }
            }

            j += 1;
        }

        w
    }

    /// The flat width of a node, up to the first hard break inside.
    fn measure(&self, node: &Node, hard: &[bool], w: &mut usize, stopped: &mut bool) {
        match node {
            Node::Item(i) => {
                if hard[*i] {
                    *stopped = true;

                    return;
                }

                *w += self.spaced_width(*i);
            }

            Node::Group {
                open,
                close,
                elements,
                ..
            } => {
                if hard[*open] {
                    *stopped = true;

                    return;
                }

                *w += self.spaced_width(*open);
                self.measure_inside(elements, *close, hard, w, stopped);
            }
        }
    }

    /// The flat width of a group past its opener, up to the first hard
    /// break inside.
    fn measure_inside(
        &self,
        elements: &[(Vec<Node>, Option<usize>)],
        close: usize,
        hard: &[bool],
        w: &mut usize,
        stopped: &mut bool,
    ) {
        for (el, sep) in elements {
            for n in el {
                self.measure(n, hard, w, stopped);

                if *stopped {
                    return;
                }
            }

            if let Some(s) = sep {
                *w += self.spaced_width(*s);
            }
        }

        *w += self.spaced_width(close);
    }

    /// Whether the group at `open` writes a comma after its last element
    /// when it expands. A call, type arguments, and an index take none:
    /// `t[k,]`, `t![k,]`, and `w->[k,]` do not parse.
    fn trailing_comma(&self, open: usize) -> bool {
        let opener = self.items[open].text.as_str();
        let index = opener.ends_with('[') && self.is_index(open);

        self.options.trailing_comma
            && !matches!(opener, "(" | "?(" | "<<")
            && !index
            && !self.is_comprehension(open)
    }

    /// Whether the `[` at `open` holds a comprehension: its `for` sits
    /// right inside the brackets. `[ v for x in xs, ]` does not parse.
    fn is_comprehension(&self, open: usize) -> bool {
        let mut depth = 0usize;

        for it in &self.items[open + 1..] {
            match it.text.as_str() {
                t if t.ends_with(['(', '[', '{']) => depth += 1,

                ")" | "]" | "}" if depth == 0 => return false,

                ")" | "]" | "}" => depth -= 1,

                "for" if depth == 0 && it.name_here => return true,

                _ => {}
            }
        }

        false
    }

    /// The width of item `i` on a flat line, with the space the render
    /// puts before it. The source's own spacing would change the width
    /// from one run to the next, so a second run could break a group
    /// the first run kept on one line.
    fn spaced_width(&self, i: usize) -> usize {
        self.items[i].width() + usize::from(i > 0 && self.wants_space(i - 1, i))
    }

    /// A space inside the brackets of the group at `open`, by the options.
    pub(crate) fn inner_space(&self, open: usize) -> bool {
        match self.items[open].text.as_str() {
            // The `with` clause of an import has one form.
            "{" if self.is_with_clause(open) => true,

            "{" => self.options.space_inside_braces,
            "(" | "?(" => self.options.space_inside_parens,
            // Luau's own list, `@[native]`, keeps the form Luau writes.
            "[" if self.luau_attr_list(open) => false,

            "[" | "?[" => {
                if self.is_index(open) || self.in_macro_brackets(open) {
                    self.options.space_inside_brackets
                } else {
                    self.options.space_inside_array
                }
            }
            _ => false,
        }
    }

    /// Whether the line of item `i` opens with an attribute before it:
    /// `@test namespace Suite`, `@derive(Eq) struct P`.
    fn attributes_open_line(&self, i: usize) -> bool {
        let mut j = i;

        while j > 0 && self.items[j].newlines_before == 0 {
            j -= 1;
        }

        j < i && self.items[j].is("@")
    }

    /// The `[` of Luau's attribute list, `@[native]`.
    pub(crate) fn luau_attr_list(&self, open: usize) -> bool {
        self.items[open].is("[") && self.prev_code(open).is_some_and(|p| self.items[p].is("@"))
    }

    /// Whether item `i` sits inside Luau's attribute list, where the
    /// arguments are Luau's and take no rewrite.
    pub(crate) fn in_luau_attr_list(&self, i: usize) -> bool {
        let mut at = i;

        while let Some(open) = self.enclosing_open(at) {
            if self.luau_attr_list(open) {
                return true;
            }

            at = open;
        }

        false
    }

    /// A pair of `$map[["a", 1], ["b", 2]]`: the macro's brackets and the
    /// pairs inside them are one literal, so they take one spacing rule.
    fn in_macro_brackets(&self, open: usize) -> bool {
        let Some(outer) = self.enclosing_open(open) else {
            return false;
        };

        if !self.items[outer].is("[") {
            return false;
        }

        self.prev_code(outer)
            .and_then(|name| self.prev_code(name))
            .is_some_and(|sigil| self.items[sigil].is("$"))
    }

    /// `[` that indexes or keys, as opposed to an array literal: `t[k]`,
    /// `t![k]`, a child by name, `w->[k]`, and the indexer of a table
    /// type, `{ [k]: v }` and `{ read [k]: v }`.
    fn is_index(&self, i: usize) -> bool {
        if self.items[i].is("?[") {
            return true;
        }

        self.prev_code(i).is_some_and(|p| {
            let t = &self.items[p];

            (t.is_ident() && !t.is_keyword_here())
                || matches!(t.text.as_str(), "->" | "=>" | "!" | "read" | "write")
                || t.is(")")
                || t.is("]")
                || t.is("}")
                || t.is_string()
                || t.is("{")
                || ((t.is(",") || t.is(";"))
                    && self
                        .enclosing_open(p)
                        .is_some_and(|o| self.items[o].is("{")))
        })
    }

    // --- the `if` expression ------------------------------------------------------

    /// Breaks every `if` expression the last render left on one line past
    /// `column_width`. True when one broke, so the caller renders again.
    ///
    /// The shape is StyLua's: the condition stays after the `if`, and the
    /// first `then` and each `elseif` and `else` open a line one level in,
    /// each with its value. An `if` inside one that breaks here waits for
    /// the next pass, so it breaks only when its own line is too long.
    pub(crate) fn force_long_expr_ifs(&mut self) -> bool {
        let mut changed = false;
        // The end of the last `if` that broke in this pass.
        let mut broke_until = 0;

        for i in 0..self.items.len() {
            // A chain around the `if` that has not broken breaks first.
            if i < broke_until
                || self.hole[i]
                || self.held_chain[i]
                || !self.items[i].is("if")
                || self.starts_block(i)
            {
                continue;
            }

            let (breaks, end) = self.expr_if_breaks(i);

            if breaks.is_empty() || breaks.iter().any(|b| self.forced[*b]) {
                continue;
            }

            // One line holds the whole expression, and it is too long.
            let line = self.at_line[i];

            if breaks.iter().any(|b| self.at_line[*b] != line) {
                continue;
            }

            let width = self.lines.get(line).map_or(0, |l| l.chars().count());

            if width <= self.options.column_width {
                continue;
            }

            for b in breaks {
                self.forced[b] = true;
                self.items[b].newlines_before = self.items[b].newlines_before.max(1);
            }

            broke_until = end;
            changed = true;
        }

        changed
    }

    /// The items an `if` expression breaks before, the first `then` and
    /// each `elseif` and `else`, and the index past its last item. An `if`
    /// inside it keeps its own keywords. No breaks for an expression the
    /// parser would refuse.
    fn expr_if_breaks(&self, start: usize) -> (Vec<usize>, usize) {
        let mut out = Vec::new();
        let mut depth = 0i32;
        // The `if` expressions open inside this one. Each takes the next
        // `else`, and an `elseif` before it.
        let mut inner = 0usize;
        let mut has_else = false;
        let mut i = start + 1;

        while i < self.items.len() {
            let it = &self.items[i];

            if it.is_comment() {
                i += 1;

                continue;
            }

            let text = it.text.as_str();
            let prev = self.prev_code(i).map(|p| self.items[p].text.as_str());
            // A `then`, `else`, or `elseif` that opens a line continues
            // the expression, and so does the value after one of them.
            let continues = matches!(text, "then" | "else" | "elseif")
                || matches!(prev, Some("then") | Some("else"));

            if depth == 0 && it.newlines_before > 0 && !continues {
                break;
            }

            if opens(text) {
                depth += 1;
            } else if closes(text) {
                if depth == 0 {
                    break;
                }

                depth -= 1;
            } else if depth == 0 {
                match text {
                    "if" => inner += 1,

                    // A keyword after this expression's own `else`
                    // belongs to an `if` around it.
                    "then" | "elseif" | "else" if inner == 0 && has_else => break,

                    "then" if inner == 0 && out.is_empty() => out.push(i),

                    "elseif" if inner == 0 => out.push(i),

                    "else" if inner > 0 => inner -= 1,

                    "else" => {
                        has_else = true;
                        out.push(i);
                    }

                    // Before the first `then`, a `;` joins two bindings,
                    // as in `if const a = x; const b = a.y then`.
                    ";" if out.is_empty() => {}

                    "," | ";" | "end" | "do" | "return" => break,

                    _ => {}
                }
            }

            i += 1;
        }

        (out, i)
    }

    /// The items of each `if` expression that has no hard break inside it
    /// yet. See `held`.
    pub(crate) fn held_items(&self, hard: &[bool]) -> Vec<bool> {
        let mut held = vec![false; self.items.len()];

        for i in 0..self.items.len() {
            if !self.items[i].is("if") || self.starts_block(i) {
                continue;
            }

            let (breaks, end) = self.expr_if_breaks(i);

            if !breaks.is_empty() && !hard[i + 1..end].contains(&true) {
                held[i..end].fill(true);
            }
        }

        held
    }

    /// The items of each chain that has no hard break inside it yet. See
    /// `held_chain`.
    pub(crate) fn held_chains(&self, hard: &[bool]) -> Vec<bool> {
        let mut held = vec![false; self.items.len()];

        for c in &self.chains {
            if !self.hole[c.first] && !hard[c.first + 1..=c.last].contains(&true) {
                held[c.first..=c.last].fill(true);
            }
        }

        held
    }

    // --- the binary chain ------------------------------------------------------------

    /// Breaks a chain of binary operators on each line the last render
    /// left past `column_width`, before each operator of the chain. True
    /// when one broke, so the caller renders again. An `if` expression
    /// around the chain breaks first, as with `force_long_expr_ifs`.
    ///
    /// One chain breaks on a line in a pass, and the other chains on the
    /// line wait for the next render: the break can make the line fit.
    /// The chain inside the fewest bracket groups breaks first, so a
    /// chain inside the operands, or inside a call on the line, waits. Two
    /// chains broke in one pass before: the call around the inner one
    /// then broke, and a second run joined the call again (LANG_BUGS 124).
    ///
    /// The condition of an `if` statement first takes a line of its own,
    /// between the `if` and the `then`. It breaks at its operators only
    /// when that line is too long too.
    pub(crate) fn force_long_chains(&mut self) -> bool {
        let groups_around = |i: usize| {
            std::iter::successors(self.enclosing_open(i), |&o| self.enclosing_open(o)).count()
        };
        let mut long: Vec<usize> = (0..self.chains.len())
            .filter(|&c| {
                let (first, last) = (self.chains[c].first, self.chains[c].last);
                let line = self.at_line[first];

                !self.hole[first]
                    && !self.held[first]
                    && self.at_line[last] == line
                    && self.code_width(line, last) > self.options.column_width
            })
            .collect();
        // A stable sort keeps an outer chain before the chains inside it.
        long.sort_by_cached_key(|&c| groups_around(self.chains[c].first));
        let mut broke = std::collections::HashSet::new();

        for c in long {
            let first = self.chains[c].first;
            let line = self.at_line[first];

            if broke.contains(&line) {
                continue;
            }

            let breaks = match self.chains[c].then {
                Some(then) if self.items[first].newlines_before == 0 => vec![first, then],

                _ => self.chains[c].ops.clone(),
            };

            if breaks.iter().any(|b| self.forced[*b]) {
                continue;
            }

            for b in breaks {
                self.forced[b] = true;
                self.items[b].newlines_before = self.items[b].newlines_before.max(1);
            }

            broke.insert(line);
        }

        !broke.is_empty()
    }

    /// The width of output line `line` without the line comment that ends
    /// it: a comment runs on past the column and breaks nothing. `from`
    /// is an item on the line; the comment, if any, comes after it.
    fn code_width(&self, line: usize, from: usize) -> usize {
        let text = self.lines.get(line).map_or("", String::as_str);
        let comment = (from + 1..self.items.len())
            .take_while(|&k| self.at_line[k] <= line)
            .find(|&k| self.items[k].kind == ItemKind::LineComment && self.at_line[k] == line);
        let code = match comment {
            Some(k) => text
                .strip_suffix(self.items[k].text.as_str())
                .unwrap_or(text)
                .trim_end(),

            None => text,
        };

        code.chars().count()
    }

    /// Whether each item sits inside an interpolation hole. The `}` that
    /// closes a hole counts, so no line breaks before it either.
    pub(crate) fn holes(&self) -> Vec<bool> {
        let mut depth = 0usize;

        self.items
            .iter()
            .map(|it| match it.kind {
                ItemKind::Tok(TokKind::InterpHead) => {
                    depth += 1;

                    depth > 1
                }

                ItemKind::Tok(TokKind::InterpTail) => {
                    depth = depth.saturating_sub(1);

                    true
                }

                _ => depth > 0,
            })
            .collect()
    }

    // --- the `match` block ---------------------------------------------------------

    /// Breaks every `match` the last render left crowded: one whose head
    /// line runs past `column_width` with an arm still on it, or one that
    /// holds two arms on a line. True when one broke, so the caller
    /// renders again.
    ///
    /// The shape is the one a hand-broken `match` already takes: each arm
    /// one level under the `match`, its body one level deeper, and `end`
    /// back at the `match`. A `match` whose arms each own a line stays as
    /// it is, so a second run changes nothing.
    pub(crate) fn force_long_matches(&mut self) -> bool {
        let mut changed = false;

        for i in 0..self.items.len() {
            if !self.items[i].is("match") || self.items[i].name_here || !self.starts_block(i) {
                continue;
            }

            let (arms, bodies, close) = self.match_parts(i);

            if arms.is_empty() {
                continue;
            }

            let head = self.at_line[i];
            let long =
                self.lines.get(head).map_or(0, |l| l.chars().count()) > self.options.column_width;
            let on_head = arms
                .iter()
                .chain(close.iter())
                .any(|m| self.at_line[*m] == head);
            let crowded = arms
                .windows(2)
                .any(|w| self.at_line[w[0]] == self.at_line[w[1]]);

            if !crowded && !(long && on_head) {
                continue;
            }

            for b in arms.into_iter().chain(bodies).chain(close) {
                if self.items[b].newlines_before == 0 {
                    self.forced[b] = true;
                    self.items[b].newlines_before = 1;
                    changed = true;
                }
            }
        }

        changed
    }

    /// The arms of the `match` at `start`, the first item of each arm
    /// body, and the `end` that closes the block. An arm of a nested
    /// `match` belongs to that one, so only the arms one block in count.
    fn match_parts(&self, start: usize) -> (Vec<usize>, Vec<usize>, Option<usize>) {
        let mut arms = Vec::new();
        let mut bodies = Vec::new();
        let mut close = None;
        let mut depth = 1i32;
        let mut i = start + 1;

        while i < self.items.len() {
            if self.items[i].is_comment() {
                i += 1;

                continue;
            }

            depth += self.block_delta(i);

            if depth == 0 {
                close = Some(i);

                break;
            }

            let it = &self.items[i];
            let arm = depth == 1 && !it.name_here && (it.is("case") || it.is("default"));

            if arm {
                arms.push(i);

                // The body opens after the `then` of a `case`; a
                // `default` takes the arm word itself.
                let head = match it.is("default") {
                    true => Some(i),

                    false => self.arm_then(i),
                };

                if let Some(h) = head
                    && let Some(b) = self.next_code(h)
                    && !self.opens_arm(b)
                {
                    bodies.push(b);
                }
            }

            i += 1;
        }

        (arms, bodies, close)
    }

    /// The `then` that ends the head of the `case` arm at `start`, or
    /// none for an arm the parser would refuse.
    fn arm_then(&self, start: usize) -> Option<usize> {
        let mut bracket = 0i32;

        for j in start + 1..self.items.len() {
            let t = &self.items[j];

            if t.is_comment() {
                continue;
            }

            if opens(&t.text) {
                bracket += 1;
            } else if closes(&t.text) {
                bracket -= 1;
            } else if bracket <= 0 {
                if t.is("then") {
                    return Some(j);
                }

                if self.opens_arm(j) {
                    return None;
                }
            }
        }

        None
    }

    /// Whether the item at `i` ends the arm before it: the word of
    /// another arm, or the `end` of the `match`.
    fn opens_arm(&self, i: usize) -> bool {
        let it = &self.items[i];

        !it.name_here && (it.is("case") || it.is("default") || it.is("end"))
    }

    /// The closer of the group that opens at `open`.
    fn closer_at(&self, open: usize) -> Option<usize> {
        let mut depth = 0i32;

        for (j, t) in self.items.iter().enumerate().skip(open) {
            if t.is_comment() {
                continue;
            }

            if opens(&t.text) {
                depth += 1;
            } else if closes(&t.text) {
                depth -= 1;

                if depth == 0 {
                    return Some(j);
                }
            }
        }

        None
    }

    /// The opener of the group that holds item `i`, or none at the top.
    fn enclosing_open(&self, i: usize) -> Option<usize> {
        let mut depth = 0i32;
        let mut j = i;

        while j > 0 {
            j -= 1;
            let t = &self.items[j];

            if t.is_comment() {
                continue;
            }

            if closes(&t.text) {
                depth += 1;
            } else if opens(&t.text) {
                if depth == 0 {
                    return Some(j);
                }

                depth -= 1;
            }
        }

        None
    }
}
