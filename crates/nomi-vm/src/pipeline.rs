//! One run of a sequence: its sources and stages, each holding what it needs
//! between two elements.
//!
//! An element is made when the run is asked for one. The question goes up
//! from stage to stage to a source, and the element comes back down. Both go
//! round one loop, so a pipeline of any length takes no Rust stack.
//!
//! A user type's `each_while?` gives its elements out when it likes, so it
//! runs on frames of its own that stop at each one ([`Paused`]). A run holds
//! as many of them as it has such sources, and either side of a zip can be
//! one. A walk that nothing wants more of is told so and runs to its own end
//! before the run goes on.

use std::cmp::Ordering;
use std::collections::VecDeque;
use std::mem::take;

use nomi_num::Int;
use nomi_rt::{
    graphemes, members, Bytes, Elements, Equality, Halt, List, Map, Record, Seq, SeqKind, Shared,
    Stack, Step, Str, Value,
};

use crate::control::{decided, Outcome};
use crate::debug::{Debug, Tap};
use crate::frame::Paused;
use crate::function;
use crate::item::Item;
use crate::iter::VIEW;
use crate::known::into_pipeline;
use crate::native::Cx;
use crate::range::{Along, Range, Steps, Walk};
use crate::scope::Runs;
use crate::task::Request;

/// What a run comes to when it is asked for an element.
pub(crate) enum Out {
    /// [`Cx::item`] answers it.
    Item,
    /// There are no more. False says that a source stopped before its end.
    End(bool),
    /// The call that [`Cx::asked`] answers runs first.
    Call,
}

pub(crate) struct Pipeline {
    nodes: Vec<Option<Node>>,
    /// The places in `nodes` that hold none.
    free: Vec<usize>,
    root: Input,
    /// The node that waits for an answer.
    waiting: Option<usize>,
    /// The walks to end before the run goes on, the first to end first.
    closing: VecDeque<Closing>,
    /// What is over once they have ended, and whether at its end.
    ended: Option<(Option<Place>, bool)>,
    /// What ends the run once they have ended.
    failing: Option<Halt>,
    /// How many turns it has had since a function ran, or the task could stop.
    turns: u64,
    /// The next turn and its element, while the machine sees whether the task
    /// goes on.
    resting: Option<(Turn, Item)>,
    /// What debugs the program.
    debug: Option<Shared<Debug>>,
}

/// How many turns a run has before its task may stop, and another go on.
const REST: u64 = 4_096;

/// How many nodes the list may have room for that the next run takes over.
const KEPT: usize = 16;

struct Closing {
    walk: Paused,
    /// It is on the right of a zip, so a fault stops it as the end of the
    /// left side does.
    pulled: bool,
}

/// The node that takes a node's elements, and which of its inputs that is.
type Place = (usize, usize);

pub(crate) struct Node {
    /// `None` when its elements are the run's.
    to: Option<Place>,
    inputs: [Input; 2],
    /// It gives no element after the last one it gave.
    finished: bool,
    stage: Stage,
    /// Notes its elements for a debugger.
    tap: Option<Shared<Tap>>,
}

#[derive(Default)]
enum Input {
    #[default]
    None,
    /// A sequence that nothing has asked yet.
    Later(Value),
    Open(usize),
}

enum Stage {
    Elements(Elements),
    /// A Map and the position of the next entry.
    Entries(Map, usize),
    Members(Map, usize),
    Octets(Bytes, usize),
    /// A String and where the next cluster starts.
    Graphemes(Str, usize),
    Ints {
        next: Int,
        stop: Option<Int>,
        range: Range,
    },
    Codepoints {
        next: Value,
        range: Range,
    },
    Range(Walk),
    StepBy(Box<Steps>),
    User {
        source: Value,
        each_while: Value,
        walk: Option<Paused>,
    },
    Repeat(Value),
    Iterate {
        state: Value,
        step: Value,
    },
    Map(Value),
    /// `held` is the element the function is asked about, here and below.
    Filter {
        function: Value,
        held: Item,
    },
    TakeWhile {
        function: Value,
        held: Item,
    },
    DropWhile {
        function: Value,
        held: Item,
        /// The function has answered False.
        passed: bool,
    },
    /// How many more there are to take.
    Take(i64),
    Drop(i64),
    WithIndex(i64),
    Cycle {
        source: Value,
        /// This pass has given an element.
        any: bool,
    },
    Concat {
        second: bool,
    },
    Chunks {
        size: usize,
        items: Vec<Value>,
    },
    Windows {
        size: usize,
        /// The elements before the first window.
        items: Vec<Value>,
        /// The window it gave last.
        window: List,
    },
    ChunkBy {
        function: Value,
        held: Item,
        run: Vec<Value>,
        key: Value,
        /// The key of `held`, being compared with the run's.
        comparing: Option<Box<(Value, Equality)>>,
    },
    FlatMap {
        function: Value,
        /// The sequence being walked is the last.
        last: bool,
    },
    Zip {
        left: Value,
    },
    Scan {
        function: Value,
        state: Value,
    },
}

/// What happens next in a run.
enum Turn {
    /// The node is asked for an element.
    Ask(usize),
    /// The node gives one ([`Cx::gives`]).
    Item(usize),
    /// The node is over.
    End(usize),
    /// The node is over before its end, since a source stopped.
    Stopped(usize),
    /// The node waits for the answer of what it asked for ([`Cx::asks`]).
    Call(usize),
}

fn list(items: impl IntoIterator<Item = Value, IntoIter: DoubleEndedIterator>) -> Value {
    Value::List(List::onto(items, List::EMPTY))
}

fn wrong(what: &str) -> Halt {
    Halt::malformed(format!("a sequence {what}"))
}

/// The scalar value of a Codepoint.
fn codepoint(value: &Value) -> Result<i64, Halt> {
    crate::range::codepoint(value).ok_or_else(|| wrong("of no Codepoint"))
}

impl Node {
    /// The start of a run of `value`, which is a sequence, or the List that a
    /// `flat_map`'s function answered.
    fn new(value: Value, to: Option<Place>, tap: Option<Shared<Tap>>) -> Result<Node, Halt> {
        let (stage, inputs) = match value {
            Value::List(xs) => (Stage::Elements(Elements::List(xs)), Default::default()),
            _ => opened(value)?,
        };
        Ok(Node {
            to,
            inputs,
            finished: matches!(stage, Stage::Take(n) if n <= 0),
            stage,
            tap,
        })
    }
}

/// What a stage starts from, and the sequences it is over. They are moved out
/// of a sequence that nothing else holds.
fn opened(seq: Value) -> Result<(Stage, [Input; 2]), Halt> {
    let (kind, mut operands) = Seq::into_parts(into_pipeline(seq)?);
    let malformed = || Halt::malformed(format!("the operands of a sequence of {kind:?}"));
    let unit = Value::default;
    let over = |source: &mut Value| [Input::Later(take(source)), Input::None];
    let none = <[Input; 2]>::default;
    Ok(match (kind, &mut operands[..]) {
        (SeqKind::Elements, [items]) => {
            let items = Elements::of(take(items)).map_err(|_| malformed())?;
            (Stage::Elements(items), none())
        }
        (SeqKind::Entries, [Value::Map(map)]) => (Stage::Entries(map.clone(), 0), none()),
        (SeqKind::Members, [set]) => {
            let items = set.as_record().and_then(members).ok_or_else(malformed)?;
            (Stage::Members(items.clone(), 0), none())
        }
        (SeqKind::Octets, [Value::Bytes(octets)]) => (Stage::Octets(octets.clone(), 0), none()),
        (SeqKind::Graphemes, [Value::String(text)]) => (Stage::Graphemes(text.clone(), 0), none()),
        (SeqKind::From, [Value::Int(next)]) => {
            let (next, stop) = (next.clone(), None);
            let range = Range::from(Value::Int(next.clone()));
            (Stage::Ints { next, stop, range }, none())
        }
        (SeqKind::IntRange, [range]) => {
            let range = Range::of(range)?;
            let stop = match &range.stop {
                None => None,
                Some(Value::Int(stop)) => Some(stop.clone()),
                Some(_) => return Err(malformed()),
            };
            let Value::Int(next) = range.start.clone() else {
                return Err(malformed());
            };
            (Stage::Ints { next, stop, range }, none())
        }
        (SeqKind::CodepointRange, [range]) => {
            let range = Range::of(range)?;
            let next = range.start.clone();
            (Stage::Codepoints { next, range }, none())
        }
        (SeqKind::Range, [range, compare, next, ..]) => {
            let walk = Walk::new(Range::of(range)?, take(compare), take(next));
            (Stage::Range(walk), none())
        }
        (SeqKind::StepBy, [range, by, compare, step]) => {
            let [by, compare, step] = [by, compare, step].map(take);
            let steps = Steps::new(Range::of(range)?, by, compare, step);
            (Stage::StepBy(Box::new(steps)), none())
        }
        (SeqKind::User, [source, each_while, ..]) => {
            let stage = Stage::User {
                source: take(source),
                each_while: take(each_while),
                walk: None,
            };
            (stage, none())
        }
        (SeqKind::Repeat, [value]) => (Stage::Repeat(take(value)), none()),
        (SeqKind::Iterate, [state, step]) => {
            let [state, step] = [state, step].map(take);
            (Stage::Iterate { state, step }, none())
        }
        (SeqKind::WithIndex, [source]) => (Stage::WithIndex(0), over(source)),
        (SeqKind::Cycle, [source]) => {
            let inputs = over(&mut source.clone());
            let source = take(source);
            (Stage::Cycle { source, any: false }, inputs)
        }
        (SeqKind::Concat, [first, second]) => {
            let inputs = [first, second].map(|s| Input::Later(take(s)));
            (Stage::Concat { second: false }, inputs)
        }
        (SeqKind::Zip, [left, right]) => {
            let inputs = [left, right].map(|s| Input::Later(take(s)));
            (Stage::Zip { left: unit() }, inputs)
        }
        (SeqKind::Take, [source, Value::Int(n)]) => (Stage::Take(n.saturated()), over(source)),
        (SeqKind::Drop, [source, Value::Int(n)]) => (Stage::Drop(n.saturated()), over(source)),
        (SeqKind::Chunks, [source, Value::Int(n)]) => {
            let (size, items) = (n.saturated().max(1) as usize, Vec::new());
            (Stage::Chunks { size, items }, over(source))
        }
        (SeqKind::Windows, [source, Value::Int(n)]) => {
            let stage = Stage::Windows {
                size: n.saturated().max(1) as usize,
                items: Vec::new(),
                window: List::EMPTY,
            };
            (stage, over(source))
        }
        (SeqKind::Scan, [source, state, function]) => {
            let [state, function] = [state, function].map(take);
            (Stage::Scan { function, state }, over(source))
        }
        (kind, [source, function]) => {
            let (function, held) = (take(function), Item::default());
            let stage = match kind {
                SeqKind::Map => Stage::Map(function),
                SeqKind::Filter => Stage::Filter { function, held },
                SeqKind::TakeWhile => Stage::TakeWhile { function, held },
                SeqKind::DropWhile => Stage::DropWhile {
                    function,
                    held,
                    passed: false,
                },
                SeqKind::ChunkBy => Stage::ChunkBy {
                    function,
                    held,
                    run: Vec::new(),
                    key: unit(),
                    comparing: None,
                },
                SeqKind::FlatMap => Stage::FlatMap {
                    function,
                    last: false,
                },
                _ => return Err(malformed()),
            };
            (stage, over(source))
        }
        _ => return Err(malformed()),
    })
}

impl Pipeline {
    pub(crate) fn new(seq: Value) -> Pipeline {
        Pipeline {
            nodes: Vec::new(),
            free: Vec::new(),
            root: Input::Later(seq),
            waiting: None,
            closing: VecDeque::new(),
            ended: None,
            failing: None,
            turns: 0,
            resting: None,
            debug: None,
        }
    }

    /// The sequence, before it is asked for an element. It is let go then: an
    /// element that the run has gone past is freed when nothing else holds it.
    pub(crate) fn sequence(&self) -> Result<&Value, Halt> {
        match &self.root {
            Input::Later(seq) => Ok(seq),
            _ => Err(wrong("that is open already")),
        }
    }

    /// Asks for the next element.
    #[inline(always)]
    pub(crate) fn ask(&mut self, cx: &mut Cx<'_>) -> Result<Out, Halt> {
        let at = match take(&mut self.root) {
            Input::Open(at) => at,
            Input::Later(seq) => {
                self.nodes = take(&mut cx.nodes);
                self.debug = cx.world.debug.clone();
                self.open(seq, None)?
            }
            Input::None => return Ok(Out::End(true)),
        };
        self.root = Input::Open(at);
        self.go(cx, Turn::Ask(at))
    }

    /// Goes on with the answer of what it called.
    #[inline(always)]
    pub(crate) fn answer(&mut self, cx: &mut Cx<'_>, answer: Value) -> Result<Out, Halt> {
        if let Some((turn, item)) = self.resting.take() {
            cx.gives(item);
            return self.go(cx, turn);
        }
        match self.waiting.take() {
            Some(at) => {
                let turn = self.answered(cx, at, answer)?;
                self.go(cx, turn)
            }
            // A walk that was told to stop has ended.
            None => match self.settle(cx)? {
                Settled::Out(out) => Ok(out),
                Settled::Turn(turn) => self.go(cx, turn),
            },
        }
    }

    /// Goes on with an element of the walk it called.
    pub(crate) fn element(
        &mut self,
        cx: &mut Cx<'_>,
        paused: Paused,
        item: Value,
    ) -> Result<Out, Halt> {
        let at = self.waiting.take().ok_or_else(|| wrong("not walked"))?;
        match &mut self.node(at)?.stage {
            Stage::User { walk, .. } => *walk = Some(paused),
            _ => return Err(wrong("with no walk")),
        }
        let turn = one(cx, at, item);
        self.go(cx, turn)
    }

    /// Ends the run before its end. Answers its end once every walk has
    /// ended.
    pub(crate) fn stop(&mut self, cx: &mut Cx<'_>) -> Result<Out, Halt> {
        self.close_all();
        self.ended = Some((None, false));
        match self.settle(cx)? {
            Settled::Out(out) => Ok(out),
            Settled::Turn(turn) => self.go(cx, turn),
        }
    }

    /// Ends the run with a fault or a cancel, which leaves through every walk
    /// that waits.
    pub(crate) fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Out, Halt> {
        self.waiting = None;
        self.resting = None;
        self.ended = None;
        self.failing = Some(halt);
        self.close_all();
        match self.settle(cx)? {
            Settled::Out(out) => Ok(out),
            Settled::Turn(_) => Err(wrong("that goes on after a fault")),
        }
    }

    /// The walks that wait, when the run is never to go on.
    pub(crate) fn paused(&mut self) -> Vec<Paused> {
        self.close_all();
        self.closing.drain(..).map(|c| c.walk).collect()
    }

    /// The walks that wait, for a debugger.
    pub(crate) fn walks(&self) -> Vec<&Paused> {
        let walks = self.nodes.iter().flatten().filter_map(|n| match &n.stage {
            Stage::User { walk, .. } => walk.as_ref(),
            _ => None,
        });
        walks.collect()
    }

    /// Which operation's function it waits for, for a debugger.
    pub(crate) fn called(&self) -> Option<&'static str> {
        let Some(at) = self.waiting else {
            // A walk that ends.
            return Some(VIEW);
        };
        Some(match &self.nodes.get(at)?.as_ref()?.stage {
            Stage::Map(_) => "map",
            Stage::Filter { .. } => "filter",
            Stage::TakeWhile { .. } => "take_while",
            Stage::DropWhile { .. } => "drop_while",
            Stage::ChunkBy { .. } => "chunk_by",
            Stage::FlatMap { .. } => "flat_map",
            Stage::Scan { .. } => "scan",
            Stage::Iterate { .. } => "iterate",
            Stage::User { .. } | Stage::Range(_) | Stage::StepBy(_) => VIEW,
            _ => return None,
        })
    }

    fn close_all(&mut self) {
        if let Input::Open(root) = take(&mut self.root) {
            self.close(root);
        }
    }

    fn node(&mut self, at: usize) -> Result<&mut Node, Halt> {
        let node = self.nodes.get_mut(at).and_then(Option::as_mut);
        node.ok_or_else(|| wrong("stage that is over"))
    }

    fn open(&mut self, seq: Value, to: Option<Place>) -> Result<usize, Halt> {
        let tap = self.debug.as_ref().and_then(|debug| debug.tap(&seq));
        tap.iter().for_each(|tap| tap.starts());
        let node = Some(Node::new(seq, to, tap)?);
        Ok(match self.free.pop() {
            Some(at) => {
                self.nodes[at] = node;
                at
            }
            None => {
                self.nodes.push(node);
                self.nodes.len() - 1
            }
        })
    }

    /// Takes a node and all it is over away, and says where its elements
    /// went. The walks that wait in it are to end: the inner one of a
    /// `flat_map` before the outer, and the left of a zip before the right.
    fn close(&mut self, at: usize) -> Option<Place> {
        let to = self.nodes.get(at)?.as_ref()?.to;
        let mut pending = Stack::of((at, false));
        while let Some((node_at, pulled)) = pending.pop() {
            let Some(node) = self.nodes.get_mut(node_at).and_then(Option::take) else {
                continue;
            };
            // A run whose root is over opens no other node.
            if to.is_some() {
                self.free.push(node_at);
            }
            let zip = matches!(node.stage, Stage::Zip { .. });
            let flat = matches!(node.stage, Stage::FlatMap { .. });
            if let Stage::User {
                walk: Some(walk), ..
            } = node.stage
            {
                self.closing.push_back(Closing { walk, pulled });
            }
            let open = |input: &Input| match input {
                Input::Open(at) => Some(*at),
                _ => None,
            };
            let first = open(&node.inputs[0]).map(|at| (at, pulled));
            let second = open(&node.inputs[1]).map(|at| (at, pulled || zip));
            let inputs = if flat {
                [first, second]
            } else {
                [second, first]
            };
            for input in inputs.into_iter().flatten() {
                pending.push(input);
            }
        }
        if let Some((parent, which)) = to {
            if let Some(Some(node)) = self.nodes.get_mut(parent) {
                node.inputs[which] = Input::None;
            }
        }
        to
    }

    /// Ends the next walk that is to end, or goes on when all have.
    fn settle(&mut self, cx: &mut Cx<'_>) -> Result<Settled, Halt> {
        if let Some(Closing { walk, pulled }) = self.closing.pop_front() {
            let (runs, args) = match &self.failing {
                Some(halt) if !pulled => (Runs::Failed(Box::new((walk, halt.clone()))), Vec::new()),
                _ => (Runs::Paused(walk), vec![Value::Bool(false)]),
            };
            cx.asks(runs.into(), args);
            return Ok(Settled::Out(Out::Call));
        }
        if let Some(halt) = self.failing.take() {
            return Err(halt);
        }
        match self.ended.take() {
            Some((Some(place), done)) => self.input_ended(cx, place, done).map(Settled::Turn),
            Some((None, done)) => {
                let mut nodes = take(&mut self.nodes);
                if nodes.capacity() <= KEPT {
                    nodes.clear();
                    cx.nodes = nodes;
                }
                Ok(Settled::Out(Out::End(done)))
            }
            None => Err(wrong("with nothing to end")),
        }
    }

    fn go(&mut self, cx: &mut Cx<'_>, mut turn: Turn) -> Result<Out, Halt> {
        let debugged = self.debug.is_some();
        loop {
            if let (true, Turn::Item(at)) = (debugged, &turn) {
                if let Some(tap) = &self.node(*at)?.tap {
                    tap.gives(&cx.item.clone().whole());
                }
            }
            self.turns += 1;
            if self.turns >= REST {
                self.resting = Some((turn, cx.item()));
                let rest = Request::Rest(take(&mut self.turns));
                cx.asks(Runs::Ask(Box::new(rest)).into(), Vec::new());
                return Ok(Out::Call);
            }
            turn = match turn {
                Turn::Ask(at) => self.asked(cx, at)?,
                Turn::Item(at) => match self.node(at)?.to {
                    Some(place) => self.item(cx, place)?,
                    None => return Ok(Out::Item),
                },
                Turn::Call(at) => {
                    self.turns = 0;
                    self.waiting = Some(at);
                    return Ok(Out::Call);
                }
                Turn::End(at) | Turn::Stopped(at) => {
                    let done = matches!(turn, Turn::End(_));
                    let to = self.close(at);
                    if to.is_none() {
                        self.root = Input::None;
                    }
                    self.ended = Some((to, done));
                    match self.settle(cx)? {
                        Settled::Out(out) => return Ok(out),
                        Settled::Turn(turn) => turn,
                    }
                }
            };
        }
    }

    /// Asks an input of a node for an element.
    fn input(&mut self, at: usize, which: usize) -> Result<Turn, Halt> {
        let from = match take(&mut self.node(at)?.inputs[which]) {
            Input::Open(from) => from,
            Input::Later(seq) => self.open(seq, Some((at, which)))?,
            Input::None => return Err(wrong("stage over nothing")),
        };
        self.node(at)?.inputs[which] = Input::Open(from);
        Ok(Turn::Ask(from))
    }

    fn asked(&mut self, cx: &mut Cx<'_>, at: usize) -> Result<Turn, Halt> {
        let node = self.node(at)?;
        if node.finished {
            return Ok(Turn::End(at));
        }
        let item = match &mut node.stage {
            Stage::Elements(rest) => rest.next(),
            Stage::Entries(map, next) => {
                let entry = map.entry(*next);
                *next += 1;
                let parts = |(key, value): (&Value, &Value)| [key.clone(), value.clone()];
                let given = entry.map(|entry| gives(cx, at, Item::Pair(parts(entry))));
                return Ok(given.unwrap_or(Turn::End(at)));
            }
            Stage::Members(items, next) => {
                let member = items.entry(*next);
                *next += 1;
                member.map(|(member, _)| member.clone())
            }
            Stage::Octets(octets, next) => {
                let octet = octets.get(*next).copied();
                *next += 1;
                octet.map(Value::Byte)
            }
            Stage::Graphemes(text, next) => {
                let rest = text.get(*next..).unwrap_or_default();
                let len = graphemes(rest.as_bytes()).next().map_or(0, <[u8]>::len);
                *next += len;
                let cluster = rest.get(..len).filter(|cluster| !cluster.is_empty());
                cluster.map(Value::string)
            }
            Stage::Ints { next, stop, range } => {
                let inside = |stop: &Int| range.before_stop(Ord::cmp(&*next, stop));
                stop.as_ref().is_none_or(inside).then(|| {
                    let after = &*next + &Int::ONE;
                    Value::Int(std::mem::replace(next, after))
                })
            }
            Stage::Codepoints { next, range } => {
                let code = codepoint(next)?;
                let order = match &range.stop {
                    Some(stop) => code.cmp(&codepoint(stop)?),
                    None => Ordering::Less,
                };
                if !range.before_stop(order) {
                    return Ok(Turn::End(at));
                }
                let after = match code {
                    0x10FFFF => {
                        node.finished = true;
                        code
                    }
                    0xD7FF => 0xE000,
                    _ => code + 1,
                };
                let given = next.clone();
                match Record::to_change(next) {
                    Some((_, [codepoint])) => *codepoint = Value::Int(after.into()),
                    Some(_) => {}
                    None => return Err(wrong("of no Codepoint")),
                }
                Some(given)
            }
            Stage::Range(walk) => {
                let along = walk.step(None)?;
                return self.along(cx, at, along);
            }
            Stage::StepBy(steps) => {
                let along = steps.step(None)?;
                return self.along(cx, at, along);
            }
            Stage::User {
                source,
                each_while,
                walk,
            } => {
                if let Some(paused) = walk.take() {
                    let more = cx.args([Value::Bool(true)]);
                    cx.asks(Runs::Paused(paused).into(), more);
                    return Ok(Turn::Call(at));
                }
                let id = cx.world.walk();
                let yields = function::yields(id);
                let Value::Function(each_while) = each_while else {
                    return Err(wrong("walked by no function"));
                };
                let runs = Runs::Walk(each_while.clone(), id);
                let args = cx.args([source.clone(), yields]);
                cx.asks(runs.into(), args);
                return Ok(Turn::Call(at));
            }
            Stage::Repeat(value) => Some(value.clone()),
            Stage::Iterate { state, step } => {
                cx.gives(Item::Whole(state.clone()));
                return call(cx, at, step, []);
            }
            Stage::Concat { second } => {
                let which = usize::from(*second);
                return self.input(at, which);
            }
            Stage::FlatMap { .. } => {
                let inner = matches!(node.inputs[1], Input::Open(_));
                return self.input(at, usize::from(inner));
            }
            _ => return self.input(at, 0),
        };
        Ok(match item {
            Some(item) => one(cx, at, item),
            None => Turn::End(at),
        })
    }

    /// Goes on with what the walk along a range came to.
    fn along(&mut self, cx: &mut Cx<'_>, at: usize, along: Along) -> Result<Turn, Halt> {
        Ok(match along {
            Along::Ask(function, args) => {
                cx.asks(function::runs(&function)?.into(), args);
                Turn::Call(at)
            }
            Along::Element(item) => one(cx, at, item),
            Along::Last(item) => {
                self.node(at)?.finished = true;
                one(cx, at, item)
            }
            Along::Over => Turn::End(at),
        })
    }

    /// Gives a stage the element of one of its inputs. A stage that passes it on
    /// leaves it where it is.
    fn item(&mut self, cx: &mut Cx<'_>, (at, which): Place) -> Result<Turn, Halt> {
        let node = self.node(at)?;
        Ok(match &mut node.stage {
            Stage::Map(function) => call(cx, at, function, [])?,
            Stage::Filter { function, held }
            | Stage::TakeWhile { function, held }
            | Stage::ChunkBy { function, held, .. } => {
                cx.asks_about(function, held)?;
                Turn::Call(at)
            }
            Stage::DropWhile {
                function,
                held,
                passed,
            } => {
                if *passed {
                    return Ok(Turn::Item(at));
                }
                cx.asks_about(function, held)?;
                Turn::Call(at)
            }
            Stage::FlatMap { .. } if which == 1 => Turn::Item(at),
            Stage::FlatMap { function, .. } => call(cx, at, function, [])?,
            Stage::Scan { function, state } => call(cx, at, function, [state.clone()])?,
            Stage::Take(left) => {
                *left -= 1;
                node.finished = *left == 0;
                Turn::Item(at)
            }
            Stage::Drop(left) if *left > 0 => {
                cx.item();
                *left -= 1;
                Turn::Ask(at)
            }
            Stage::Drop(_) | Stage::Concat { .. } => Turn::Item(at),
            Stage::WithIndex(next) => {
                let index = Value::Int((*next).into());
                *next += 1;
                let item = cx.item().whole();
                gives(cx, at, Item::Pair([index, item]))
            }
            Stage::Cycle { any, .. } => {
                *any = true;
                Turn::Item(at)
            }
            Stage::Chunks { size, items } => {
                items.push(cx.item().whole());
                match items.len() < *size {
                    true => Turn::Ask(at),
                    false => one(cx, at, list(items.drain(..))),
                }
            }
            Stage::Windows {
                size,
                items,
                window,
            } => {
                let item = cx.item().whole();
                if window.is_empty() {
                    items.push(item);
                    if items.len() < *size {
                        return Ok(Turn::Ask(at));
                    }
                    *window = List::onto(take(items), List::EMPTY);
                } else {
                    window.slide(item);
                }
                one(cx, at, Value::List(window.clone()))
            }
            Stage::Zip { left } if which == 0 => {
                *left = cx.item().whole();
                self.input(at, 1)?
            }
            Stage::Zip { left } => {
                let right = cx.item().whole();
                gives(cx, at, Item::Pair([take(left), right]))
            }
            _ => return Err(wrong("source over another")),
        })
    }

    /// Tells a stage that one of its inputs is over.
    fn input_ended(
        &mut self,
        cx: &mut Cx<'_>,
        (at, which): Place,
        done: bool,
    ) -> Result<Turn, Halt> {
        let node = self.node(at)?;
        Ok(match &mut node.stage {
            Stage::Cycle { source, any } if done && *any => {
                *any = false;
                node.inputs[0] = Input::Later(source.clone());
                Turn::Ask(at)
            }
            Stage::Concat { second } if done && !*second => {
                *second = true;
                Turn::Ask(at)
            }
            Stage::Chunks { items, .. } | Stage::ChunkBy { run: items, .. }
                if done && !items.is_empty() =>
            {
                node.finished = true;
                one(cx, at, list(items.drain(..)))
            }
            Stage::FlatMap { last, .. } if which == 1 && done && !*last => Turn::Ask(at),
            Stage::Zip { .. } if which == 1 => Turn::End(at),
            _ => over(at, done),
        })
    }

    /// Goes on with what a node asked for.
    fn answered(&mut self, cx: &mut Cx<'_>, at: usize, answer: Value) -> Result<Turn, Halt> {
        let node = self.node(at)?;
        match &mut node.stage {
            Stage::Range(walk) => {
                let along = walk.step(Some(answer))?;
                return self.along(cx, at, along);
            }
            Stage::StepBy(steps) => {
                let along = steps.step(Some(answer))?;
                return self.along(cx, at, along);
            }
            // The walk is over.
            Stage::User { .. } => return Ok(over(at, decided(&answer)?)),
            Stage::ChunkBy {
                held,
                run,
                key,
                comparing,
                ..
            } => {
                let (new, mut walk, answer) = match comparing.take() {
                    Some(half) => (half.0, half.1, Some(answer)),
                    None if run.is_empty() => {
                        run.push(take(held).whole());
                        *key = answer;
                        return Ok(Turn::Ask(at));
                    }
                    None => {
                        let walk = Equality::new(answer.clone(), key.clone());
                        (answer, walk, None)
                    }
                };
                let item = take(held).whole();
                return Ok(match walk.step(cx.program, answer)? {
                    Step::Call(func, args) => {
                        *held = Item::Whole(item);
                        *comparing = Some(Box::new((new, walk)));
                        cx.asks(func.into(), args);
                        Turn::Call(at)
                    }
                    Step::Done(true) => {
                        run.push(item);
                        Turn::Ask(at)
                    }
                    Step::Done(false) => {
                        *key = new;
                        let given = list(run.drain(..));
                        run.push(item);
                        one(cx, at, given)
                    }
                });
            }
            _ => {}
        }
        let outcome = Outcome::of(answer);
        // One that has an answer gives it before it ends.
        node.finished = outcome.stop;
        let item = match &mut node.stage {
            Stage::Map(_) => outcome.value,
            Stage::Filter { held, .. } => {
                let keep = outcome.decision()? == Some(true);
                return Ok(passes(cx, at, held, keep));
            }
            Stage::TakeWhile { held, .. } => {
                let keep = outcome.decision()?;
                node.finished |= keep == Some(false);
                return Ok(passes(cx, at, held, keep == Some(true)));
            }
            Stage::DropWhile { held, passed, .. } => {
                *passed = outcome.decision()? == Some(false);
                return Ok(passes(cx, at, held, *passed));
            }
            Stage::Scan { state, .. } => {
                if let Some(next) = &outcome.value {
                    *state = next.clone();
                }
                outcome.value
            }
            Stage::Iterate { state, .. } => match outcome.value {
                // `break v` gives v in the place of the state.
                Some(next) if outcome.stop => Some(next),
                Some(next) => Some(std::mem::replace(state, next)),
                None if outcome.stop => None,
                None => return Err(wrong("whose step has no next state")),
            },
            Stage::FlatMap { last, .. } => match outcome.value {
                Some(inner) => {
                    *last = outcome.stop;
                    node.finished = false;
                    node.inputs[1] = Input::Later(inner);
                    return self.input(at, 1);
                }
                None => None,
            },
            _ => return Err(wrong("answered for nothing")),
        };
        Ok(match item {
            Some(item) => one(cx, at, item),
            None => Turn::Ask(at),
        })
    }
}

/// What came of ending walks.
enum Settled {
    Out(Out),
    Turn(Turn),
}

/// The node is over, at its end or before.
fn over(at: usize, done: bool) -> Turn {
    match done {
        true => Turn::End(at),
        false => Turn::Stopped(at),
    }
}

/// The node gives this element.
#[inline(always)]
fn gives(cx: &mut Cx<'_>, at: usize, item: Item) -> Turn {
    cx.gives(item);
    Turn::Item(at)
}

/// The node gives one value.
#[inline(always)]
fn one(cx: &mut Cx<'_>, at: usize, item: Value) -> Turn {
    gives(cx, at, Item::Whole(item))
}

/// The node gives the element that it holds, or asks for the next when that one
/// does not pass.
#[inline(always)]
fn passes(cx: &mut Cx<'_>, at: usize, held: &mut Item, passes: bool) -> Turn {
    match passes {
        true => gives(cx, at, take(held)),
        false => Turn::Ask(at),
    }
}

fn call<const N: usize>(
    cx: &mut Cx<'_>,
    at: usize,
    function: &Value,
    before: [Value; N],
) -> Result<Turn, Halt> {
    cx.asks_of(function, before)?;
    Ok(Turn::Call(at))
}
