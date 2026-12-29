//! The hover of a keyword: what is known at its place, the construct it is a
//! part of, and where that is taught. A word that is a keyword only in some
//! places has no such hover elsewhere.

use nomi_check::known::Item;
use nomi_check::print::spelled;
use nomi_check::program::Means;
use nomi_syntax::ast::*;
use nomi_syntax::keyword::CONTEXTUAL_WORDS;
use nomi_syntax::lexer::lex;
use nomi_syntax::shape::{cast, Shape};
use nomi_syntax::token::{Token, TokenKind};

use crate::flow::{self, is_at};
use crate::keyword_docs::{find, Doc, Existing};
use crate::site::{a_type, callee_text, result, Site};
use crate::{fence, names, shapes, At, Hover};

/// Where the links point.
const SITE: &str = "https://nomi-lang.org";

/// The longest text of the file that a hover quotes.
const QUOTED: usize = 40;

/// What a place says of the keyword in it, besides the keyword's own text.
#[derive(Default)]
struct Here {
    context: &'static str,
    /// A sentence after the text.
    extra: String,
    /// What stands for the form, and for the text.
    form: Option<String>,
    text: Option<String>,
}

fn context(context: &'static str) -> Option<Here> {
    Some(Here {
        context,
        ..Here::default()
    })
}

/// The hover of the keyword at a place.
pub fn hover(at: At) -> Option<Hover> {
    let source = &at.sources[at.file];
    let (start, word) = nomi_query::name_at(source, at.pos)?;
    let is_contextual = CONTEXTUAL_WORDS.contains(&word);
    if !is_contextual && nomi_syntax::keyword::keyword(word).is_none() {
        return None;
    }
    let tokens = lex(source.text.as_bytes());
    let i = tokens
        .iter()
        .position(|x| x.pos == start && *x.text == *word)?;
    if is_contextual && !tokens[i].is(TokenKind::Ident) {
        return None;
    }
    let site = Site::new(At { pos: start, ..at });
    let words = Words { tokens, i };
    let here = here(&site, &words, word)?;
    let doc = find(word, here.context)?;
    Some(Hover {
        markdown: render(doc, &here, &existing(&site)),
        start,
        end: start.right(word.len()),
    })
}

/// What a keyword's place shows without the keyword's own text.
fn existing(site: &Site) -> String {
    let at_start = |x: &Hover| x.start == site.at.pos;
    let mark = shapes::hover(site.at).filter(at_start).map(|x| x.markdown);
    let known = mark.or_else(|| flow::hover(site));
    let known = known.or_else(|| names::hover(site.at).filter(at_start).map(|x| x.markdown));
    known.unwrap_or_default()
}

fn render(doc: &Doc, here: &Here, existing: &str) -> String {
    let page = match doc.link.starts_with("/spec/") {
        true => "spec",
        false => "tour",
    };
    let link = format!("More in the [{page}]({SITE}{})", doc.link);
    let mut text = here.text.clone().unwrap_or(doc.text.to_string());
    if !here.extra.is_empty() {
        text.push(' ');
        text.push_str(&here.extra);
    }
    match doc.existing {
        Existing::Typed if !existing.is_empty() => format!("{existing}\n\n{link}"),
        Existing::Above if !existing.is_empty() => {
            format!("{existing}\n\n---\n\n{text}\n\n{link}")
        }
        _ => {
            let form = here.form.as_deref().unwrap_or(doc.form);
            format!("{}\n\n{text}\n\n{link}", fence(form))
        }
    }
}

/// The tokens of a file, at one of them.
struct Words<'s> {
    tokens: Vec<Token<'s>>,
    i: usize,
}

impl<'s> Words<'s> {
    fn is_code(token: &&Token) -> bool {
        use TokenKind::*;
        !matches!(
            token.kind,
            Newline | Comment | DocComment | BlankLine | TestPrompt
        )
    }

    fn before(&self) -> Option<&Token<'s>> {
        self.tokens[..self.i].iter().rev().find(Self::is_code)
    }

    /// The `n`th token after this one, from 1.
    fn after(&self, n: usize) -> Option<&Token<'s>> {
        self.tokens[self.i + 1..]
            .iter()
            .filter(Self::is_code)
            .nth(n - 1)
    }

    /// The first token of the line, after `pub` or `private`.
    fn line_start(&self) -> &Token<'s> {
        let line = self.tokens[self.i].pos.line;
        let own = self.tokens[..self.i].iter().rev();
        let own = own.take_while(|x| x.pos.line == line && !x.is(TokenKind::Semicolon));
        let first = self.i - own.count();
        let is_modifier = first < self.i && is_modifier(&self.tokens[first..]);
        &self.tokens[first + usize::from(is_modifier)]
    }
}

/// Whether the first of `tokens` is a `pub` or `private` before what it
/// modifies.
fn is_modifier(tokens: &[Token]) -> bool {
    let mut code = tokens.iter().filter(Words::is_code);
    let (Some(first), Some(next)) = (code.next(), code.next()) else {
        return false;
    };
    let is_name = first.is(TokenKind::Ident) && *first.text == *"private";
    // `private` is a name where an operator or a bracket follows it.
    let declares = next.is(TokenKind::Ident) || nomi_syntax::keyword::is_keyword(next.kind);
    (first.text == "pub" || is_name) && declares && next.pos.line == first.pos.line
}

/// Whether a node of the file that `is_it` is true of has the word at its
/// place.
fn declares<T: Shape>(site: &Site, is_it: impl Fn(&Head, &T) -> bool) -> bool {
    let mut around = site.path.iter();
    around.any(|x| cast::<T>(x.shape).is_some_and(|y| is_it(x.head, y)))
}

fn here(site: &Site, words: &Words, word: &str) -> Option<Here> {
    let pos = site.at.pos;
    let is_after_pipe = words.before().is_some_and(|x| x.is(TokenKind::Pipe));
    let only = |is_it: bool, of: &'static str| is_it.then(|| context(of)).flatten();
    let starts = |x: &Head| x.pos == pos;
    let is_next = |n: usize, text: &str| words.after(n).is_some_and(|x| x.text == text);
    let innermost = |names: &[&str]| {
        let mut all = site.path.iter().rev().map(|x| x.shape.name());
        all.find(|x| names.contains(x))
    };
    match word {
        "as" => context(
            match innermost(&["AsPattern", "Ascription", "ImportStmt", "ImportBlock"]) {
                Some("ImportStmt" | "ImportBlock") => "import",
                _ => "",
            },
        ),
        "case" | "dbg" | "if" if is_after_pipe => context("stage"),
        "if" => Some(statement(site).unwrap_or_default()),
        "then" => context(if is_after_pipe { "" } else { "if" }),
        "else" => Some(binding_else(site).unwrap_or_default()),
        "fn" => {
            let is_lambda = declares::<Lambda>(site, |x, _| starts(x));
            context(if is_lambda { "lambda" } else { "" })
        }
        "for" | "with" => {
            let is_derive = words.line_start().text == "derive";
            context(if is_derive { "derive" } else { "" })
        }
        "or" => {
            let is_pattern = innermost(&["OrPattern", "Binary"]) == Some("OrPattern");
            context(if is_pattern { "pattern" } else { "" })
        }
        "pub" | "private" => modifier(words, word),
        "return" => Some(leaves(site)),
        "break" | "continue" => Some(Here {
            extra: callback(site),
            ..Here::default()
        }),
        "self" => itself(site),
        "type" => {
            let before = words.before();
            let is_host = before.is_some_and(|x| x.text == "host" && x.pos.line == pos.line);
            context(if is_host { "host" } else { "" })
        }
        "where" => context(if is_next(1, "self") { "self" } else { "" }),
        "host" if is_next(1, "fn") => context(""),
        "host" => only(is_next(1, "type"), "type"),
        "open" => {
            let in_interface = innermost(&["InterfaceDef"]).is_some();
            only(in_interface && (is_next(1, "fn") || is_next(1, "host")), "")
        }
        "defer" => context(match is_next(1, "on") && is_next(2, "error") {
            true => "error",
            false => "",
        }),
        "on" => only(
            declares::<Defer>(site, |_, x| x.on_error && is_at(x.on_pos, pos)),
            "",
        ),
        "error" => {
            let on = words.before().filter(|x| x.text == "on")?.pos;
            only(
                declares::<Defer>(site, |_, x| x.on_error && is_at(x.on_pos, on)),
                "",
            )
        }
        "embeds" => {
            let is_first = words.line_start().pos == pos;
            only(is_first && innermost(&["EnumDef"]).is_some(), "")
        }
        "derive" => {
            let next = words.after(1)?;
            let is_type = next.is(TokenKind::TypeIdent) && next.pos.line == pos.line;
            only(words.line_start().pos == pos && is_type, "")
        }
        "phrase" | "noun" => only(
            declares::<KeywordDecl>(site, |x, y| starts(x) && &*y.keyword == word),
            "",
        ),
        "embed" => only(declares::<EmbedDecl>(site, |x, _| starts(x)), ""),
        "concurrent" => only(declares::<ConcurrentBlock>(site, |x, _| starts(x)), ""),
        "old" => only(
            matches!(site.named(pos).map(|x| x.means), Some(Means::Old)),
            "",
        ),
        "todo" => {
            // One with no reason is a name that nothing defines.
            let is_bare = declares::<Ident>(site, |x, y| starts(x) && &*y.name == word);
            let is_free = is_bare && site.named(pos).is_none();
            only(is_free || declares::<Todo>(site, |x, _| starts(x)), "")
        }
        "subtests" => {
            let is_group = declares::<GroupSubtests>(site, |x, _| starts(x));
            let is_own = declares::<Subtests>(site, |x, _| starts(x));
            match is_group {
                true => context("group"),
                false => only(is_own, ""),
            }
        }
        "group" | "clock" | "boot" | "setup" => {
            let is_it = |head: &Head, x: &TestDecl| {
                let of = match word {
                    "group" => head.pos,
                    "clock" => x.clock_pos,
                    "boot" => x.boot_pos,
                    _ => x.setup_pos,
                };
                x.group && is_at(of, pos)
            };
            only(declares::<TestDecl>(site, is_it), "")
        }
        _ => context(""),
    }
}

/// What a `pub` publishes, or a `private` keeps.
fn modifier(words: &Words, word: &str) -> Option<Here> {
    if !is_modifier(&words.tokens[words.i..]) {
        return None;
    }
    let mut n = 1;
    let mut modifiers = String::new();
    while let Some(next) = words
        .after(n)
        .filter(|x| x.text == "opaque" || x.text == "host")
    {
        modifiers.push_str(&format!("{} ", next.text));
        n += 1;
    }
    let keyword = words.after(n);
    if word == "pub" && keyword.is_some_and(|x| x.is(TokenKind::Import)) {
        return context("import");
    }
    let is_name = |x: &&Token| x.is(TokenKind::Ident) || x.is(TokenKind::TypeIdent);
    let (Some(keyword), Some(name)) = (keyword, words.after(n + 1).filter(is_name)) else {
        return context("");
    };
    let what = format!("{modifiers}{} {}", keyword.text, name.text);
    let extra = match word {
        "private" => format!("Here it keeps `{what}` to its file."),
        _ => format!("Here it publishes `{what}`."),
    };
    Some(Here {
        extra,
        form: Some(format!("{word} {what}")),
        ..Here::default()
    })
}

/// What a `return` leaves.
fn leaves(site: &Site) -> Here {
    let leave = |what: &str, ty: &str| match ty {
        "Unit" => Here {
            form: Some("return".to_string()),
            text: Some(format!("Leaves {what}, which returns `Unit`.")),
            ..Here::default()
        },
        _ => Here {
            form: Some(format!("return value: {ty}")),
            text: Some(format!("Leaves {what} with `value`, its result.")),
            ..Here::default()
        },
    };
    let extra = |extra: String| Here {
        extra,
        ..Here::default()
    };
    for around in site.path.iter().rev() {
        if let Some(x) = cast::<FuncDef>(around.shape) {
            let ty = x.return_type_expr.as_deref().map(spelled);
            return leave(&format!("`fn {}`", x.name), ty.as_deref().unwrap_or("Unit"));
        }
        if cast::<Lambda>(around.shape).is_some() {
            let ty = site.value(around.head.id);
            let ty = ty.and_then(|x| site.at.program.types.as_func(x));
            return match ty {
                Some(ty) => leave("the lambda", &site.text(ty.ret)),
                None => extra("Here it leaves the lambda.".to_string()),
            };
        }
        if let Some(x) = cast::<TestDecl>(around.shape) {
            return extra(match x.group {
                true => "Here it ends the group's `setup` with its value.".to_string(),
                false => format!("Here it ends `test {:?}`, which passes.", x.name),
            });
        }
    }
    Here::default()
}

/// The callback that a `break` or a `continue` leaves.
fn callback(site: &Site) -> String {
    for (j, around) in site.path.iter().enumerate().rev() {
        if let Some(x) = cast::<FuncDef>(around.shape) {
            return format!(
                "Here it leaves `fn {}`, which is passed as an iteration callback.",
                x.name
            );
        }
        if cast::<Lambda>(around.shape).is_none() {
            continue;
        }
        let mut above = site.path[..j].iter().rev();
        let call = above.find_map(|x| cast::<Call>(x.shape)).filter(|x| {
            x.args.iter().any(|x| match &x.kind {
                NodeKind::NamedArg(x) => x.value.head.id == around.head.id,
                _ => x.head.id == around.head.id,
            })
        });
        return match call.and_then(|x| callee_text(&x.func)) {
            Some(callee) => format!("Here it leaves the callback passed to `{callee}`."),
            None => "Here it leaves this lambda, which must be an iteration callback.".to_string(),
        };
    }
    String::new()
}

/// What `self` stands for.
fn itself(site: &Site) -> Option<Here> {
    let extra = site.path.iter().rev().find_map(|x| {
        if matches!(x.shape.name(), "ImportStmt" | "ImportBlock") {
            return Some(None);
        }
        if let Some(x) = cast::<InterfaceDef>(x.shape) {
            return Some(Some(format!(
                "In `interface {0}`, it stands for each type that implements `{0}`, and an impl \
                 writes that type in its place.",
                x.name
            )));
        }
        let receiver = cast::<ImplBlock>(x.shape)?.receiver.as_deref()?;
        Some(Some(format!(
            "In this `impl`, it is `{}`.",
            spelled(receiver)
        )))
    });
    match extra {
        Some(None) => context("import"),
        extra => Some(Here {
            extra: extra.flatten().unwrap_or_default(),
            ..Here::default()
        }),
    }
}

/// The text of a node, when it is short and on one line.
fn quote(site: &Site, of: &Node) -> Option<String> {
    let span = of.head.span;
    if !span.is_known() {
        // The parser gives a `return` no end.
        let text = nomi_format::render_node(of);
        return (!text.contains('\n') && text.len() <= QUOTED).then_some(text);
    }
    if span.start.line != span.end.line {
        return None;
    }
    let line = site.at.sources[site.at.file].line(span.start.line)?;
    let text = line
        .get(span.start.col as usize - 1..span.end.col as usize - 1)?
        .trim();
    (!text.is_empty() && text.len() <= QUOTED).then(|| text.to_string())
}

fn code(text: Option<String>, or: &str) -> String {
    text.map_or(or.to_string(), |x| format!("`{x}`"))
}

/// How an expression leaves the block it is in, when it never has a value.
fn never(site: &Site, of: &Node) -> Option<&'static str> {
    match &of.kind {
        NodeKind::Return(_) => Some("`return`"),
        NodeKind::Break(_) => Some("`break`"),
        NodeKind::Continue(_) => Some("`continue`"),
        _ => {
            let ty = site.value(of.head.id)?;
            let is_never = site.args(ty, Item::Infallible).is_some();
            is_never.then_some("an expression that never produces a value")
        }
    }
}

/// The hover of an `if` whose chain has no last `else`, which is a statement.
fn statement(site: &Site) -> Option<Here> {
    let mut all = site.path.iter().enumerate().rev();
    let (_, own) = all.find(|x| x.1.head.pos == site.at.pos && x.1.shape.name() == "If")?;
    let of = cast::<If>(own.shape)?;
    let mut last = of;
    while let Some(next) = &last.otherwise {
        match &next.kind {
            NodeKind::If(x) => last = x,
            _ => return None,
        }
    }
    let cond = of.cond.as_deref().and_then(|x| quote(site, x));
    let (holds, fails) = match &of.cond_pattern {
        Some(pattern) => {
            let (value, pattern) = (
                code(cond, "the value"),
                code(quote(site, pattern), "the pattern"),
            );
            (
                format!("{value} matches {pattern}"),
                format!("{value} doesn't match {pattern}"),
            )
        }
        None => {
            let cond = code(cond, "the condition");
            (format!("{cond} holds"), format!("{cond} doesn't hold"))
        }
    };
    let branch = result(&of.then.kind.stmts);
    let quoted = branch
        .and_then(|x| quote(site, x))
        .unwrap_or("…".to_string());
    let text = match branch.and_then(|x| never(site, x)) {
        Some(how) => format!(
            "An `if` without `else` whose branch leaves ({how}) is a statement with no value: the \
             code after it runs only when {fails}."
        ),
        None => {
            let ends = match branch.map(|x| &x.kind) {
                Some(NodeKind::Assertion(x)) if x.refute => "ends in `refute`",
                Some(NodeKind::Assertion(_)) => "ends in `assert`",
                Some(NodeKind::Dbg(_)) => "ends in `dbg`",
                _ => "is `Unit`",
            };
            format!(
                "An `if` without `else` whose branch {ends} is a statement: it runs the branch \
                 when {holds} and has no value."
            )
        }
    };
    Some(Here {
        context: "statement",
        form: Some(format!("if … then {quoted}")),
        text: Some(text),
        ..Here::default()
    })
}

/// The hover of the `else` of a binding.
fn binding_else(site: &Site) -> Option<Here> {
    let mut all = site.path.iter().rev();
    let of = all.find_map(|x| {
        let of = cast::<PatternBinding>(x.shape)?;
        let otherwise = of.otherwise.as_ref()?;
        (otherwise.head.pos == site.at.pos).then_some((x.head.id, of, otherwise))
    });
    let (_, of, otherwise) = of?;
    let (pattern, value) = (quote(site, &of.pattern), quote(site, &of.value));
    let form = format!(
        "{} = {} else …",
        pattern.as_deref().unwrap_or("Pattern"),
        value.as_deref().unwrap_or("value")
    );
    let arms = match otherwise.kind.arms.is_empty() {
        true => "",
        false => "; its arms match the value that didn't",
    };
    let runs = format!(
        "Runs when {} doesn't match {}{arms}",
        code(value, "the value"),
        code(pattern, "the pattern")
    );
    let block = otherwise
        .kind
        .block
        .as_ref()
        .and_then(|x| result(&x.kind.stmts));
    let results: Vec<&Node> = block
        .into_iter()
        .chain(otherwise.kind.arms.iter().map(|x| &*x.kind.body))
        .collect();
    let payload = results.iter().find_map(|x| site.asked(x.head.id));
    let payload = payload.map(|x| a_type(&site.text(x.ty)));
    let how = results
        .iter()
        .find_map(|x| never(site, x))
        .unwrap_or_default();
    let gives = results.iter().any(|x| never(site, x).is_none());
    let mut bare = &*of.pattern;
    while let NodeKind::AsPattern(x) = &bare.kind {
        bare = &x.pattern;
    }
    let has_no_payload = matches!(
        bare.kind,
        NodeKind::ListPattern(_) | NodeKind::MapPattern(_) | NodeKind::TuplePattern(_)
    );
    let what = match (gives, payload) {
        (true, payload) => format!(
            "Where it doesn't leave the function, its value{} stands in for the pattern's payload, \
             and the pattern's names bind from it.",
            payload.map_or(String::new(), |x| format!(", {x},"))
        ),
        (false, Some(payload)) => format!(
            "Here it leaves the function ({how}); {payload} in its place would stand in for the \
             pattern's payload instead."
        ),
        (false, None) if has_no_payload => "It must leave the function (`return`, `break`, \
             `continue`, or a call that never returns), so the pattern's names are bound after it."
            .to_string(),
        (false, None) => format!(
            "Here it leaves the function ({how}), so the pattern's names are bound after it."
        ),
    };
    Some(Here {
        context: "binding",
        form: Some(form),
        text: Some(format!("{runs}. {what}")),
        ..Here::default()
    })
}
