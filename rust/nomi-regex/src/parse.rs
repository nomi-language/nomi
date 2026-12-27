//! Go's `regexp/syntax` parser, in the mode `regexp.Compile` parses with
//! (`syntax.Perl`): what it accepts, what it reads a pattern as, and the text
//! of each error.
//!
//! The parser keeps a stack of parsed pieces, as Go's does, and joins them at
//! a `|` or a `)`. An alternation is factored as Go factors it
//! ([`Parser::factor`]), since the limits on a pattern's size and depth count
//! the pieces the parser has made. For the same reason a piece Go would use
//! again is used again here, and the size of one is worked out when Go works
//! it out.

use crate::class::{self, Class, MAX_RUNE};

/// Why a pattern does not compile, as Go's `syntax.Error` prints it.
#[derive(Debug)]
pub(crate) struct Error {
    code: &'static str,
    expr: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "error parsing regexp: {}: `{}`", self.code, self.expr)
    }
}

fn fail<T>(code: &'static str, expr: &str) -> Result<T, Error> {
    Err(Error {
        code,
        expr: expr.to_string(),
    })
}

const INVALID_CHAR_RANGE: &str = "invalid character class range";
const INVALID_ESCAPE: &str = "invalid escape sequence";
const INVALID_NAMED_CAPTURE: &str = "invalid named capture";
const INVALID_PERL_OP: &str = "invalid or unsupported Perl syntax";
const INVALID_REPEAT_OP: &str = "invalid nested repetition operator";
const INVALID_REPEAT_SIZE: &str = "invalid repeat count";
const LARGE: &str = "expression too large";
const MISSING_BRACKET: &str = "missing closing ]";
const MISSING_PAREN: &str = "missing closing )";
const MISSING_REPEAT_ARGUMENT: &str = "missing argument to repetition operator";
const NESTING_DEPTH: &str = "expression nests too deeply";
const TRAILING_BACKSLASH: &str = "trailing backslash at end of expression";
const UNEXPECTED_PAREN: &str = "unexpected )";

/// The most copies of a piece repetitions may ask for.
const MAX_REPEAT: i64 = 1000;
/// The most pieces one may be nested in.
const MAX_HEIGHT: usize = 1000;
/// The most instructions of Go's a pattern may compile to.
const MAX_SIZE: i64 = (128 << 20) / 40;
/// The most code points and range ends the pieces may hold.
const MAX_RUNES: usize = (128 << 20) / 4;

/// The flags a pattern sets, a bit each.
type Flags = u8;
pub(crate) const FOLD_CASE: Flags = 1;
const DOT_NL: Flags = 2;
const ONE_LINE: Flags = 4;
pub(crate) const NON_GREEDY: Flags = 8;
/// A [`Kind::EndText`] that is a `$`. Go tells the two apart when it asks
/// whether two pieces are equal.
const WAS_DOLLAR: Flags = 16;

/// A piece of a pattern, by its place in [`Tree::nodes`].
pub(crate) type Id = usize;

pub(crate) struct Node {
    pub(crate) kind: Kind,
    pub(crate) flags: Flags,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Kind {
    NoMatch,
    Empty,
    Literal(Vec<u32>),
    Class(Class),
    AnyNotNl,
    Any,
    BeginLine,
    EndLine,
    BeginText,
    EndText,
    WordBoundary,
    NoWordBoundary,
    /// A group and its number, from 1.
    Capture(usize, Id),
    Star(Id),
    Plus(Id),
    Quest(Id),
    /// At least and at most so many, the second -1 when there is no most.
    Repeat(i64, i64, Id),
    Concat(Vec<Id>),
    Alternate(Vec<Id>),
    /// On the parser's stack only: a `(`, with its group's number, and a `|`.
    LeftParen(Option<usize>),
    VerticalBar,
}

impl Kind {
    fn subs(&self) -> &[Id] {
        match self {
            Kind::Concat(subs) | Kind::Alternate(subs) => subs,
            Kind::Capture(_, sub)
            | Kind::Star(sub)
            | Kind::Plus(sub)
            | Kind::Quest(sub)
            | Kind::Repeat(_, _, sub) => std::slice::from_ref(sub),
            _ => &[],
        }
    }

    fn is_pseudo(&self) -> bool {
        matches!(self, Kind::LeftParen(_) | Kind::VerticalBar)
    }

    /// How much one that matches a single code point can hold: a literal
    /// less than a class, a class by its ranges. `None` for any other.
    fn single(&self) -> Option<(u8, usize)> {
        match self {
            Kind::Literal(runes) if runes.len() == 1 => Some((0, 0)),
            Kind::Class(class) => Some((1, class.len())),
            Kind::AnyNotNl => Some((2, 0)),
            Kind::Any => Some((3, 0)),
            _ => None,
        }
    }
}

/// A parsed pattern.
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
    pub(crate) root: Id,
    /// Each group's name from group 1, empty for one without.
    pub(crate) names: Vec<String>,
}

pub(crate) fn parse(pattern: &str) -> Result<Tree, Error> {
    let mut parser = Parser {
        pattern,
        flags: ONE_LINE,
        nodes: Vec::new(),
        free: Vec::new(),
        stack: Vec::new(),
        names: Vec::new(),
        rune_count: 0,
        repeats: 1,
        sizes: None,
        heights: None,
    };
    let root = parser.run()?;
    Ok(Tree {
        nodes: parser.nodes,
        root,
        names: parser.names,
    })
}

struct Parser<'p> {
    pattern: &'p str,
    flags: Flags,
    nodes: Vec<Node>,
    /// The nodes no piece holds, to use again.
    free: Vec<Id>,
    stack: Vec<Id>,
    names: Vec<String>,
    rune_count: usize,
    /// The product of the repetitions seen, while `sizes` is `None`.
    repeats: i64,
    /// The size of each node, once the pattern is large enough to count it.
    sizes: Option<Vec<Option<i64>>>,
    /// The height of each node, once there are enough of them.
    heights: Option<Vec<Option<usize>>>,
}

impl<'p> Parser<'p> {
    fn node(&mut self, kind: Kind, flags: Flags) -> Id {
        let node = Node { kind, flags };
        if let Some(id) = self.free.pop() {
            self.nodes[id] = node;
            return id;
        }
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Lets a node no piece holds be used again.
    fn reuse(&mut self, id: Id) {
        if let Some(heights) = &mut self.heights {
            store(heights, id, None);
        }
        self.free.push(id);
    }

    fn check_limits(&mut self, id: Id) -> Result<(), Error> {
        if self.rune_count > MAX_RUNES {
            return fail(LARGE, self.pattern);
        }
        self.check_size(id)?;
        self.check_height(id)
    }

    fn check_size(&mut self, id: Id) -> Result<(), Error> {
        if self.sizes.is_none() {
            if let Kind::Repeat(min, max, _) = self.nodes[id].kind {
                let n = if max == -1 { min } else { max }.max(1);
                if n > MAX_SIZE / self.repeats {
                    self.repeats = MAX_SIZE;
                } else {
                    self.repeats *= n;
                }
            }
            if (self.nodes.len() as i64) < MAX_SIZE / self.repeats {
                return Ok(());
            }
            self.sizes = Some(Vec::new());
            for at in 0..self.stack.len() {
                self.check_size(self.stack[at])?;
            }
        }
        if self.calc_size(id, true) > MAX_SIZE {
            return fail(LARGE, self.pattern);
        }
        Ok(())
    }

    /// How many instructions Go compiles a node to, as it last worked it out
    /// unless `force` is set.
    fn calc_size(&mut self, id: Id, force: bool) -> i64 {
        if !force {
            if let Some(size) = known(&self.sizes, id) {
                return size;
            }
        }
        let mut subs = 0;
        for at in 0..self.nodes[id].kind.subs().len() {
            subs += self.calc_size(self.nodes[id].kind.subs()[at], false);
        }
        let size = match &self.nodes[id].kind {
            Kind::Literal(runes) => runes.len() as i64,
            Kind::Capture(..) | Kind::Star(_) => 2 + subs,
            Kind::Plus(_) | Kind::Quest(_) => 1 + subs,
            Kind::Concat(_) => subs,
            Kind::Alternate(all) => subs + (all.len() as i64 - 1).max(0),
            Kind::Repeat(0, -1, _) => 2 + subs,
            Kind::Repeat(min, -1, _) => 1 + min * subs,
            Kind::Repeat(min, max, _) => max * subs + (max - min),
            _ => 0,
        };
        let size = size.max(1);
        if let Some(sizes) = &mut self.sizes {
            store(sizes, id, Some(size));
        }
        size
    }

    fn check_height(&mut self, id: Id) -> Result<(), Error> {
        if self.nodes.len() < MAX_HEIGHT {
            return Ok(());
        }
        if self.heights.is_none() {
            self.heights = Some(Vec::new());
            for at in 0..self.stack.len() {
                self.check_height(self.stack[at])?;
            }
        }
        if self.calc_height(id, true) > MAX_HEIGHT {
            return fail(NESTING_DEPTH, self.pattern);
        }
        Ok(())
    }

    fn calc_height(&mut self, id: Id, force: bool) -> usize {
        if !force {
            if let Some(height) = known(&self.heights, id) {
                return height;
            }
        }
        let mut height = 1;
        for at in 0..self.nodes[id].kind.subs().len() {
            height = height.max(1 + self.calc_height(self.nodes[id].kind.subs()[at], false));
        }
        if let Some(heights) = &mut self.heights {
            store(heights, id, Some(height));
        }
        height
    }

    /// Puts a piece on the stack. A class of one code point, or of the two
    /// cases of one, goes there as a literal.
    fn push(&mut self, id: Id) -> Result<(), Error> {
        let node = &self.nodes[id];
        let mut literal = None;
        match &node.kind {
            Kind::Literal(runes) => self.rune_count += runes.len(),
            Kind::Class(class) => {
                self.rune_count += 2 * class.len();
                let pair = match class[..] {
                    [(lo, hi)] if lo == hi => {
                        literal = Some((lo, self.flags & !FOLD_CASE));
                        None
                    }
                    [(a, b), (c, d)] if a == b && c == d => Some((a, c)),
                    [(lo, hi)] if lo + 1 == hi => Some((lo, hi)),
                    _ => None,
                };
                if let Some((a, b)) = pair {
                    if class::simple_fold(a) == b && class::simple_fold(b) == a {
                        literal = Some((a, self.flags | FOLD_CASE));
                    }
                }
            }
            _ => {}
        }
        if self.maybe_concat(literal) {
            return Ok(());
        }
        if let Some((rune, flags)) = literal {
            self.nodes[id] = Node {
                kind: Kind::Literal(vec![rune]),
                flags,
            };
        }
        self.stack.push(id);
        self.check_limits(id)
    }

    /// Joins the two literals on top of the stack into one, which no
    /// repetition can reach now. `next`, a literal about to be pushed, then
    /// takes the place of the upper one, and the answer is whether it did.
    fn maybe_concat(&mut self, next: Option<(u32, Flags)>) -> bool {
        let [.., lower, upper] = self.stack[..] else {
            return false;
        };
        let (Kind::Literal(_), Kind::Literal(tail)) =
            (&self.nodes[lower].kind, &self.nodes[upper].kind)
        else {
            return false;
        };
        if (self.nodes[lower].flags ^ self.nodes[upper].flags) & FOLD_CASE != 0 {
            return false;
        }
        let tail = tail.clone();
        if let Kind::Literal(runes) = &mut self.nodes[lower].kind {
            runes.extend(tail);
        }
        if let Some((rune, flags)) = next {
            self.nodes[upper] = Node {
                kind: Kind::Literal(vec![rune]),
                flags,
            };
            return true;
        }
        self.stack.pop();
        self.reuse(upper);
        false
    }

    fn literal(&mut self, rune: u32) -> Result<(), Error> {
        let rune = if self.flags & FOLD_CASE != 0 {
            class::orbit(rune).fold(rune, u32::min)
        } else {
            rune
        };
        self.op(Kind::Literal(vec![rune]))
    }

    fn op(&mut self, kind: Kind) -> Result<(), Error> {
        let id = self.node(kind, self.flags);
        self.push(id)
    }

    /// Repeats the piece on top of the stack. `before` is the pattern from the
    /// operator on, `after` what follows it, and `last` the pattern from the
    /// operator just before this one on, empty when there is none. The answer
    /// is what is left of the pattern.
    fn repeat(
        &mut self,
        kind: fn(i64, i64, Id) -> Kind,
        (min, max): (i64, i64),
        before: &str,
        after: &'p str,
        last: &str,
    ) -> Result<&'p str, Error> {
        let mut flags = self.flags;
        let mut rest = after;
        if let Some(lazy) = after.strip_prefix('?') {
            rest = lazy;
            flags ^= NON_GREEDY;
        }
        if !last.is_empty() {
            return fail(INVALID_REPEAT_OP, &last[..last.len() - rest.len()]);
        }
        let operator = &before[..before.len() - rest.len()];
        let sub = match self.stack.last() {
            Some(&sub) if !self.nodes[sub].kind.is_pseudo() => sub,
            _ => return fail(MISSING_REPEAT_ARGUMENT, operator),
        };
        let id = self.node(kind(min, max, sub), flags);
        self.stack.pop();
        self.stack.push(id);
        self.check_limits(id)?;
        if (min >= 2 || max >= 2) && !self.repeat_is_valid(id, MAX_REPEAT) {
            return fail(INVALID_REPEAT_SIZE, operator);
        }
        Ok(rest)
    }

    /// Whether the counted repetitions of a piece, each inside another, ask
    /// for at most `n` copies.
    fn repeat_is_valid(&self, id: Id, mut n: i64) -> bool {
        let kind = &self.nodes[id].kind;
        if let Kind::Repeat(min, max, _) = *kind {
            let m = match max {
                0 => return true,
                -1 => min,
                _ => max,
            };
            if m > n {
                return false;
            }
            if m > 0 {
                n /= m;
            }
        }
        kind.subs().iter().all(|&sub| self.repeat_is_valid(sub, n))
    }

    /// Takes the pieces above the topmost `|` or `(` off the stack.
    fn pop_pieces(&mut self) -> Vec<Id> {
        let pieces = self.stack.iter().rev();
        let count = pieces
            .take_while(|&&id| !self.nodes[id].kind.is_pseudo())
            .count();
        self.stack.split_off(self.stack.len() - count)
    }

    fn concat(&mut self) -> Result<(), Error> {
        self.maybe_concat(None);
        let subs = self.pop_pieces();
        let id = if subs.is_empty() {
            self.node(Kind::Empty, 0)
        } else {
            self.collapse(subs, false)?
        };
        self.push(id)
    }

    fn alternate(&mut self) -> Result<(), Error> {
        let subs = self.pop_pieces();
        let id = match subs.last() {
            Some(&last) => {
                self.clean_alternative(last);
                self.collapse(subs, true)?
            }
            None => self.node(Kind::NoMatch, 0),
        };
        self.push(id)
    }

    /// Cleans a class that no alternative will join now.
    fn clean_alternative(&mut self, id: Id) {
        let Kind::Class(class) = &mut self.nodes[id].kind else {
            return;
        };
        class::clean(class);
        match class[..] {
            [(0, MAX_RUNE)] => self.nodes[id].kind = Kind::Any,
            [(0, 0x9), (0xb, MAX_RUNE)] => self.nodes[id].kind = Kind::AnyNotNl,
            _ => {}
        }
    }

    /// One piece of `subs`: their alternation or their concatenation, without
    /// one of the same kind inside it.
    fn collapse(&mut self, subs: Vec<Id>, alternate: bool) -> Result<Id, Error> {
        if let [only] = subs[..] {
            return Ok(only);
        }
        let id = self.node(Kind::Empty, 0);
        let mut all = Vec::with_capacity(subs.len());
        for sub in subs {
            match &self.nodes[sub].kind {
                Kind::Concat(inner) if !alternate => all.extend_from_slice(inner),
                Kind::Alternate(inner) if alternate => all.extend_from_slice(inner),
                _ => {
                    all.push(sub);
                    continue;
                }
            }
            self.reuse(sub);
        }
        if !alternate {
            self.nodes[id].kind = Kind::Concat(all);
            return Ok(id);
        }
        let all = self.factor(all)?;
        if let [only] = all[..] {
            self.reuse(id);
            return Ok(only);
        }
        self.nodes[id].kind = Kind::Alternate(all);
        Ok(id)
    }

    /// Takes what alternatives begin with in common out of them: `ABC|ABD|AEF`
    /// becomes `A(?:B[CD]|EF)`.
    fn factor(&mut self, subs: Vec<Id>) -> Result<Vec<Id>, Error> {
        if subs.len() < 2 {
            return Ok(subs);
        }
        let subs = self.factor_literals(subs)?;
        let subs = self.factor_classes(subs)?;
        let mut subs = self.merge_singles(subs);
        subs.dedup_by(|a, b| {
            self.nodes[*a].kind == Kind::Empty && self.nodes[*b].kind == Kind::Empty
        });
        Ok(subs)
    }

    /// The first round: the literal text alternatives in a row begin with.
    fn factor_literals(&mut self, mut subs: Vec<Id>) -> Result<Vec<Id>, Error> {
        let mut out = Vec::with_capacity(subs.len());
        let mut start = 0;
        let mut prefix: (Vec<u32>, Flags) = (Vec::new(), 0);
        for i in 0..=subs.len() {
            let mut leading = (Vec::new(), 0);
            if i < subs.len() {
                leading = self.leading_string(subs[i]);
                if leading.1 == prefix.1 {
                    let both = prefix.0.iter().zip(&leading.0);
                    let same = both.take_while(|(a, b)| a == b).count();
                    if same > 0 {
                        prefix.0.truncate(same);
                        continue;
                    }
                }
            }
            let (common, flags) = std::mem::replace(&mut prefix, leading);
            match i - start {
                0 => {}
                1 => out.push(subs[start]),
                _ => {
                    let len = common.len();
                    let first = self.node(Kind::Literal(common), flags);
                    for sub in &mut subs[start..i] {
                        *sub = self.remove_leading_string(*sub, len);
                        self.check_limits(*sub)?;
                    }
                    out.push(self.factored(first, &subs[start..i])?);
                }
            }
            start = i;
        }
        Ok(out)
    }

    /// The second round: the class, or the class repeated so many times, that
    /// alternatives in a row begin with. Another piece is not safe to take
    /// out, as Go says of it.
    fn factor_classes(&mut self, mut subs: Vec<Id>) -> Result<Vec<Id>, Error> {
        let mut out = Vec::with_capacity(subs.len());
        let mut start = 0;
        let mut first: Option<Id> = None;
        for i in 0..=subs.len() {
            let mut leading = None;
            if i < subs.len() {
                leading = self.leading_piece(subs[i]);
                if let (Some(a), Some(b)) = (first, leading) {
                    if self.equal(a, b) && self.is_fixed_class(a) {
                        continue;
                    }
                }
            }
            match (std::mem::replace(&mut first, leading), i - start) {
                (_, 0) => {}
                (Some(prefix), 2..) => {
                    // The prefix is the first one's piece.
                    for (nth, sub) in subs[start..i].iter_mut().enumerate() {
                        *sub = self.remove_leading_piece(*sub, nth > 0);
                        self.check_limits(*sub)?;
                    }
                    out.push(self.factored(prefix, &subs[start..i])?);
                }
                _ => out.push(subs[start]),
            }
            start = i;
        }
        Ok(out)
    }

    /// `prefix`, and then one of `suffixes`.
    fn factored(&mut self, prefix: Id, suffixes: &[Id]) -> Result<Id, Error> {
        let suffix = self.collapse(suffixes.to_vec(), true)?;
        Ok(self.node(Kind::Concat(vec![prefix, suffix]), 0))
    }

    /// The third round: alternatives in a row that match one code point each
    /// become one class.
    fn merge_singles(&mut self, mut subs: Vec<Id>) -> Vec<Id> {
        let mut out = Vec::with_capacity(subs.len());
        let mut start = 0;
        for i in 0..=subs.len() {
            if i < subs.len() && self.nodes[subs[i]].kind.single().is_some() {
                continue;
            }
            if i > start {
                let mut most = start;
                for j in start + 1..i {
                    if self.nodes[subs[most]].kind.single() < self.nodes[subs[j]].kind.single() {
                        most = j;
                    }
                }
                subs.swap(start, most);
                for &sub in &subs[start + 1..i] {
                    self.merge_single(subs[start], sub);
                    self.reuse(sub);
                }
                if i > start + 1 {
                    self.clean_alternative(subs[start]);
                }
                out.push(subs[start]);
            }
            out.extend(subs.get(i));
            start = i + 1;
        }
        out
    }

    fn leading_string(&self, id: Id) -> (Vec<u32>, Flags) {
        let node = match &self.nodes[id].kind {
            Kind::Concat(subs) => &self.nodes[subs[0]],
            _ => &self.nodes[id],
        };
        match &node.kind {
            Kind::Literal(runes) => (runes.clone(), node.flags & FOLD_CASE),
            _ => (Vec::new(), 0),
        }
    }

    /// A piece without the first `n` code points of the literal it begins
    /// with.
    fn remove_leading_string(&mut self, id: Id, n: usize) -> Id {
        let first = match &self.nodes[id].kind {
            Kind::Concat(subs) => subs[0],
            _ => id,
        };
        if let Kind::Literal(runes) = &mut self.nodes[first].kind {
            runes.drain(..n);
            if runes.is_empty() {
                self.nodes[first].kind = Kind::Empty;
            }
        }
        if first == id || self.nodes[first].kind != Kind::Empty {
            return id;
        }
        self.reuse(first);
        self.remove_first(id)
    }

    /// A concatenation without its first piece.
    fn remove_first(&mut self, id: Id) -> Id {
        let Kind::Concat(subs) = &mut self.nodes[id].kind else {
            return id;
        };
        subs.remove(0);
        if let [only] = subs[..] {
            self.reuse(id);
            return only;
        }
        id
    }

    fn leading_piece(&self, id: Id) -> Option<Id> {
        let first = match &self.nodes[id].kind {
            Kind::Concat(subs) => subs[0],
            _ => id,
        };
        (self.nodes[first].kind != Kind::Empty).then_some(first)
    }

    /// A piece without the one it begins with, which is used again when
    /// `reuse` is set.
    fn remove_leading_piece(&mut self, id: Id, reuse: bool) -> Id {
        let first = match &self.nodes[id].kind {
            Kind::Concat(subs) => subs[0],
            _ => id,
        };
        if reuse {
            self.reuse(first);
        }
        if first == id {
            return self.node(Kind::Empty, 0);
        }
        self.remove_first(id)
    }

    /// Whether a piece is a class, or one repeated a fixed number of times.
    fn is_fixed_class(&self, id: Id) -> bool {
        let one = match self.nodes[id].kind {
            Kind::Repeat(min, max, sub) if min == max => sub,
            _ => id,
        };
        self.nodes[one].kind.single().is_some()
    }

    fn equal(&self, a: Id, b: Id) -> bool {
        let (x, y) = (&self.nodes[a], &self.nodes[b]);
        let differ = x.flags ^ y.flags;
        let same = |flag| differ & flag == 0;
        match (&x.kind, &y.kind) {
            (Kind::EndText, Kind::EndText) => same(WAS_DOLLAR),
            (Kind::Literal(p), Kind::Literal(q)) => same(FOLD_CASE) && p == q,
            (Kind::Class(p), Kind::Class(q)) => same(FOLD_CASE) && p == q,
            (Kind::Star(p), Kind::Star(q))
            | (Kind::Plus(p), Kind::Plus(q))
            | (Kind::Quest(p), Kind::Quest(q)) => same(NON_GREEDY) && self.equal(*p, *q),
            (Kind::Repeat(min, max, p), Kind::Repeat(least, most, q)) => {
                same(NON_GREEDY) && min == least && max == most && self.equal(*p, *q)
            }
            (Kind::Concat(p), Kind::Concat(q)) | (Kind::Alternate(p), Kind::Alternate(q)) => {
                p.len() == q.len() && p.iter().zip(q).all(|(&p, &q)| self.equal(p, q))
            }
            (p, q) => p == q,
        }
    }

    /// Adds what `from` matches to `to`, which holds at least as much.
    fn merge_single(&mut self, to: Id, from: Id) {
        let flags = self.nodes[from].flags;
        let from = self.nodes[from].kind.clone();
        let node = &mut self.nodes[to];
        match (&mut node.kind, &from) {
            (Kind::AnyNotNl, Kind::Literal(runes)) => {
                if runes[0] == 0xa {
                    node.kind = Kind::Any;
                }
            }
            (Kind::AnyNotNl, Kind::Class(class)) => {
                if class.iter().any(|&(lo, hi)| lo <= 0xa && 0xa <= hi) {
                    node.kind = Kind::Any;
                }
            }
            (Kind::Class(class), Kind::Literal(runes)) => append_literal(class, runes[0], flags),
            (Kind::Class(class), Kind::Class(more)) => class::append_class(class, more, false),
            (Kind::Literal(old), Kind::Literal(new)) => {
                if old[0] != new[0] || node.flags != flags {
                    let mut class = Vec::new();
                    append_literal(&mut class, old[0], node.flags);
                    append_literal(&mut class, new[0], flags);
                    node.kind = Kind::Class(class);
                }
            }
            _ => {}
        }
    }

    /// Puts the piece above a `|` below it, into the one there when each
    /// matches a single code point. The answer is whether there was a `|`.
    fn swap_vertical_bar(&mut self) -> bool {
        let [.., bar, top] = self.stack[..] else {
            return false;
        };
        if self.nodes[bar].kind != Kind::VerticalBar {
            return false;
        }
        let n = self.stack.len();
        if n >= 3 {
            let below = self.stack[n - 3];
            let (a, b) = (
                self.nodes[top].kind.single(),
                self.nodes[below].kind.single(),
            );
            if let (Some((top_rank, _)), Some((below_rank, _))) = (a, b) {
                let (to, from) = if top_rank > below_rank {
                    (top, below)
                } else {
                    (below, top)
                };
                self.stack[n - 3] = to;
                self.merge_single(to, from);
                self.reuse(from);
                self.stack.pop();
                return true;
            }
            self.clean_alternative(below);
        }
        self.stack.swap(n - 2, n - 1);
        true
    }

    /// Joins everything above the topmost `(` into one piece.
    fn close(&mut self) -> Result<(), Error> {
        self.concat()?;
        if self.swap_vertical_bar() {
            self.stack.pop();
        }
        self.alternate()
    }

    fn right_paren(&mut self) -> Result<(), Error> {
        self.close()?;
        let [.., paren, inner] = self.stack[..] else {
            return fail(UNEXPECTED_PAREN, self.pattern);
        };
        self.stack.truncate(self.stack.len() - 2);
        let Kind::LeftParen(group) = self.nodes[paren].kind else {
            return fail(UNEXPECTED_PAREN, self.pattern);
        };
        self.flags = self.nodes[paren].flags;
        let Some(number) = group else {
            return self.push(inner);
        };
        self.nodes[paren].kind = Kind::Capture(number, inner);
        self.push(paren)
    }

    fn left_paren(&mut self, name: &str) -> Result<(), Error> {
        self.names.push(name.to_string());
        self.op(Kind::LeftParen(Some(self.names.len())))
    }

    fn run(&mut self) -> Result<Id, Error> {
        let mut rest = self.pattern;
        let mut last = "";
        while let Some(&byte) = rest.as_bytes().first() {
            let before = rest;
            let mut operator = "";
            match byte {
                b'(' if rest.starts_with("(?") => rest = self.perl_flags(rest)?,
                b'(' => {
                    self.left_paren("")?;
                    rest = &rest[1..];
                }
                b'|' => {
                    self.concat()?;
                    if !self.swap_vertical_bar() {
                        self.op(Kind::VerticalBar)?;
                    }
                    rest = &rest[1..];
                }
                b')' => {
                    self.right_paren()?;
                    rest = &rest[1..];
                }
                b'^' => {
                    self.op(if self.flags & ONE_LINE != 0 {
                        Kind::BeginText
                    } else {
                        Kind::BeginLine
                    })?;
                    rest = &rest[1..];
                }
                b'$' => {
                    if self.flags & ONE_LINE != 0 {
                        let id = self.node(Kind::EndText, self.flags | WAS_DOLLAR);
                        self.push(id)?;
                    } else {
                        self.op(Kind::EndLine)?;
                    }
                    rest = &rest[1..];
                }
                b'.' => {
                    self.op(if self.flags & DOT_NL != 0 {
                        Kind::Any
                    } else {
                        Kind::AnyNotNl
                    })?;
                    rest = &rest[1..];
                }
                b'[' => rest = self.class(rest)?,
                b'*' | b'+' | b'?' => {
                    let kind: fn(i64, i64, Id) -> Kind = match byte {
                        b'*' => |_, _, sub| Kind::Star(sub),
                        b'+' => |_, _, sub| Kind::Plus(sub),
                        _ => |_, _, sub| Kind::Quest(sub),
                    };
                    rest = self.repeat(kind, (0, 0), before, &rest[1..], last)?;
                    operator = before;
                }
                b'{' => match counts(rest) {
                    None => {
                        self.literal(u32::from(byte))?;
                        rest = &rest[1..];
                    }
                    Some((min, max, after)) => {
                        let (Some(min @ 0..=MAX_REPEAT), Some(max)) = (min, max) else {
                            return fail(
                                INVALID_REPEAT_SIZE,
                                &before[..before.len() - after.len()],
                            );
                        };
                        if max > MAX_REPEAT || (max >= 0 && min > max) {
                            return fail(
                                INVALID_REPEAT_SIZE,
                                &before[..before.len() - after.len()],
                            );
                        }
                        rest = self.repeat(Kind::Repeat, (min, max), before, after, last)?;
                        operator = before;
                    }
                },
                b'\\' => rest = self.escape(rest)?,
                _ => {
                    let (c, after) = next(rest);
                    self.literal(u32::from(c))?;
                    rest = after;
                }
            }
            last = operator;
        }
        self.close()?;
        match self.stack[..] {
            [only] => Ok(only),
            _ => fail(MISSING_PAREN, self.pattern),
        }
    }

    /// Reads what a `\` outside a class begins.
    fn escape(&mut self, text: &'p str) -> Result<&'p str, Error> {
        let kind = match text.as_bytes().get(1) {
            Some(b'A') => Some(Kind::BeginText),
            Some(b'b') => Some(Kind::WordBoundary),
            Some(b'B') => Some(Kind::NoWordBoundary),
            Some(b'z') => Some(Kind::EndText),
            Some(b'C') => return fail(INVALID_ESCAPE, &text[..2]),
            Some(b'Q') => {
                let quoted = &text[2..];
                let (quoted, rest) = quoted.split_once("\\E").unwrap_or((quoted, ""));
                for c in quoted.chars() {
                    self.literal(u32::from(c))?;
                }
                return Ok(rest);
            }
            _ => None,
        };
        if let Some(kind) = kind {
            self.op(kind)?;
            return Ok(&text[2..]);
        }
        let mut class = Vec::new();
        if let Some(rest) = self.class_escape(text, &mut class)? {
            self.op(Kind::Class(class))?;
            return Ok(rest);
        }
        let (rune, rest) = single_escape(text)?;
        self.literal(rune)?;
        Ok(rest)
    }

    /// Adds the class that a `\p{Greek}` or a `\d` at the start of `text`
    /// names, and answers what follows it. `None` when none is there.
    fn class_escape(&self, text: &'p str, class: &mut Class) -> Result<Option<&'p str>, Error> {
        let bytes = text.as_bytes();
        let (Some(b'\\'), Some(&letter)) = (bytes.first(), bytes.get(1)) else {
            return Ok(None);
        };
        if !matches!(letter, b'p' | b'P') {
            let Some((ranges, negated)) = class::perl(letter) else {
                return Ok(None);
            };
            self.append_group(class, ranges, negated);
            return Ok(Some(&text[2..]));
        }
        let (c, mut rest) = next(&text[2..]);
        let mut whole = &text[..text.len() - rest.len()];
        let mut name = &whole[2..];
        if c == '{' {
            let Some(end) = text.find('}') else {
                return fail(INVALID_CHAR_RANGE, text);
            };
            (whole, rest) = text.split_at(end + 1);
            name = &text[3..end];
        }
        let bare = name.strip_prefix('^');
        let negated = (letter == b'P') != bare.is_some();
        let fold = self.flags & FOLD_CASE != 0;
        let Some(ranges) = class::unicode(bare.unwrap_or(name), fold) else {
            return fail(INVALID_CHAR_RANGE, whole);
        };
        class::append_class(class, ranges, negated);
        Ok(Some(rest))
    }

    /// Adds an ASCII class, with the other cases of its members when case
    /// does not count.
    fn append_group(&self, class: &mut Class, ranges: &[class::Range], negated: bool) {
        if self.flags & FOLD_CASE == 0 {
            return class::append_class(class, ranges, negated);
        }
        let mut folded = Vec::new();
        for &(lo, hi) in ranges {
            class::append_folded_range(&mut folded, lo, hi);
        }
        class::clean(&mut folded);
        class::append_class(class, &folded, negated);
    }

    /// Reads a class in brackets.
    fn class(&mut self, text: &'p str) -> Result<&'p str, Error> {
        let mut rest = &text[1..];
        // Go takes the node before it reads the class.
        let id = self.node(Kind::Empty, self.flags);
        let negated = rest.starts_with('^');
        if negated {
            rest = &rest[1..];
        }
        let mut class = Vec::new();
        let mut first = true;
        while first || !rest.starts_with(']') {
            first = false;
            if let Some(inner) = rest.strip_prefix("[:") {
                if let Some(end) = inner.find(":]") {
                    let Some((ranges, negated)) = class::posix(&inner[..end]) else {
                        return fail(INVALID_CHAR_RANGE, &rest[..end + 4]);
                    };
                    self.append_group(&mut class, ranges, negated);
                    rest = &inner[end + 2..];
                    continue;
                }
            }
            if let Some(after) = self.class_escape(rest, &mut class)? {
                rest = after;
                continue;
            }
            let from = rest;
            let (lo, after) = class_char(rest, text)?;
            rest = after;
            let mut hi = lo;
            if rest.len() >= 2 && rest.starts_with('-') && !rest.starts_with("-]") {
                (hi, rest) = class_char(&rest[1..], text)?;
                if hi < lo {
                    return fail(INVALID_CHAR_RANGE, &from[..from.len() - rest.len()]);
                }
            }
            if self.flags & FOLD_CASE == 0 {
                class::append_range(&mut class, lo, hi);
            } else {
                class::append_folded_range(&mut class, lo, hi);
            }
        }
        class::clean(&mut class);
        if negated {
            let mut complement = Vec::new();
            class::append_class(&mut complement, &class, true);
            class = complement;
        }
        self.nodes[id].kind = Kind::Class(class);
        self.push(id)?;
        Ok(&rest[1..])
    }

    /// Reads what a `(?` begins: a named group, or flags, for the rest of the
    /// group or for one of their own.
    fn perl_flags(&mut self, text: &'p str) -> Result<&'p str, Error> {
        let named = if text.len() > 4 && text.starts_with("(?P<") {
            Some(4)
        } else if text.len() > 3 && text.starts_with("(?<") {
            Some(3)
        } else {
            None
        };
        if let Some(start) = named {
            let Some(end) = text.find('>') else {
                return fail(INVALID_NAMED_CAPTURE, text);
            };
            let name = &text[start..end];
            if name.is_empty() || !name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) {
                return fail(INVALID_NAMED_CAPTURE, &text[..=end]);
            }
            self.left_paren(name)?;
            return Ok(&text[end + 1..]);
        }
        let mut rest = &text[2..];
        let mut flags = self.flags;
        let mut clearing = false;
        let mut saw_flag = false;
        while !rest.is_empty() {
            let (c, after) = next(rest);
            rest = after;
            // The flag, and whether the letter sets it.
            let (flag, sets) = match c {
                'i' => (FOLD_CASE, true),
                'm' => (ONE_LINE, false),
                's' => (DOT_NL, true),
                'U' => (NON_GREEDY, true),
                '-' if !clearing => {
                    clearing = true;
                    saw_flag = false;
                    continue;
                }
                ':' | ')' if !clearing || saw_flag => {
                    if c == ':' {
                        self.op(Kind::LeftParen(None))?;
                    }
                    self.flags = flags;
                    return Ok(rest);
                }
                _ => break,
            };
            saw_flag = true;
            if sets != clearing {
                flags |= flag;
            } else {
                flags &= !flag;
            }
        }
        fail(INVALID_PERL_OP, &text[..text.len() - rest.len()])
    }
}

fn known<T: Copy>(table: &Option<Vec<Option<T>>>, id: Id) -> Option<T> {
    *table.as_ref()?.get(id)?
}

fn store<T: Clone>(table: &mut Vec<Option<T>>, id: Id, value: Option<T>) {
    if table.len() <= id {
        table.resize(id + 1, None);
    }
    table[id] = value;
}

fn append_literal(class: &mut Class, rune: u32, flags: Flags) {
    if flags & FOLD_CASE != 0 {
        class::append_folded_range(class, rune, rune);
    } else {
        class::append_range(class, rune, rune);
    }
}

/// The first character and what follows it. The end of the text reads as
/// U+FFFD, as Go's decoder has it.
fn next(text: &str) -> (char, &str) {
    let mut chars = text.chars();
    let c = chars.next().unwrap_or(char::REPLACEMENT_CHARACTER);
    (c, chars.as_str())
}

/// Reads `{min}`, `{min,}` or `{min,max}` at the start of `text`, and answers
/// the counts, `None` for one too long to read and -1 for no most, with what
/// follows. `None` when no such form is there.
fn counts(text: &str) -> Option<(Option<i64>, Option<i64>, &str)> {
    let (min, rest) = integer(text.strip_prefix('{')?)?;
    if let Some(rest) = rest.strip_prefix('}') {
        return Some((min, min, rest));
    }
    let rest = rest.strip_prefix(',')?;
    if let Some(rest) = rest.strip_prefix('}') {
        return Some((min, Some(-1), rest));
    }
    let (max, rest) = integer(rest)?;
    Some((min, max, rest.strip_prefix('}')?))
}

/// Reads an integer without leading zeros, `None` in it when it is too long to
/// be a count.
fn integer(text: &str) -> Option<(Option<i64>, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    if digits.is_empty() || (digits.len() > 1 && digits.starts_with('0')) {
        return None;
    }
    let value = (digits.len() <= 9).then(|| digits.parse().ok()).flatten();
    Some((value, rest))
}

/// Reads one character of the class `whole`, escaped or not.
fn class_char<'p>(text: &'p str, whole: &str) -> Result<(u32, &'p str), Error> {
    if text.is_empty() {
        return fail(MISSING_BRACKET, whole);
    }
    if text.starts_with('\\') {
        return single_escape(text);
    }
    let (c, rest) = next(text);
    Ok((u32::from(c), rest))
}

/// Reads an escape that is a single code point.
fn single_escape(text: &str) -> Result<(u32, &str), Error> {
    let (c, mut rest) = next(&text[1..]);
    if text.len() == 1 {
        return fail(TRAILING_BACKSLASH, "");
    }
    let octal = |rest: &str| {
        rest.as_bytes()
            .first()
            .is_some_and(|b| (b'0'..=b'7').contains(b))
    };
    let rune = match c {
        '0'..='7' if c == '0' || octal(rest) => {
            let mut rune = u32::from(c) - 0x30;
            for _ in 0..2 {
                if octal(rest) {
                    rune = rune * 8 + u32::from(rest.as_bytes()[0]) - 0x30;
                    rest = &rest[1..];
                }
            }
            Some(rune)
        }
        'x' => hexadecimal(&mut rest),
        'a' => Some(0x7),
        'f' => Some(0xc),
        'n' => Some(0xa),
        'r' => Some(0xd),
        't' => Some(0x9),
        'v' => Some(0xb),
        c if c.is_ascii() && !c.is_ascii_alphanumeric() => Some(u32::from(c)),
        _ => None,
    };
    match rune {
        Some(rune) => Ok((rune, rest)),
        None => fail(INVALID_ESCAPE, &text[..text.len() - rest.len()]),
    }
}

/// Reads the digits of a `\x`, two of them or any number in braces. `rest`
/// moves past what was read, which an error shows.
fn hexadecimal(rest: &mut &str) -> Option<u32> {
    let mut take = || {
        let (c, after) = next(rest);
        *rest = after;
        c
    };
    let first = take();
    if first != '{' {
        let second = take();
        return Some(first.to_digit(16)? * 16 + second.to_digit(16)?);
    }
    let mut rune = 0;
    let mut digits = 0;
    loop {
        let c = take();
        if c == '}' {
            return (digits > 0).then_some(rune);
        }
        rune = rune * 16 + c.to_digit(16)?;
        if rune > MAX_RUNE {
            return None;
        }
        digits += 1;
    }
}
