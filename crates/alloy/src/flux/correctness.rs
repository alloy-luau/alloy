//! Flux: the correctness, suspicious, and style lints that read
//! control flow. A statement after `return`, a table that sets one
//! key twice, an `if` with two identical branches, a `return` written
//! as an `if`. `bindings` holds the lints that read declarations and
//! names instead; the names and levels of both sit in `lint::LINTS`.

use super::scan::{CLOSERS, IfParts, Scan};
use crate::lint::{Fix, Lint};

/// Runs the structure lints on one file.
pub(crate) fn run(s: &Scan) -> Vec<Lint> {
    let mut out = Vec::new();
    s.self_assignment(&mut out);
    s.unreachable_code(&mut out);
    s.constant_condition(&mut out);
    s.duplicate_key(&mut out);
    s.misplaced_not(&mut out);
    s.identical_branches(&mut out);
    s.empty_block(&mut out);
    s.bool_comparison(&mut out);
    s.needless_guard(&mut out);
    s.if_returns(&mut out);
    s.redundant_return(&mut out);
    s.local_then_return(&mut out);
    s.numeric_for_index(&mut out);
    s.unused_variable(&mut out);
    s.private_access(&mut out);
    s.deprecated_call(&mut out);
    s.argument_count(&mut out);
    s.const_mutation(&mut out);
    s.duplicate_function(&mut out);
    s.prefer_const(&mut out);
    out
}

impl<'s> Scan<'s> {
    /// `x = x` and `a.b = a.b`.
    fn self_assignment(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if !self.at(i, "=") || i == 0 {
                continue;
            }

            let c = self.expr_start_before(i);

            if !self.statement_start(c) || self.at(c, "local") || self.at(c, "const") {
                continue;
            }

            if self.path_end(c) != Some(i) {
                continue;
            }

            let Some(v_end) = self.same_path(c, i, i + 1) else {
                continue;
            };
            // A `,` or a `}` ends a table field, which is no statement.
            if !self.statement_ends_at(v_end) {
                continue;
            }

            let path = self.slice(c, i);
            self.lint(
                out,
                "self_assignment",
                c,
                v_end - 1,
                format!("`{path} = {path}` changes nothing; one side is a typo"),
                None,
            );
        }
    }

    /// A statement after `return`, `break`, or `continue`.
    fn unreachable_code(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            let word = self.t(i);

            // A `@cfg` statement runs on one side of the build alone, so
            // the rest of the block runs on the other.
            if !matches!(word, "return" | "break" | "continue")
                || !self.statement_start(i)
                || matches!(self.prev(i), "." | ":")
                || self.cfg_gated(i)
            {
                continue;
            }

            let mut next = if word == "return" {
                self.statement_end(i)
            } else {
                i + 1
            };

            if self.at(next, ";") {
                next += 1;
            }

            if next >= self.toks.len() || CLOSERS.contains(&self.t(next)) {
                continue;
            }

            // `continue` is a name in plain Luau: `continue()` calls it.
            if word == "continue" && self.at(next, "(") {
                continue;
            }

            let stop = self.statement_end(next);
            self.lint(
                out,
                "unreachable_code",
                next,
                stop.max(next + 1) - 1,
                format!("this statement never runs: `{word}` leaves the block before it"),
                None,
            );
        }
    }

    /// `if true`, `if false`, `if nil`, `while false`.
    fn constant_condition(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            let word = self.t(i);

            let (literal, closer) = match word {
                "if" | "elseif" => (self.t(i + 1), "then"),
                "while" => (self.t(i + 1), "do"),
                _ => continue,
            };

            if !matches!(literal, "true" | "false" | "nil") || !self.at(i + 2, closer) {
                continue;
            }

            if matches!(self.prev(i), "." | ":") || (word == "while" && literal == "true") {
                continue;
            }

            let message = if literal == "true" {
                format!("`{word} true` always runs its body")
            } else {
                format!("`{word} {literal}` never runs its body")
            };
            self.lint(out, "constant_condition", i, i + 2, message, None);
        }
    }

    /// A table constructor with one key set twice.
    fn duplicate_key(&self, out: &mut Vec<Lint>) {
        for open in 0..self.toks.len() {
            if !self.at(open, "{") || matches!(self.prev(open), "local" | "const" | "?.") {
                continue;
            }

            let Some(close) = self.matching(open) else {
                continue;
            };
            let mut keys: Vec<(String, usize)> = Vec::new();
            let mut j = open + 1;
            let mut element_start = true;

            while j < close {
                let text = self.t(j);

                if element_start {
                    let key = if self.is_name(j) && self.at(j + 1, "=") {
                        Some((self.t(j).to_string(), j))
                    } else if self.at(j, "[")
                        && self.at(j + 3, "=")
                        && let Some(k) = self.string_content(j + 1)
                        && self.at(j + 2, "]")
                    {
                        Some((k.to_string(), j + 1))
                    } else {
                        None
                    };

                    if let Some((k, at)) = key {
                        if let Some((_, first)) = keys.iter().find(|(n, _)| *n == k) {
                            // On one line the reader sees both values, so
                            // naming the line adds nothing.
                            let lost = if self.line_of(*first) == self.line_of(at) {
                                String::new()
                            } else {
                                format!("; the value on line {} is lost", self.line_of(*first) + 1)
                            };
                            self.lint(
                                out,
                                "duplicate_key",
                                at,
                                at,
                                format!("`{k}` is set twice in this table{lost}"),
                                None,
                            );
                        } else {
                            keys.push((k, at));
                        }
                    }

                    element_start = false;
                }

                if matches!(text, "(" | "[" | "{") || text.ends_with('(') || text.ends_with('[') {
                    j = self.matching(j).unwrap_or(close);
                } else if matches!(text, "," | ";") {
                    element_start = true;
                }

                j += 1;
            }
        }
    }

    /// `not a == b` is `(not a) == b`; the test meant is `a ~= b`.
    fn misplaced_not(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if !self.at(i, "not") {
                continue;
            }

            let Some(a_end) = self.expr_end(i + 1) else {
                continue;
            };
            let op = self.t(a_end);

            if !matches!(op, "==" | "~=") {
                continue;
            }

            let Some(b_end) = self.expr_end(a_end + 1) else {
                continue;
            };
            let a = self.slice(i + 1, a_end);
            let b = self.slice(a_end + 1, b_end);
            let flipped = if op == "==" { "~=" } else { "==" };
            self.lint(
                out,
                "misplaced_not",
                i,
                b_end - 1,
                format!("`not {a} {op} {b}` compares `not {a}` to `{b}`; `{a} {flipped} {b}` is the test"),
                Some(format!("{a} {flipped} {b}")),
            );
        }
    }

    /// The token texts of `a..b`, for a comparison of two ranges.
    fn texts(&self, a: usize, b: usize) -> Vec<&'s str> {
        (a..b.min(self.toks.len())).map(|j| self.t(j)).collect()
    }

    /// An `if` whose `then` and `else` hold the same statements, and a
    /// ternary with the same value on both sides.
    fn identical_branches(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            // `??` lexes as two `?`, and the second opens no ternary.
            if self.at(i, "?")
                && self.prev(i) != "?"
                && !self.at(i + 1, "(")
                && let Some(a_end) = self.expr_end(i + 1)
                && self.at(a_end, ":")
                && let Some(b_end) = self.expr_end(a_end + 1)
                && self.value_ends_at(b_end)
                && self.texts(i + 1, a_end) == self.texts(a_end + 1, b_end)
            {
                let a = self.slice(i + 1, a_end);
                self.lint(
                    out,
                    "identical_branches",
                    i,
                    b_end - 1,
                    format!("both sides of the ternary are `{a}`; the condition decides nothing"),
                    None,
                );

                continue;
            }

            let Some(IfParts {
                then,
                elseifs,
                else_at: Some(else_at),
                end,
            }) = self.if_parts(i)
            else {
                continue;
            };

            if !elseifs.is_empty() || then + 1 == else_at {
                continue;
            }

            if self.texts(then + 1, else_at) == self.texts(else_at + 1, end) {
                self.lint(
                    out,
                    "identical_branches",
                    i,
                    then,
                    "the `then` and `else` bodies are the same; the condition decides nothing"
                        .to_string(),
                    None,
                );
            }
        }
    }

    /// An `if`, `else`, or loop body with nothing in it.
    fn empty_block(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if let Some(parts) = self.if_parts(i) {
                let after_then = parts
                    .elseifs
                    .first()
                    .map(|(e, _)| *e)
                    .or(parts.else_at)
                    .unwrap_or(parts.end);

                if after_then == parts.then + 1 && !self.comment_between(parts.then, after_then) {
                    self.lint(
                        out,
                        "empty_block",
                        i,
                        parts.then,
                        "this `if` runs nothing; fill the body or drop the branch".to_string(),
                        None,
                    );
                }

                if let Some(e) = parts.else_at
                    && e + 1 == parts.end
                    && !self.comment_between(e, parts.end)
                {
                    self.lint(
                        out,
                        "empty_block",
                        e,
                        e,
                        "an empty `else`; drop it".to_string(),
                        None,
                    );
                }

                continue;
            }

            if matches!(self.t(i), "for" | "while")
                && self.statement_start(i)
                && let Some(end) = self.st.ends[i]
                && self.at(end - 1, "do")
                && end > i + 2
                && !self.comment_between(end - 1, end)
            {
                let word = self.t(i);
                self.lint(
                    out,
                    "empty_block",
                    i,
                    end - 1,
                    format!("this `{word}` loop runs nothing"),
                    None,
                );
            }
        }
    }

    /// `x == true` and `x == false`.
    fn bool_comparison(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            let op = self.t(i);

            if !matches!(op, "==" | "~=") {
                continue;
            }

            let (x, x_from, x_to, literal, from, to) = if matches!(self.t(i + 1), "true" | "false")
            {
                let c = self.expr_start_before(i);

                if c == i {
                    continue;
                }

                (self.slice(c, i), c, i, self.t(i + 1), c, i + 1)
            } else if i > 0
                && matches!(self.prev(i), "true" | "false")
                && let Some(e) = self.expr_end(i + 1)
            {
                (self.slice(i + 1, e), i + 1, e, self.prev(i), i - 1, e - 1)
            } else {
                continue;
            };

            let _ = (x_from, x_to);

            // `c == true` on a `boolean?` is the one shape where the
            // comparison is the right thing to write: it has to tell
            // `false` from `nil`.
            if self.declared_optional_boolean(x) {
                continue;
            }

            let plain = matches!((op, literal), ("==", "true") | ("~=", "false"));
            let form = if plain {
                x.to_string()
            } else {
                format!("not {x}")
            };
            self.lint(
                out,
                "bool_comparison",
                from,
                to,
                format!("`{x} {op} {literal}` is `{form}` when `{x}` is a boolean, and always false otherwise"),
                None,
            );
        }
    }

    /// Whether the tokens `a..b` yield a boolean: a comparison, `not`,
    /// or `is` at depth zero.
    fn is_boolean_expr(&self, a: usize, b: usize) -> bool {
        // One name, declared `boolean`: a parameter or a local says so.
        if b == a + 1 && self.declared_boolean(self.t(a)) {
            return true;
        }

        let mut depth = 0i32;

        for j in a..b {
            let text = self.t(j);

            if matches!(text, "(" | "[" | "{") || text.ends_with('(') || text.ends_with('[') {
                depth += 1;
            } else if matches!(text, ")" | "]" | "}") {
                depth -= 1;
            } else if depth == 0
                && matches!(
                    text,
                    "==" | "~=" | "<" | ">" | "<=" | ">=" | "not" | "is" | "true" | "false"
                )
            {
                return true;
            }
        }

        false
    }

    /// Reports if a name carries a `: boolean?` annotation anywhere in
    /// the file. Three states need the comparison.
    fn declared_optional_boolean(&self, name: &str) -> bool {
        // A field reads through its declaration: `flight.wet` is the
        // `wet: boolean? = nil` of a struct, where `== false` tells
        // false from "no value yet" (LANG_BUGS 103).
        let name = name
            .rsplit_once(['.', ':'])
            .map_or(name, |(_, field)| field)
            .trim_start_matches('?');

        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return false;
        }

        (0..self.toks.len().saturating_sub(2)).any(|j| {
            if self.t(j) != name || self.t(j + 1) != ":" {
                return false;
            }

            // The annotation up to its end or its line's end: a field
            // with no default ends at the newline, not at a token.
            let line = self.line_of(j);
            let words: Vec<&str> = (j + 2..self.annotation_end(j + 2))
                .take_while(|&k| self.line_of(k) == line)
                .map(|k| self.t(k))
                .collect();

            words.contains(&"boolean") && words.iter().any(|w| matches!(*w, "?" | "nil"))
        })
    }

    /// Reports if a name carries a `: boolean` annotation anywhere in the
    /// file, as a parameter or as a local.
    fn declared_boolean(&self, name: &str) -> bool {
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return false;
        }

        (0..self.toks.len().saturating_sub(2))
            .any(|j| self.t(j) == name && self.t(j + 1) == ":" && self.t(j + 2) == "boolean")
    }

    /// The exclusive end of the type annotation that starts at `from`:
    /// the `,`, `=`, `)` or `;` that closes it at depth zero.
    pub(super) fn annotation_end(&self, from: usize) -> usize {
        let mut depth = 0i32;
        let mut j = from;

        while j < self.toks.len() {
            match self.t(j) {
                "(" | "[" | "{" | "<" | "<<" => depth += 1,

                ")" | "]" | "}" | ">" | ">>" if depth == 0 => break,

                ")" | "]" | "}" | ">" | ">>" => depth -= 1,

                // `for a: T in t do` ends the annotation at `in`.
                "," | "=" | ";" | "in" | "do" if depth == 0 => break,

                _ => {}
            }

            j += 1;
        }

        j
    }

    /// The token of each name the file annotates, with whether its type
    /// ends in `?`. Reads `local`, `const`, and the parameters of a
    /// function. A field of a record type binds nothing, so it stays out.
    fn annotated_bindings(&self) -> Vec<(usize, bool)> {
        let mut out = Vec::new();

        for i in 0..self.toks.len() {
            let params = self.at(i, "function");
            let mut j = match (matches!(self.t(i), "local" | "const"), params) {
                (true, _) => i + 1,

                // `function name<T>(a: A, b: B)`: the head runs to the
                // `(` over the path and the generics alone, so a call
                // never reads as a signature.
                (_, true) => {
                    let mut k = i + 1;

                    while matches!(self.t(k), "." | ":" | "<" | ">" | ",")
                        || self.is_name(k)
                        || self.at(k, "async")
                    {
                        k += 1;
                    }

                    match self.at(k, "(") {
                        true => k + 1,

                        false => continue,
                    }
                }

                _ => continue,
            };

            let stop = match params {
                true => self.matching(j - 1).unwrap_or(self.toks.len()),

                false => self.toks.len(),
            };

            while j < stop && self.is_name(j) {
                match self.at(j + 1, ":") {
                    true => {
                        let end = self.annotation_end(j + 2);
                        out.push((j, end > j + 2 && self.at(end - 1, "?")));
                        j = end;
                    }

                    false => j += 1,
                }

                if !self.at(j, ",") {
                    break;
                }

                j += 1;
            }
        }

        out
    }

    /// `p!` and `p?[k]` where `p` carries a type with no `?`. The
    /// assert can never throw and the guard can never stop the chain,
    /// so both operators only cost a reader a second look.
    fn needless_guard(&self, out: &mut Vec<Lint>) {
        let bindings = self.annotated_bindings();

        if bindings.is_empty() {
            return;
        }

        for i in 1..self.toks.len() {
            let guard = self.t(i);

            if !matches!(guard, "!" | "?") || !self.is_name(i - 1) {
                continue;
            }

            // `a.b!` asserts a field, whose type the annotations of the
            // file do not name, and `a->b!` a child found by name. Only a
            // bound name reads here.
            if matches!(self.prev(i - 1), "." | ":" | "?." | "?:" | "->") {
                continue;
            }

            // `?` alone is the ternary; the bracket after it makes the
            // safe index. The parser fuses the two only when they touch,
            // so `c ? [1] : [2]` is a ternary with an array arm.
            if guard == "?" && (!self.at(i + 1, "[") || self.end(i) != self.start(i + 1)) {
                continue;
            }

            let name = self.t(i - 1);

            // The declaration that the name reads decides. A parameter
            // `ring: buffer` says nothing about a later `local ring =
            // t.ring`. A type nobody wrote is no ground for a
            // diagnostic, and the checker may still read `T?` there.
            let typed = self
                .binding_at(i - 1)
                .is_some_and(|d| bindings.contains(&(d, false)));

            if !typed {
                continue;
            }

            let (lint, message) = match guard {
                "!" => (
                    "needless_assert",
                    format!(
                        "`{name}` is never nil, so the `!` asserts what already holds; remove it"
                    ),
                ),

                _ => (
                    "optional_access",
                    format!(
                        "`{name}` is never nil, so `?[` guards what already holds; index it with `[`"
                    ),
                ),
            };
            self.lint(out, lint, i, i, message, Some(String::new()));
        }
    }

    /// `if c then return a else return b end`: a boolean by hand, or a
    /// ternary by hand.
    fn if_returns(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            let Some(IfParts {
                then,
                elseifs,
                else_at: Some(else_at),
                end,
            }) = self.if_parts(i)
            else {
                continue;
            };

            if !elseifs.is_empty()
                || !self.at(then + 1, "return")
                || !self.at(else_at + 1, "return")
            {
                continue;
            }

            let a_end = self.statement_end(then + 1);
            let b_end = self.statement_end(else_at + 1);

            if a_end != else_at || b_end != end || then + 2 == else_at || else_at + 2 == end {
                continue;
            }

            if self.expr_end(then + 2) != Some(else_at) || self.expr_end(else_at + 2) != Some(end) {
                continue;
            }

            let cond = self.slice(i + 1, then);
            let a = self.slice(then + 2, else_at);
            let b = self.slice(else_at + 2, end);
            let boolean = self.is_boolean_expr(i + 1, then);

            match (a, b) {
                ("true", "false") => {
                    let fix = boolean.then(|| format!("return {cond}"));
                    let message = if boolean {
                        format!(
                            "`if {cond} then return true else return false end` is `return {cond}`"
                        )
                    } else {
                        format!(
                            "the `if` converts `{cond}` to a boolean by hand; `return {cond} == true` says it in one statement"
                        )
                    };
                    self.lint(out, "needless_bool", i, end, message, fix);
                }

                ("false", "true") => {
                    let form = if self.expr_end(i + 1) == Some(then) {
                        format!("return not {cond}")
                    } else {
                        format!("return not ({cond})")
                    };
                    self.lint(
                        out,
                        "needless_bool",
                        i,
                        end,
                        format!("`if {cond} then return false else return true end` is `{form}`"),
                        Some(form.clone()),
                    );
                }

                // `identical_branches` covers two returns of one value;
                // a ternary of the same value on both sides is no fix.
                (x, y) if x == y => {}

                _ => {
                    let rewrite = format!("return {cond} ? {a} : {b}");
                    self.lint(
                        out,
                        "manual_ternary_return",
                        i,
                        end,
                        format!("two returns that differ in the value are one: `{rewrite}`"),
                        Some(rewrite.clone()),
                    );
                }
            }
        }
    }

    /// A bare `return` before the function's `end`.
    fn redundant_return(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if !self.at(i, "function") || matches!(self.prev(i), "." | ":") {
                continue;
            }

            let Some(end) = self.st.ends[i] else {
                continue;
            };

            if end < i + 2 || !self.at(end - 1, "return") || !self.statement_start(end - 1) {
                continue;
            }

            // The rewrite deletes the line, not the token: an empty
            // replacement over `return` alone leaves the indentation
            // behind, and `fmt --check` then reports the file.
            let (from, to) = self.whole_line(end - 1);
            out.push(Lint {
                name: "redundant_return",
                start: self.start(end - 1),
                end: self.end(end - 1),
                message:
                    "a bare `return` at the end of a function does what the `end` does; delete it"
                        .to_string(),
                fix: Some(Fix::new(self.src, from, to, "")),
            });
        }
    }

    /// `local x = v` then `return x`, and the same with `const`.
    /// `prefer_const` writes `const` over the same `local`, and `--fix`
    /// takes that rewrite first, so a `const` has to fire too: the
    /// second pass then applies this one.
    fn local_then_return(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if !(self.at(i, "local") || self.at(i, "const"))
                || !self.statement_start(i)
                || self.cond_binding(i)
                || !self.is_name(i + 1)
                || !self.at(i + 2, "=")
            {
                continue;
            }

            let v_end = self.statement_end(i);

            if v_end == i + 3 || !self.at(v_end, "return") || self.t(v_end + 1) != self.t(i + 1) {
                continue;
            }

            if !self.statement_ends_at(v_end + 2) {
                continue;
            }

            let word = self.t(i);
            let name = self.t(i + 1);
            let value = self.slice(i + 3, v_end).trim();
            // A call or `...` may yield several values; the local kept
            // one, so the return keeps one too.
            let value = if value.ends_with(')') || value == "..." {
                format!("({value})")
            } else {
                value.to_string()
            };
            self.lint(
                out,
                "local_then_return",
                i,
                v_end + 1,
                format!("`{word} {name} = ...` followed by `return {name}` is `return {value}`"),
                Some(format!("return {value}")),
            );
        }
    }

    /// `for i = 1, #t do local v = t[i]`.
    fn numeric_for_index(&self, out: &mut Vec<Lint>) {
        for i in 0..self.toks.len() {
            if !(self.at(i, "for")
                && self.statement_start(i)
                && self.is_name(i + 1)
                && self.at(i + 2, "=")
                && self.at(i + 3, "1")
                && self.at(i + 4, ",")
                && self.at(i + 5, "#"))
            {
                continue;
            }

            let Some(d) = self.path_end(i + 6) else {
                continue;
            };

            if !(self.at(d, "do")
                && self.at(d + 1, "local")
                && self.is_name(d + 2)
                && self.at(d + 3, "="))
            {
                continue;
            }

            let Some(x) = self.same_path(i + 6, d, d + 4) else {
                continue;
            };

            if !(self.at(x, "[") && self.t(x + 1) == self.t(i + 1) && self.at(x + 2, "]")) {
                continue;
            }

            if !self.statement_ends_at(x + 3) {
                continue;
            }

            let index = self.t(i + 1);
            let value = self.t(d + 2);
            let table = self.slice(i + 6, d);
            // A body that never reads the index gets `_`; naming it
            // would leave an `unused_variable` behind the rewrite.
            let body = self.st.ends[i].unwrap_or(self.toks.len());
            let read = (x + 3..body).any(|k| self.is_name(k) && self.t(k) == index);
            let bound = if read { index } else { "_" };
            let rewrite = format!("for {bound}, {value} in {table} do");
            self.lint(
                out,
                "numeric_for_index",
                i,
                x + 2,
                format!(
                    "`for {index} = 1, #{table} do local {value} = {table}[{index}]` is `{rewrite}`"
                ),
                Some(rewrite.clone()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::helpers::{fixed_by, names_of};
    use crate::lint::apply_fixes;

    /// The lints of one source, straight from the lint pass.
    ///
    /// These lints read the token stream, so they fire on a source the
    /// parser rejects too, and `compile` drops the lints of such a file.
    fn lints(src: &str) -> Vec<crate::Lint> {
        let Ok(parsed) =
            alloy_syntax::parse_lenient(src, alloy_syntax::parser::ParseOptions::default())
        else {
            panic!("the source does not lex");
        };

        crate::lint::run(src, &parsed.lexed.toks, &parsed.chunk, &Default::default())
            .into_iter()
            .filter(|l| {
                !matches!(
                    l.name,
                    "unused_variable" | "unused_function" | "redundant_as" | "prefer_const"
                )
            })
            .collect()
    }

    fn fixed(src: &str) -> String {
        fixed_by(src, &lints(src))
    }

    fn names(src: &str) -> Vec<&'static str> {
        names_of(&lints(src))
    }

    /// `!` and `?[` on a name the file types with no `?`: the check
    /// never fires, so both operators go. An optional keeps them.
    #[test]
    fn a_guard_on_a_name_that_is_never_nil_fires() {
        assert_eq!(
            names("local m: { [string]: number } = {}\nprint(m![\"k\"])\n"),
            vec!["needless_assert"]
        );
        assert_eq!(
            names("local m: { [string]: number } = {}\nprint(m?[\"k\"])\n"),
            vec!["optional_access"]
        );
        assert_eq!(
            names("local function f(p: Part)\n    print(p!.Name)\nend\n"),
            vec!["needless_assert"]
        );
        assert_eq!(
            fixed("local m: { [string]: number } = {}\nprint(m![\"k\"])\n"),
            "local m: { [string]: number } = {}\nprint(m[\"k\"])\n"
        );

        // An optional needs both, and a field carries no annotation the
        // file can read.
        assert_eq!(
            names("local m: { [string]: number }? = nil\nprint(m![\"k\"])\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            names("local function f(p: Part?)\n    print(p!.Name)\nend\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            names("local function f(p: Part)\n    print(p.Parent!.Name)\nend\n"),
            Vec::<&str>::new()
        );
        // The name after `->` is a child's name, never the local of
        // that name.
        assert_eq!(
            names("local folder: { number } = {}\nprint(#folder)\nprint(script.Parent->folder!)\n"),
            Vec::<&str>::new()
        );
        // A name nothing annotates says nothing either way.
        assert_eq!(names("print(m![\"k\"])\n"), Vec::<&str>::new());
        // The ternary is no safe index.
        assert_eq!(
            names("local n: number = 1\nlocal s = n > 0 ? \"up\" : \"down\"\nprint(s)\n"),
            Vec::<&str>::new()
        );
        // A space after the `?` makes a ternary whose arm is an array,
        // not a `?[`.
        for arm in ["[ 'a', 'b' ] : [ 'a' ]", "[] : [ 1 ]"] {
            let src = format!("local function f(dead: boolean)\n    return dead ? {arm}\nend\n");

            assert_eq!(names(&src), Vec::<&str>::new(), "{src}");
        }
        // A record field of a type is no binding: `name` there says
        // nothing about the local the assert reads.
        assert_eq!(
            names("type P = { a: number, name: string }\nprint(name!.x)\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn an_assignment_to_itself_fires() {
        assert_eq!(names("x = x\n"), vec!["self_assignment"]);
        assert_eq!(names("a.b = a.b\n"), vec!["self_assignment"]);
        assert_eq!(names("local x = x\n"), Vec::<&str>::new());
        assert_eq!(names("a.b = a.b.c\n"), Vec::<&str>::new());
    }

    #[test]
    fn code_after_a_jump_fires() {
        assert_eq!(
            names("local function f()\n    return 1\n    print(2)\nend\n"),
            vec!["unreachable_code"]
        );
        assert_eq!(
            names("for i = 1, 2 do\n    break\n    print(i)\nend\n"),
            vec!["unreachable_code"]
        );
        assert_eq!(
            names(
                "local function f(x)\n    if x then\n        return 1\n    end\n    return 2\nend\n"
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            names("local function f()\n    return {\n        a = 1,\n    }\nend\n"),
            Vec::<&str>::new()
        );
    }

    /// A `@cfg` return runs on one side of the build, so the rest of the
    /// block runs on the other. The lint read the line past it as dead.
    #[test]
    fn code_after_a_cfg_jump_stays_clean() {
        for jump in ["return true", "break"] {
            let src = format!(
                "local function f(): boolean\n    while true do\n        @cfg(server)\n        {jump}\n\n        return false\n    end\nend\n"
            );
            assert_eq!(names(&src), Vec::<&str>::new(), "{src}");
        }
    }

    /// The lexer splits `|>` in two, so a stage on its own line read as
    /// a new statement after the `return`.
    #[test]
    fn a_returned_pipe_over_lines_stays_clean() {
        let src = "local function edge(n: number): number\n    return double(n)\n        |> double(_)\n        |> double(_)\nend\n";
        assert_eq!(names(src), Vec::<&str>::new());

        // Code after the whole pipe still fires.
        let dead = "local function edge(n: number): number\n    return double(n)\n        |> double(_)\n    print(n)\nend\n";
        assert_eq!(names(dead), vec!["unreachable_code"]);
    }

    /// A `return` whose value spans several lines is one statement, so
    /// no line of it is code after the jump. The broken form of a long
    /// `if` expression is the shape `alloy fmt` writes.
    #[test]
    fn a_return_over_several_lines_stays_clean() {
        let broken = "local function f(n: number): string\n    return if n == 1 then\n        \"one\"\n        elseif n == 2 then\n        \"two\"\n        else\n        \"other\"\nend\n";
        assert_eq!(names(broken), Vec::<&str>::new());

        let table_and_call = "local function g(a: number)\n    return {\n        value = a,\n        name = tostring(\n            a\n        ),\n    }\nend\n";
        assert_eq!(names(table_and_call), Vec::<&str>::new());

        // A line that opens with an operator, an access or a bracket goes
        // on with the value above it.
        for rest in [
            "a\n        + b\n        + c",
            "a\n        and b",
            "a\n        .. b",
            "a\n        == b",
            "a\n        ?? b",
            "t\n        .x",
            "t\n        [1]",
        ] {
            let src = format!(
                "local function k(a: any, b: any, c: any, t: any)\n    return {rest}\nend\n"
            );
            assert_eq!(names(&src), Vec::<&str>::new(), "{src}");
        }

        // A `;` in the condition of an `if` expression joins two
        // bindings of one `if`.
        assert_eq!(
            names(
                "local function m(t: { x: { y: string }? }?): string\n    return if const s = t; const x = s.x then x.y else ''\nend\n"
            ),
            Vec::<&str>::new()
        );

        // A line that opens with the `then`, `elseif` or `else` of an
        // `if` expression goes on with it.
        for rest in [
            "if const s = t; const x = s.x\n        then x.y\n        else ''",
            "if t\n        then 'a'\n        elseif t.x\n        then 'b'\n        else ''",
        ] {
            let src = format!(
                "local function m(t: {{ x: {{ y: string }}? }}?): string\n    return {rest}\nend\n"
            );
            assert_eq!(names(&src), Vec::<&str>::new(), "{src}");
        }

        // A real statement after the jump still fires.
        assert_eq!(
            names("local function j(a: number)\n    return a\n    print(a)\nend\n"),
            vec!["unreachable_code"]
        );
        assert_eq!(
            names(
                "local function i(a: number)\n    return if a > 1 then a else 0; print(a)\nend\n"
            ),
            vec!["unreachable_code"]
        );
        assert_eq!(
            names(
                "local function h(n: number): string\n    return if n == 1 then\n        \"one\"\n        else\n        \"other\"\n    print(n)\nend\n"
            ),
            vec!["unreachable_code"]
        );
    }

    #[test]
    fn a_literal_condition_fires() {
        assert_eq!(
            names("if true then print(1) end\n"),
            vec!["constant_condition"]
        );
        assert_eq!(
            names("while false do print(1) end\n"),
            vec!["constant_condition"]
        );
        assert_eq!(names("while true do break end\n"), Vec::<&str>::new());
    }

    #[test]
    fn a_key_set_twice_fires() {
        assert_eq!(
            names("local t = { a = 1, b = 2, a = 3 }\n"),
            vec!["duplicate_key"]
        );
        assert_eq!(
            names("local t = { [\"a\"] = 1, [\"a\"] = 2 }\n"),
            vec!["duplicate_key"]
        );
        assert_eq!(
            names("local t = { a = 1, inner = { a = 2 } }\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_not_before_a_comparison_flips_it() {
        assert_eq!(fixed("if not a == b then end\n"), "if a ~= b then end\n");
        assert_eq!(
            fixed("if not (a == b) then end\n"),
            "if not (a == b) then end\n"
        );
    }

    #[test]
    fn identical_branches_fire() {
        assert_eq!(
            names("if c then\n    print(1)\nelse\n    print(1)\nend\n"),
            vec!["identical_branches"]
        );
        assert_eq!(names("local x = c ? 1 : 1\n"), vec!["identical_branches"]);
        assert_eq!(
            names("if c then\n    print(1)\nelse\n    print(2)\nend\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn empty_blocks_fire_unless_a_comment_explains() {
        assert_eq!(names("if c then end\n"), vec!["empty_block"]);
        assert_eq!(
            names("if c then\n    print(1)\nelse\nend\n"),
            vec!["empty_block"]
        );
        assert_eq!(names("for i = 1, 2 do end\n"), vec!["empty_block"]);
        assert_eq!(
            names("if c then\n    -- nothing to do yet\nend\n"),
            Vec::<&str>::new()
        );
        assert_eq!(names("local f = function() end\n"), Vec::<&str>::new());
    }

    #[test]
    fn comparing_to_a_boolean_fires() {
        assert_eq!(
            names("if x == true then\n    print(1)\nend\n"),
            vec!["bool_comparison"]
        );
        assert_eq!(
            names("if false == x then\n    print(1)\nend\n"),
            vec!["bool_comparison"]
        );
        assert_eq!(names("if x then\n    print(1)\nend\n"), Vec::<&str>::new());
    }

    #[test]
    fn a_boolean_if_becomes_a_return() {
        assert_eq!(
            fixed(
                "local function f(a, b)\n    if a == b then\n        return true\n    else\n        return false\n    end\nend\n"
            ),
            "local function f(a, b)\n    return a == b\nend\n"
        );
        assert_eq!(
            fixed(
                "local function f(a)\n    if a then\n        return false\n    else\n        return true\n    end\nend\n"
            ),
            "local function f(a)\n    return not a\nend\n"
        );
        assert_eq!(
            names(
                "local function f(a)\n    if a then\n        return true\n    else\n        return false\n    end\nend\n"
            ),
            vec!["needless_bool"]
        );
    }

    #[test]
    fn two_returns_become_a_ternary() {
        assert_eq!(
            fixed(
                "local function f(a)\n    if a > 1 then\n        return \"big\"\n    else\n        return \"small\"\n    end\nend\n"
            ),
            "local function f(a)\n    return a > 1 ? \"big\" : \"small\"\nend\n"
        );
    }

    #[test]
    fn a_bare_return_at_the_end_goes() {
        assert_eq!(
            fixed("local function f()\n    print(1)\n    return\nend\n"),
            "local function f()\n    print(1)\nend\n"
        );
        assert_eq!(
            names("local function f()\n    return 1\nend\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_local_returned_at_once_folds() {
        assert_eq!(
            fixed("local function f()\n    local x = g(1)\n    return x\nend\n"),
            "local function f()\n    return (g(1))\nend\n"
        );
        assert_eq!(
            fixed("local function f(a)\n    local x = a + 1\n    return x\nend\n"),
            "local function f(a)\n    return a + 1\nend\n"
        );
        assert_eq!(
            names("local function f()\n    local x = g(1)\n    x = x + 1\n    return x\nend\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_local_nothing_reads_fires() {
        let unused = |src: &str| -> Vec<&'static str> {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .map(|l| l.name)
                .filter(|n| n.starts_with("unused_"))
                .collect()
        };
        let src = "local count = 1\nlocal used = 2\nprint(used)\n";
        let out = crate::compile(src).unwrap();
        let kept: Vec<_> = out
            .lints
            .into_iter()
            .filter(|l| l.name != "prefer_const")
            .collect();
        assert_eq!(
            apply_fixes(src, &kept).0,
            "local _count = 1\nlocal used = 2\nprint(used)\n"
        );
        assert_eq!(
            unused("for i, v in t do\n    print(v)\nend\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("for _, v in t do\n    print(v)\nend\n"),
            Vec::<&str>::new()
        );
        // The annotation ends at `in`, so the `>` in the body does not
        // close it and `w` in the body is no loop variable (#80).
        assert_eq!(
            unused(
                "local w = {}\nfor e, v: number in w do\n    if v > 0 then\n        w[e] = v\n    end\nend\n"
            ),
            Vec::<&str>::new()
        );
        // A function above a top-level `const` reads it. The read is a
        // global, which the checker reports; the const is not unused.
        assert_eq!(
            unused(
                "local function f(): number\n    return LIMIT\nend\nconst LIMIT = 1\nprint(f())\n"
            ),
            Vec::<&str>::new()
        );
        // A read at the top level above it is no use of the const.
        assert_eq!(
            unused("print(LIMIT)\nconst LIMIT = 1\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("local function helper() end\nlocal x: number = 1\nprint(x)\n"),
            vec!["unused_function"]
        );
        // A destructuring pattern binds its names one by one, so each
        // unread name is its own report.
        assert_eq!(
            unused("local { a, b } = t\nprint(a)\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("local [first, second] = arr\nprint(first)\n"),
            vec!["unused_variable"]
        );
        // `{ b = c }` binds `c`; `b` is the field it reads.
        assert_eq!(
            unused("local { a = kept, b = gone } = t\nprint(kept)\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("local [head, ...rest] = arr\nprint(head)\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("local { a, b } = t\nprint(a)\nprint(b)\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            unused("local async function f() end\nf()\n"),
            Vec::<&str>::new()
        );
        // A field of another value spelled the same counted as a read.
        assert_eq!(
            unused("local t = { origin = 1 }\nlocal origin = 5\nprint(t.origin)\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused(
                "local t = { origin = function() end }\nlocal origin = 5\nt:origin()\nprint(t)\n"
            ),
            vec!["unused_variable"]
        );
        // A type annotation still reads the name it writes.
        assert_eq!(
            unused("local t = { a = 1 }\nlocal x: typeof(t) = t\nprint(x)\n"),
            Vec::<&str>::new()
        );
        // Every `local` on one physical line is its own statement.
        assert_eq!(
            unused("local used_x = 1  local unused_y = 2\nprint(used_x)\n"),
            vec!["unused_variable"]
        );
        assert_eq!(
            unused("local a = 1  local b = 2  local c = 3\nprint(b)\n"),
            vec!["unused_variable", "unused_variable"]
        );
        // The module table reads an export, so no exported binding is
        // unused. A plain `local` beside one keeps its report.
        assert_eq!(unused("export const SCHEMA = 1\n"), Vec::<&str>::new());
        assert_eq!(unused("export local count = 3\n"), Vec::<&str>::new());
        assert_eq!(unused("export const { a, b } = t\n"), Vec::<&str>::new());
        assert_eq!(unused("global const LIMIT = 9\n"), Vec::<&str>::new());
        assert_eq!(
            unused("export const SCHEMA = 1\nlocal unused = 1\n"),
            vec!["unused_variable"]
        );
        // The fix no longer offers `_SCHEMA` for an export.
        let src = "export const SCHEMA = 1\nlocal unused = 1\n";
        let out = crate::compile(src).unwrap();
        let kept: Vec<_> = out
            .lints
            .into_iter()
            .filter(|l| l.name != "prefer_const")
            .collect();
        assert_eq!(
            apply_fixes(src, &kept).0,
            "export const SCHEMA = 1\nlocal _unused = 1\n"
        );
    }

    /// The `:` of a ternary read as a method call, `a():b()`, so the
    /// function after it was never called. A method keeps no local of
    /// its name alive.
    #[test]
    fn a_call_after_the_colon_of_a_ternary_reads_the_function() {
        let unused = |src: &str| -> Vec<&'static str> {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .map(|l| l.name)
                .filter(|n| n.starts_with("unused_"))
                .collect()
        };
        let fns = "local function a(): number\n    return 1\nend\nlocal function b(): number\n    return 2\nend\n";

        assert_eq!(
            unused(&format!(
                "{fns}export function f(c: boolean): number\n    return c ? a() : b()\nend\n"
            )),
            Vec::<&str>::new()
        );
        assert_eq!(
            unused(&format!(
                "{fns}export function f(t: any): number\n    return a() + t:b()\nend\n"
            )),
            vec!["unused_function"]
        );
    }

    #[test]
    fn a_function_nothing_calls_fires() {
        let unused = |src: &str| -> Vec<&'static str> {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .map(|l| l.name)
                .filter(|n| n.starts_with("unused_"))
                .collect()
        };
        assert_eq!(unused("function f() end\n"), vec!["unused_function"]);
        assert_eq!(unused("async function f() end\n"), vec!["unused_function"]);
        assert_eq!(
            unused("local f = function() end\n"),
            vec!["unused_function"]
        );
        assert_eq!(
            unused("const g = async function() end\n"),
            vec!["unused_function"]
        );
        assert_eq!(
            unused("local f = function() end\nf()\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            unused("print(1)\nfunction f() end\nf()\n"),
            Vec::<&str>::new()
        );
        assert_eq!(unused("export function f() end\n"), Vec::<&str>::new());
        assert_eq!(unused("@test\nfunction f() end\n"), Vec::<&str>::new());
        // An attribute exempts the `local function` form too: the spec
        // calls the test, not the file.
        assert_eq!(
            unused("@test\nlocal function f() end\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            unused("@test\nlocal f = function() end\n"),
            Vec::<&str>::new()
        );
        // A `local` with no function keeps its report.
        assert_eq!(unused("@test\nlocal x = 1\n"), vec!["unused_variable"]);
        assert_eq!(
            unused("@ratelimit(1, 2)\nasync function f() end\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            unused("struct S as\n    x: number\nend\nimpl S as\n    function m(self) end\nend\n"),
            Vec::<&str>::new()
        );
        let src = "local f = function() end\n";
        let out = crate::compile(src).unwrap();
        let kept: Vec<_> = out
            .lints
            .into_iter()
            .filter(|l| l.name != "prefer_const")
            .collect();
        assert_eq!(apply_fixes(src, &kept).0, "local _f = function() end\n");
    }

    #[test]
    fn a_private_member_read_outside_its_impl_fires() {
        let src = "struct C as\n    private count: number = 0\nend\nimpl C as\n    function bump(self): number\n        self.count += 1\n        self:log()\n        return self.count\n    end\n    private function log(self)\n        print(self.count)\n    end\nend\nlocal c = new C {}\nprint(c.count)\nc:log()\nprint(c:bump())\n";
        let all = lints(src);
        let hits: Vec<&str> = all
            .iter()
            .filter(|l| l.name == "private_access")
            .map(|l| l.message.as_str())
            .collect();
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!(hits[0].contains("`count` is private to `C`"));
        assert!(hits[1].contains("`log` is private to `C`"));
    }

    #[test]
    fn a_private_field_of_an_imported_struct_fires() {
        // The lint reads tokens, so a struct another module declares
        // reaches it through the shape the import carries.
        let src = "import { Item } from \"./lib\"\nlocal it: Item = make(1)\nlocal leak = it.secret\nprint(leak)\n";
        let privates = vec![("Item".to_string(), vec!["secret".to_string()])];
        let Ok(parsed) =
            alloy_syntax::parse_lenient(src, alloy_syntax::parser::ParseOptions::default())
        else {
            panic!("the source does not lex");
        };
        let options = crate::EmitOptions {
            import_privates: privates,
            ..Default::default()
        };
        let hits: Vec<String> = crate::lint::run(src, &parsed.lexed.toks, &parsed.chunk, &options)
            .into_iter()
            .filter(|l| l.name == "private_access")
            .map(|l| l.message)
            .collect();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(
            hits[0].contains("`secret` is private to `Item`"),
            "{hits:?}"
        );
    }

    /// An optional boolean has three states, so `c == true` is the
    /// right thing to write.
    #[test]
    fn bool_comparison_stands_down_on_an_optional() {
        assert_eq!(
            names("local function tri(c: boolean?): boolean\n    return c == true\nend\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            names("local function two(c: boolean): boolean\n    return c == true\nend\n"),
            vec!["bool_comparison"]
        );

        // A field declared optional reads the same way, with or without
        // a default, and so does `boolean | nil` (LANG_BUGS 103).
        for field in ["wet: boolean? = nil", "wet: boolean?", "wet: boolean | nil"] {
            let src = format!(
                "struct Flight as\n    {field}\n    n: number\nend\n\nlocal function entered(flight: Flight, wet: boolean): boolean\n    return flight.wet == false and wet\nend\n\nprint(entered)\n"
            );
            assert_eq!(names(&src), Vec::<&str>::new(), "{field}");
        }

        // A plain boolean field still reports, and the `?` of the next
        // line's field is not its own.
        let plain = "struct Flight as\n    wet: boolean\n    seen: number?\nend\n\nlocal function dry(flight: Flight): boolean\n    return flight.wet == false\nend\n\nprint(dry)\n";
        assert_eq!(names(plain), vec!["bool_comparison"]);
    }

    /// A call on the left: the walk back stopped at the `(` of the call
    /// and quoted "`) == true` is `)`".
    /// The value of a lambda starts after the bar that closes its
    /// parameters. The report quoted the parameters with the value, and
    /// its `not` then stood in front of the lambda.
    #[test]
    fn bool_comparison_stays_in_the_value_of_a_lambda() {
        for (src, want) in [
            (
                "local f = |player: Player| allowed[player] == false\nprint(f)\n",
                "`allowed[player] == false` is `not allowed[player]` when",
            ),
            (
                "local t = { pick = |a, b| a.ok ~= true, n = 1 }\nprint(t)\n",
                "`a.ok ~= true` is `not a.ok` when",
            ),
            (
                "local f = || ready == true\nprint(f)\n",
                "`ready == true` is `ready` when",
            ),
            (
                "local v = xs |> first(_) == false\nprint(v)\n",
                "`xs |> first(_) == false` is `not xs |> first(_)` when",
            ),
        ] {
            let found: Vec<String> = lints(src)
                .into_iter()
                .filter(|l| l.name == "bool_comparison")
                .map(|l| l.message)
                .collect();
            assert_eq!(found.len(), 1, "{src}: {found:?}");
            assert!(found[0].starts_with(want), "{src}: {found:?}");
        }
    }

    #[test]
    fn bool_comparison_quotes_a_call_whole() {
        let got = lints("local ok = t.value(a, b) == true\n");

        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            got[0]
                .message
                .starts_with("`t.value(a, b) == true` is `t.value(a, b)`"),
            "{}",
            got[0].message
        );
    }

    /// The receiver decides which struct a member belongs to: a field
    /// named `coins` on an unrelated record is not the private `coins`
    /// of a struct nearby.
    #[test]
    fn private_access_reads_the_receiver() {
        let src = "struct Profile as\n    private coins: number\nend\n\nimpl Profile as\n    public function earn(self, n: number)\n        self.coins += n\n    end\nend\n\ntype Raw = { coins: number }\n\nlocal function load(raw: Raw, p: Profile)\n    p:earn(raw.coins)\nend\n\nreturn load\n";
        assert_eq!(names(src), Vec::<&str>::new());

        // A receiver the file does not type proves nothing.
        let bare = "struct Profile as\n    private coins: number\nend\n\nlocal p = make()\nprint(p.coins)\n";
        assert_eq!(names(bare), Vec::<&str>::new());

        // The struct's own name reaches a private static.
        let own = "struct Profile as\n    x: number\nend\n\nimpl Profile as\n    private function load(): number\n        return 1\n    end\nend\n\nprint(Profile.load())\n";
        assert_eq!(names(own), vec!["private_access"]);
    }

    /// The project lists the private members of every struct. The lint
    /// matched a member by its name alone, so `task.spawn` fired for a
    /// private `spawn`, and `:Start()` on a value of another type for a
    /// private `Start`.
    #[test]
    fn private_access_stays_quiet_on_a_receiver_of_another_type() {
        let privates = vec![(
            "Provider".to_string(),
            vec!["spawn".to_string(), "Start".to_string()],
        )];
        let run = |src: &str| -> Vec<String> {
            let Ok(parsed) =
                alloy_syntax::parse_lenient(src, alloy_syntax::parser::ParseOptions::default())
            else {
                panic!("the source does not lex");
            };
            let options = crate::EmitOptions {
                import_privates: privates.clone(),
                ..Default::default()
            };
            crate::lint::run(src, &parsed.lexed.toks, &parsed.chunk, &options)
                .into_iter()
                .filter(|l| l.name == "private_access")
                .map(|l| l.message)
                .collect()
        };
        assert_eq!(
            run("task.spawn(print, 'hi')\nnew Forge():Start()\nlocal f = make()\nf:Start()\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            run("local p: Provider = make()\np:spawn()\n"),
            vec!["`spawn` is private to `Provider`; only its impl reaches it"]
        );

        // One file: a public field of one struct is not the private
        // field of another struct with the same name.
        let src = "struct A as\n    x: number\nend\n\nstruct B as\n    private x: number\nend\n\nlocal a = new A { x = 1 }\nprint(a.x)\n";
        assert_eq!(names(src), Vec::<&str>::new());
    }

    /// `impl Zoo.Lion` is the struct's own impl: the owner of a private
    /// member is the member the path names, not the namespace. The lint
    /// read the first name after `impl` and fired inside the impl.
    #[test]
    fn private_access_reads_a_namespace_path_as_its_last_name() {
        let src = "namespace Zoo as\n    struct Lion as\n        read name: string\n        private roar_power: number = 10\n    end\nend\n\nimpl Zoo.Lion as\n    function roar(self): number\n        return self.roar_power\n    end\nend\nprint(Zoo)\n";
        assert_eq!(names(src), Vec::<&str>::new());

        // From outside the impl it still fires, and it names the struct.
        let outside =
            format!("{src}local l = new Zoo.Lion {{ name = \"Leo\" }}\nprint(l.roar_power)\n");
        let hits: Vec<String> = lints(&outside)
            .into_iter()
            .filter(|l| l.name == "private_access")
            .map(|l| l.message)
            .collect();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(
            hits[0].contains("`roar_power` is private to `Lion`"),
            "{hits:?}"
        );
    }

    /// A private field with a default need not be set, so a `new`
    /// outside the impl that names it reaches past the visibility.
    #[test]
    fn a_constructor_key_reads_the_visibility() {
        let src = "struct Vault as\n    owner: string\n    private code: number = 0\nend\n\nlocal v = new Vault { owner = \"ana\", code = 7 }\nprint(v)\n";
        assert_eq!(names(src), vec!["private_access"]);

        // A private field with no default has to be set at construction.
        let required = "struct Vault as\n    owner: string\n    private code: number\nend\n\nlocal v = new Vault { owner = \"ana\", code = 7 }\nprint(v)\n";
        assert_eq!(names(required), Vec::<&str>::new());

        // Inside the impl the field is the struct's own.
        let inside = "struct Vault as\n    owner: string\n    private code: number = 0\nend\n\nimpl Vault as\n    function new(owner: string): Vault\n        return new Vault { owner = owner, code = 1 }\n    end\nend\nprint(Vault)\n";
        assert_eq!(names(inside), Vec::<&str>::new());
    }

    /// `const` freezes the binding, not the value. The pedantic lint
    /// says so on a field write and an index write. A method call is
    /// not judged by its name: `push` here, or a `set` that returns a
    /// new value, may not write at all.
    #[test]
    fn a_write_into_a_const_value_fires() {
        let pedantic = |src: &str| -> Vec<&'static str> {
            lints(src)
                .iter()
                .map(|l| l.name)
                .filter(|n| *n == "const_mutation")
                .collect()
        };
        assert_eq!(
            pedantic("const LIMITS = { hp = 100 }\nLIMITS.hp = 1\nprint(LIMITS)\n"),
            vec!["const_mutation"]
        );
        assert_eq!(
            pedantic("const NAMES = [ \"ana\" ]\nNAMES:push(\"bo\")\nprint(NAMES)\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            pedantic(
                "struct Bag\n    n: number\nend\nimpl Bag\n    function set(self, v: number): Bag\n        return Bag { n = v }\n    end\nend\nconst b = Bag { n = 1 }\nprint(b:set(2))\n"
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            pedantic("const T = { a = 1 }\nT[\"a\"] = 2\nprint(T)\n"),
            vec!["const_mutation"]
        );
        // A read of a const is no write, and a plain local is not a const.
        assert_eq!(
            pedantic("const T = { a = 1 }\nprint(T.a)\nlocal u = { a = 1 }\nu.a = 2\nprint(u)\n"),
            Vec::<&str>::new()
        );
    }

    /// Luau reports `Box.value(b)` on a deprecated method and misses
    /// `b:value()`. The lint takes the method call when the file types
    /// the receiver, and a receiver of no known type stays quiet.
    #[test]
    fn a_method_call_of_a_deprecated_method_fires() {
        let src = "struct Box as\n    n: number\nend\nimpl Box as\n    @deprecated(\"use get\")\n    function value(self): number\n        return self.n\n    end\n    function get(self): number\n        return self.n\n    end\nend\nlocal b = new Box { n = 1 }\nprint(b:value(), b:get())\nlocal function show(x: Box, y)\n    print(x:value(), y:value())\nend\nshow(b, b)\n";
        let got: Vec<(usize, String)> = lints(src)
            .into_iter()
            .filter(|l| l.name == "deprecated_call")
            .map(|l| (src[..l.start as usize].matches('\n').count() + 1, l.message))
            .collect();
        assert_eq!(
            got,
            [
                (14, "`Box:value` is deprecated; use get".to_string()),
                (16, "`Box:value` is deprecated; use get".to_string()),
            ]
        );
    }

    /// A compound write into a field is a write into the value: the
    /// const draws `const_mutation`, and the local stays `local`. A
    /// `local` of the name in an inner block holds its own writes.
    /// `prefer_const` and `local_then_return` both rewrite one `local`.
    /// `--fix` took `const` first, and `local_then_return` then read
    /// nothing, so flux offered two rewrites and applied one.
    #[test]
    fn a_const_then_return_fires_so_both_rewrites_land() {
        let src = "local function total(): number\n    local x = math.random()\n    return x\nend\nprint(total())\n";
        let fixable = |text: &str| -> Vec<crate::lint::Lint> {
            crate::compile(text)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| matches!(l.name, "prefer_const" | "local_then_return"))
                .collect()
        };
        let offered = fixable(src).len();
        let mut text = src.to_string();
        let mut applied = 0;

        // The passes of `--fix`: each applies what does not overlap.
        for _ in 0..4 {
            let (next, n) = crate::lint::apply_fixes(&text, &fixable(&text));

            if n == 0 {
                break;
            }

            applied += n;
            text = next;
        }

        assert_eq!((offered, applied), (2, 2));
        assert!(text.contains("    return (math.random())\n"), "{text}");
    }

    #[test]
    fn a_compound_field_write_writes_into_the_value() {
        // The lines one lint fires on.
        let lines = |src: &str, lint: &str| -> Vec<usize> {
            crate::compile(src)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| l.name == lint)
                .map(|l| src[..l.start as usize].matches('\n').count() + 1)
                .collect()
        };
        assert_eq!(
            lines(
                "const W = { n = 0, s = \"\" }\nW.n += 1\nW[\"s\"] ..= \"x\"\nprint(W)\n",
                "const_mutation"
            ),
            [2, 3]
        );
        assert_eq!(
            lines("local u = { n = 0 }\nu.n += 1\nprint(u)\n", "prefer_const"),
            Vec::<usize>::new()
        );
        // The inner `z` takes the write, so the outer one is a const.
        assert_eq!(
            lines(
                "local z = 1\ndo\n    local z = 2\n    z = 3\n    print(z)\nend\nprint(z)\n",
                "prefer_const"
            ),
            [1]
        );
        // A `local` in one branch does not reach the other: the write
        // in the `else` keeps the outer `q` a local, and the inner `q`,
        // which nothing writes, takes `const`.
        assert_eq!(
            lines(
                "local q = 1\nif q then\n    local q = 2\n    print(q)\nelse\n    q = 3\nend\nprint(q)\n",
                "prefer_const"
            ),
            [3]
        );
    }

    /// `if not local t = f() then return end` binds `t` for the rest of
    /// the block. A write after the guard is a write to `t`: it kept
    /// `prefer_const` quiet only inside the `if`, and `const_mutation`
    /// never saw it.
    #[test]
    fn a_guard_binding_reaches_past_its_end() {
        let count = |src: &str, lint: &str| -> usize {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .filter(|l| l.name == lint)
                .count()
        };
        let guard = |word: &str, after: &str| -> String {
            format!(
                "local function f(): {{ n: number }}? return {{ n = 0 }} end\nlocal function run()\n    if not {word} t = f() then return end\n{after}    print(t)\nend\nrun()\n"
            )
        };

        // A field write after the guard keeps the `local`, and fires on a `const`.
        assert_eq!(count(&guard("local", "    t.n = 1\n"), "prefer_const"), 0);
        assert_eq!(count(&guard("const", "    t.n = 1\n"), "const_mutation"), 1);
        // A new value after the guard keeps the `local` too.
        assert_eq!(
            count(&guard("local", "    t = { n = 2 }\n"), "prefer_const"),
            0
        );
        // With no write, the `local` reads as a `const`, and the `const` is quiet.
        assert_eq!(count(&guard("local", ""), "prefer_const"), 1);
        assert_eq!(count(&guard("const", ""), "const_mutation"), 0);
        // A plain `if local` still binds inside the `if` alone: the write
        // after it reaches the outer `t`, which stays a `local`, and the
        // `if local` reads as a `const`, on line 3.
        let plain = "local function f(): { n: number }? return { n = 0 } end\nlocal t = { n = 0 }\nif local t = f() then\n    print(t)\nend\nt.n = 2\nprint(t)\n";
        let lines: Vec<usize> = crate::compile(plain)
            .unwrap()
            .lints
            .iter()
            .filter(|l| l.name == "prefer_const")
            .map(|l| plain[..l.start as usize].matches('\n').count() + 1)
            .collect();
        assert_eq!(lines, [3]);
    }

    /// A string with two holes, `{a}{b}`, ended the scope of the local
    /// that held it: the `}{` read as the close of the function. The
    /// field write below reached no binding, so `prefer_const` asked
    /// for a `const`, and `const_mutation` missed the write into one.
    #[test]
    fn a_string_with_two_holes_keeps_the_scope_around_it() {
        let count = |src: &str, lint: &str| -> usize {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .filter(|l| l.name == lint)
                .count()
        };
        let src = |word: &str| -> String {
            format!(
                "local function make(cx: number)\n    {word} t = {{ n = `{{cx}}{{cx}}` }}\n    t.n = 'x'\n    return t\nend\nprint(make(1))\n"
            )
        };

        assert_eq!(count(&src("local"), "prefer_const"), 0);
        assert_eq!(count(&src("const"), "const_mutation"), 1);
    }

    /// `run(function() a.x = 2 end)`: the write opens the body on the
    /// line of the header, after a `)`, which ended no statement. Both
    /// lints missed it; on two lines they saw it.
    #[test]
    fn a_write_in_a_one_line_function_is_a_statement() {
        let count = |src: &str, lint: &str| -> usize {
            crate::compile(src)
                .unwrap()
                .lints
                .iter()
                .filter(|l| l.name == lint)
                .count()
        };
        let src = |word: &str| -> String {
            format!(
                "local function run(f: () -> ())\n    f()\nend\n{word} a = {{ x = 1 }}\nrun(function() a.x = 2 end)\nprint(a)\n"
            )
        };

        assert_eq!(count(&src("local"), "prefer_const"), 0);
        assert_eq!(count(&src("const"), "const_mutation"), 1);
    }

    /// A bare `return` that shares its line goes with the spaces in front
    /// of it; one first on its line keeps the indent.
    #[test]
    fn a_return_on_a_shared_line_takes_one_run_of_spaces() {
        let head = "local function run(f: () -> ())\n    f()\nend\n";

        assert_eq!(
            fixed(&format!("{head}run(function() return end)\n")),
            format!("{head}run(function() end)\n")
        );
        assert_eq!(
            fixed("local function f()\n    return end\nf()\n"),
            "local function f()\n    end\nf()\n"
        );
    }

    /// `prefer_const` and `const_mutation` never disagree: once every
    /// `prefer_const` fix is in, no `const_mutation` fires.
    /// A macro that assigns its parameter assigns the caller's name:
    /// `$swap(x, y)` writes both. An intrinsic and a macro that only
    /// reads its argument write nothing.
    #[test]
    fn prefer_const_sees_a_macro_that_assigns_its_argument() {
        let src = "macro swap(a, b)\n    a, b = b, a\nend\nmacro show(a)\n    print(a)\nend\nlocal x = 1\nlocal y = 2\nlocal z = 3\n$swap(x, y)\n$show(z)\n$dbg(x)\nprint(x, y, z)\n";
        let lints: Vec<String> = crate::compile(src)
            .unwrap()
            .lints
            .into_iter()
            .filter(|l| l.name == "prefer_const")
            .map(|l| l.message)
            .collect();
        assert_eq!(
            lints,
            vec!["`z` is never assigned again; declare it `const`"]
        );

        // `alloy fmt` sees no imports: a macro it cannot find may assign.
        let fixes = crate::flux::prefer_const_fixes(
            "import { swap } from \"./m\"\nlocal x = 1\n$swap(x, x)\nprint(x)\n",
        );
        assert!(fixes.is_empty(), "{fixes:?}");
    }

    #[test]
    fn prefer_const_never_makes_a_const_mutation() {
        let f = "local function f(): { n: number }? return { n = 0 } end\n";
        for body in [
            "local t = {}\nt.n = 1\nprint(t)\n",
            "local t = {}\nt[\"k\"] = 1\nprint(t)\n",
            "local t = {}\nif not ready() then t.n = 1 end\nprint(t)\n",
            "local function run()\n    if not local t = f() then return end\n    t.n = 1\n    print(t)\nend\nrun()\n",
            "local function run()\n    if not local t = f(); local u = { n = 1 } then return end\n    u.n = 2\n    print(t, u)\nend\nrun()\n",
            "local t = {}\nt:push(1)\nprint(t)\n",
            "local b = { n = 1 }\nlocal function g() b.n = 2 end\ng()\nprint(b)\n",
        ] {
            let src = format!("{f}{body}");
            let lints = crate::compile(&src).unwrap().lints;
            let fixes: Vec<_> = lints
                .into_iter()
                .filter(|l| l.name == "prefer_const")
                .collect();
            let fixed = crate::lint::apply_fixes(&src, &fixes).0;
            let mutations: Vec<_> = crate::compile(&fixed)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| l.name == "const_mutation")
                .map(|l| l.message)
                .collect();
            assert!(mutations.is_empty(), "{fixed}\n{mutations:?}");
        }
    }

    /// A std writer method keeps a `local` a `local` in any expression:
    /// `bag:add(s)` did, but `local r = bag:add(s)` drew `prefer_const`.
    /// `const_mutation` judges no call, so a `const` with one is quiet.
    #[test]
    fn a_method_call_writes_into_the_value_in_any_expression() {
        let lines = |src: &str, lint: &str| -> Vec<usize> {
            crate::compile(src)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| l.name == lint)
                .map(|l| src[..l.start as usize].matches('\n').count() + 1)
                .collect()
        };
        let src = "local a = {}\na:push(1)\nlocal b = {}\nlocal r = b:push(2)\nlocal c = {}\nlocal n = c:len()\nprint(a, b, r, c, n, t.b:push(3))\n";
        assert_eq!(lines(src, "prefer_const"), [4, 5, 6]);
        assert_eq!(
            lines(
                "const B = {}\nlocal r = B:push(1)\nB:push(2)\nprint(r, B:len())\n",
                "const_mutation"
            ),
            Vec::<usize>::new()
        );
    }

    /// A `const` reaches only its own block. `const_mutation` read any
    /// later name of its text, so a write through a `local` or a
    /// parameter of that name in another function fired.
    #[test]
    fn a_const_does_not_reach_a_name_in_another_function() {
        let lines = |src: &str, lint: &str| -> Vec<usize> {
            crate::compile(src)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| l.name == lint)
                .map(|l| src[..l.start as usize].matches('\n').count() + 1)
                .collect()
        };
        let src = "local function read(): number\n    const held = { x = 1 }\n    held.x = 2\n    return held.x\nend\nlocal function write(): ()\n    local held = { x = 1 }\n    held.x = 3\n    print(held)\nend\nlocal function take(held: { x: number }): ()\n    held.x = 4\nend\nprint(read, write, take)\n";
        assert_eq!(lines(src, "const_mutation"), [3]);
        // The write in `write` keeps that `held` a `local`, and reaches no other.
        assert_eq!(lines(src, "prefer_const"), Vec::<usize>::new());
        // A top-level const reaches into a function that has no binding of the name.
        assert_eq!(
            lines(
                "const T = { n = 0 }\nlocal function bump(): ()\n    T.n += 1\nend\nprint(bump)\n",
                "const_mutation"
            ),
            [3]
        );
    }

    /// A field or an index among the targets of one assignment. The walk
    /// over the targets read names alone, so `best, box.goal = 1, 2`
    /// did not write `best`, and `prefer_const` asked for a `const`.
    #[test]
    fn a_multiple_assignment_with_a_field_writes_each_name() {
        let lines = |src: &str| -> Vec<usize> {
            crate::compile(src)
                .unwrap()
                .lints
                .into_iter()
                .filter(|l| l.name == "prefer_const")
                .map(|l| src[..l.start as usize].matches('\n').count() + 1)
                .collect()
        };

        for targets in [
            "best, box.goal",
            "box.goal, best",
            "box[1], best",
            "best, box[1]",
        ] {
            let src = format!(
                "local function f(box: {{ goal: number }})\n    local best = 0\n    {targets} = 1, 2\n    print(best)\nend\nprint(f)\n"
            );

            assert_eq!(lines(&src), Vec::<usize>::new(), "{src}");
        }

        // A call among the names is no list of targets.
        assert_eq!(lines("local x = 1\nprint(f(a), x)\nprint(x)\n"), [1]);
    }

    /// One name given a body twice: the second replaces the first, and
    /// the checker's `DuplicateFunction` gives way to this one.
    #[test]
    fn a_second_body_for_one_name_fires() {
        assert_eq!(
            names(
                "local function twice()\n    return 1\nend\n\nlocal function twice()\n    return 2\nend\nprint(twice())\n"
            ),
            vec!["duplicate_function"]
        );
        // Two impls may write one method name; the owner tells them apart.
        let two = "struct A as\n    x: number\nend\nstruct B as\n    x: number\nend\nimpl A as\n    function get(self): number\n        return self.x\n    end\nend\nimpl B as\n    function get(self): number\n        return self.x\n    end\nend\nprint(A, B)\n";
        assert_eq!(names(two), Vec::<&str>::new());
        // `@test` keeps both bodies in the build, so the pair still fires.
        // Only a `@cfg` pair stands apart.
        assert_eq!(
            names(
                "@test\nfunction name()\n    return 1\nend\n\nfunction name()\n    return 2\nend\n"
            ),
            vec!["duplicate_function"]
        );
        assert_eq!(
            names(
                "@cfg(debug)\nfunction name()\n    return 1\nend\n\n@cfg(not debug)\nfunction name()\n    return 2\nend\n"
            ),
            Vec::<&str>::new()
        );
        // A namespace holds its own scope, so the two names never meet.
        assert_eq!(
            names(
                "namespace A as\n    function name()\n        return 1\n    end\nend\n\nfunction name()\n    return 2\nend\n"
            ),
            Vec::<&str>::new()
        );
        // A local function in a method's body is local to that body. It
        // read as a second body of the method of its name.
        let local = "struct C as\n    n: number = 0\nend\nimpl C as\n    function run(self)\n        local function bump()\n            self:bump()\n        end\n        bump()\n    end\n    function bump(self)\n        self.n += 1\n    end\nend\nprint(C)\n";
        assert_eq!(names(local), Vec::<&str>::new());
        // Two bodies in one function body still fire.
        assert_eq!(
            names(
                "local function outer()\n    local function f()\n        return 1\n    end\n    local function f()\n        return 2\n    end\n    return f()\nend\nprint(outer())\n"
            ),
            vec!["duplicate_function"]
        );
    }

    /// An `if` expression in a `case` arm has no `end`; counting one
    /// closed the `impl` early and every later member read as private.
    #[test]
    fn an_if_expression_in_an_arm_keeps_the_impl_open() {
        let src = "enum C as\n    A(number)\n    B\nend\n\nstruct R as\n    private xs: number[]\nend\n\nimpl R as\n    public function viamatch(self, c: C): number\n        return match c with\n            case A(n) then if #self.xs > 0 then n else 0\n            case B then 0\n        end\n    end\n\n    public function stmt(self, c: C)\n        match c with\n            case A(n) then self.xs:push(n)\n            case B then print(\"b\")\n        end\n    end\nend\n\nreturn R\n";
        assert_eq!(names(src), Vec::<&str>::new());
    }

    /// The binding of a condition is not a statement. `if local r = f()`
    /// then `return r` read as one, and `--fix` wrote `if return f() then`.
    #[test]
    fn a_condition_binding_takes_no_return_rewrite() {
        for head in [
            "if local r = f() then",
            "if const r = t[1] then",
            "while local r = f() do",
            "if not local q = f() then\n        return 0\n    elseif local r = f() then",
            "if local a = f(); local r = g(a) then",
        ] {
            let src = format!("local function use()\n    {head}\n        return r\n    end\nend\n");
            assert!(!names(&src).contains(&"local_then_return"), "{src}");
        }
        // A plain `local` after a condition still takes it.
        assert_eq!(
            fixed("if ok then\n    local r = f()\n    return r\nend\n"),
            "if ok then\n    return (f())\nend\n"
        );

        // Two statements on one line: `{}` ends the first, and the name
        // after it opens the second. The rewrite once took both as the
        // value, `return ({} table.insert(out, 1))`.
        for line in [
            "const out = {} table.insert(out, 1)",
            "local out = f() print(out)",
            "local out = 1 if ok then out = 2 end",
            "local out = \"s\" print(out)",
        ] {
            let src = format!("local function g()\n    {line}\n    return out\nend\n");
            assert!(!names(&src).contains(&"local_then_return"), "{src}");
        }

        // A word operator goes on with the value: it is one statement.
        assert_eq!(
            fixed("local function g()\n    local out = a and b\n    return out\nend\n"),
            "local function g()\n    return a and b\nend\n"
        );
    }

    /// A rewrite that breaks the parse does not land, and one beside it
    /// that keeps the parse still does.
    #[test]
    fn a_fix_that_breaks_the_parse_is_refused() {
        let src = "local a = 1\nif a then\n    print(a)\nend\n";
        let fix = |from: &str, to: &str| {
            let at = src.find(from).unwrap() as u32;

            crate::Lint {
                name: "test",
                start: at,
                end: at,
                message: String::new(),
                fix: Some(crate::lint::Fix::new(src, at, at + from.len() as u32, to)),
            }
        };
        let (text, n) = apply_fixes(
            src,
            &[
                fix("if a then", "if return a then"),
                fix("local a", "const a"),
            ],
        );
        assert_eq!(
            (text.as_str(), n),
            ("const a = 1\nif a then\n    print(a)\nend\n", 1)
        );
    }

    #[test]
    fn a_numeric_loop_over_a_table_becomes_generic() {
        assert_eq!(
            fixed("for i = 1, #t do\n    local v = t[i]\n    print(v)\nend\n"),
            "for _, v in t do\n    print(v)\nend\n"
        );
        // A body that reads the index keeps its name.
        assert_eq!(
            fixed("for i = 1, #t do\n    local v = t[i]\n    print(i, v)\nend\n"),
            "for i, v in t do\n    print(i, v)\nend\n"
        );
    }

    /// The declaration that a name reads gives its type. A parameter
    /// `ring: buffer` once made a later `local ring` with no annotation
    /// never nil. The checker still typed it `buffer?`, so neither form
    /// of the call passed.
    #[test]
    fn an_assert_reads_the_binding_in_scope() {
        let src = "local function fill(ring: buffer) -> ()\n    print(ring)\nend\n\nlocal function draw(t: { ring: buffer? }) -> ()\n    local ring = t.ring\n\n    if ring == nil then\n        ring = buffer.create(4)\n    end\n\n    fill(ring!)\nend\n\ndraw({})\n";
        assert!(!names(src).contains(&"needless_assert"), "{src}");

        // An optional outside, and a parameter with no `?` inside.
        let src = "local ring: buffer? = nil\n\nlocal function fill(ring: buffer) -> ()\n    print(ring!)\nend\n\nfill(ring!)\n";
        assert_eq!(names(src), vec!["needless_assert"]);
    }

    /// The `:` of a ternary ends its first branch. It once read as a
    /// method call, so `c ? a : a` drew nothing. The second `?` of `??`
    /// opens no ternary.
    #[test]
    fn a_ternary_reads_its_own_colon() {
        for src in [
            "local x = c ? a : a\nprint(x)\n",
            "local x = c ? a.b : a.b\nprint(x)\n",
        ] {
            assert_eq!(names(src), vec!["identical_branches"], "{src}");
        }

        for src in [
            "local x = c ? a ?? b : b\nprint(x)\n",
            "local x = c ? f(b) ?? b : b\nprint(x)\n",
        ] {
            assert!(!names(src).contains(&"identical_branches"), "{src}");
        }
    }

    /// A ternary's `:` before a name lexes as the `:` of a method call.
    /// `open ? not solid(t) : t == want` once read as
    /// `not (solid(t):t) == want`, and `--fix` inverted both branches.
    #[test]
    fn a_not_in_a_ternary_branch_is_not_misplaced() {
        let src = "export function right(open: boolean, solid: (number) -> boolean, tile: number, want: number) -> boolean\n    return open ? not solid(tile) : tile == want\nend\n";
        assert!(!names(src).contains(&"misplaced_not"), "{src}");
        assert_eq!(fixed(src), src);

        // A `not` before a comparison inside a branch still fires, and
        // the rewrite stops at the branch.
        assert_eq!(
            fixed("local x = c ? not a == b : d\nprint(x)\n"),
            "local x = c ? a ~= b : d\nprint(x)\n"
        );
        assert_eq!(
            fixed("local x = c ? d : not a == b\nprint(x)\n"),
            "local x = c ? d : a ~= b\nprint(x)\n"
        );
        // A method call keeps its `:`.
        assert_eq!(
            fixed("if not a:m() == b then end\n"),
            "if a:m() ~= b then end\n"
        );
    }

    /// The else branch of a ternary runs to the end of the value. The
    /// lint once stopped at the first operand, so `c ? 1 : 1 - x` read
    /// as two equal branches.
    #[test]
    fn a_ternary_compares_whole_branches() {
        for src in [
            "local x = c ? 1 : 1 - y\nprint(x)\n",
            "t.a = s ? 1 : 1 - g.y * k\n",
            "local x = c ? a : a .. b\nprint(x)\n",
            "local x = c ? 1 : 1\n    + y\nprint(x)\n",
        ] {
            assert!(!names(src).contains(&"identical_branches"), "{src}");
        }

        for src in [
            "local x = c ? 1 : 1\nprint(x)\n",
            "print(c ? 1 : 1)\n",
            "local x = c ? 1 : 1 print(x)\n",
        ] {
            assert_eq!(names(src), vec!["identical_branches"], "{src}");
        }
    }

    /// `fmt` breaks a long ternary over lines with `?` and `:` first.
    /// The line break once ended the `return`, so the rewrite dropped
    /// the ternary.
    #[test]
    fn a_return_over_lines_takes_no_local_rewrite() {
        let src = "export function label(read: () -> { n: number }?) -> string\n    const bar = read()\n\n    return bar\n        ? string.format('%d', bar.n)\n        : ''\nend\n";
        assert!(!names(src).contains(&"local_then_return"), "{src}");

        let src = "local function g()\n    local out = a\n    return out\n        or b\nend\n";
        assert!(!names(src).contains(&"local_then_return"), "{src}");

        assert_eq!(
            fixed("local function g()\n    const bar = f()\n    return bar\nend\n"),
            "local function g()\n    return (f())\nend\n"
        );
    }

    /// `fmt` lays a long `x = x or { ... }` out with `or` first on the
    /// next line. The line break once ended the value at `x`.
    #[test]
    fn an_assignment_over_lines_is_not_to_itself() {
        let src = "export const held: { [string]: { number } } = {}\n\nexport function fill() -> ()\n    held.list = held.list\n        or {\n            1,\n            2,\n        }\nend\n";
        assert!(!names(src).contains(&"self_assignment"), "{src}");
        assert!(!names("x = x\n    .. y\n").contains(&"self_assignment"));

        // A field of a table is no assignment.
        assert_eq!(
            names("local cx = 1\nprint({\n    cx = cx,\n    cy = 2,\n})\nprint({ cx = cx })\n"),
            Vec::<&str>::new()
        );

        assert_eq!(names("x = x\nprint(x)\n"), vec!["self_assignment"]);
        assert_eq!(names("x = x print(x)\n"), vec!["self_assignment"]);
        assert_eq!(
            names("if c then\n    a.b = a.b\nend\n"),
            vec!["self_assignment"]
        );
    }
}
