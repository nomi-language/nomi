//! Vertical alignment: pads the places the emitter marked, once every line
//! break is chosen.
//!
//! A construct whose items align is a [`Block`]: a `case`'s arms, a struct's
//! fields, rows of one shape. The items of a block that stand on lines one
//! after another, each on one line, are a run, and each column of the run is
//! padded to its widest left part.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::doc::{cat, Doc, Nil};
use crate::layout::text_width;

/// What a block's items are. Blocks that share a line are padded in this
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// A `case`'s arms, at `->`.
    Arms,
    /// A struct declaration's fields, at their types.
    Fields,
    /// A map literal's entries, at `=>`.
    Entries,
    /// `once` declarations, at `=`.
    Once,
    /// Tuples of one length or calls of one function, at each element.
    Rows,
    /// Fields, named arguments and parameters, after `name:`.
    Values,
}

/// One construct whose items align with each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Block {
    kind: Kind,
    id: u64,
}

/// Every `once` declaration is in one block: those on lines one after
/// another align, whichever declarations hold them.
pub(crate) const ONCE: Block = Block {
    kind: Kind::Once,
    id: 0,
};

static NEXT: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Block {
    pub(crate) fn new(kind: Kind) -> Block {
        Block { kind, id: next() }
    }

    pub(crate) fn item(self) -> Item {
        Item(Some((self, next())))
    }
}

/// One item of a block, or [`Item::NONE`], which aligns with nothing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Item(Option<(Block, u64)>);

impl Item {
    pub(crate) const NONE: Item = Item(None);

    fn mark<'a>(self, slot: Slot) -> Doc<'a> {
        match self.0 {
            Some((block, id)) => Doc::Mark(Mark::Item { block, id, slot }),
            None => Nil,
        }
    }

    /// `doc` as the item, from its start to its end.
    pub(crate) fn wrap(self, doc: Doc<'_>) -> Doc<'_> {
        if self.0.is_none() {
            return doc;
        }
        cat![self.mark(Slot::Start), doc, self.mark(Slot::End)]
    }

    /// The place column `i` starts: what follows it is padded.
    pub(crate) fn column<'a>(self, i: usize) -> Doc<'a> {
        self.mark(Slot::Column(i))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Start,
    End,
    Column(usize),
}

/// A place in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Item {
        block: Block,
        id: u64,
        slot: Slot,
    },
    /// Where a comment that ends a line of code starts.
    Comment,
}

/// A text and the marks in it, in order.
#[derive(Default)]
pub(crate) struct Marked {
    pub(crate) text: String,
    marks: Vec<(usize, Mark)>,
}

impl Marked {
    /// Marks the end of the text.
    pub(crate) fn mark(&mut self, mark: Mark) {
        self.marks.push((self.text.len(), mark));
    }

    pub(crate) fn insert(&mut self, at: usize, text: &str) {
        self.text.insert_str(at, text);
        for (place, _) in &mut self.marks {
            if *place >= at {
                *place += text.len();
            }
        }
    }

    /// The place of the first `mark`, and its number among the marks.
    fn find(&self, mark: Mark) -> Option<(usize, usize)> {
        let n = self.marks.iter().position(|(_, m)| *m == mark)?;
        Some((n, self.marks[n].0))
    }

    /// Puts `n` spaces at the mark numbered `mark`, after the marks before it
    /// at the same place.
    fn pad(&mut self, mark: usize, n: usize) {
        self.text.insert_str(self.marks[mark].0, &" ".repeat(n));
        for (place, _) in &mut self.marks[mark..] {
            *place += n;
        }
    }

    fn indent(&self) -> usize {
        self.text.len() - self.text.trim_start_matches(' ').len()
    }

    /// The width without the comment that ends the line, which a layout does
    /// not measure either.
    fn code_width(&self) -> isize {
        match self.find(Mark::Comment) {
            Some((_, at)) => text_width(self.text[..at].trim_end_matches(' ')),
            None => text_width(&self.text),
        }
    }

    fn lines(self) -> Vec<Marked> {
        let mut marks = self.marks.into_iter().peekable();
        let mut start = 0;
        let mut out = Vec::new();
        for line in self.text.split('\n') {
            let end = start + line.len();
            let mut its = Vec::new();
            while let Some((at, mark)) = marks.next_if(|(at, _)| *at <= end) {
                its.push((at - start, mark));
            }
            out.push(Marked {
                text: line.to_string(),
                marks: its,
            });
            start = end + 1;
        }
        out
    }
}

/// Where an item's marks are.
#[derive(Default)]
struct Found {
    start: Option<usize>,
    end: Option<usize>,
    /// The line of each column.
    columns: BTreeMap<usize, usize>,
    /// Whether a column was marked twice.
    twice: bool,
}

/// An item that starts and ends on one line, which holds every one of its
/// columns.
#[derive(Clone, Copy)]
struct Row {
    id: u64,
    line: usize,
    columns: usize,
}

impl Found {
    fn row(&self, id: u64) -> Option<Row> {
        let line = self.start?;
        let columns = self.columns.keys().last()? + 1;
        let whole = !self.twice
            && self.end == Some(line)
            && self.columns.len() == columns
            && self.columns.values().all(|l| *l == line);
        whole.then_some(Row { id, line, columns })
    }
}

/// The text with its marked places padded, where that keeps each line within
/// `width`.
pub(crate) fn align(text: Marked, width: isize) -> String {
    if text.marks.is_empty() {
        return text.text;
    }
    let mut lines = text.lines();
    let mut blocks: BTreeMap<Block, BTreeMap<u64, Found>> = BTreeMap::new();
    for (n, line) in lines.iter().enumerate() {
        for (_, mark) in &line.marks {
            let Mark::Item { block, id, slot } = *mark else {
                continue;
            };
            let item = blocks.entry(block).or_default().entry(id).or_default();
            match slot {
                Slot::Start => item.start = Some(n),
                Slot::End => item.end = Some(n),
                Slot::Column(c) => item.twice |= item.columns.insert(c, n).is_some(),
            }
        }
    }
    for (block, items) in blocks {
        let mut items: Vec<(Option<usize>, Option<Row>)> = items
            .iter()
            .map(|(id, item)| (item.start, item.row(*id)))
            .collect();
        items.sort_by_key(|(start, _)| *start);
        let mut run: Vec<Row> = Vec::new();
        for (_, row) in items {
            let follows = |prev: &Row, row: &Row| {
                row.line == prev.line + 1
                    && lines[row.line].indent() == lines[prev.line].indent()
                    && row.columns == prev.columns
            };
            if !matches!((run.last(), &row), (Some(prev), Some(row)) if follows(prev, row)) {
                align_run(&mut lines, block, &run, width);
                run.clear();
            }
            run.extend(row);
        }
        align_run(&mut lines, block, &run, width);
    }
    align_comments(&mut lines, width);
    let lines: Vec<String> = lines.into_iter().map(|l| l.text).collect();
    lines.join("\n")
}

/// Two items whose left parts are both at most this wide are in one section.
const SMALL: isize = 40;
/// An item starts a section when its left part is this many times wider or
/// narrower than the geometric mean of those before it.
const RATIO: f64 = 2.5;

/// Splits a run into the sections that align on their own, by the width of
/// each item's left part, so that one long item leaves the others aligned.
/// It is gofmt's rule for the values of a composite literal.
fn sections(sizes: &[isize]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut logs = 0.0;
    for (i, &size) in sizes.iter().enumerate() {
        let wide = size.max(1) as f64;
        if i > start && (sizes[i - 1] > SMALL || size > SMALL) {
            let mean = (logs / (i - start) as f64).exp2();
            let ratio = wide / mean;
            if RATIO * ratio <= 1.0 || RATIO <= ratio {
                out.push(start..i);
                start = i;
                logs = 0.0;
            }
        }
        logs += wide.log2();
    }
    out.push(start..sizes.len());
    out
}

fn align_run(lines: &mut [Marked], block: Block, run: &[Row], width: isize) {
    let Some(first) = run.first() else {
        return;
    };
    if block.kind == Kind::Rows {
        align_section(lines, block, run, width);
        return;
    }
    let indent = lines[first.line].indent() as isize;
    let sizes = run.iter().map(|row| {
        let line = &lines[row.line];
        let (_, at) = line.find(row.column(block, 0))?;
        Some(text_width(&line.text[..at]) - indent)
    });
    let Some(sizes) = sizes.collect::<Option<Vec<_>>>() else {
        return;
    };
    for section in sections(&sizes) {
        align_section(lines, block, &run[section], width);
    }
}

impl Row {
    fn column(&self, block: Block, i: usize) -> Mark {
        Mark::Item {
            block,
            id: self.id,
            slot: Slot::Column(i),
        }
    }
}

/// Pads the lines of a section, a column after another, unless that takes
/// one past `width`.
fn align_section(lines: &mut [Marked], block: Block, run: &[Row], width: isize) {
    if run.len() < 2 {
        return;
    }
    let mut padded: Vec<Marked> = run
        .iter()
        .map(|row| Marked {
            text: lines[row.line].text.clone(),
            marks: lines[row.line].marks.clone(),
        })
        .collect();
    for c in 0..run[0].columns {
        let places = padded.iter().zip(run).map(|(line, row)| {
            let (mark, at) = line.find(row.column(block, c))?;
            Some((mark, text_width(&line.text[..at])))
        });
        let Some(places) = places.collect::<Option<Vec<_>>>() else {
            return;
        };
        let widest = places.iter().map(|(_, column)| *column).max().unwrap_or(0);
        for (line, (mark, column)) in padded.iter_mut().zip(places) {
            line.pad(mark, (widest - column) as usize);
        }
    }
    let too_wide = |(line, row): (&Marked, &Row)| {
        line.text.len() != lines[row.line].text.len() && line.code_width() > width
    };
    if padded.iter().zip(run).any(too_wide) {
        return;
    }
    for (line, row) in padded.into_iter().zip(run) {
        lines[row.line] = line;
    }
}

/// Aligns the comments that end lines of code one after another at one
/// indent.
fn align_comments(lines: &mut [Marked], width: isize) {
    let mut run: Vec<usize> = Vec::new();
    for n in 0..lines.len() {
        let comment = lines[n].find(Mark::Comment).is_some();
        let follows = run
            .last()
            .is_some_and(|&prev| prev + 1 == n && lines[prev].indent() == lines[n].indent());
        if !comment || !follows {
            align_comment_run(lines, &run, width);
            run.clear();
        }
        if comment {
            run.push(n);
        }
    }
    align_comment_run(lines, &run, width);
}

fn align_comment_run(lines: &mut [Marked], run: &[usize], width: isize) {
    let Some(&first) = run.first() else {
        return;
    };
    let indent = lines[first].indent() as isize;
    let parts: Vec<(String, String, isize)> = run
        .iter()
        .map(|&n| {
            let line = &lines[n];
            let at = line.find(Mark::Comment).map_or(line.text.len(), |f| f.1);
            let code = line.text[..at].trim_end_matches(' ');
            let comment = line.text[at..].trim_start_matches(' ');
            (code.to_string(), comment.to_string(), text_width(code))
        })
        .collect();
    let sizes: Vec<isize> = parts.iter().map(|p| p.2 - indent).collect();
    for section in sections(&sizes) {
        if section.len() < 2 {
            continue;
        }
        let its = &parts[section.clone()];
        let widest = its.iter().map(|p| p.2).max().unwrap_or(0);
        let padded: Vec<String> = its
            .iter()
            .map(|(code, comment, w)| {
                format!("{code}{:1$}{comment}", "", (widest - w + 1) as usize)
            })
            .collect();
        let too_wide = |(line, part): (&String, &(String, String, isize))| {
            part.2 != widest && text_width(line) > width
        };
        if padded.iter().zip(its).any(too_wide) {
            continue;
        }
        for (&n, text) in run[section].iter().zip(padded) {
            lines[n].text = text;
        }
    }
}
