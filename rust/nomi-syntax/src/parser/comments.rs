//! Comments and blank lines, and which node each goes to.

use super::*;

pub(super) fn comment(t: &Token) -> Trivia {
    Trivia {
        kind: TriviaKind::Comment,
        text: (&*t.text).into(),
        pos: t.pos,
    }
}

pub(super) fn comments_only(trivia: Vec<Trivia>) -> Vec<Trivia> {
    let mut trivia = trivia;
    trivia.retain(|t| t.kind == TriviaKind::Comment);
    trivia
}

impl Parser<'_> {
    /// Reads the comments, blank lines and line ends before the next token.
    pub(super) fn leading_trivia(&mut self) -> Vec<Trivia> {
        let mut out = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                T::Comment => out.push(comment(t)),
                T::BlankLine => out.push(Trivia {
                    kind: TriviaKind::BlankLine,
                    text: "".into(),
                    pos: t.pos,
                }),
                T::Newline | T::Semicolon => {}
                _ => return out,
            }
            self.pos += 1;
        }
    }

    /// Puts `leading` above `node`, and the comment that ends its last line
    /// after it.
    pub(super) fn attach_trivia(&mut self, node: &mut Node, leading: Vec<Trivia>) {
        add_leading(node, leading);
        if let Some(t) = self.trailing_comment(node.head.pos.line) {
            node.head.comments_mut().trailing.push(t);
        }
    }

    /// Reads the comment after something that starts on `line`, on that line
    /// or on its last one.
    pub(super) fn trailing_comment(&mut self, line: u32) -> Option<Trivia> {
        let last = self.previous().map_or(0, |t| t.finish().line).max(line);
        self.comment_on_line(line)
            .or_else(|| self.comment_on_line(last))
    }

    /// Passes over line ends, blank lines and comments.
    pub(super) fn skip_newlines(&mut self) {
        while matches!(
            self.kind(),
            T::Newline | T::Semicolon | T::BlankLine | T::Comment
        ) {
            self.pos += 1;
        }
    }

    /// Passes over line ends and semicolons.
    pub(super) fn skip_separators(&mut self) {
        while matches!(self.kind(), T::Newline | T::Semicolon) {
            self.pos += 1;
        }
    }

    /// Reads the comment on `line`, when the next token is one.
    pub(super) fn comment_on_line(&mut self, line: u32) -> Option<Trivia> {
        let t = self.peek();
        if t.kind != T::Comment || t.pos.line != line {
            return None;
        }
        self.pos += 1;
        Some(comment(t))
    }

    /// Reads the comment the next token is.
    pub(super) fn next_comment(&mut self) -> Trivia {
        comment(self.next())
    }

    /// Reads the comments between two items of a list, and the line ends
    /// among them: the one on the line of the token before, and the others.
    /// Line ends with no comment after them are left.
    pub(super) fn boundary_comments(&mut self) -> (Option<Trivia>, Vec<Trivia>) {
        let line = self.tokens[..self.pos.min(self.tokens.len())]
            .iter()
            .rfind(|t| !matches!(t.kind, T::Newline | T::BlankLine | T::Comment))
            .map(|t| t.finish().line);
        let (mut same, mut own) = (None, Vec::new());
        loop {
            let t = self.peek();
            match t.kind {
                T::Newline | T::BlankLine => {
                    let mut to = self.pos;
                    while self.kind_is(to, T::Newline) || self.kind_is(to, T::BlankLine) {
                        to += 1;
                    }
                    if same.is_none() && own.is_empty() && !self.kind_is(to, T::Comment) {
                        break;
                    }
                    self.pos = to;
                }
                T::Comment => {
                    self.pos += 1;
                    if Some(t.pos.line) == line && same.is_none() && own.is_empty() {
                        same = Some(comment(t));
                    } else {
                        own.push(comment(t));
                    }
                }
                _ => break,
            }
        }
        (same, own)
    }

    pub(super) fn kind_is(&self, i: usize, kind: T) -> bool {
        self.tokens.get(i).is_some_and(|t| t.kind == kind)
    }

    /// The kind of the token `n` past the next one, not counting line ends
    /// and comments.
    pub(super) fn kind_past_comments(&self, n: usize) -> T {
        self.tokens[self.pos.min(self.tokens.len())..]
            .iter()
            .filter(|t| !matches!(t.kind, T::Newline | T::BlankLine | T::Comment))
            .nth(n)
            .map_or(T::Eof, |t| t.kind)
    }

    /// Reads the comments after an item, or after a list's opening token.
    pub(super) fn list_after(&mut self, list: &mut ListComments) {
        let (same, own) = self.boundary_comments();
        if let Some(t) = same {
            if list.pending.is_empty() && list.last.is_some() && !list.last_has_trailing {
                list.later.extend(list.last.map(|i| (i, Place::Trailing, t)));
                list.last_has_trailing = true;
            } else {
                list.pending.push(t);
            }
        }
        list.pending.extend(own);
    }

    /// [`Parser::list_after`], and the line ends after the comments.
    pub(super) fn list_gap(&mut self, list: &mut ListComments) {
        loop {
            self.list_after(list);
            if !matches!(self.kind(), T::Newline | T::Semicolon | T::BlankLine) {
                return;
            }
            self.pos += 1;
        }
    }

    /// Reads what separates two items of a list whose commas are optional.
    pub(super) fn list_separators(&mut self, list: &mut ListComments) -> Parsed<()> {
        loop {
            self.list_after(list);
            match self.kind() {
                T::Comma => self.doubled_comma()?,
                T::Newline | T::Semicolon | T::BlankLine => {}
                _ => return Ok(()),
            }
            self.pos += 1;
        }
    }

    /// Rejects a comma right after another.
    pub(super) fn doubled_comma(&self) -> Parsed<()> {
        if !self.at(T::Comma) {
            return Ok(());
        }
        let before = self.tokens[..self.pos].iter().rfind(|t| {
            !matches!(
                t.kind,
                T::Newline | T::Semicolon | T::BlankLine | T::Comment
            )
        });
        if before.is_some_and(|t| t.kind == T::Comma) {
            return fail(
                self.peek().pos,
                "unexpected `,`: there is nothing between these commas",
            );
        }
        Ok(())
    }

    pub(super) fn skip_list_breaks(&mut self) {
        while matches!(self.kind(), T::Newline | T::Semicolon | T::BlankLine) {
            self.pos += 1;
        }
    }

    /// Passes over the line ends before `close`, when it is what follows
    /// them.
    pub(super) fn skip_breaks_before(&mut self, close: T) {
        let mut to = self.pos;
        while self.kind_is(to, T::Newline) || self.kind_is(to, T::BlankLine) {
            to += 1;
        }
        if self.kind_is(to, close) {
            self.pos = to;
        }
    }

    /// Whether a comma was read since token `from`.
    pub(super) fn comma_since(&self, from: usize) -> bool {
        let to = self.pos.min(self.tokens.len());
        self.tokens[from.min(to)..to]
            .iter()
            .any(|t| t.kind == T::Comma)
    }

    /// Reads what follows a field of a struct literal, and answers whether a
    /// comma was there.
    pub(super) fn field_value_end(&mut self, field: &mut StructFieldVal) -> Parsed<bool> {
        let start = self.pos;
        let skip_breaks = |p: &mut Self| {
            while matches!(p.kind(), T::Newline | T::Semicolon) {
                p.pos += 1;
            }
        };
        skip_breaks(self);
        if self.accept(T::Comma) {
            skip_breaks(self);
        }
        self.doubled_comma()?;
        if self.at(T::Comment) {
            let last = self.tokens[..self.pos]
                .iter()
                .rfind(|t| !matches!(t.kind, T::Newline | T::Semicolon));
            let line = last.map(|t| t.finish().line);
            if let Some(t) = line.and_then(|line| self.comment_on_line(line)) {
                field.trailing.push(t);
                skip_breaks(self);
            }
        }
        Ok(self.comma_since(start))
    }
}

/// Puts `comments` above `node`.
pub(super) fn add_leading<K>(node: &mut Syntax<K>, comments: Vec<Trivia>) {
    if !comments.is_empty() {
        node.head.comments_mut().leading.extend(comments);
    }
}

/// An item of a list, with a place for the comments around it.
pub(super) trait Commented {
    fn around(&mut self) -> &mut ItemComments;
    fn has_trailing(&self) -> bool;
}

impl<K> Commented for Syntax<K> {
    fn around(&mut self) -> &mut ItemComments {
        &mut self.head.comments_mut().item
    }
    fn has_trailing(&self) -> bool {
        !self.head.comments().item.trailing.is_empty()
    }
}

/// The comments alone, for a list whose items are not all of one type.
impl Commented for ItemComments {
    fn around(&mut self) -> &mut ItemComments {
        self
    }
    fn has_trailing(&self) -> bool {
        !self.trailing.is_empty()
    }
}

macro_rules! commented {
    ($($record:ident)*) => {
        $(impl Commented for $record {
            fn around(&mut self) -> &mut ItemComments {
                &mut self.comments
            }
            fn has_trailing(&self) -> bool {
                !self.comments.trailing.is_empty()
            }
        })*
    };
}

commented! { Param TypeParam StructPatternField }

/// The comments of a list being read. A comment goes to the item before it
/// on its line, or else to the item after it, or else, at the list's end, to
/// the last item.
#[derive(Default)]
pub(super) struct ListComments {
    /// Comments that have found no item yet.
    pending: Vec<Trivia>,
    /// The index of the last item that takes comments.
    last: Option<usize>,
    last_has_trailing: bool,
    /// Comments for items already read, which their list gives them when it
    /// is whole.
    later: Vec<(usize, Place, Trivia)>,
}

enum Place {
    Trailing,
    After,
}

impl ListComments {
    /// The comments of a list with `pending` before its first item.
    pub(super) fn after(pending: Vec<Trivia>) -> ListComments {
        ListComments {
            pending,
            ..ListComments::default()
        }
    }

    /// Notes that `item` was read and will be the list's item `index`.
    pub(super) fn item(&mut self, index: usize, item: &mut impl Commented) {
        self.last = Some(index);
        self.last_has_trailing = item.has_trailing();
        if !self.pending.is_empty() {
            let before = std::mem::take(&mut self.pending);
            item.around().before.splice(0..0, before);
        }
    }

    /// Notes that an item was read which takes no comments. Those before it
    /// go to the item before.
    pub(super) fn bare_item(&mut self) {
        if let Some(last) = self.last {
            let pending = self.pending.drain(..);
            self.later
                .extend(pending.map(|t| (last, Place::After, t)));
        }
    }

    /// Ends the list, whose items are `items`, and gives the comments after
    /// the last item to it.
    pub(super) fn close(mut self, items: &mut [impl Commented]) {
        self.bare_item();
        self.end(items);
    }

    /// Ends the list, and answers the comments after its last item.
    pub(super) fn end(mut self, items: &mut [impl Commented]) -> Vec<Trivia> {
        let pending = std::mem::take(&mut self.pending);
        for (i, place, t) in self.later {
            if let Some(item) = items.get_mut(i) {
                match place {
                    Place::Trailing => item.around().trailing.push(t),
                    Place::After => item.around().after.push(t),
                }
            }
        }
        pending
    }

    /// Whether comments wait for the next item.
    pub(super) fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// Makes the comments a node has as a list's one item those inside
/// parentheses, for a pattern in parentheses of its own.
pub(super) fn unlist(node: &mut Node) {
    let ItemComments {
        before,
        trailing,
        after,
        parens,
    } = node.head.comments().item.clone();
    let parens: Vec<Trivia> = [before, parens, trailing, after].concat();
    if !parens.is_empty() {
        node.head.comments_mut().item = ItemComments {
            parens,
            ..ItemComments::default()
        };
    }
}
