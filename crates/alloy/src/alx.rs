//! `.alx`: markup lowered by luaux, then the Alloy desugar.
//!
//! luaux runs first and is text-local: it replaces each markup region with
//! calls and passes every other byte through, so Alloy syntax outside and
//! inside `{ }` holes reaches the desugar unchanged. Every element lands
//! on its source line, so the line count holds across both passes.

use std::collections::HashSet;

use alloy_syntax::lexer::TokKind;

use crate::render::{Edit, SpanMap, apply_edits};
use crate::{CompileError, Diagnostic, EmitOptions, Output};

/// The lint name of luaux's one warning, as `[lint.rules]` writes it.
pub const STATIC_CONDITIONAL_CHILD: &str = "alx.static_conditional_child";

/// One `.alx` compile: the Alloy output of the lowered text, plus the
/// text itself for a caller that maps positions.
pub struct AlxOutput {
    pub output: Output,
    /// The lowered Alloy source luaux produced.
    pub lowered: String,
}

/// Compiles `.alx` source with a luaux config, usually from `luaux.toml`.
///
/// Markup errors and Alloy diagnostics both land in `output.diagnostics`
/// with offsets into the `.alx` source. An Alloy diagnostic keeps its line
/// and clamps its column, because the lowered line may be longer.
pub fn compile_alx(
    src: &str,
    options: &EmitOptions,
    config: luaux::Config,
) -> Result<AlxOutput, CompileError> {
    let spans = luaux::compile::markup_spans(src).map_err(|e| CompileError {
        offset: e.offset,
        message: markup_message(&e.message, None),
    })?;
    let blanked = luaux::resolve::blank_luaux_regions(src, &spans);
    let bound = bound_names(&blanked);
    // A reactive library takes a source where a property wants a value,
    // so only a plain lowering types a Roblox tag's attributes.
    let plain = config.interpolate == luaux::config::Interpolate::Plain;
    let (problems, typed) = component_props_problems(src, &bound, plain, options.new_solver);

    let compiled = match config.backend {
        luaux::config::BackendKind::Table => {
            luaux::compile::compile_recovering(src, &luaux::Table, config)
        }

        luaux::config::BackendKind::Element => {
            luaux::compile::compile_recovering(src, &luaux::Element, config)
        }
    }
    .map_err(|e| CompileError {
        // luaux reports a scope error against the whole file; the first
        // tag is the place the reader can act on.
        offset: if e.offset == 0 {
            spans.first().map_or(0, |(at, _)| *at)
        } else {
            e.offset
        },
        message: markup_message(&e.message, e.help.as_deref()),
    })?;

    let lowering = lowering_map(src, &compiled);
    let preamble = compiled.preamble;
    let lowered = compiled.output;
    // A function that returns markup, or that a tag names, is a
    // component, which `[lint.naming] component` styles.
    let mut options = options.clone();
    options.markup = crate::naming::Markup::of(src, &compiled.regions);
    // The text an ingot wrote, as bytes of the lowered text.
    options.generated = options
        .generated
        .iter()
        .flat_map(|&(a, b)| lowering.copied_from(a, b))
        .collect();
    // A lone `{expr}` that the markup gives as `Text` is a string or a
    // number, or a binding of one, as `Text={expr}` is. A hole that held
    // markup of its own has no copied bytes to map, and goes unchecked.
    let text = bindable("string | number", options.new_solver);
    let holes = compiled.text_holes.iter().filter_map(|&(open, close)| {
        let inner = src.get(open + 1..close.checked_sub(1)?)?;
        let start = open + 1 + inner.len() - inner.trim_start().len();
        let end = open + 1 + inner.trim_end().len();

        (start < end).then(|| (start, end, text.clone()))
    });
    // An attribute value the walk typed, as bytes of the lowered text.
    options.attribute_types = typed
        .into_iter()
        .chain(holes)
        .filter_map(|(start, end, ty)| {
            Some((
                lowering.to_output(start as u32)?,
                lowering.to_output(end as u32 - 1)? + 1,
                ty,
            ))
        })
        .collect();

    let mut output = crate::compile_with(&lowered, &options)?;
    let back = |offset: u32| lowering.to_source(offset);

    // The lowering prepends its helpers in front of the file. They are
    // the emit's text, not the author's, so a lint inside them has
    // nothing the reader can act on, and its rewrite would land on the
    // first line of the source.
    if let Some((at, len)) = preamble {
        let end = (at + len) as u32;
        output
            .lints
            .retain(|l| l.start >= end || l.start < at as u32);
    }

    for d in &mut output.diagnostics {
        d.start = back(d.start);
        d.end = back(d.end);
    }

    // A lint message may quote the lowered text. Where it quotes a
    // markup region, the reader sees the markup they wrote instead.
    for l in &mut output.lints {
        for r in &compiled.regions {
            let written = &lowered[r.out_start..r.out_end];

            if l.message.contains(written) {
                let own = src[r.src_start..r.src_end]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                l.message = l.message.replace(written, &own);
            }
        }
    }

    // A lint inside markup reads the calls the markup lowered to. A tag
    // hands its component the props table, so a component with no
    // parameters is no wrong call. A lint that still quotes code the
    // author never wrote, `create(Menu, {})`, describes the lowering,
    // and its rewrite would write that code into the file; the markup's
    // own lints cover the shape.
    let in_markup = |at: u32| {
        compiled
            .regions
            .iter()
            .any(|r| r.out_start <= at as usize && (at as usize) < r.out_end)
    };
    let written: String = src.split_whitespace().collect::<Vec<_>>().join(" ");
    // A rewrite over bytes the author wrote is about the author's code,
    // even when its message quotes the new form: `UDim2.new` in
    // `Size={UDim2.new(1, 0)}` is copied from the source, and
    // `new UDim2` lands there.
    let authored = |l: &crate::lint::Lint| {
        let mut back = [l.clone()];
        crate::lint::to_source(&mut back, src, &lowering);

        back[0].fix.is_some()
            && l.fix
                .iter()
                .flat_map(|f| f.edits())
                .all(|e| !lowering.is_generated(e.start))
    };

    output.lints.retain(|l| {
        if !in_markup(l.start) || authored(l) {
            return true;
        }

        l.name != "argument_count"
            && l.message.split('`').skip(1).step_by(2).all(|quoted| {
                written.contains(&quoted.split_whitespace().collect::<Vec<_>>().join(" "))
            })
    });

    // A rewrite carries a range of its own, and the lowering moves
    // every byte after the first tag. Without this the rewrite lands at
    // the wrong offset and writes over the author's code.
    crate::lint::to_source(&mut output.lints, src, &lowering);

    // A markup error can drop the code it covers from the lowering, as
    // `Text={pad(x)}` beside text between the tags. A name that only this
    // code reads is not unused: the error is the fix, not the import.
    let dropped: Vec<&str> = compiled
        .errors
        .iter()
        .filter_map(|e| src.get(e.offset..e.offset + e.length))
        .collect();

    output.lints.retain(|l| {
        !matches!(
            l.name,
            "unused_import" | "unused_variable" | "unused_function"
        ) || !l.message.split('`').nth(1).is_some_and(|name| {
            dropped
                .iter()
                .any(|code| whole_word_from(code, name, 0).is_some())
        })
    });

    for e in compiled.errors {
        output.diagnostics.push(Diagnostic {
            start: e.offset as u32,
            end: (e.offset + e.length) as u32,
            message: markup_message(&e.message, e.help.as_deref()),
        });
    }

    output.diagnostics.extend(problems);
    output
        .diagnostics
        .extend(class_tag_problems(src, &blanked, options.target.platform));

    for d in struct_props_problems(&blanked, &spans, &options) {
        output.diagnostics.push(d);
    }

    // luaux warns only for a warn-level markup lint; `deny` comes back as
    // an error above. A diagnostic is an error and fails the build, so the
    // warning goes out as a lint, which the `[lint]` table levels.
    for w in compiled.warnings {
        output.lints.push(crate::lint::Lint {
            name: STATIC_CONDITIONAL_CHILD,
            start: w.offset as u32,
            end: (w.offset + w.length) as u32,
            message: markup_message(&w.message, w.help.as_deref())
                .trim_start_matches("markup: ")
                .to_string(),
            fix: None,
        });
    }

    output.lints.sort_by_key(|l| (l.start, l.name));
    output.diagnostics.sort_by_key(|d| d.start);

    // With the lowering in front of it the map speaks the author's own
    // text, the way it does for a `.aly`; every reader crosses one map.
    output.map = lowering.compose(&output.map);
    output.lowered = Some(lowered.clone());

    Ok(AlxOutput { output, lowered })
}

/// A component whose props parameter names a struct. A tag's attributes
/// lower to a plain table and a struct is nominal, so no tag satisfies
/// the parameter, whatever it writes. The report sits on the declaration,
/// which is the place to change.
///
/// `blanked` is the source with the markup regions blanked, so it parses
/// as Alloy and every offset is still the author's own.
fn struct_props_problems(
    blanked: &str,
    spans: &[(usize, usize)],
    options: &EmitOptions,
) -> Vec<Diagnostic> {
    use alloy_syntax::ast::Stmt;

    let Ok(parsed) = alloy_syntax::parse_lenient(blanked, Default::default()) else {
        return Vec::new();
    };
    let toks = &parsed.lexed.toks;
    let text = |span: alloy_syntax::ast::TokSpan| span.text_or_empty(blanked, toks);
    let bytes = |span: alloy_syntax::ast::TokSpan| {
        let last = (span.end as usize)
            .saturating_sub(1)
            .max(span.start as usize);

        match (toks.get(span.start as usize), toks.get(last)) {
            (Some(first), Some(last)) => Some((first.start as usize, last.end as usize)),

            _ => None,
        }
    };
    // A struct this file declares, or one a module it imports declares.
    let declares_struct = |name: &str| {
        crate::declarations::shapes(blanked)
            .iter()
            .any(|s| matches!(s, crate::declarations::Shape::Struct { .. }) && s.name() == name)
            || options.import_struct_fields.iter().any(|(n, _)| n == name)
    };
    let mut out = Vec::new();

    for stmt in &parsed.chunk.block.stmts {
        let (name, body, span) = match stmt {
            Stmt::Function(f) if f.path.len() == 1 => (f.path[0], &f.body, f.span),

            Stmt::LocalFunction(f) => (f.name, &f.body, f.span),

            _ => continue,
        };

        // A component is a function a tag names, so its name starts with
        // a capital, and its body builds markup.
        if !text(name).starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }

        let Some(ty) = body.params.first().and_then(|p| p.ty) else {
            continue;
        };
        let props = text(ty).trim().trim_start_matches(':').trim().to_string();

        if !declares_struct(&props) {
            continue;
        }

        let (Some((from, to)), Some((at, end))) = (bytes(span), bytes(ty)) else {
            continue;
        };

        if !spans.iter().any(|(start, _)| (from..to).contains(start)) {
            continue;
        }

        out.push(Diagnostic {
            start: at as u32,
            end: end as u32,
            message: format!(
                "markup: a component's props are a plain table; declare `{props}` as a `type` or an `interface`, not a `struct`"
            ),
        });
    }

    out
}

/// Whether a markup diagnostic is one of the attribute checks. The
/// lowering runs past these, so the emit is the same either way and a
/// checker report elsewhere on the line still stands.
pub fn is_attribute_check(message: &str) -> bool {
    message.starts_with("markup: prop ")
        || message.starts_with("markup: property ")
        || message.contains(" has no prop named ")
        || message.contains("` is an event of ")
        || (message.starts_with("markup: `<") && message.contains("` leaves "))
}

/// One prop a component declares.
struct Prop {
    name: String,
    ty: String,
    optional: bool,
}

/// The props a tag may set without its class or its component
/// declaring them. React reads `key` itself and it never reaches the
/// component; `ClassName` is the utility list a styling ingot reads and
/// rewrites into properties before the tag is built.
pub const FREE_PROPS: &[&str] = &["key", "ClassName"];

/// The source bytes of an attribute value and the Luau type it must
/// have, for the check artifact.
type Typed = (usize, usize, String);

/// The attributes of every component tag, against the props the
/// component declares: a prop it does not take, a required prop the tag
/// leaves out, and a literal of the wrong type. The second list holds
/// each other value a declared type covers, for the check artifact. With
/// `plain` false, a Roblox tag adds nothing to it. `new_solver` says
/// which Luau solver reads the check artifact, see `bindable`.
fn component_props_problems(
    src: &str,
    bound: &HashSet<String>,
    plain: bool,
    new_solver: bool,
) -> (Vec<Diagnostic>, Vec<Typed>) {
    let Ok(spans) = luaux::compile::markup_spans(src) else {
        return (Vec::new(), Vec::new());
    };
    let mut out = Vec::new();
    let mut typed = Vec::new();

    for (start, _) in spans {
        let Ok((node, _)) = luaux::markup::parse_node(src, start) else {
            continue;
        };
        each_element(&node, src, &mut |e| {
            check_element(e, src, bound, plain, new_solver, &mut out, &mut typed);
        });
    }

    out.sort_by_key(|d| d.start);
    out.dedup_by(|a, b| a.start == b.start && a.message == b.message);
    typed.sort();
    typed.dedup();

    (out, typed)
}

/// Calls `f` for each element under a node, the tags inside its holes
/// included.
fn each_element(node: &luaux::markup::Node, src: &str, f: &mut dyn FnMut(&luaux::markup::Element)) {
    use luaux::markup::{Child, Node};

    let children = match node {
        Node::Element(e) => {
            f(e);
            &e.children
        }

        Node::Fragment(f) => &f.children,
    };

    for child in children {
        match child {
            Child::Node(n) => each_element(n, src, f),

            // A tag inside a hole is one expression to the markup
            // parser, so its own region is parsed from the text.
            Child::Expression { span, .. } => {
                let mut at = span.start;

                while let Some(lt) = src.get(at..span.end).and_then(|t| t.find('<')) {
                    at += lt;

                    match luaux::markup::parse_node(src, at) {
                        Ok((inner, next)) => {
                            each_element(&inner, src, f);
                            at = next.max(at + 1);
                        }

                        Err(_) => at += 1,
                    }
                }
            }

            _ => {}
        }
    }
}

/// Each tag that names a Roblox class, off Roblox: a `TargetError` on
/// the name. `blanked` is the source with the markup blanked. It says
/// which code a `@cfg` drops on the platform, and a tag there is not
/// reported.
fn class_tag_problems(
    src: &str,
    blanked: &str,
    platform: crate::config::Platform,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    if platform.is_roblox() {
        return out;
    }

    let dropped = crate::platform::dropped(blanked, platform);

    for (start, _) in luaux::compile::markup_spans(src).unwrap_or_default() {
        let Ok((node, _)) = luaux::markup::parse_node(src, start) else {
            continue;
        };

        each_element(&node, src, &mut |e| {
            let name = e.name.as_written();
            // The name follows the `<` of the tag.
            let at = e.span.start + 1;

            if luaux::roblox::is_class(&name)
                && !dropped.iter().any(|(a, b)| (*a..*b).contains(&at))
            {
                out.push(Diagnostic {
                    start: at as u32,
                    end: (at + name.len()) as u32,
                    message: crate::platform::message(&format!("<{name}>"), platform),
                });
            }
        });
    }

    out
}

fn check_element(
    element: &luaux::markup::Element,
    src: &str,
    bound: &HashSet<String>,
    plain: bool,
    new_solver: bool,
    out: &mut Vec<Diagnostic>,
    typed: &mut Vec<Typed>,
) {
    use luaux::markup::{Attribute, AttributeValue};

    let name = element.name.as_written();

    if luaux::roblox::is_class(&name) {
        check_intrinsic(element, &name, src, plain.then_some(typed), new_solver, out);

        return;
    }

    if !bound.contains(&name) {
        return;
    }

    let Some(props) = component_props(src, &name) else {
        return;
    };
    let mut set: Vec<String> = Vec::new();
    let mut spread = false;

    for attribute in &element.attributes {
        let (attr, span, value) = match attribute {
            Attribute::Named { name, span, value } => (name.clone(), *span, Some(value)),

            Attribute::Inferred { expression, span } => {
                let last = expression.rsplit('.').next().unwrap_or(expression).trim();

                if last.is_empty() || !last.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }

                (last.to_string(), *span, None)
            }

            Attribute::Spread { .. } => {
                spread = true;
                continue;
            }
        };
        set.push(attr.clone());

        if FREE_PROPS.contains(&attr.as_str()) {
            continue;
        }

        let Some(prop) = props.iter().find(|p| p.name == attr) else {
            let names: Vec<&str> = props.iter().map(|p| p.name.as_str()).collect();
            let message = match nearest(&attr, &names) {
                Some(m) => format!("markup: {name} has no prop named {attr} (did you mean {m}?)"),

                None => format!("markup: {name} has no prop named {attr}"),
            };
            out.push(Diagnostic {
                start: span.start as u32,
                end: (span.start + attr.len()) as u32,
                message,
            });
            continue;
        };

        let literal = value.and_then(literal_type);
        let want = prop.ty.trim().trim_end_matches('?');
        let primitive = matches!(want, "string" | "number" | "boolean");

        // A literal against a primitive is the text check's report. The
        // checker types every other value, `item={5}` against `Item` too.
        if !(literal.is_some() && primitive)
            && !matches!(value, Some(AttributeValue::Boolean))
            && let Some(ty) = prop_type(prop)
            && let Some(bytes) = value_bytes(src, span)
        {
            typed.push((bytes.0, bytes.1, ty));
        }

        let Some(got) = literal else {
            continue;
        };

        if primitive && want != got {
            out.push(Diagnostic {
                start: span.start as u32,
                end: (span.start + attr.len()) as u32,
                message: format!(
                    "markup: prop {attr} of {name} is {}, not {got}",
                    prop.ty.trim()
                ),
            });
        }
    }

    if spread {
        return;
    }

    let missing: Vec<&str> = props
        .iter()
        .filter(|p| !p.optional && !set.contains(&p.name))
        .map(|p| p.name.as_str())
        .collect();

    if !missing.is_empty() {
        let tag = element.span.start + 1;
        out.push(Diagnostic {
            start: tag as u32,
            end: (tag + name.len()) as u32,
            message: format!(
                "markup: `<{name}>` leaves {} unset",
                crate::desugar::list_names(&missing)
            ),
        });
    }
}

/// A value of type `want`, or a React binding of one, for the check
/// artifact. React reads a binding through `getValue`. The new solver
/// takes an `any` parameter as a hidden error, so `(any) -> T` passed a
/// binding of any `T`. It checks a read-only `(never) -> T` in full. The
/// old solver rejects `read`, and checks `(any) -> T` in full.
fn bindable(want: &str, new_solver: bool) -> String {
    match new_solver {
        true => format!("{want} | {{ read getValue: (never) -> ({want}) }}"),

        false => format!("{want} | {{ getValue: (any) -> ({want}) }}"),
    }
}

/// A property type as Luau code names it. The class list writes an
/// enum as `EnumSortOrder`, and a script names it `Enum.SortOrder`. A
/// string-backed type is a `string`. `None` for a type the Roblox
/// definitions do not declare, so its value goes unchecked.
fn luau_property_type(ty: &str) -> Option<String> {
    match ty {
        "BinaryString" | "ContentId" | "ProtectedString" => Some("string".to_string()),

        "QDir" | "QFont" | "UniqueId" | "EnumLanguage" | "EnumSolidPrimitiveType" => None,

        _ => Some(
            match ty
                .strip_prefix("Enum")
                .filter(|r| r.starts_with(char::is_uppercase))
            {
                Some(rest) => format!("Enum.{rest}"),

                None => ty.to_string(),
            },
        ),
    }
}

/// A Roblox tag's attributes against the class: a literal where the
/// property takes another type, and a literal on an event, which takes
/// a function. A property the class does not have is luaux's report.
/// Each other value of a typed property goes to `typed`, when given.
fn check_intrinsic(
    element: &luaux::markup::Element,
    class: &str,
    src: &str,
    mut typed: Option<&mut Vec<Typed>>,
    new_solver: bool,
    out: &mut Vec<Diagnostic>,
) {
    use luaux::markup::{Attribute, AttributeValue};

    for attribute in &element.attributes {
        let Attribute::Named { name, span, value } = attribute else {
            continue;
        };
        if FREE_PROPS.contains(&name.as_str()) {
            continue;
        }

        let Some(got) = literal_type(value) else {
            // A nil field of the props table leaves the property unset,
            // so the value may be nil too: `if on then red else nil`.
            // React takes a binding where a property wants a value.
            if let (Some(typed), AttributeValue::Expression(_)) = (typed.as_mut(), value)
                && !luaux::roblox::is_event(class, name)
                && let Some(want) =
                    crate::roblox_props::property_type(class, name).and_then(luau_property_type)
                && let Some((start, end)) = value_bytes(src, *span)
            {
                typed.push((start, end, format!("({})?", bindable(&want, new_solver))));
            }

            continue;
        };
        let report = |out: &mut Vec<Diagnostic>, message: String| {
            out.push(Diagnostic {
                start: span.start as u32,
                end: (span.start + name.len()) as u32,
                message,
            });
        };

        if luaux::roblox::is_event(class, name) {
            report(
                out,
                format!(
                    "markup: `{name}` is an event of {class}; it takes a function, not a {got}"
                ),
            );

            continue;
        }

        let Some(want) = crate::roblox_props::property_type(class, name) else {
            continue;
        };

        // A ContentId is a string in Luau: `Image="rbxassetid://1"`.
        if want != got && !(want == "ContentId" && got == "string") {
            report(
                out,
                format!(
                    "markup: property {name} of {class} is {}, not {got}",
                    readable_type(want)
                ),
            );
        }
    }
}

/// The source bytes of an attribute's value: the expression between its
/// braces, or its quoted text. `None` for a bare attribute.
fn value_bytes(src: &str, span: luaux::markup::Span) -> Option<(usize, usize)> {
    let text = src.get(span.start..span.end)?;
    let after = text.find('=')? + 1;
    let value = text[after..].trim();
    let mut at = span.start + after + (text[after..].len() - text[after..].trim_start().len());
    let value = match value.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
        Some(inner) => {
            at += 1 + inner.len() - inner.trim_start().len();
            inner.trim()
        }

        None => value,
    };

    (!value.is_empty()).then_some((at, at + value.len()))
}

/// The type a prop's value must have, on one line, since the check
/// artifact writes it into the line of the tag. A comment in the type
/// would end that line, so such a type is left out.
fn prop_type(prop: &Prop) -> Option<String> {
    let ty = prop.ty.split_whitespace().collect::<Vec<_>>().join(" ");

    if ty.is_empty() || ty.contains("--") {
        return None;
    }

    match prop.optional && !ty.ends_with('?') {
        true => Some(format!("({ty})?")),

        false => Some(ty),
    }
}

/// A Roblox type as the source writes it: the dump spells an enum
/// `EnumFont`, and the reader writes `Enum.Font`.
fn readable_type(name: &str) -> String {
    match name.strip_prefix("Enum") {
        Some(rest) if rest.starts_with(char::is_uppercase) => format!("Enum.{rest}"),

        _ => name.to_string(),
    }
}

/// The nearest name within an edit distance of two.
fn nearest(word: &str, names: &[&str]) -> Option<String> {
    names
        .iter()
        .map(|n| (edit_distance(n, word), *n))
        .filter(|(d, _)| *d <= 2)
        .min()
        .map(|(_, n)| n.to_string())
}

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();

    for (i, ca) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;

        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let next = (row[j] + 1).min(row[j + 1] + 1).min(previous + cost);
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }

    row[b.len()]
}

/// The type of an attribute value the reader can name without the
/// checker: a literal. Anything else is `None`.
fn literal_type(value: &luaux::markup::AttributeValue) -> Option<&'static str> {
    use luaux::markup::AttributeValue;

    let text = match value {
        AttributeValue::StringLiteral(_) => return Some("string"),

        AttributeValue::Boolean => return Some("boolean"),

        AttributeValue::Expression(e) => e.trim(),
    };

    // One literal token, read by the lexer: `"a" == b` starts with a
    // quote and is a comparison, and `inf` parses as a number and is a
    // name.
    let toks = alloy_syntax::lexer::lex(text).ok()?.toks;

    if let [minus, number] = &toks[..]
        && minus.text(text) == "-"
    {
        return (number.kind == TokKind::Number).then_some("number");
    }

    match &toks[..] {
        [t] => match t.kind {
            TokKind::Str { .. } | TokKind::InterpStr => Some("string"),

            TokKind::Number => Some("number"),

            TokKind::Ident if matches!(t.text(text), "true" | "false") => Some("boolean"),

            _ => None,
        },

        // An interpolated string with holes, when its tail ends the text.
        [head, .., tail] if head.kind == TokKind::InterpHead => {
            let mut depth = 0i32;

            for t in &toks {
                match t.kind {
                    TokKind::InterpHead => depth += 1,

                    TokKind::InterpTail => depth -= 1,

                    _ => {}
                }

                if depth == 0 && !std::ptr::eq(t, tail) {
                    return None;
                }
            }

            Some("string")
        }

        _ => None,
    }
}

/// The props a component declares, from the record its parameter names.
/// `None` when the file does not declare the component, or it writes no
/// parameter type: there is then nothing to check against.
fn component_props(src: &str, name: &str) -> Option<Vec<Prop>> {
    let at = src.find(&format!("function {name}("))?;
    let rest = &src[at..];
    let open = rest.find('(')?;
    let close = rest.find(')')?;
    let (_, declared) = rest.get(open + 1..close)?.split_once(':')?;
    let declared = declared.trim();

    let record = match declared.starts_with('{') {
        true => balanced_record(declared)?.to_string(),

        // `props: Props`, where `type Props = { ... }`.
        false => {
            let alias = src.find(&format!("type {declared} ="))?;
            let body = src[alias..].split_once('=')?.1.trim_start();

            balanced_record(body)?.to_string()
        }
    };

    Some(record_props(&record))
}

/// The text from `{` to the `}` that closes it.
fn balanced_record(text: &str) -> Option<&str> {
    if !text.starts_with('{') {
        return None;
    }

    let mut depth = 0i32;

    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,

            '}' => {
                depth -= 1;

                if depth == 0 {
                    return Some(&text[..=i]);
                }
            }

            _ => {}
        }
    }

    None
}

/// `{ label: string, size: number? }` as its fields.
fn record_props(record: &str) -> Vec<Prop> {
    let inner = record
        .trim()
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .unwrap_or("");
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut field = String::new();

    let mut previous = ' ';

    for c in inner.chars() {
        match c {
            '{' | '(' | '[' | '<' => depth += 1,

            // The `>` of `->` closes nothing; a function type in a
            // record would otherwise unbalance the count and swallow
            // the comma that ends the field.
            '>' if matches!(previous, '-' | '=') => {}

            '}' | ')' | ']' | '>' => depth -= 1,

            ',' | ';' if depth == 0 => {
                push_prop(&field, &mut out);
                field.clear();
                continue;
            }

            _ => {}
        }

        field.push(c);
        previous = c;
    }

    push_prop(&field, &mut out);

    out
}

fn push_prop(field: &str, out: &mut Vec<Prop>) {
    let Some((name, ty)) = field.split_once(':') else {
        return;
    };
    let name = name.trim();
    let ty = ty.trim().trim_end_matches([',', ';']).trim();
    let optional = name.ends_with('?') || ty.ends_with('?');
    let name = name.trim_end_matches('?');

    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return;
    }

    out.push(Prop {
        name: name.to_string(),
        ty: ty.to_string(),
        optional,
    });
}

fn markup_message(message: &str, help: Option<&str>) -> String {
    // luaux names its own `luaux.toml` tables; an Alloy project writes
    // the same keys under `[alx]`.
    let alloy_keys = |text: &str| {
        text.replace("[factory]", "[alx.factory]")
            .replace("[lints]", "[alx.lints]")
            .replace("[build]", "[alx.build]")
            .replace("luaux.toml", "alloy.toml")
    };

    match help {
        Some(h) => format!(
            "markup: {} ({})",
            quote_tags(&alloy_keys(message)),
            quote_tags(&alloy_keys(h))
        ),

        None => format!("markup: {}", quote_tags(&alloy_keys(message))),
    }
}

/// A tag inside a message reads as code, the way every other name the
/// compiler prints does: `` `</Frame>` ``.
fn quote_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;

    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let slash = usize::from(after.starts_with('/'));
        let len = after[slash..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .count();
        let name_end = at + 1 + slash + len;

        if len == 0 || out.ends_with('`') {
            out.push('<');
            rest = after;

            continue;
        }

        let end = name_end + usize::from(rest[name_end..].starts_with('>'));
        out.push('`');
        out.push_str(&rest[at..end]);
        out.push('`');
        rest = &rest[end..];
    }

    out.push_str(rest);

    out
}

/// The map from the `.alx` source to the text luaux lowered it to.
///
/// The lowering is text-local: every byte outside a markup region is
/// copied, and inside one the code of each `{ }` hole is copied too.
/// So the map is the source with one edit per region, plus one for the
/// helper preamble. `None` when the pieces do not rebuild the lowered
/// text, which leaves the caller with the line-and-word mapping.
fn lowering_map(src: &str, compiled: &luaux::compile::Compiled) -> SpanMap {
    region_map(src, compiled)
        .or_else(|| line_map(src, &compiled.output))
        // Both readings need the lowering to keep the line count. It
        // does, by construction; the source itself stands in for a
        // build that broke the rule, and holds up to the first tag.
        .unwrap_or_else(|| apply_edits(src, &[]).1)
}

/// The map read from the regions luaux reports: one edit per region,
/// and the holes inside it left in place.
fn region_map(src: &str, compiled: &luaux::compile::Compiled) -> Option<SpanMap> {
    let mut edits = Vec::new();

    if let Some((at, len)) = compiled.preamble {
        // The preamble goes before the first statement, which stands
        // ahead of every region, so its offset is a source offset too.
        if compiled.regions.iter().any(|r| r.out_start < at + len) || at > src.len() {
            return None;
        }

        edits.push(Edit {
            start: at as u32,
            end: at as u32,
            text: compiled.output.get(at..at + len)?.to_string(),
        });
    }

    for region in &compiled.regions {
        let emitted = compiled.output.get(region.out_start..region.out_end)?;
        let coarse = || Edit {
            start: region.src_start as u32,
            end: region.src_end as u32,
            text: emitted.to_string(),
        };

        match region_edits(src, region, emitted) {
            Some(fine) => edits.extend(fine),

            None => edits.push(coarse()),
        }
    }

    let (text, map, errors) = apply_edits(src, &edits);

    (errors.is_empty() && text == compiled.output).then_some(map)
}

/// The map read line by line: on a line the lowering rewrote, the
/// common head and tail are the author's and the middle is the
/// lowering's. It answers where the regions cannot.
fn line_map(src: &str, lowered: &str) -> Option<SpanMap> {
    let mut edits = Vec::new();
    let mut lows = lowered.split('\n');
    let mut at = 0usize;

    for a in src.split('\n') {
        let b = lows.next()?;

        if a != b {
            let (head, tail) = common_ends(a, b);
            edits.push(Edit {
                start: (at + head) as u32,
                end: (at + a.len() - tail) as u32,
                text: b[head..b.len() - tail].to_string(),
            });
        }

        at += a.len() + 1;
    }

    let (text, map, errors) = apply_edits(src, &edits);

    (errors.is_empty() && text == lowered && lows.next().is_none()).then_some(map)
}

/// The bytes two lines share at the head and at the tail, each cut to a
/// character boundary and never overlapping. The shared bytes are equal,
/// so one line's boundaries are the other's there.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    let mut head = 0usize;

    while head < a.len().min(b.len()) && a.as_bytes()[head] == b.as_bytes()[head] {
        head += 1;
    }

    while !a.is_char_boundary(head) {
        head -= 1;
    }

    let room = (a.len() - head).min(b.len() - head);
    let mut tail = 0usize;

    while tail < room && a.as_bytes()[a.len() - 1 - tail] == b.as_bytes()[b.len() - 1 - tail] {
        tail += 1;
    }

    while !a.is_char_boundary(a.len() - tail) {
        tail -= 1;
    }

    (head, tail)
}

/// One region as edits that leave every `{ }` hole in place, so the
/// code the author wrote inside a tag keeps its own bytes. `None` when
/// a piece between two holes holds a different number of newlines than
/// the source it replaces, which `apply_edits` refuses.
fn region_edits(src: &str, region: &luaux::compile::Region, emitted: &str) -> Option<Vec<Edit>> {
    let mut kept = Vec::new();
    let (node, _) = luaux::markup::parse_node(src, region.src_start).ok()?;
    copied_spans(src, &node, &mut kept);

    let mut edits = Vec::new();
    let mut at = region.src_start;
    let mut out = 0usize;

    for (start, end) in kept {
        if start < at || end > region.src_end {
            continue;
        }

        // Text the lowering rewrote is not in the emitted call: a hole
        // that held markup of its own, a property an alias renamed. It
        // stays inside the piece around it.
        let Some(found) = whole_word_from(emitted, &src[start..end], out) else {
            continue;
        };

        edits.push(piece(src, at, start, &emitted[out..found])?);
        at = end;
        out = found + (end - start);
    }

    edits.push(piece(src, at, region.src_end, &emitted[out..])?);

    Some(edits)
}

/// Where `needle` next stands in `hay` at or after `from`, as a whole
/// word: a name never matches inside a longer one. The search runs in
/// source order, so an earlier match belongs to an earlier piece.
fn whole_word_from(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let head = needle.starts_with(word);
    let tail = needle.ends_with(word);

    hay.get(from..)?
        .match_indices(needle)
        .map(|(i, _)| from + i)
        .find(|at| {
            let before = !head || !hay[..*at].ends_with(word);
            let after = !tail || !hay[at + needle.len()..].starts_with(word);

            before && after
        })
}

/// One edit, when the text it writes keeps the line count of the span
/// it replaces. `apply_edits` refuses any other, and one refusal drops
/// the whole map.
fn piece(src: &str, start: usize, end: usize, text: &str) -> Option<Edit> {
    let same = src[start..end].matches('\n').count() == text.matches('\n').count();

    same.then(|| Edit {
        start: start as u32,
        end: end as u32,
        text: text.to_string(),
    })
}

/// The byte ranges of a node the lowering copies, in source order: the
/// name of each attribute, the string it is given, and the code in
/// every `{ }` hole. A range whose text is not in the emitted call is
/// dropped later, so a renamed property costs nothing.
fn copied_spans(src: &str, node: &luaux::markup::Node, out: &mut Vec<(usize, usize)>) {
    use luaux::markup::{Attribute, AttributeValue, Child, Node};

    /// The range, when the source there reads as the parser recorded it.
    fn kept(src: &str, start: usize, end: usize, text: &str) -> Option<(usize, usize)> {
        (src.get(start..end) == Some(text) && !text.is_empty()).then_some((start, end))
    }

    let children = match node {
        Node::Element(element) => {
            for attribute in &element.attributes {
                let (expression, span) = match attribute {
                    Attribute::Named { name, value, span } => {
                        out.extend(kept(src, span.start, span.start + name.len(), name));

                        match value {
                            AttributeValue::Expression(expression) => (expression, span),

                            AttributeValue::StringLiteral(text) => {
                                out.extend(kept(src, span.end - text.len(), span.end, text));

                                continue;
                            }

                            AttributeValue::Boolean => continue,
                        }
                    }

                    Attribute::Spread { expression, span }
                    | Attribute::Inferred { expression, span } => (expression, span),
                };
                let open = span.start + src[span.start..span.end].find('{').unwrap_or(0);

                if !markup_hole_spans(src, open, span.end, out) {
                    out.extend(hole_range(src, open, span.end, expression));
                }
            }

            &element.children
        }

        Node::Fragment(fragment) => &fragment.children,
    };

    for child in children {
        match child {
            Child::Node(node) => copied_spans(src, node, out),

            Child::Expression { expression, span } => {
                if !markup_hole_spans(src, span.start, span.end, out) {
                    out.extend(hole_range(src, span.start, span.end, expression));
                }
            }

            Child::Text { .. } | Child::Comment { .. } => {}
        }
    }
}

/// The copied ranges of a hole that holds markup of its own,
/// `{xs:map(function(x) return <Row n={x} /> end)}`. The lowering copies
/// the code around each tag, and each tag copies what any tag does.
/// Without them the whole hole maps as generated text, and the editor
/// loses every token on the line. `false` for a hole with no tag.
fn markup_hole_spans(src: &str, open: usize, close: usize, out: &mut Vec<(usize, usize)>) -> bool {
    let Some(inner) = src.get(open + 1..close.saturating_sub(1)) else {
        return false;
    };
    let tags = match luaux::compile::markup_spans(inner) {
        Ok(tags) if !tags.is_empty() => tags,

        _ => return false,
    };
    let base = open + 1;
    let code = |start: usize, end: usize, out: &mut Vec<(usize, usize)>| {
        if !src[start..end].trim().is_empty() {
            out.push((start, end));
        }
    };
    let mut at = base;

    for (start, end) in tags {
        let (start, end) = (base + start, base + end);
        code(at, start, out);

        if let Ok((node, _)) = luaux::markup::parse_node(src, start) {
            copied_spans(src, &node, out);
        }

        at = end;
    }

    code(at, base + inner.len(), out);

    true
}

/// Where `expression` sits inside the hole that spans `open..close`.
/// `None` when the text is not the source's own, which is what a hole
/// holding markup of its own leaves behind.
fn hole_range(src: &str, open: usize, close: usize, expression: &str) -> Option<(usize, usize)> {
    let inner = src.get(open + 1..close.checked_sub(1)?)?;
    let start = open + 1 + (inner.len() - inner.trim_start().len());
    let end = start + expression.len();

    (src.get(start..end)? == expression && !expression.is_empty()).then_some((start, end))
}

/// The byte ranges of the markup, and the source with every one of
/// them blanked: `nil` and then spaces to the width the region had,
/// with every newline kept. The text is Alloy the parser reads, and
/// every byte outside a region keeps the offset it had, so a position
/// still maps.
///
/// The editor compiles this when the markup cannot lower, so the code
/// around a tag still answers. `None` when the markup does not parse,
/// which leaves no region to blank.
pub fn blank_markup(src: &str) -> Option<(Vec<(usize, usize)>, String)> {
    let spans = luaux::compile::markup_spans(&markup_view(src)).ok()?;
    let spans = after_script(src, spans);

    (!spans.is_empty()).then(|| {
        let text = luaux::resolve::blank_luaux_regions(src, &spans);

        (spans, text)
    })
}

pub use luaux::resolve::bound_names;

/// The tags around the script of a component file.
const SCRIPT_OPEN: &str = "<script>";
const SCRIPT_CLOSE: &str = "</script>";

/// A `.alx` file that starts with `<script>` is a component file, after
/// Svelte. The script is the body of a function of `props`, the markup
/// after the script is the fragment that the function returns, and the
/// module returns the function:
///
/// ```text
/// <script>                     return function(props)
///   const name = props.name      const name = props.name
/// </script>                    return (<>
/// <TextLabel Text={name} />    <TextLabel Text={name} />
///                              </>) end
/// ```
///
/// The imports at the top of the script stay at the top of the module,
/// because an import cannot stand in a function. Every line keeps its
/// place. `None` for a file that does not start with a script.
pub fn script_edits(src: &str) -> Option<Vec<Edit>> {
    let open = leading_trivia_end(src);

    if !src[open..].starts_with(SCRIPT_OPEN) {
        return None;
    }

    let body = open + SCRIPT_OPEN.len();
    let close = body + src[body..].find(SCRIPT_CLOSE)?;
    let start = body + first_statement(&src[body..close]).unwrap_or(close - body);
    let end = src.trim_end().len();
    let edit = |start: usize, end: usize, text: &str| Edit {
        start: start as u32,
        end: end as u32,
        text: text.to_string(),
    };

    Some(vec![
        edit(open, body, ""),
        edit(start, start, "return function(props) "),
        edit(close, close + SCRIPT_CLOSE.len(), "return (<>"),
        edit(end, end, "</>) end"),
    ])
}

/// A component file as the module it becomes; see [`script_edits`].
/// The map runs from `src` to the text, and marks the text it wrote as
/// generated, so no lint lands on it.
pub fn script_layer(src: &str) -> Option<(String, SpanMap)> {
    let (text, map, errors) = apply_edits(src, &script_edits(src)?);

    errors.is_empty().then_some((text, map))
}

/// A component file as markup tools read it, with every offset the
/// source's own: `<script>` becomes spaces and `</script>` becomes
/// `return(<>`, so the script is code and the markup after it is one
/// fragment, closed past the end of the text. Another file comes back as
/// it is.
pub fn markup_view(src: &str) -> std::borrow::Cow<'_, str> {
    let open = leading_trivia_end(src);
    let close = src[open..]
        .strip_prefix(SCRIPT_OPEN)
        .and_then(|rest| rest.find(SCRIPT_CLOSE))
        .map(|at| open + SCRIPT_OPEN.len() + at);

    let Some(close) = close else {
        return std::borrow::Cow::Borrowed(src);
    };

    let mut view = String::with_capacity(src.len() + 4);
    view.push_str(&src[..open]);
    view.push_str(&" ".repeat(SCRIPT_OPEN.len()));
    view.push_str(&src[open + SCRIPT_OPEN.len()..close]);
    view.push_str("return(<>");
    view.push_str(&src[close + SCRIPT_CLOSE.len()..]);
    view.push_str("</>)");

    std::borrow::Cow::Owned(view)
}

/// One past the `</script>` of a component file, where its markup
/// starts; `None` for another file.
pub fn script_end(src: &str) -> Option<usize> {
    let open = leading_trivia_end(src);
    let body = open + SCRIPT_OPEN.len();

    src[open..].starts_with(SCRIPT_OPEN).then_some(())?;

    src[body..]
        .find(SCRIPT_CLOSE)
        .map(|at| body + at + SCRIPT_CLOSE.len())
}

/// The byte ranges of `<script>` and `</script>` in a component file;
/// `None` for another file.
pub fn script_tags(src: &str) -> Option<[(usize, usize); 2]> {
    let open = leading_trivia_end(src);
    let end = script_end(src)?;

    Some([
        (open, open + SCRIPT_OPEN.len()),
        (end - SCRIPT_CLOSE.len(), end),
    ])
}

/// The markup regions of [`markup_view`], cut to the source: a region
/// starts past `</script>` and ends at the end of the text, so blanking
/// one keeps the script tags whole.
pub fn after_script(src: &str, spans: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    let Some(start) = script_end(src) else {
        return spans;
    };

    spans
        .into_iter()
        .map(|(a, b)| {
            (
                if a < start && b > start { start } else { a },
                b.min(src.len()),
            )
        })
        .filter(|(a, b)| a < b)
        .collect()
}

/// The offset of the first byte past the whitespace and comments that
/// open a file.
fn leading_trivia_end(src: &str) -> usize {
    let mut at = 0;

    loop {
        at += src[at..].len() - src[at..].trim_start().len();

        let Some(rest) = src[at..].strip_prefix("--") else {
            return at;
        };

        let level = rest
            .strip_prefix('[')
            .map(|r| r.bytes().take_while(|b| *b == b'=').count())
            .filter(|n| rest.as_bytes().get(1 + n) == Some(&b'['));

        at = match level {
            Some(n) => {
                let close = format!("]{}]", "=".repeat(n));
                let body = at + 2 + n + 2;

                src[body..]
                    .find(&close)
                    .map_or(src.len(), |i| body + i + close.len())
            }

            None => src[at..].find('\n').map_or(src.len(), |i| at + i),
        };
    }
}

/// The offset in a script body of its first statement that is not an
/// import, or `None` when the body holds imports alone. An import runs
/// from `import` to its module string.
fn first_statement(body: &str) -> Option<usize> {
    let text = blank_markup(body).map_or_else(|| body.to_string(), |(_, t)| t);
    let Ok(lexed) = alloy_syntax::lexer::lex(&text) else {
        // A body the lexer refuses fails the compile anyway; the function
        // starts at its first byte.
        return Some(body.len() - body.trim_start().len()).filter(|n| *n < body.len());
    };
    let mut toks = lexed.toks.iter();

    while let Some(t) = toks.next() {
        if t.kind == TokKind::Ident && t.text(&text) == "import" {
            toks.find(|t| matches!(t.kind, TokKind::Str { .. }));
            continue;
        }

        return Some(t.start as usize);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A component file returns a function of `props`: the script is its
    /// body, and the markup after the script is the fragment it returns.
    /// The imports stay at the top, and every line keeps its place.
    #[test]
    fn a_script_file_returns_its_component() {
        let src = "-- a comment\n<script>\n  import { create } from './f'\n  const n = props.n\n</script>\n<TextLabel Text={n} />\n";
        let (text, _) = script_layer(src).expect("a component file");

        assert_eq!(
            text,
            "-- a comment\n\n  import { create } from './f'\n  return function(props) const n = props.n\nreturn (<>\n<TextLabel Text={n} /></>) end\n"
        );
        assert_eq!(text.lines().count(), src.lines().count());
        assert!(script_layer("local x = 1 -- <script>\n").is_none());
    }

    /// The markup view keeps every offset: the script reads as code, and
    /// the markup after it as one region.
    #[test]
    fn the_markup_view_keeps_the_offsets() {
        let src = "<script>\n  local n = 1\n</script>\n<Frame />\n<TextLabel />\n";
        let view = markup_view(src);

        assert_eq!(view.len(), src.len() + 4);
        assert_eq!(
            &view[..src.len()],
            "        \n  local n = 1\nreturn(<>\n<Frame />\n<TextLabel />\n"
        );

        let spans = luaux::compile::markup_spans(&view).expect("the view reads");
        assert_eq!(spans.len(), 1);
        assert!(spans[0].0 > src.find("local").unwrap());
        assert!(matches!(
            markup_view("local x = 1\n"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    /// A script of imports alone puts the function at the close tag.
    #[test]
    fn a_script_of_imports_alone_starts_the_function_at_its_close() {
        let (text, _) =
            script_layer("<script>\nimport { create } from './f'\n</script>\n<Frame />")
                .expect("a component file");

        assert_eq!(
            text,
            "\nimport { create } from './f'\nreturn function(props) return (<>\n<Frame /></>) end"
        );
    }

    /// A lint's rewrite after the lowering. The markup grows the text,
    /// so a rewrite that kept the lowered offsets writes over the wrong
    /// bytes of the author's file. The range is a source range, and the
    /// applier drops one that no longer covers what the lint read.
    #[test]
    fn a_rewrite_reads_the_source_the_author_wrote() {
        let src = "import { create } from \"./util\"\n\nlocal function Cond(props: { open: boolean })\n    return <Frame>{function() return if props.open then <TextLabel /> else nil end}</Frame>\nend\n\nlocal function dead(n: number)\n    return n\nend\n\nreturn Cond\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::bare())
            .expect("the markup compiles")
            .output;
        let lint = out
            .lints
            .iter()
            .find(|l| l.name == "unused_function")
            .expect("`dead` is never called");
        let fix = lint.fix.as_ref().expect("the rewrite");

        assert_eq!(&src[fix.start as usize..fix.end as usize], fix.saw);

        let (text, n) = crate::lint::apply_fixes(src, &out.lints);

        assert_eq!(n, 1);
        assert!(text.contains("local function _dead(n: number)"), "{text}");

        // The guard: a range the source moved under writes nothing.
        let moved = crate::lint::Fix {
            saw: "Gone".to_string(),
            ..fix.clone()
        };

        assert!(!crate::lint::fix_applies(src, &moved));
    }

    /// `on ? <On /> : <Off />` lowers to `on ? On({}) : Off({})`, and
    /// the `:` read as the method call `On({}):Off({})`, so `Off` was
    /// never called. The `:` of a ternary names no method.
    #[test]
    fn a_component_after_the_colon_of_a_ternary_is_called() {
        let src = "import { create } from \"./util\"\n\nlocal function On()\n    return <Frame />\nend\n\nlocal function Off()\n    return <Frame />\nend\n\nreturn function(on: boolean)\n    return on ? <On /> : <Off />\nend\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::bare())
            .expect("the markup compiles")
            .output;
        let unused: Vec<&str> = out
            .lints
            .iter()
            .filter(|l| l.name.starts_with("unused_"))
            .map(|l| l.message.as_str())
            .collect();

        assert!(unused.is_empty(), "{unused:?}");
    }

    /// A function that returns markup, or that a tag names, is a
    /// component and takes `[lint.naming] component`, PascalCase by
    /// default. Any other function takes the function style.
    #[test]
    fn a_component_takes_the_component_style() {
        let src = "local function create(n: string): any return n end\nlocal function Row()\n    return <TextLabel />\nend\nlocal function main_panel()\n    return <Frame><Row /></Frame>\nend\nlocal function FormatText(s: string): string\n    return s:upper()\nend\nreturn { main_panel = main_panel, format = FormatText }\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;
        let naming: Vec<&str> = out
            .lints
            .iter()
            .filter(|l| l.name == "naming_convention")
            .map(|l| l.message.as_str())
            .collect();

        assert_eq!(
            naming,
            [
                "`main_panel` is a component, and components are PascalCase here: `MainPanel`",
                "`FormatText` is a function, and functions are snake_case here: `format_text`",
            ]
        );
    }

    /// A function that returns a local holding markup is a component
    /// too. A local that holds anything else does not make one.
    #[test]
    fn a_component_may_return_its_markup_through_a_local() {
        let src = "local function create(n: string): any return n end\nlocal function NameInput()\n    local box = <TextBox />\n    if box then\n        return box\n    end\n    return box\nend\nlocal function Count(): number\n    local n = 1\n    return n\nend\nreturn { NameInput = NameInput, Count = Count }\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;
        let naming: Vec<&str> = out
            .lints
            .iter()
            .filter(|l| l.name == "naming_convention")
            .map(|l| l.message.as_str())
            .collect();

        assert_eq!(
            naming,
            ["`Count` is a function, and functions are snake_case here: `count`"]
        );
    }

    /// `X.new(...)` in an attribute and in a child hole is the author's
    /// code, copied into the lowering, so `prefer_new` reports it and
    /// its rewrite lands on the source. The markup emits the same Luau
    /// after the rewrite. A call an ingot wrote stays quiet.
    #[test]
    fn prefer_new_reads_the_markup_holes() {
        let src = "local function create(n: string, p: any, ...: any): any return n end\nreturn <Frame Size={UDim2.new(1, 0, 0, 24)}>\n    {Vector2.new(1, 2)}\n</Frame>\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let compile = |src: &str, options: &EmitOptions| {
            compile_alx(src, options, config.clone())
                .expect("the markup compiles")
                .output
        };
        let out = compile(src, &EmitOptions::default());
        let hits: Vec<&str> = out
            .lints
            .iter()
            .filter(|l| l.name == "prefer_new")
            .map(|l| &src[l.start as usize..l.end as usize])
            .collect();

        assert_eq!(hits, ["UDim2.new", "Vector2.new"]);

        let (fixed, n) = crate::lint::apply_fixes(src, &out.lints);
        let want = src
            .replace("UDim2.new(", "new UDim2(")
            .replace("Vector2.new(", "new Vector2(");

        assert_eq!((fixed.as_str(), n), (want.as_str(), 2));
        assert_eq!(compile(&fixed, &EmitOptions::default()).ship, out.ship);

        // The same call, written by an ingot.
        let at = src.find("UDim2.new").expect("the call") as u32;
        let options = EmitOptions {
            generated: vec![(at, at + "UDim2.new(1, 0, 0, 24)".len() as u32)],
            ..EmitOptions::default()
        };
        let hits: Vec<u32> = compile(src, &options)
            .lints
            .iter()
            .filter(|l| l.name == "prefer_new")
            .map(|l| l.start)
            .collect();

        assert_eq!(hits, [src.find("Vector2.new").expect("the hole") as u32]);
    }

    /// A lint message quotes the markup the author wrote, not the
    /// calls it lowers to.
    #[test]
    fn a_lint_message_quotes_the_markup() {
        let src = "local function create(n: string): any return n end\nlocal function Panel()\n    local e = <Frame Name=\"x\">\n        <TextLabel />\n    </Frame>\n    return e\nend\nreturn Panel\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;
        let lint = out
            .lints
            .iter()
            .find(|l| l.name == "local_then_return")
            .expect("the lint");

        assert!(!lint.message.contains("create("), "{}", lint.message);
        assert!(
            lint.message
                .contains("<Frame Name=\"x\"> <TextLabel /> </Frame>"),
            "{}",
            lint.message
        );
    }

    /// A `Text` attribute beside text between the tags is a markup
    /// error. The lowering drops the attribute, so the import only it
    /// reads must not also read as unused.
    #[test]
    fn a_text_conflict_reports_and_keeps_its_names_used() {
        let src = "import { pad } from \"./util\"\nlocal function create(n: string): any return n end\nreturn <TextLabel Text={pad(\"x\")}>hello</TextLabel>\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;
        let errors: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();

        assert_eq!(
            errors,
            [
                "markup: `Text` is set twice: by this attribute and by the text between the tags (remove the attribute, or the text between the tags)"
            ]
        );
        assert_eq!(
            &src[out.diagnostics[0].start as usize..out.diagnostics[0].end as usize],
            "Text={pad(\"x\")}"
        );
        assert!(
            !out.lints.iter().any(|l| l.name == "unused_import"),
            "{:?}",
            out.lints.iter().map(|l| &l.message).collect::<Vec<_>>()
        );
    }

    /// A lone `{expr}` that becomes `Text` must be a string or a number,
    /// or a React binding of one, as `Text={expr}` may be. With no
    /// reactivity, the check artifact passes it through `__alloy.prop`,
    /// and the ship artifact keeps it bare. Text with holes is a string
    /// already. A reactive library takes a source there, so its hole
    /// stays bare in both.
    #[test]
    fn a_lone_text_hole_checks_its_type() {
        let src = "local function create(n: string): any return n end\nlocal function Corner(): any return 1 end\nreturn <Frame><TextLabel>{Corner()}</TextLabel><TextBox>n: {Corner()}</TextBox></Frame>\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        config.interpolate = luaux::config::Interpolate::Plain;
        let out = compile_alx(src, &EmitOptions::default(), config.clone())
            .expect("the markup compiles")
            .output;

        let text = "string | number | { read getValue: (never) -> (string | number) }";
        assert!(
            out.check.contains(&format!(
                "Text = (__alloy.prop :: ({text}) -> ({text}))(Corner())"
            )),
            "{}",
            out.check
        );
        assert!(
            out.check.contains("Text = `n: {Corner()}`"),
            "{}",
            out.check
        );
        assert!(out.ship.contains("Text = Corner()"), "{}", out.ship);
        assert!(!out.ship.contains("__alloy"), "{}", out.ship);

        config.interpolate = luaux::config::Interpolate::Wrap;
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;

        assert!(!out.check.contains("__alloy.prop"), "{}", out.check);
    }

    /// An attribute value that is no literal must fit its property or
    /// its prop. The check artifact casts `__alloy.prop` to a function
    /// of that type and passes the value through it. The ship artifact
    /// keeps it bare. A literal against a primitive stays with the text
    /// check, and a reactive library keeps a Roblox tag's values bare.
    /// The class list names an enum `EnumSortOrder`, which no script can
    /// write, so a check of an enum property read "Unknown type".
    #[test]
    fn a_property_type_takes_the_name_luau_code_writes() {
        assert_eq!(
            luau_property_type("EnumSortOrder").as_deref(),
            Some("Enum.SortOrder")
        );
        assert_eq!(luau_property_type("ContentId").as_deref(), Some("string"));
        assert_eq!(luau_property_type("UDim2").as_deref(), Some("UDim2"));
        assert_eq!(luau_property_type("QFont"), None);
    }

    #[test]
    fn an_attribute_value_checks_its_type() {
        let src = "local function create(k: any, p: any): any return p end\ntype Props = { item: Item, count: number }\nlocal function Row(props: Props) return nil end\nlocal n = 1\nreturn <Frame><TextLabel Text={n} Visible /><Row item={5} count={1} /></Frame>\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        config.interpolate = luaux::config::Interpolate::Plain;
        let out = compile_alx(src, &EmitOptions::default(), config.clone())
            .expect("the markup compiles")
            .output;

        for want in [
            "Text = (__alloy.prop :: ((string | { read getValue: (never) -> (string) })?) -> ((string | { read getValue: (never) -> (string) })?))(n)",
            "item = (__alloy.prop :: (Item) -> (Item))(5)",
            "count = 1",
        ] {
            assert!(out.check.contains(want), "{want}\n{}", out.check);
        }
        assert!(!out.ship.contains("__alloy"), "{}", out.ship);

        config.interpolate = luaux::config::Interpolate::Wrap;
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;

        assert!(out.check.contains("Text = n"), "{}", out.check);
        assert!(out.check.contains("(__alloy.prop :: (Item) -> (Item))(5)"));
    }

    /// A warn-level markup lint is a lint. As a diagnostic it was an
    /// error, and the build skipped the file.
    #[test]
    fn a_built_once_child_is_a_lint_not_an_error() {
        let src = "local function create(n: string): any return n end\nreturn <Frame>{if a then <TextLabel /> else nil}</Frame>\n";
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let out = compile_alx(src, &EmitOptions::default(), config)
            .expect("the markup compiles")
            .output;

        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);

        let lint = out
            .lints
            .iter()
            .find(|l| l.name == STATIC_CONDITIONAL_CHILD)
            .expect("the lint");

        assert_eq!(lint.start as usize, src.find("{if").unwrap());
    }

    #[test]
    fn the_scan_sees_alloy_bindings() {
        let names = bound_names(
            "import * as React from \"x\"\nimport { a as b, type T } from \"y\"\nconst Row = 1\nlocal { w = h } = t\nstruct Card as end\nlocal function f() end\nnamespace Scope as end\n",
        );

        for n in ["React", "b", "Row", "h", "Card", "f", "Scope"] {
            assert!(names.contains(n), "{n} missing from {names:?}");
        }

        assert!(!names.contains("from"));

        // What full_moon's walk used to add: parameters, loop names, and
        // a global a statement assigns.
        let names = bound_names(
            "local function Wrap<T>(Inner, n: number, opt: { k: T } = d)\nend\nfor i, Item: T in items do end\nReceipt = function() end\n",
        );

        for n in ["Wrap", "Inner", "n", "opt", "i", "Item", "Receipt"] {
            assert!(names.contains(n), "{n} missing from {names:?}");
        }

        for n in ["number", "k", "T", "d", "items"] {
            assert!(!names.contains(n), "{n} is no binding: {names:?}");
        }
    }

    /// A component whose props parameter names a struct: a tag's
    /// attributes lower to a plain table, which a nominal struct never
    /// takes. The report sits on the declaration; a `type` says nothing,
    /// and a PascalCase function that builds no markup is no component.
    #[test]
    fn a_struct_props_parameter_reports_at_the_declaration() {
        let messages = |src: &str| -> Vec<String> {
            compile_alx(src, &EmitOptions::default(), luaux::Config::default())
                .expect("the markup compiles")
                .output
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect()
        };
        let head = "import * as React from \"react\"\n\n";
        let body = "export function Card(props: CardProps): any\n    return (<TextLabel Text={props.title} />)\nend\n";
        let record = format!("{head}export type CardProps = {{ title: string }}\n\n");
        let declared = format!("{head}export struct CardProps as\n    title: string\nend\n\n");

        assert_eq!(
            messages(&format!("{declared}{body}")),
            vec![
                "markup: a component's props are a plain table; declare `CardProps` as a `type` or an `interface`, not a `struct`"
            ]
        );

        let clean = messages(&format!("{record}{body}"));
        assert!(clean.is_empty(), "{clean:?}");

        // No markup in the body: the function is no component.
        let plain = messages(&format!(
            "{declared}export function Make(props: CardProps): any\n    return props.title\nend\n\nlocal function App(): any\n    return (<TextLabel Text=\"a\" />)\nend\nprint(App)\n"
        ));
        assert!(plain.is_empty(), "{plain:?}");
    }

    /// The props of a component tag: a name it does not take, a
    /// required one it leaves out, and a literal of the wrong type.
    #[test]
    fn a_component_tag_checks_its_props() {
        let src = "import * as React from \"@packages/react\" --@alloy-ignore\n\
local function Badge(props: { label: string, size: number? })\n\
    return (<TextLabel Text={props.label} />)\n\
end\n\
\n\
local function Bad(props: { title: string })\n\
    return (\n\
        <Frame>\n\
            <Badge title={props.title} />\n\
            <Badge label={7} />\n\
            <Badge label=\"ok\" />\n\
        </Frame>\n\
    )\n\
end\n\
\n\
return Bad\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::default())
            .expect("the markup compiles");
        let messages: Vec<&str> = out
            .output
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert!(
            messages.contains(&"markup: Badge has no prop named title"),
            "{messages:?}"
        );
        assert!(
            messages.contains(&"markup: `<Badge>` leaves `label` unset"),
            "{messages:?}"
        );
        assert!(
            messages.contains(&"markup: prop label of Badge is string, not number"),
            "{messages:?}"
        );
        // An optional prop left out, and a good tag, say nothing.
        assert_eq!(messages.len(), 3, "{messages:?}");
    }

    /// A prop whose type ends in `?` needs no value. The `>` of a
    /// function type closes nothing, so the field before it still ends
    /// at its comma.
    #[test]
    fn an_optional_prop_with_a_function_type_needs_no_value() {
        let src = "import * as React from \"@packages/react\" --@alloy-ignore\n\
type Props = {\n\
    title: string,\n\
    on_click: (() -> ())?,\n\
}\n\
\n\
local function Badge(props: Props)\n\
    return (<TextLabel Text={props.title} />)\n\
end\n\
\n\
local function Panel()\n\
    return (\n\
        <Frame>\n\
            <Badge title=\"ok\" />\n\
            <Badge />\n\
        </Frame>\n\
    )\n\
end\n\
\n\
return Panel\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::default())
            .expect("the markup compiles");
        let messages: Vec<&str> = out
            .output
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(
            messages,
            vec!["markup: `<Badge>` leaves `title` unset"],
            "{messages:?}"
        );
    }

    /// A tag inside a `{ }` hole is checked too, and `key` is React's.
    #[test]
    fn a_component_tag_inside_a_hole_checks_its_props() {
        let src = "import * as React from \"@packages/react\" --@alloy-ignore\n\
local function Badge(props: { label: string })\n\
    return (<TextLabel Text={props.label} />)\n\
end\n\
\n\
local function List(props: { rows: string[] })\n\
    return (\n\
        <Frame>\n\
            {props.rows:map(function(s) return <Badge key={s} lable={s} /> end)}\n\
        </Frame>\n\
    )\n\
end\n\
\n\
return List\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::default())
            .expect("the markup compiles");
        let messages: Vec<&str> = out
            .output
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert!(
            messages.contains(&"markup: Badge has no prop named lable (did you mean label?)"),
            "{messages:?}"
        );
        assert!(
            !messages.iter().any(|m| m.contains("key")),
            "`key` is React's own: {messages:?}"
        );
    }

    /// A Roblox property takes the type the class declares, and an
    /// event takes a function.
    #[test]
    fn a_roblox_property_checks_the_literal_it_is_given() {
        let src = "import * as React from \"@packages/react\" --@alloy-ignore\n\
local function Panel()\n\
    return (\n\
        <Frame>\n\
            <TextLabel Size={12} Text={5} />\n\
            <TextButton Activated={\"not a function\"} />\n\
            <TextLabel Text=\"fine\" TextSize={14} Visible={true} />\n\
            <ImageLabel Image=\"rbxassetid://1\" />\n\
        </Frame>\n\
    )\n\
end\n\
\n\
return Panel\n";
        let out = compile_alx(src, &EmitOptions::default(), luaux::Config::default())
            .expect("the markup compiles");
        let messages: Vec<&str> = out
            .output
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();

        assert_eq!(
            messages,
            vec![
                "markup: property Size of TextLabel is UDim2, not number",
                "markup: property Text of TextLabel is string, not number",
                "markup: `Activated` is an event of TextButton; it takes a function, not a string",
            ],
            "{messages:?}"
        );
    }

    /// Only a whole literal has a type the check can name. A comparison
    /// that starts with a quote is a boolean, and `inf` is a name.
    #[test]
    fn a_literal_is_one_token() {
        use luaux::markup::AttributeValue::Expression;

        let ty = |e: &str| literal_type(&Expression(e.to_string()));

        assert_eq!(ty("\"a\""), Some("string"));
        assert_eq!(ty("`a{b}c`"), Some("string"));
        assert_eq!(ty("-1.5"), Some("number"));
        assert_eq!(ty("true"), Some("boolean"));

        for e in [
            "\"admin\" == props.role",
            "inf",
            "nan",
            "`a` .. `b{c}`",
            "-x",
        ] {
            assert_eq!(ty(e), None, "{e}");
        }
    }

    #[test]
    fn an_enum_property_reads_as_the_source_writes_it() {
        assert_eq!(readable_type("EnumFont"), "Enum.Font");
        assert_eq!(readable_type("UDim2"), "UDim2");
        assert_eq!(readable_type("number"), "number");
    }

    /// The lowering of a `.alx` file, with a config the file can reach.
    fn lower(src: &str) -> (luaux::compile::Compiled, SpanMap) {
        let mut config = luaux::Config::bare();
        config.create = "create".to_string();
        let compiled = luaux::compile::compile_recovering(src, &luaux::Table, config)
            .expect("the markup compiles");
        let map = lowering_map(src, &compiled);

        (compiled, map)
    }

    /// A line with no markup on it is copied, so every byte of it keeps
    /// its own place in the lowered text.
    #[test]
    fn a_line_beside_the_markup_maps_byte_for_byte() {
        let src = "local create = f\nlocal a = 1\nlocal e = <Frame />\n";
        let (_, map) = lower(src);

        for at in 0..src.find("<Frame").expect("the tag") as u32 {
            assert_eq!(map.to_output(at), Some(at), "byte {at}");
            assert_eq!(map.to_source(at), at, "byte {at}");
        }
    }

    /// The code in a `{ }` hole is the author's, so it is copied and its
    /// bytes map both ways. The tag around it is the lowering's.
    #[test]
    fn a_hole_keeps_its_own_bytes() {
        let src = "local create = f\nlocal p = { n = 1 }\nlocal e = <Frame Size={p.n} />\n";
        let (compiled, map) = lower(src);
        let hole = src.find("p.n").expect("the hole") as u32;
        let at = map.to_output(hole).expect("the hole is copied");

        assert!(compiled.output[at as usize..].starts_with("p.n"));
        assert_eq!(map.to_source(at), hole);
        assert!(!map.is_generated(at));

        // The call the lowering wrote is no one's text.
        let call = compiled.output.find("create(").expect("the call") as u32;
        assert!(map.is_generated(call));
    }

    /// A hole that holds a tag of its own is still the author's code
    /// around the tag, and the tag's own hole is too. The map read the
    /// whole hole as generated text, and the editor drew no token on
    /// the line.
    #[test]
    fn a_hole_with_a_tag_keeps_the_code_around_it() {
        let src = "local create = f\nlocal xs = {}\nlocal e = <Frame>{xs:map(function(s) return <Row n={s.id} /> end)}</Frame>\n";
        let (compiled, map) = lower(src);

        for needle in ["xs:map(function(s) return ", "s.id", " end)"] {
            let at = src.find(needle).expect(needle) as u32;
            let out = map.to_output(at).expect(needle) as usize;
            assert!(compiled.output[out..].starts_with(needle), "{needle}");
            assert_eq!(map.to_source(out as u32), at, "{needle}");
            assert!(!map.is_generated(out as u32), "{needle}");
        }
    }

    /// Every position the map answers stays on the line the author
    /// wrote it on, markup or not.
    #[test]
    fn the_map_keeps_every_line() {
        let src = "local create = f\nlocal p = { n = 1 }\nlocal e = (\n    <Frame Size={p.n}>\n        <Label />\n    </Frame>\n)\n";
        let (compiled, map) = lower(src);
        let lines = |text: &str, at: usize| text[..at].matches('\n').count();

        for at in 0..compiled.output.len() {
            let src_at = map.to_source(at as u32) as usize;
            assert_eq!(
                lines(src, src_at),
                lines(&compiled.output, at),
                "output byte {at}"
            );
        }
    }

    /// The reading of last resort: with no region to go by, the head
    /// and the tail a line shares with its lowering are the author's.
    #[test]
    fn a_rewritten_line_maps_by_its_common_ends() {
        let src = "local a = 1\nlocal b = 2\n";
        let lowered = "local a = 1\nlocal bbbb = 2\n";
        let map = line_map(src, lowered).expect("a map");

        assert_eq!(map.to_output(6), Some(6));
        assert_eq!(map.to_source(6), 6);
        // `2` is past the rewrite on both sides.
        assert_eq!(map.to_source(lowered.find('2').expect("2") as u32), 22);
    }

    /// An attribute's name and the string it is given come through the
    /// lowering as they were written, so they map too.
    #[test]
    fn an_attribute_name_and_its_string_keep_their_bytes() {
        let src = "local create = f\nlocal e = <Frame Name=\"Hud\" />\n";
        let (compiled, map) = lower(src);

        for needle in ["Name", "\"Hud\""] {
            let at = src.find(needle).expect(needle) as u32;
            let out = map.to_output(at).expect(needle) as usize;
            assert!(compiled.output[out..].starts_with(needle), "{needle}");
            assert_eq!(map.to_source(out as u32), at, "{needle}");
        }
    }

    /// The blanked copy is Alloy the parser reads, keeps the width and
    /// the lines of the source, and leaves everything outside the
    /// markup where it was.
    #[test]
    fn blanking_the_markup_keeps_the_width_and_the_lines() {
        let src = "local x = 1\nlocal e = <Frame Size={x}>\n    <Label />\n</Frame>\nreturn e\n";
        let (spans, text) = blank_markup(src).expect("one region");

        assert_eq!(spans.len(), 1);
        assert_eq!(text.len(), src.len());
        assert_eq!(text.matches('\n').count(), src.matches('\n').count());
        assert!(text.starts_with("local x = 1\nlocal e = nil"), "{text}");
        assert!(text.ends_with("\nreturn e\n"), "{text}");
        assert!(!text.contains('<'), "{text}");

        // A file with no markup has nothing to blank.
        assert!(blank_markup("local x = 1\n").is_none());
    }

    #[test]
    fn common_ends_cut_on_a_character() {
        assert_eq!(common_ends("ab", "ab"), (2, 0));
        assert_eq!(common_ends("axb", "ayb"), (1, 1));
        assert_eq!(common_ends("aéb", "axxb"), (1, 1));
        assert_eq!(common_ends("", "abc"), (0, 0));
    }
}
