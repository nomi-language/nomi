//! Marks each operand that is the last read of its cell, so that the step
//! takes the value out of the cell. A collection that nothing else holds is
//! then the step's own, and a change to it is made in place.
//!
//! What a block needs of the cells when it starts follows from what it reads
//! before it writes, and from what the blocks it goes on to need. Those facts
//! are worked out together until none changes, so a value that the next pass
//! of a loop reads is needed at the jump back. A read is the last when no
//! path from it comes to another read of the cell with no write between. An
//! instruction that reads a cell twice takes the value with the later read.
//! Nothing is read after a step that always fails, such as the one a `case`
//! comes to when no arm matches.
//!
//! The same is worked out for the fields that an update replaces. In
//! `{..p, m: Map.put(p.m, k, v)}` the update reads the record, but not the
//! `m` it had. So the read of `p.m` is the last of that field, and it takes
//! the Map out of the record when nothing else holds the record. `Map.put`
//! then has the only reference to it. Until the update the record holds Unit
//! in the field's place. No step sees that: one that reads the whole record,
//! to pass it on, to print it or to hold it, needs every field of it, so a
//! read before that takes nothing. A record that something else holds as well
//! keeps the field, whichever step or task that other holder is.
//!
//! A read of such a field is first moved down to the step of its block that
//! reads the answer (`sink`), so that what is computed between the two may
//! read the whole record, as `f(p)` does in
//! `{..p, m: Map.put(p.m, k, f(p))}`.
//!
//! What a function gives away is no longer its cells': a closure holds its
//! own captures and a deferred call its own arguments, both read where they
//! are made. A region of the function runs for each element, so what it reads
//! of the function's own cells is read again and never taken (`region.rs`). A
//! step is never run twice, whether the task waits in it, gives its turn to
//! another or is canceled, and a fault or a cancel leaves the function, so
//! neither reads a cell after a step has taken from it. A function with a fault
//! edge would, and none of its reads is marked. The image format has such edges
//! and the compiler makes none.
//!
//! A step that only looks at an operand leaves it in the cell, marked or not,
//! and there it stays until the cell is written again or the call ends
//! (`ends.rs`).

use std::collections::HashMap;

use nomi_image::{BlockId, ProjKind, Temp};
use nomi_rt::Str;

use crate::link::{Code, Exit, Link, Operand, Step, Steps};
use crate::make::{Change, Plan};
use crate::program::Program;
use crate::region::Flow;

/// A set of cells, and of fields of the records in them.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Places(Vec<u64>);

impl Places {
    pub(crate) fn none(places: usize) -> Places {
        Places(vec![0; places.div_ceil(64)])
    }

    pub(crate) fn has(&self, place: usize) -> bool {
        let word = self.0.get(place / 64).copied().unwrap_or_default();
        word & (1 << (place % 64)) != 0
    }

    /// Adds a place. Answers whether it is new.
    pub(crate) fn add(&mut self, place: usize) -> bool {
        let Some(word) = self.0.get_mut(place / 64) else {
            return false;
        };
        let bit = 1 << (place % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }

    pub(crate) fn remove(&mut self, place: usize) {
        if let Some(word) = self.0.get_mut(place / 64) {
            *word &= !(1 << (place % 64));
        }
    }

    /// Adds others. Answers whether any of them is new.
    pub(crate) fn add_all(&mut self, others: &Places) -> bool {
        let mut new = false;
        for (word, other) in self.0.iter_mut().zip(&others.0) {
            new |= other & !*word != 0;
            *word |= other;
        }
        new
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.0.len() * 64).filter(|&place| self.has(place))
    }

    pub(crate) fn clear(&mut self) {
        self.0.fill(0);
    }
}

/// The cell an operand reads.
fn cell(operand: Temp) -> Option<usize> {
    match Operand::of(operand) {
        Operand::Cell(at) if operand != Temp::NONE => Some(at),
        _ => None,
    }
}

/// The update a step makes: the record's cell and what it replaces.
fn update(link: &Link) -> Option<(usize, &[Change])> {
    let Link::Make(plan) = link else { return None };
    match &**plan {
        Plan::Update(base, changes, _) => Some((cell(*base)?, changes)),
        _ => None,
    }
}

/// The fields that updates replace, by the cell the updated record is in.
/// Each is a place of its own, after those of the cells.
struct Fields {
    of: HashMap<usize, Vec<(Str, usize)>>,
    /// How many places there are, the cells counted.
    places: usize,
}

impl Fields {
    fn new(blocks: &[Steps], cells: usize) -> Fields {
        let mut fields = Fields {
            of: HashMap::new(),
            places: cells,
        };
        let steps = blocks.iter().flat_map(|block| &block.steps);
        for (record, changes) in steps.filter_map(|step| update(&step.link)) {
            let known = fields.of.entry(record).or_default();
            for Change { name, .. } in changes {
                if known.iter().all(|(other, _)| other != name) {
                    known.push((name.clone(), fields.places));
                    fields.places += 1;
                }
            }
        }
        fields
    }

    fn of(&self, cell: usize) -> &[(Str, usize)] {
        self.of.get(&cell).map(Vec::as_slice).unwrap_or_default()
    }

    /// The record that a step reads a field of, and the field's place when an
    /// update replaces it.
    fn read(&self, program: &Program, link: &Link) -> Option<(usize, Option<usize>)> {
        let Link::Proj(reading, _) = link else {
            return None;
        };
        let proj = &reading.proj;
        if !matches!(proj.kind, ProjKind::Field | ProjKind::RecordField) {
            return None;
        }
        let record = cell(proj.subj)?;
        let name = program.str(proj.text);
        let field = self.of(record).iter().find(|(field, _)| field == name);
        Some((record, field.map(|(_, place)| *place)))
    }

    /// Moves each read of a field that an update replaces down to the first
    /// step of its block that reads the answer. Nothing before that step
    /// replaces the record or updates it, so the field is the same there. A
    /// field read cannot fail and does nothing else.
    fn sink(&self, program: &Program, steps: &mut [Step]) {
        for at in (0..steps.len()).rev() {
            let Some((record, Some(_))) = self.read(program, &steps[at].link) else {
                continue;
            };
            let Some(answer) = cell(steps[at].dst) else {
                continue;
            };
            for to in at + 1..steps.len() {
                let step = &mut steps[to];
                let mut reads = false;
                step.link
                    .operands(&mut |operand| reads |= cell(*operand) == Some(answer));
                if reads {
                    steps[at..to].rotate_left(1);
                    break;
                }
                let written = cell(step.dst);
                let updated = update(&step.link).map(|(record, _)| record);
                if written == Some(answer) || [written, updated].contains(&Some(record)) {
                    break;
                }
            }
        }
    }
}

/// What sees each operand of a step.
type See<'a> = dyn FnMut(&mut Temp) + 'a;

/// What goes through a function's steps from its end.
struct Reads<'a> {
    program: &'a Program,
    fields: &'a Fields,
    /// The places that are read from here on.
    needed: Places,
    /// Those that are read after the region that the block is in.
    after: Places,
    /// Each last read is marked.
    marks: bool,
}

impl Reads<'_> {
    /// Adds what `reader` reads: each cell and every field of the record in
    /// it. Of the first operand it reads none of the fields in `spared`.
    fn read<R>(&mut self, reader: &mut R, operands: impl Fn(&mut R, &mut See), spared: &[Str]) {
        let mut reads = Vec::new();
        operands(reader, &mut |operand| reads.push((cell(*operand), false)));
        for (at, (cell, is_last)) in reads.iter_mut().enumerate().rev() {
            let spared = if at == 0 { spared } else { &[] };
            let Some(cell) = *cell else { continue };
            *is_last = self.needed.add(cell);
            for (name, place) in self.fields.of(cell) {
                if spared.iter().all(|other| other != name) {
                    self.needed.add(*place);
                }
            }
        }
        if !self.marks {
            return;
        }
        let mut reads = reads.iter();
        operands(reader, &mut |operand| {
            if let Some((_, true)) = reads.next() {
                *operand = Operand::last(*operand);
            }
        });
    }

    /// Adds what a step reads.
    fn link(&mut self, link: &mut Link) {
        let Some((record, field)) = self.fields.read(self.program, link) else {
            // An update reads the record first.
            let names =
                |changes: &[Change]| changes.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
            let spared = update(link).map(|(_, changes)| names(changes));
            let operands = |link: &mut Link, mut see: &mut See| link.operands(&mut see);
            return self.read(link, operands, &spared.unwrap_or_default());
        };
        let of_record = self.needed.add(record);
        let of_field = field.is_some_and(|field| self.needed.add(field));
        if let (Link::Proj(reading, takes), true) = (link, self.marks) {
            // The last read of the record takes the record itself.
            *takes = of_field && !of_record && !reading.is_scalar;
            if of_record {
                reading.proj.subj = Operand::last(reading.proj.subj);
            }
        }
    }

    /// Goes through a block. What is needed after it is known, and is then
    /// what is needed from its start on.
    fn block(&mut self, block: &mut Steps) {
        let exit = |exit: &mut Exit, mut see: &mut See| exit.operands(&mut see);
        self.read(&mut block.exit, exit, &[]);
        for step in block.steps.iter_mut().rev() {
            if step.link.ends_the_run() {
                self.needed.clear();
            }
            if step.link.may_leave() {
                self.needed.add_all(&self.after);
            }
            if let Some(written) = cell(step.dst) {
                self.writes(written);
            }
            self.link(&mut step.link);
        }
    }

    /// Nothing before this reads what the cell has from here on.
    fn writes(&mut self, cell: usize) {
        self.needed.remove(cell);
        for (_, place) in self.fields.of(cell) {
            self.needed.remove(*place);
        }
    }
}

/// The places that are read from the start of any of these blocks on, by what
/// each block needs.
fn after(targets: &[BlockId], needs: &[Places], places: usize) -> Places {
    let mut after = Places::none(places);
    for target in targets {
        if let Some(needs) = needs.get(target.0 as usize) {
            after.add_all(needs);
        }
    }
    after
}

/// Marks the last reads of a function's cells, and of the fields that its
/// updates replace. Answers the cells that are read before anything writes
/// them, which are parameters'. With `in_order` each step stays where the
/// function has it.
pub(crate) fn mark(program: &Program, code: &mut Code, flow: &Flow, in_order: bool) -> Vec<usize> {
    let Code {
        blocks,
        cells,
        regions,
        ..
    } = code;
    let cells = *cells;
    let fields = Fields::new(blocks, cells);
    for block in blocks.iter_mut().filter(|_| !in_order) {
        fields.sink(program, &mut block.steps);
    }
    let needed_from = |at: usize, block: &mut Steps, needs: &[Places], marks: bool| {
        let mut reads = Reads {
            program,
            fields: &fields,
            needed: after(flow.next(at), needs, fields.places),
            after: after(flow.leaves(at), needs, fields.places),
            marks,
        };
        reads.block(block);
        // What calls the region writes these.
        let starts = regions
            .iter()
            .filter(|region| region.first.0 as usize == at);
        for param in starts
            .flat_map(|region| &region.params)
            .filter_map(|x| cell(*x))
        {
            reads.writes(param);
        }
        reads.needed
    };
    let mut needs = vec![Places::none(fields.places); blocks.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for (at, block) in blocks.iter_mut().enumerate().rev() {
            let needed = needed_from(at, block, &needs, false);
            if needed != needs[at] {
                needs[at] = needed;
                changed = true;
            }
        }
    }
    for (at, block) in blocks.iter_mut().enumerate() {
        needed_from(at, block, &needs, true);
    }
    let at_start = needs.first();
    (0..cells)
        .filter(|&cell| at_start.is_some_and(|needs| needs.has(cell)))
        .collect()
}

#[cfg(test)]
mod tests;
