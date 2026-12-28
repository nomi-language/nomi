//! Operands: literals, names, and what starts with a keyword or an opening
//! bracket.

use nomi_num::{Decimal, Int};
use nomi_text::quote::quote;

use super::comments::{comments_only, ListComments};
use super::confusion::is_mark;
use super::expr::can_start_operand;
use super::*;
use crate::precedence::{self, PREFIX};
use crate::strlit::decode_codepoint;

/// The code of the error for a `..` where a value is needed.
pub const DOT_DOT_OPERAND_CODE: &str = "dotdot-operand";
/// The code of the error for `.name` as a function.
pub const FIELD_SHORTHAND_CODE: &str = "field-shorthand";

pub(super) const EMPTY_ANON_STRUCT: &str = "an anonymous struct has at least one field";

pub(super) fn is_string_start(kind: T) -> bool {
    matches!(kind, T::StringStart | T::TripleStringStart) || is_plain_string(kind)
}

fn is_plain_string(kind: T) -> bool {
    matches!(
        kind,
        T::StringLit | T::TripleStringLit | T::RawStringLit | T::RawTripleStringLit
    )
}

/// Whether a string of any kind starts with a `kind`.
pub(super) fn is_any_string(kind: T) -> bool {
    is_string_start(kind) || is_tagged_string(kind)
}

fn is_tagged_string(kind: T) -> bool {
    matches!(
        kind,
        T::TaggedStringStart
            | T::TaggedTripleStringStart
            | T::TaggedStringLit
            | T::TaggedTripleStringLit
            | T::RawTaggedStringLit
            | T::RawTaggedTripleStringLit
    )
}

/// Reads an integer with its base prefix and underscores.
fn read_int(text: &str) -> Option<Int> {
    let lower = text.to_ascii_lowercase();
    let (base, digits) = if let Some(rest) = lower.strip_prefix("0x") {
        (16, rest)
    } else if let Some(rest) = lower.strip_prefix("0b") {
        (2, rest)
    } else if let Some(rest) = lower.strip_prefix("0o") {
        (8, rest)
    } else if lower.len() > 1 && lower.starts_with('0') {
        (8, &lower[1..])
    } else {
        (10, &*lower)
    };
    if base == 10 && !digits.contains('_') {
        return Int::parse(digits);
    }
    if digits.contains("__") || digits.ends_with('_') {
        return None;
    }
    let digits: Vec<Int> = digits
        .chars()
        .filter(|&c| c != '_')
        .map(|c| c.to_digit(base).map(|d| Int::from(i64::from(d))))
        .collect::<Option<_>>()?;
    if digits.is_empty() {
        return None;
    }
    Int::from_digits(&digits, &Int::from(i64::from(base)))
        .ok()
        .flatten()
}

fn read_float(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let between_digits = |i: usize| {
        let digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
        i > 0 && digit(bytes.get(i - 1)) && digit(bytes.get(i + 1))
    };
    let separates = text.match_indices('_').all(|(i, _)| between_digits(i));
    let value: f64 = text.replace('_', "").parse().ok()?;
    (separates && value.is_finite()).then_some(value)
}

/// Names the enum of `.Name` in `value`, when nothing has.
pub(super) fn set_enum(value: &mut Node, name: &str) {
    let set = |resolved: &mut Text| {
        if resolved.is_empty() {
            *resolved = name.into();
        }
    };
    let ty = match &mut value.kind {
        NodeKind::DotVariant(v) => return set(&mut v.resolved_enum),
        NodeKind::Call(call) => {
            if let NodeKind::DotVariant(v) = &mut call.func.kind {
                set(&mut v.resolved_enum);
            }
            return;
        }
        NodeKind::StructLit(lit) => &mut lit.type_name,
        NodeKind::ListLit(lit) => &mut lit.type_name,
        NodeKind::MapLit(lit) => &mut lit.type_name,
        _ => return,
    };
    if let Some(TypeKind::DotVariantType(v)) = ty.as_deref_mut().map(|ty| &mut ty.kind) {
        set(&mut v.resolved_enum);
    }
}

pub(super) fn tuple_with_hash(hash: &Token) -> ParseError {
    ParseError::new(hash.pos, "a tuple is written without `#`: `(a, b)`")
        .hint("a tuple is its parentheses alone")
        .fix(drop_mark(hash))
}

pub(super) fn dot_before_brace(dot: &Token) -> ParseError {
    ParseError::new(
        dot.pos,
        "an anonymous struct is written with its brace alone, `{x: 1}`, with no `.`",
    )
    .fix(drop_mark(dot))
}

/// The fix that removes the one byte `mark`.
pub(super) fn drop_mark(mark: &Token) -> Fix {
    let title = format!("Drop the `{}`", mark.text);
    Fix::replace(title, mark.pos, mark.pos.right(1), "")
}

fn missing_field_comma<X>(at: &Token, before: &str) -> Parsed<X> {
    fail(
        at.pos,
        format!("expected `,` or `}}` after the field `{before}`"),
    )
}

/// The first pipeline in `operand` outside parentheses.
fn bare_pipe(operand: &Node) -> Option<&Node> {
    match &operand.kind {
        NodeKind::Binary(n) if n.op.0 == "|>" => Some(operand),
        NodeKind::Binary(n) => bare_pipe(&n.left).or_else(|| bare_pipe(&n.right)),
        NodeKind::Unary(n) => bare_pipe(&n.right),
        NodeKind::Is(n) => bare_pipe(&n.value),
        NodeKind::Ascription(n) => bare_pipe(&n.value),
        NodeKind::RangeLit(n) => {
            let ends = [&n.start, &n.end];
            ends.into_iter().flatten().find_map(|end| bare_pipe(end))
        }
        _ => None,
    }
}

/// The `..head` that starts an update.
struct Update {
    head: Node,
    pos: Pos,
    /// Whether a comma follows it.
    separated: bool,
    /// What an error calls it.
    label: String,
}

impl Update {
    fn missing_comma<X>(&self, at: &Token) -> Parsed<X> {
        fail(
            at.pos,
            format!("expected `,` or `}}` after {}", self.label),
        )
    }
}

/// What a list or map literal holds: its items, and the spreads among them.
struct Items<X> {
    items: Vec<X>,
    spreads: Vec<Spread>,
    end_trivia: Vec<Trivia>,
}

impl<'t> Parser<'t> {
    /// Reads an operand, whose own expression ends before a `|>` with
    /// `stop_at_pipe`.
    pub(super) fn prefix_stop(&mut self, stop_at_pipe: bool) -> Parsed<Node> {
        let t = self.peek();
        if stop_at_pipe && t.kind == T::Fn {
            return Ok(self.lambda(true)?.up());
        }
        if stop_at_pipe && t.kind == T::Dbg {
            let next = self.peek_at(1);
            if next.pos.line == t.pos.line && can_start_operand(next.kind) {
                self.pos += 1;
                let expr = Some(Box::new(self.expr_stop(1, true)?));
                return Ok(self.node(Dbg { expr }, t.pos));
            }
        }
        self.prefix()
    }

    fn prefix(&mut self) -> Parsed<Node> {
        let t = self.peek();
        self.confused_operand()?;
        if let Some(width) = self.literal_name_ahead() {
            return self.named_literal(width);
        }
        match t.kind {
            T::Int
            | T::Float
            | T::Decimal
            | T::CodepointLit
            | T::StringLit
            | T::TripleStringLit
            | T::RawStringLit
            | T::RawTripleStringLit => {
                self.pos += 1;
                self.literal(t, "", t.pos)
            }
            T::Percent => {
                self.pos += 1;
                let next = self.peek();
                let is_operand = matches!(
                    next.kind,
                    T::Int
                        | T::Float
                        | T::Decimal
                        | T::Percent
                        | T::Ident
                        | T::TypeIdent
                        | T::LParen
                );
                if is_operand && t.touches(next) {
                    let sign = Pos::new(t.pos.line, next.pos.col - 1);
                    return Err(message::remainder(&Token::new(T::PercentSign, "%", sign)).into());
                }
                self.literal(t, "", t.pos)
            }
            T::TaggedStringLit
            | T::TaggedTripleStringLit
            | T::RawTaggedStringLit
            | T::RawTaggedTripleStringLit => {
                self.pos += 1;
                let text = StringText {
                    value: (&*t.text).into(),
                    dollars: Vec::new(),
                };
                let raw = matches!(t.kind, T::RawTaggedStringLit | T::RawTaggedTripleStringLit);
                Ok(self.tagged(t, raw, vec![StringPart::Text(text)]))
            }
            T::StringStart
            | T::TripleStringStart
            | T::TaggedStringStart
            | T::TaggedTripleStringStart => self.interpolated(),
            T::Not => Err(ParseError::new(
                t.pos,
                "`not` binds looser than comparisons and arithmetic, so it cannot be their operand",
            )
            .hint("put the negation in parentheses: `a == (not b)`")
            .into()),
            T::Assert | T::Refute => self.assertion(),
            T::Dbg => self.dbg(),
            T::Unreachable => self.unreachable_expr(),
            T::DotDot if self.dot_dot_as_operand() => Err(ParseError::new(
                t.pos,
                "`..` is not a value: write `old` for the value this field holds",
            )
            .code(DOT_DOT_OPERAND_CODE)
            .hint("inside an update, `old` is the value already at the field or key it is written in: `{..user, visits: old + 1}`")
            .fix(Fix::replace("Write `old`", t.pos, t.pos.right(2), "old"))
            .into()),
            T::DotDot | T::DotDotEq => fail(t.pos, "open-ended ranges have been removed; use `0..N` / `0..=N` for closed lower bound, `Range.from(N)` for unbounded ascending from N, `Range.naturals()` for unbounded from 0"),
            T::Minus | T::BitNot => {
                self.pos += 1;
                let right = Box::new(self.expr(PREFIX)?);
                let op = Op(if t.kind == T::Minus { "-" } else { "~~~" });
                Ok(self.node(Unary { op, right }, t.pos))
            }
            T::Try | T::Must => {
                self.pos += 1;
                let word = &t.text;
                if !can_start_operand(self.kind()) {
                    return fail(
                        t.pos,
                        format!("`{word}` needs an operand after it: `{word} parse(text)`"),
                    );
                }
                let min = precedence::operand(word, precedence::Side::Prefix);
                let expr = Box::new(self.expr(min)?);
                Ok(if t.kind == T::Must {
                    self.node(Unwrap { expr }, t.pos)
                } else {
                    self.node(TryOp { expr: Some(expr) }, t.pos)
                })
            }
            T::Underscore => {
                self.pos += 1;
                Ok(self.node(Ident { name: "_".into() }, t.pos))
            }
            T::Dot => self.dot_variant(),
            T::Ident | T::Path => self.name(),
            T::SelfKw => {
                self.pos += 1;
                Ok(self.node(SelfExpr {}, t.pos))
            }
            T::Fn => Ok(self.lambda(false)?.up()),
            T::Then | T::Tap => fail(
                t.pos,
                format!(
                    "`{0}` is a pipe stage: write `value |> {0} fn v -> ...`",
                    t.text
                ),
            ),
            T::TypeIdent => {
                self.pos += 1;
                let name = (&*t.text).into();
                let owner = self.node(TypeIdent { name }, t.pos);
                let member = self.peek_at(1);
                if !self.at(T::Dot) || member.kind != T::TypeIdent {
                    return Ok(owner);
                }
                self.pos += 2;
                Ok(self.field_access(owner, &member.text, member.pos, t.pos))
            }
            T::Case => self.case_expr(),
            T::If => self.if_expr(),
            T::LBracket => self.list(None, t.pos),
            T::Hash | T::PercentSign => self.sigil_error(false),
            T::LBrace if self.brace_opens_map(0) => self.map(),
            T::LBrace => self.anon_struct(),
            T::Begin => self.begin(),
            T::LParen => self.parenthesized(),
            _ if is_mark(t) && t.text == "!" => fail(
                t.pos,
                "Nomi spells logical not `not`: write `not x`, not `!x`",
            ),
            _ if !t.problem().is_empty() => Err(message::problem(t).into()),
            _ => {
                self.doubled_comma()?;
                self.unexpected(t)
            }
        }
    }

    /// The node for the literal `t`, with `sign` in front, written at `pos`.
    pub(super) fn literal(&mut self, t: &Token, sign: &str, pos: Pos) -> Parsed<Node> {
        let invalid = |what: &str| fail(t.pos, format!("invalid {what} {}", quote(t.text.as_bytes())));
        let lexeme: Text = format!("{sign}{}", t.text).into();
        let kind: NodeKind = match t.kind {
            T::Int => match read_int(&t.text) {
                Some(n) if sign.is_empty() => IntLit { value: n, lexeme }.into(),
                Some(n) => IntLit { value: -&n, lexeme }.into(),
                None => return invalid("integer"),
            },
            T::Float => match read_float(&t.text) {
                Some(x) if sign.is_empty() => FloatLit { value: x, lexeme }.into(),
                Some(x) => FloatLit { value: -x, lexeme }.into(),
                None => return invalid("float"),
            },
            T::Decimal => match Decimal::parse_lexeme(&t.text) {
                Some(_) => DecimalLit { lexeme }.into(),
                None => return invalid("decimal"),
            },
            T::Percent => {
                match Decimal::parse_lexeme(t.text.strip_suffix('%').unwrap_or(&t.text)) {
                    Some(_) => PercentLit { lexeme }.into(),
                    None => return invalid("percent literal"),
                }
            }
            T::CodepointLit => CodepointLit {
                value: decode_codepoint(&t.text).unwrap_or_default(),
                lexeme,
            }
            .into(),
            _ => string_of(t).into(),
        };
        Ok(self.node(kind, pos))
    }

    fn tagged(&mut self, t: &Token, raw: bool, parts: Vec<StringPart>) -> Node {
        let triple = matches!(
            t.kind,
            T::TaggedTripleStringLit | T::RawTaggedTripleStringLit | T::TaggedTripleStringStart
        );
        let string = TaggedString {
            tag: t.tag().into(),
            raw,
            triple,
            parts,
            body_col: if triple { t.indent() + 1 } else { 0 },
        };
        self.node(string, t.pos)
    }

    /// Reads a string with `${…}` in it.
    fn interpolated(&mut self) -> Parsed<Node> {
        let open = self.peek();
        let is_tagged = is_tagged_string(open.kind);
        let triple = matches!(open.kind, T::TripleStringStart | T::TaggedTripleStringStart);
        let (part, end) = if triple {
            (T::TripleStringPart, T::TripleStringEnd)
        } else {
            (T::StringPart, T::StringEnd)
        };
        let what = if is_tagged {
            "interpolated tagged string"
        } else {
            "interpolated string"
        };
        let mut parts = Vec::new();
        loop {
            let t = self.peek();
            let is_open = parts.is_empty() && std::ptr::eq(t, open);
            if self.at_end() {
                return fail(open.pos, format!("unterminated {what}"));
            }
            if !is_open && t.kind != part && t.kind != end {
                return message::unexpected_in(t, what, "");
            }
            self.pos += 1;
            if !t.text.is_empty() {
                parts.push(StringPart::Text(StringText {
                    value: (&*t.text).into(),
                    dollars: if is_tagged {
                        Vec::new()
                    } else {
                        t.dollars().to_vec()
                    },
                }));
            }
            if t.kind == end {
                break;
            }
            let expr = Box::new(self.expr(1)?);
            parts.push(StringPart::Expr(StringExpr { expr }));
        }
        if is_tagged {
            return Ok(self.tagged(open, false, parts));
        }
        let string = StringInterp {
            parts,
            triple,
            end: open.end.filter(|_| triple).unwrap_or_default(),
            source: open.source().into(),
        };
        Ok(self.node(string, open.pos))
    }

    /// Whether the `..` here stands where a value is needed, and is no range
    /// without a start.
    fn dot_dot_as_operand(&self) -> bool {
        let next = self.peek_at(1).kind;
        matches!(next, T::Plus | T::Minus | T::Star | T::Slash | T::As) || !can_start_operand(next)
    }

    /// Whether the `..` here is an item's first operand, not a spread.
    fn dot_dot_starts_item(&self) -> bool {
        let next = self.peek_at(1).kind;
        self.dot_dot_as_operand()
            && !matches!(next, T::Minus | T::DotDot | T::DotDotEq)
            && precedence::infix(next) > 0
    }

    fn dbg(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        if self.peek().pos.line != keyword.pos.line || !can_start_operand(self.kind()) {
            return Ok(self.node(Dbg { expr: None }, keyword.pos));
        }
        let first = self.pos;
        let expr = self.expr(1)?;
        if let Some(pipe) = bare_pipe(&expr) {
            return Err(self.dbg_over_pipe(keyword, first, &expr, pipe).into());
        }
        let expr = Some(Box::new(expr));
        Ok(self.node(Dbg { expr }, keyword.pos))
    }

    /// The error for a `dbg` in front of `operand`, which starts at token
    /// `first` and holds `pipe`.
    fn dbg_over_pipe(
        &self,
        keyword: &Token,
        first: usize,
        operand: &Node,
        pipe: &Node,
    ) -> ParseError {
        let e = ParseError::new(keyword.pos, "a `dbg` in a pipeline is a stage of its own: write `|> dbg` after the stage whose value you want to see")
            .hint("to see the head's value, put the `dbg` and the head in parentheses: `(dbg x) |> f()`");
        let start = self.tokens[first].pos;
        let end = self.previous().map_or(start, Token::finish);
        let edit = |start: Pos, end: Pos, text: String| Edit { start, end, text };
        let fix = |title: &str, edits: Vec<Edit>| Fix {
            title: title.into(),
            edits,
            ..Fix::default()
        };
        let value = match &operand.kind {
            NodeKind::Ascription(n) => &n.value,
            _ => operand,
        };
        if value.head.id != pipe.head.id {
            let edits = vec![
                edit(start, start, "(".into()),
                edit(end, end, ")".into()),
            ];
            return e.fix(fix("Put the `dbg`'s operand in parentheses", edits));
        }
        let before = first.checked_sub(2).map(|i| self.tokens[i].kind);
        let is_operand = before.is_some_and(|kind| match kind {
            T::LParen | T::Dot => false,
            T::Not | T::Try | T::Must | T::BitNot | T::Then | T::Else => true,
            _ => precedence::infix(kind) > 0,
        });
        let (open, stage) = if is_operand {
            ("(", " |> dbg)".to_string())
        } else {
            let read = &self.tokens[first..self.pos];
            let at = read.iter().rposition(|t| t.pos == pipe.head.pos);
            let above = at.and_then(|i| read.get(i.checked_sub(1)?));
            let col = pipe.head.pos.col as usize;
            if above.is_some_and(|t| t.pos.line < pipe.head.pos.line) {
                ("", format!("\n{}|> dbg", " ".repeat(col - 1)))
            } else {
                ("", " |> dbg".to_string())
            }
        };
        let edits = vec![edit(keyword.pos, start, open.into()), edit(end, end, stage)];
        e.fix(fix(
            "Write `|> dbg` as the pipeline's last stage",
            edits,
        ))
    }

    /// Reads the reason after `todo` or `unreachable`, when there is one on
    /// the line of `keyword`. `what` is how an error calls it.
    fn reason(&mut self, keyword: &Token, what: &str) -> Parsed<Option<Box<Syntax<StringLit>>>> {
        let next = self.peek();
        if next.pos.line != keyword.pos.line {
            return Ok(None);
        }
        if is_plain_string(next.kind) {
            let start = self.pos;
            self.pos += 1;
            let mut reason = self.one(string_of(next), next.pos);
            self.record_span(&mut reason, start);
            return Ok(Some(Box::new(reason)));
        }
        if is_string_start(next.kind) || is_tagged_string(next.kind) {
            return fail(
                next.pos,
                format!("{what} reason is a plain string literal: it cannot interpolate or carry a tag"),
            );
        }
        Ok(None)
    }

    fn todo(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let reason = self.reason(keyword, "a `todo`")?;
        Ok(self.node(Todo { reason }, keyword.pos))
    }

    fn unreachable_expr(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let reason = self.reason(keyword, "an `unreachable`")?;
        if reason.is_none() {
            return Err(
                ParseError::new(keyword.pos, "`unreachable` needs a reason")
                    .hint("write the invariant it claims, as in `unreachable \"every student is listed\"`")
                    .into(),
            );
        }
        Ok(self.node(Unreachable { reason }, keyword.pos))
    }

    /// Reads `.Name`.
    fn dot_variant(&mut self) -> Parsed<Node> {
        let dot = self.peek();
        if self.at_struct_open(0) {
            return Err(dot_before_brace(dot).into());
        }
        let name = self.peek_at(1);
        if name.kind == T::Ident {
            let mut path = String::new();
            let mut i = 0;
            while self.peek_at(i).kind == T::Dot && self.peek_at(i + 1).kind == T::Ident {
                path.push('.');
                path.push_str(&self.peek_at(i + 1).text);
                i += 2;
            }
            return Err(ParseError::new(dot.pos, format!("Nomi has no `{path}` shorthand: to read a field in a function, write a lambda such as `fn x -> x{path}`"))
                .code(FIELD_SHORTHAND_CODE)
                .into());
        }
        if name.kind != T::TypeIdent {
            return fail(dot.pos, "expected a variant name after '.'");
        }
        self.pos += 2;
        let variant = DotVariant {
            name: (&*name.text).into(),
            resolved_enum: "".into(),
        };
        Ok(self.node(variant, dot.pos))
    }

    /// Reads a name, or what a name that is a word somewhere opens.
    fn name(&mut self) -> Parsed<Node> {
        let t = self.peek();
        if let Some(head) = self.concurrent_head() {
            return self.concurrent(head);
        }
        let next = self.peek_at(1);
        if t.is_word("todo")
            && next.pos.line == t.pos.line
            && (is_string_start(next.kind) || is_tagged_string(next.kind))
        {
            return self.todo();
        }
        self.pos += 1;
        if t.kind == T::Path {
            if !self.at(T::Dot) {
                return paths::path_alone(t);
            }
            let segments = paths::segments(t);
            return Ok(self.node(FilePath { segments }, t.pos));
        }
        let name = (&*t.text).into();
        Ok(self.node(Ident { name }, t.pos))
    }

    // Literals that name their type.

    /// How many tokens the type's name is that starts here with its `[` or
    /// `{` after it.
    fn literal_name_ahead(&self) -> Option<usize> {
        let first = self.peek();
        let more = |from: usize| {
            let mut i = from;
            while self.peek_at(i).kind == T::Dot && self.peek_at(i + 1).kind == T::TypeIdent {
                i += 2;
            }
            i
        };
        let width = match first.kind {
            T::Dot if self.peek_at(1).kind == T::TypeIdent => 2,
            T::TypeIdent => more(1),
            T::Ident | T::Path => Some(more(1)).filter(|&width| width > 1)?,
            _ => return None,
        };
        let (last, open) = (self.peek_at(width - 1), self.peek_at(width));
        let opens = match open.kind {
            T::LBracket => true,
            T::LBrace => {
                open.pos.line == last.pos.line
                    && (first.kind != T::Dot || first.touches(self.peek_at(1)))
            }
            _ => false,
        };
        opens.then_some(width)
    }

    /// Reads the literal whose type's name is `width` tokens.
    fn named_literal(&mut self, width: usize) -> Parsed<Node> {
        let pos = self.peek().pos;
        let is_map = self.brace_opens_map(width) && !self.brace_is_empty(width);
        let name = self.literal_name();
        if self.at(T::LBracket) {
            return self.list(Some(name), pos);
        }
        if !is_map {
            return self.named_struct(name, pos);
        }
        self.pos += 1;
        self.skip_separators();
        let items = self.map_entries(pos.line, Vec::new(), None)?;
        Ok(self.map_of(Some(name), items, pos))
    }

    /// Reads `Name`, `file.Name` or `.Name`.
    pub(super) fn literal_name(&mut self) -> TypeExpr {
        let first = self.next();
        if first.kind == T::Dot {
            let name = (&*self.next().text).into();
            let resolved_enum = "".into();
            let ty = DotVariantType {
                name,
                resolved_enum,
            };
            return self.type_node(ty, first.pos);
        }
        self.dotted_type(first, false)
    }

    /// Reads the `.Name`s after `first`, or with `any_name` the `.name`s too,
    /// and answers the type they name.
    pub(super) fn dotted_type(&mut self, first: &Token, any_name: bool) -> TypeExpr {
        let mut names: Vec<&str> = Vec::new();
        let (mut last, mut last_pos) = (&*first.text, first.pos);
        while self.at(T::Dot) {
            let name = self.peek_at(1);
            if name.kind != T::TypeIdent && !(any_name && name.kind == T::Ident) {
                break;
            }
            names.push(last);
            (last, last_pos) = (&*name.text, name.pos);
            self.pos += 2;
        }
        let member = self.type_node(SimpleType { name: last.into() }, last_pos);
        if names.is_empty() {
            return member;
        }
        let ty = QualifiedType {
            module: names.join(".").into(),
            path: paths::segments(first),
            member: Box::new(member),
        };
        self.type_node(ty, first.pos)
    }

    pub(super) fn at_struct_open(&self, offset: usize) -> bool {
        let (dot, brace) = (self.peek_at(offset), self.peek_at(offset + 1));
        dot.kind == T::Dot && brace.kind == T::LBrace && dot.touches(brace)
    }

    fn brace_is_empty(&self, offset: usize) -> bool {
        let rest = self.tokens.get(self.pos + offset + 1..).unwrap_or(&[]);
        let next = rest.iter().find(|t| {
            !matches!(
                t.kind,
                T::Newline | T::BlankLine | T::Comment | T::DocComment | T::Semicolon
            )
        });
        next.is_some_and(|t| t.kind == T::RBrace)
    }

    /// Whether the brace `offset` tokens on opens a map: one with a `=>`, or
    /// with nothing but spreads, unless it is one alone.
    pub(super) fn brace_opens_map(&self, offset: usize) -> bool {
        let rest = self.tokens.get(self.pos + offset..).unwrap_or(&[]);
        let Some((open, inside)) = rest.split_first() else {
            return false;
        };
        if open.kind != T::LBrace {
            return false;
        }
        let (mut spreads, mut entries, mut depth) = (0, 0, 0);
        let mut at_start = true;
        for t in inside {
            match t.kind {
                T::Newline | T::BlankLine | T::Comment | T::DocComment => continue,
                T::Eof => return false,
                T::RBrace if depth == 0 => return entries == 0 && spreads != 1,
                T::FatArrow if depth == 0 => return true,
                T::Colon if depth == 0 => return false,
                T::Comma if depth == 0 => {
                    at_start = true;
                    continue;
                }
                _ => {}
            }
            if depth == 0 && std::mem::replace(&mut at_start, false) {
                if t.kind == T::DotDot {
                    spreads += 1;
                } else {
                    entries += 1;
                }
            }
            match t.kind {
                T::LBrace | T::LBracket | T::LParen => depth += 1,
                T::RBrace | T::RBracket | T::RParen => depth -= 1,
                _ => {}
            }
        }
        false
    }

    /// Rejects a `#` or a `%`, which other languages put before a literal.
    pub(super) fn sigil_error<X>(&self, in_pattern: bool) -> Parsed<X> {
        let (t, next) = (self.peek(), self.peek_at(1));
        let is_hash = t.kind == T::Hash;
        let touches = t.touches(next);
        if is_hash && touches && is_mark(next) && next.text == "!" {
            return fail(t.pos, "a `#!` line is allowed only as the first line of a file, starting at its first byte");
        }
        if is_hash && touches && next.kind == T::LParen {
            return Err(tuple_with_hash(t).into());
        }
        if !is_hash && !self.percent_opens_literal() {
            return Err(message::remainder(t).into());
        }
        if is_hash && !touches {
            if in_pattern {
                return fail(
                    t.pos,
                    format!("unexpected {} in pattern", message::shown(t)),
                );
            }
            return self.unexpected(t);
        }
        let sigil = &t.text;
        let message = match next.kind {
            T::LBrace if !is_hash && in_pattern => {
                "a map pattern is written without `%`: `{key => pattern}`".to_string()
            }
            T::LBrace if !is_hash => "a map is written without `%`: `{key => value}`".to_string(),
            T::LBrace => "a struct is written without `#`: `{name: value}`".to_string(),
            T::LBracket if in_pattern => format!("a pattern is written without `{sigil}`: `[...]` takes apart the list, vector or set it matches"),
            T::LBracket => {
                let (name, shape) = if is_hash {
                    ("Vector", "vector")
                } else {
                    ("Set", "set")
                };
                return Err(ParseError::new(t.pos, format!("a {shape} is written without `{sigil}`: `[1, 2]` where a {name} is expected, else `{name}[1, 2]`"))
                    .fix(Fix::replace(format!("Write `{name}`"), t.pos, t.pos.right(1), name))
                    .into());
            }
            _ => format!("a literal or pattern naming its type is written without `{sigil}`: `Name[...]`, `Name{{...}}`"),
        };
        Err(ParseError::new(t.pos, message).fix(drop_mark(t)).into())
    }

    fn percent_opens_literal(&self) -> bool {
        let (percent, next) = (self.peek(), self.peek_at(1));
        let names_type = |dot: usize| {
            self.peek_at(dot).kind == T::Dot && self.peek_at(dot + 1).kind == T::TypeIdent
        };
        percent.kind == T::PercentSign
            && percent.touches(next)
            && match next.kind {
                T::LBrace | T::LBracket | T::TypeIdent => true,
                T::Dot => names_type(1),
                T::Ident => names_type(2),
                _ => false,
            }
    }

    // Lists and maps.

    /// Reads `[…]`.
    fn list(&mut self, type_name: Option<TypeExpr>, pos: Pos) -> Parsed<Node> {
        let open = self.next();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        let mut all: Vec<Node> = Vec::new();
        let mut spreads = Vec::new();
        let mut has_bare = false;
        let end_trivia = loop {
            self.skip_list_breaks();
            self.list_after(&mut list);
            self.skip_list_breaks();
            if self.accept(T::RBracket) {
                break list.end(&mut all);
            }
            let at = self.peek();
            let mut item = if at.kind == T::DotDot && !self.dot_dot_starts_item() {
                spreads.push((all.len(), at.pos));
                self.spread_head(T::RBracket, "list literal", &mut has_bare)?
            } else {
                self.expr(1)?
            };
            list.item(all.len(), &mut item);
            all.push(item);
            self.list_after(&mut list);
            self.skip_list_breaks();
            if self.at_end() {
                return fail(open.pos, "expected ']' to close list literal");
            }
            if !self.at(T::RBracket) && !self.accept(T::Comma) {
                return fail(self.peek().pos, "expected ',' or ']' in list literal");
            }
        };
        let Items { items, spreads, .. } = split_spreads(all, spreads);
        let lit = ListLit {
            type_name: type_name.map(Box::new),
            items,
            spreads,
            end_trivia,
        };
        Ok(self.node(lit, pos))
    }

    /// Reads `..` and its head, which is the value an update changes when
    /// none is written.
    fn spread_head(&mut self, close: T, what: &str, has_bare: &mut bool) -> Parsed<Node> {
        let pos = self.next().pos;
        if !self.pun_colon_ends(close) {
            self.skip_newlines();
            return self.expr(1);
        }
        if std::mem::replace(has_bare, true) {
            return fail(pos, format!("{what} takes one bare `..`"));
        }
        Ok(self.node(CurrentValue {}, pos))
    }

    /// Reads a map without a type's name.
    fn map(&mut self) -> Parsed<Node> {
        let pos = self.next().pos;
        let mut opening = self.leading_trivia();
        let mut update = None;
        if self.at(T::DotDot) {
            let first = self.update(&mut opening)?;
            if !first.separated {
                if let Some(next) = self.next_past_breaks() {
                    if next.kind != T::RBrace {
                        return first.missing_comma(next);
                    }
                }
            }
            update = Some(first);
        }
        let items = self.map_entries(pos.line, opening, update)?;
        Ok(self.map_of(None, items, pos))
    }

    fn map_of(&mut self, type_name: Option<TypeExpr>, items: Items<MapEntry>, pos: Pos) -> Node {
        let lit = MapLit {
            type_name: type_name.map(Box::new),
            entries: items.items,
            spreads: items.spreads,
            end_trivia: items.end_trivia,
        };
        self.node(lit, pos)
    }

    /// Reads a map's entries and its `}`, after the comments `opening` and
    /// `update`.
    fn map_entries(
        &mut self,
        line: u32,
        opening: Vec<Trivia>,
        update: Option<Update>,
    ) -> Parsed<Items<MapEntry>> {
        let mut has_bare = update
            .as_ref()
            .is_some_and(|u| matches!(u.head.kind, NodeKind::CurrentValue(_)));
        let mut list = ListComments::after(comments_only(opening));
        self.list_after(&mut list);
        // The keys and the spreads' heads, which the comments go to.
        let mut all: Vec<Node> = Vec::new();
        let mut spreads = Vec::new();
        let mut values = Vec::new();
        while !self.at_end() && !self.at(T::RBrace) {
            let at = self.peek();
            let mut item = if at.kind == T::DotDot {
                spreads.push((all.len(), at.pos));
                self.spread_head(T::RBrace, "map literal", &mut has_bare)?
            } else {
                self.expr(1)?
            };
            list.item(all.len(), &mut item);
            all.push(item);
            if at.kind != T::DotDot {
                if !self.accept(T::FatArrow) {
                    return fail(self.peek().pos, "expected '=>' in map literal");
                }
                values.push(self.expr(1)?);
            }
            let end = self.pos;
            self.list_separators(&mut list)?;
            if !self.comma_since(end) && !self.at_end() && !self.at(T::RBrace) {
                return fail(
                    self.peek().pos,
                    "expected `,` or `}` after the map entry",
                );
            }
        }
        if !self.accept(T::RBrace) {
            return self.error_on_line(line, "expected '}' to close map literal");
        }
        let end_trivia = list.end(&mut all);
        let split = split_spreads(all, spreads);
        let entries = split.items.into_iter().zip(values);
        let first = update.map(|u| Spread {
            head: Box::new(u.head),
            at: 0,
            pos: u.pos,
        });
        Ok(Items {
            items: entries
                .map(|(key, value)| MapEntry {
                    key: Box::new(key),
                    value: Box::new(value),
                })
                .collect(),
            spreads: first.into_iter().chain(split.spreads).collect(),
            end_trivia,
        })
    }

    // Structs.

    /// Reads the `..head` that starts an update, after the comments
    /// `opening`, which it takes when there are any.
    fn update(&mut self, opening: &mut Vec<Trivia>) -> Parsed<Update> {
        let pos = self.next().pos;
        let start = self.pos;
        let (same, own) = self.boundary_comments();
        let mut after: Vec<Trivia> = same.into_iter().chain(own).collect();
        let is_bare = self.pun_colon_ends(T::RBrace)
            || self.next_past_breaks().is_some_and(|t| t.kind == T::Ident) && self.field_ahead();
        let mut head = if is_bare {
            self.node(CurrentValue {}, pos)
        } else {
            self.skip_newlines();
            self.expr(1)?
        };
        let end = self.pos;
        let before = comments_only(opening.clone());
        if !before.is_empty() {
            let around = &mut head.head.comments_mut().item;
            around.before.splice(0..0, before);
            opening.clear();
        }
        let mut end_of = StructFieldVal {
            name: "".into(),
            value: Box::new(self.node(CurrentValue {}, pos)),
            leading_comments: Vec::new(),
            trailing: Vec::new(),
            source: "".into(),
            pos,
        };
        self.field_value_end(&mut end_of)?;
        after.extend(end_of.trailing);
        if !after.is_empty() {
            let around = &mut head.head.comments_mut().item;
            around.trailing.push(after.remove(0));
            around.after.extend(after);
        }
        Ok(Update {
            head,
            pos,
            separated: self.comma_since(end),
            label: self.spread_label(start, end),
        })
    }

    /// The next token that is no line end and no comment.
    pub(super) fn next_past_breaks(&self) -> Option<&'t Token<'t>> {
        let rest = self.tokens.get(self.pos..).unwrap_or(&[]);
        let next = rest.iter().find(|t| {
            !matches!(
                t.kind,
                T::Newline | T::Comment | T::BlankLine | T::Semicolon
            )
        })?;
        (next.kind != T::Eof).then_some(next)
    }

    /// Whether a field's `name:` is next, past line ends and comments.
    fn field_ahead(&self) -> bool {
        let rest = self.tokens.get(self.pos..).unwrap_or(&[]);
        let at = rest.iter().position(|t| {
            !matches!(
                t.kind,
                T::Newline | T::Comment | T::BlankLine | T::Semicolon
            )
        });
        at.is_some_and(|i| {
            rest[i].kind == T::Ident && rest.get(i + 1).is_some_and(|t| t.kind == T::Colon)
        })
    }

    fn spread_label(&self, from: usize, to: usize) -> String {
        let mut out = String::from("`..");
        for t in self.tokens.get(from..to).unwrap_or(&[]) {
            match t.kind {
                T::Ident | T::TypeIdent | T::Dot => out.push_str(&t.text),
                T::Newline | T::Comment | T::BlankLine | T::Semicolon => {}
                _ => return "the spread".into(),
            }
        }
        out.push('`');
        out
    }

    /// Reads `{field: value}`.
    fn anon_struct(&mut self) -> Parsed<Node> {
        let open = self.next();
        let mut opening = self.leading_trivia();
        let update = if self.at(T::DotDot) {
            Some(self.update(&mut opening)?)
        } else {
            None
        };
        let mut fields: Vec<StructFieldVal> = Vec::new();
        let mut separated = update.as_ref().is_none_or(|u| u.separated);
        let mut end_trivia = Vec::new();
        while !self.at_end() && !self.at(T::RBrace) {
            let leading = self.field_trivia();
            if self.at(T::RBrace) {
                end_trivia = leading;
                break;
            }
            let name = self.peek();
            if name.kind == T::DotDot {
                return fail(name.pos, "struct spread `..` must be the first element");
            }
            if name.kind != T::Ident {
                self.doubled_comma()?;
                message::keyword_as_name(name, "a field")?;
                return fail(name.pos, "expected field name in struct literal");
            }
            if !separated {
                match (fields.last(), &update) {
                    (Some(field), _) => return missing_field_comma(name, &field.name),
                    (None, Some(update)) => return update.missing_comma(name),
                    (None, None) => {}
                }
            }
            let (field, comma) = self.field_value("", leading)?;
            separated = comma;
            fields.push(field);
        }
        if !self.accept(T::RBrace) {
            return fail(open.pos, "expected '}' to close struct literal");
        }
        let before = fields
            .first_mut()
            .map_or(&mut end_trivia, |first| &mut first.leading_comments);
        before.splice(0..0, opening);
        if fields.is_empty() && update.is_none() {
            return fail(open.pos, EMPTY_ANON_STRUCT);
        }
        let (spread, spread_pos) = match update {
            Some(update) => (Some(Box::new(update.head)), update.pos),
            None => (None, Pos::default()),
        };
        let lit = StructLit {
            type_name: None,
            fields,
            positional: Vec::new(),
            spread,
            spread_pos,
            end_trivia,
        };
        Ok(self.node(lit, open.pos))
    }

    /// Reads the comments above a field, when the next token is one.
    pub(super) fn field_trivia(&mut self) -> Vec<Trivia> {
        if matches!(self.kind(), T::Comment | T::BlankLine) {
            return self.leading_trivia();
        }
        Vec::new()
    }

    /// Reads a field's name, value and separator, and answers whether that
    /// was a comma. `head` is how the literal's type is written.
    fn field_value(&mut self, head: &str, leading: Vec<Trivia>) -> Parsed<(StructFieldVal, bool)> {
        let name = self.next();
        let is_pun = self.field_colon(name, head)?;
        let value = if is_pun || self.pun_colon_ends(T::RBrace) {
            let name_text = (&*name.text).into();
            self.node(Ident { name: name_text }, name.pos)
        } else {
            self.expr(1)?
        };
        let mut field = StructFieldVal {
            name: (&*name.text).into(),
            value: Box::new(value),
            leading_comments: leading,
            trailing: Vec::new(),
            source: "".into(),
            pos: name.pos,
        };
        let comma = self.field_value_end(&mut field)?;
        Ok((field, comma))
    }

    /// Reads the `:` after a field's name, or answers that the name is alone.
    pub(super) fn field_colon(&mut self, name: &Token, head: &str) -> Parsed<bool> {
        if self.accept(T::Colon) {
            return Ok(false);
        }
        if !self.bare_field_ends() {
            return missing_field_comma(self.peek(), &name.text);
        }
        self.soft_error(pattern::bare_pun(name, head));
        Ok(true)
    }

    /// Reads the fields of a struct whose type is named.
    fn named_struct(&mut self, type_name: TypeExpr, pos: Pos) -> Parsed<Node> {
        self.pos += 1;
        self.skip_separators();
        let head = types::spelling(&type_name);
        let mut fields: Vec<StructFieldVal> = Vec::new();
        let mut positional = Vec::new();
        let mut end_trivia = Vec::new();
        let (mut separated, mut after_positional) = (true, false);
        while !self.at_end() && !self.at(T::RBrace) {
            let leading = self.field_trivia();
            if self.at(T::RBrace) {
                end_trivia = leading;
                break;
            }
            let at = self.peek();
            if at.kind == T::DotDot {
                return fail(at.pos, "struct spread `..` has no named form; write `{..base, field: value}` — the spread head carries the type");
            }
            let is_positional = self.at_positional_value();
            if !separated && (at.kind == T::Ident || is_positional) {
                match fields.last() {
                    Some(field) if !after_positional => {
                        return missing_field_comma(at, &field.name)
                    }
                    _ => return fail(at.pos, "expected `,` or `}` after the value"),
                }
            }
            after_positional = is_positional;
            if !is_positional {
                let (field, comma) = self.field_value(&head, leading)?;
                separated = comma;
                fields.push(field);
                continue;
            }
            self.doubled_comma()?;
            if self.peek_at(1).kind == T::Colon {
                message::keyword_as_name(at, "a field")?;
            }
            let (start, errors) = (self.pos, self.errors.len());
            let Ok(value) = self.expr(1) else {
                self.pos = start;
                self.errors.truncate(errors);
                return fail(at.pos, "expected field name in struct literal");
            };
            let mut field = StructFieldVal {
                name: "".into(),
                value: Box::new(value),
                leading_comments: leading,
                trailing: Vec::new(),
                source: self.tokens_text(start, self.pos, "").into(),
                pos: at.pos,
            };
            separated = self.field_value_end(&mut field)?;
            positional.push(field);
        }
        if !self.accept(T::RBrace) {
            return self.error_on_line(pos.line, "expected '}' to close struct literal");
        }
        let lit = StructLit {
            type_name: Some(Box::new(type_name)),
            fields,
            positional,
            spread: None,
            spread_pos: Pos::default(),
            end_trivia,
        };
        Ok(self.node(lit, pos))
    }

    /// Whether a value without a field's name stands here.
    fn at_positional_value(&self) -> bool {
        !self.at(T::Ident)
            || !matches!(
                self.peek_at(1).kind,
                T::Colon
                    | T::Comma
                    | T::RBrace
                    | T::Newline
                    | T::Semicolon
                    | T::Comment
                    | T::BlankLine
                    | T::Eof
                    | T::Eq
                    | T::Ident
                    | T::TypeIdent
            )
    }

    /// Whether nothing stands here before the next comma or `close`, as after
    /// the `:` of `{name:}`.
    pub(super) fn pun_colon_ends(&self, close: T) -> bool {
        self.pun_colon_ends_from(self.pos, close)
    }

    /// [`Parser::pun_colon_ends`] for the colon `offset` tokens on.
    pub(super) fn pun_colon_ends_at(&self, offset: usize, close: T) -> bool {
        self.pun_colon_ends_from(self.pos + offset + 1, close)
    }

    fn pun_colon_ends_from(&self, from: usize, close: T) -> bool {
        let rest = self.tokens.get(from..).unwrap_or(&[]);
        let next = rest
            .iter()
            .find(|t| !matches!(t.kind, T::Newline | T::Comment | T::BlankLine));
        next.is_some_and(|t| t.kind == T::Comma || t.kind == close)
    }

    pub(super) fn bare_field_ends(&self) -> bool {
        matches!(
            self.kind(),
            T::Comma
                | T::RBrace
                | T::Newline
                | T::Semicolon
                | T::Comment
                | T::BlankLine
                | T::Eof
        )
    }

    /// Reads `(expr)` or a tuple.
    fn parenthesized(&mut self) -> Parsed<Node> {
        let open = self.next();
        let mut list = ListComments::default();
        self.list_gap(&mut list);
        if self.at(T::RParen) {
            return fail(open.pos, "`()` is no value: a tuple has at least two elements, and the empty value is `Unit`");
        }
        let mut items: Vec<Node> = Vec::new();
        let mut has_comma = false;
        loop {
            let mut item = self.expr(1)?;
            list.item(items.len(), &mut item);
            items.push(item);
            self.list_gap(&mut list);
            if !self.accept(T::Comma) {
                break;
            }
            has_comma = true;
            self.list_gap(&mut list);
            if matches!(self.kind(), T::Eof | T::RParen) {
                break;
            }
        }
        let next = self.peek();
        if next.kind != T::RParen {
            if has_comma {
                return fail(next.pos, "expected ',' or ')' after a tuple element");
            }
            if message::is_binary_only(next.kind) {
                return self.unexpected(next);
            }
            return fail(next.pos, "expected ')' after expression");
        }
        if items.len() < 2 && has_comma {
            return fail(open.pos, "a tuple has at least two elements; `(x)` is grouping. Use a struct or distinct type if you need a wrapper");
        }
        list.close(&mut items);
        self.pos += 1;
        if items.len() > 1 {
            return Ok(self.node(TupleLit { items }, open.pos));
        }
        match items.pop() {
            Some(item) => {
                let expr = Box::new(item);
                Ok(self.node(GroupedExpr { expr }, open.pos))
            }
            None => self.unexpected(next),
        }
    }
}

/// The string `t` is, without interpolation.
pub(super) fn string_of(t: &Token) -> StringLit {
    let triple = matches!(t.kind, T::TripleStringLit | T::RawTripleStringLit);
    let raw = matches!(t.kind, T::RawStringLit | T::RawTripleStringLit);
    StringLit {
        value: (&*t.text).into(),
        triple,
        raw,
        end: t.end.filter(|_| triple).unwrap_or_default(),
        dollars: if raw {
            Vec::new()
        } else {
            t.dollars().to_vec()
        },
        source: if t.kind == T::StringLit {
            t.source().into()
        } else {
            "".into()
        },
    }
}

/// `all` apart: the items, and the heads at the indexes `at` as spreads.
fn split_spreads(all: Vec<Node>, at: Vec<(usize, Pos)>) -> Items<Node> {
    let mut items = Vec::new();
    let mut spreads = Vec::new();
    let mut at = at.into_iter().peekable();
    for (i, node) in all.into_iter().enumerate() {
        match at.next_if(|(index, _)| *index == i) {
            Some((_, pos)) => spreads.push(Spread {
                head: Box::new(node),
                at: items.len() as u32,
                pos,
            }),
            None => items.push(node),
        }
    }
    Items {
        items,
        spreads,
        end_trivia: Vec::new(),
    }
}
