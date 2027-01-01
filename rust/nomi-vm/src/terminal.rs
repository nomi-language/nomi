//! What each terminal makes of the elements a run gives it.

use std::mem::take;

use nomi_image::IterOp;
use nomi_rt::{hash_key, Find, Halt, List, Map, Record, RecordKind, Step, Str, Value};

use crate::control::Outcome;
use crate::native::Cx;
use crate::sort::{Order, Sorting};
use crate::subtests::Table;

/// What a terminal comes to with one element.
pub(crate) enum Took {
    /// It takes the next.
    More,
    /// It takes no other.
    Enough,
    /// The call that [`Cx::asked`] answers runs first.
    Call,
}

/// What a terminal comes to at the end of the run.
pub(crate) enum Made {
    Value(Value),
    /// The answer is these elements, in order.
    Sort(Box<Sorting>),
}

pub(crate) enum Terminal {
    Collect(Vec<Value>, Into),
    /// `text` is what has come, or `None` before the first.
    Join {
        separator: Str,
        text: Option<String>,
    },
    Count(i64),
    Empty,
    First(Option<Value>),
    Last(Option<Value>),
    /// The element after so many others.
    Get(i64, Option<Value>),
    Each(Value),
    EachWhile(Value),
    /// `any_match?` and `all_match?`.
    Test {
        function: Value,
        all: bool,
        signals: bool,
        decided: Option<bool>,
    },
    Find {
        function: Value,
        held: Value,
        found: bool,
    },
    Partition {
        function: Value,
        held: Value,
        parts: [Vec<Value>; 2],
    },
    Reduce {
        function: Value,
        state: State,
    },
    MapReduce {
        function: Value,
        state: State,
        outs: Vec<Value>,
    },
    Keyed(Box<Keyed>),
    /// A `subtests` statement's rows.
    Table(Box<Table>),
}

/// What a function gets back with the next element.
pub(crate) struct State {
    value: Value,
    /// The function can say that it has no answer for an element. The state
    /// is then still what it was, so the function gets a reference to it.
    /// Without that the function gets the state itself, and what changes
    /// the state can do it in place.
    signals: bool,
}

impl State {
    fn give(&mut self) -> Value {
        match self.signals {
            true => self.value.clone(),
            false => take(&mut self.value),
        }
    }

    fn unchanged(&self) -> Result<(), Halt> {
        match self.signals {
            true => Ok(()),
            false => Err(Halt::malformed("a signal where none can come")),
        }
    }
}

/// What [`Terminal::Collect`] makes of the elements.
pub(crate) enum Into {
    List,
    Vector,
    Reversed,
    Sorted(Order),
}

/// A Map being built, whose keys can have impls of their own.
pub(crate) struct Keyed {
    into: Map,
    makes: Makes,
    /// The key being put, and its value.
    find: Option<(Find, Value)>,
}

enum Makes {
    Set,
    Map,
    /// The function answers each element's key. A key's value in the Map is
    /// the place of its group until the end.
    Groups {
        function: Value,
        held: Value,
        groups: Vec<Vec<Value>>,
    },
}

fn list(items: Vec<Value>) -> Value {
    Value::List(List::onto(items, List::EMPTY))
}

/// The two parts of a pair, moved out of one that nothing else holds.
fn pair(mut value: Value) -> Result<[Value; 2], Halt> {
    let record = value.as_record();
    let record = record.filter(|r| r.desc().kind == RecordKind::Tuple);
    if record.is_none_or(|r| r.fields().len() != 2) {
        return Err(Halt::malformed(format!("{value:?} where a pair belongs")));
    }
    let first = Record::take(&mut value, 0);
    let first = first.or_else(|| value.as_record()?.fields().first().cloned());
    match (first, Record::into_field(value, 1)) {
        (Some(first), Some(second)) => Ok([first, second]),
        _ => Err(Halt::malformed("a pair without its parts")),
    }
}

/// Whether a sort's Direction, when it has one, is Descending.
fn descending(direction: Option<&Value>) -> Result<bool, Halt> {
    let Some(direction) = direction else {
        return Ok(false);
    };
    let variant = direction.as_variant().and_then(|r| r.variant_desc());
    let variant = variant.ok_or_else(|| Halt::malformed(format!("a sort {direction:?}")))?;
    Ok(*variant.name == *"Descending")
}

impl Terminal {
    /// A terminal, which takes its operands after the sequence.
    pub(crate) fn new(op: IterOp, signals: bool, operands: &mut [Value]) -> Result<Terminal, Halt> {
        let keyed = |makes| {
            Terminal::Keyed(Box::new(Keyed {
                into: Map::default(),
                makes,
                find: None,
            }))
        };
        let collect = |into| Terminal::Collect(Vec::new(), into);
        let unit = Value::default;
        let given = operands.len();
        let kept = |state: &mut Value| State {
            value: take(state),
            signals,
        };
        Ok(match (op, operands) {
            (IterOp::ToList, []) => collect(Into::List),
            (IterOp::ToVector, []) => collect(Into::Vector),
            (IterOp::Reverse, []) => collect(Into::Reversed),
            (IterOp::Join, [separator]) => Terminal::Join {
                separator: piece(separator)?.clone(),
                text: None,
            },
            (IterOp::Sort | IterOp::SortWith, [compare, direction @ ..]) => {
                collect(Into::Sorted(Order {
                    key: None,
                    compare: take(compare),
                    descending: descending(direction.first())?,
                }))
            }
            (IterOp::SortBy, [key, compare, direction @ ..]) => collect(Into::Sorted(Order {
                key: Some(take(key)),
                compare: take(compare),
                descending: descending(direction.first())?,
            })),
            (IterOp::Count, []) => Terminal::Count(0),
            (IterOp::Empty, []) => Terminal::Empty,
            (IterOp::First, []) => Terminal::First(None),
            (IterOp::Last, []) => Terminal::Last(None),
            (IterOp::Get, [Value::Int(at)]) => Terminal::Get(at.saturated(), None),
            (IterOp::Each, [function]) => Terminal::Each(take(function)),
            (IterOp::EachWhile, [function]) => Terminal::EachWhile(take(function)),
            (IterOp::Any | IterOp::All, [function]) => Terminal::Test {
                function: take(function),
                all: op == IterOp::All,
                signals,
                decided: None,
            },
            (IterOp::Find, [function]) => Terminal::Find {
                function: take(function),
                held: unit(),
                found: false,
            },
            (IterOp::Partition, [function]) => Terminal::Partition {
                function: take(function),
                held: unit(),
                parts: [Vec::new(), Vec::new()],
            },
            (IterOp::Reduce, [state, function]) => Terminal::Reduce {
                function: take(function),
                state: kept(state),
            },
            (IterOp::MapReduce, [state, function]) => Terminal::MapReduce {
                function: take(function),
                state: kept(state),
                outs: Vec::new(),
            },
            (IterOp::ToSet, []) => keyed(Makes::Set),
            (IterOp::ToMap, []) => keyed(Makes::Map),
            (IterOp::GroupBy, [function]) => keyed(Makes::Groups {
                function: take(function),
                held: unit(),
                groups: Vec::new(),
            }),
            _ => {
                let what = format!("iter {op:?} with {given} operands");
                return Err(Halt::malformed(what));
            }
        })
    }

    /// Whether it has its answer without asking the sequence for anything.
    pub(crate) fn is_settled(&self) -> bool {
        matches!(self, Terminal::Get(at, _) if *at < 0)
    }

    /// Takes one element.
    pub(crate) fn item(&mut self, cx: &mut Cx<'_>, item: Value) -> Result<Took, Halt> {
        match self {
            Terminal::Collect(items, _) => items.push(item),
            Terminal::Join { separator, text } => {
                let item = piece(&item)?;
                match text {
                    Some(text) => {
                        text.push_str(separator);
                        text.push_str(item);
                    }
                    None => text.insert(take(&mut cx.text)).push_str(item),
                }
            }
            Terminal::Count(n) => *n += 1,
            Terminal::Last(last) => *last = Some(item),
            Terminal::Empty => return Ok(Took::Enough),
            Terminal::First(first) => {
                *first = Some(item);
                return Ok(Took::Enough);
            }
            Terminal::Get(0, found) => {
                *found = Some(item);
                return Ok(Took::Enough);
            }
            Terminal::Get(left, _) => *left -= 1,
            Terminal::Each(function)
            | Terminal::EachWhile(function)
            | Terminal::Test { function, .. } => return call(cx, function, [item]),
            Terminal::Find { function, held, .. } | Terminal::Partition { function, held, .. } => {
                *held = item.clone();
                return call(cx, function, [item]);
            }
            Terminal::Reduce { function, state }
            | Terminal::MapReduce {
                function, state, ..
            } => return call(cx, function, [state.give(), item]),
            Terminal::Keyed(keyed) => return keyed.item(cx, item),
            Terminal::Table(table) => return table.item(cx, item),
        }
        Ok(Took::More)
    }

    /// Goes on with what the function it asked for answered.
    pub(crate) fn answer(&mut self, cx: &mut Cx<'_>, answer: Value) -> Result<Took, Halt> {
        match self {
            Terminal::Keyed(keyed) => return keyed.answer(cx, answer),
            Terminal::Table(table) => return table.answer(cx, answer),
            _ => {}
        }
        let outcome = Outcome::of(answer);
        let mut enough = outcome.stop;
        match self {
            Terminal::Each(_) => {}
            Terminal::EachWhile(_) => enough = outcome.decision()? == Some(false),
            Terminal::Test { all, decided, .. } => {
                let said = outcome.decision()?;
                if said.is_some_and(|said| said != *all) {
                    enough = true;
                }
                if enough {
                    *decided = Some(said.unwrap_or(*all));
                }
            }
            Terminal::Find { found, .. } => {
                *found = outcome.decision()? == Some(true);
                enough |= *found;
            }
            Terminal::Partition { held, parts, .. } => {
                let [yes, no] = parts;
                match outcome.decision()? {
                    Some(true) => yes.push(take(held)),
                    _ => no.push(take(held)),
                }
            }
            Terminal::Reduce { state, .. } => match outcome.value {
                Some(next) => state.value = next,
                None => state.unchanged()?,
            },
            Terminal::MapReduce { state, outs, .. } => match outcome.value {
                Some(both) => {
                    let [next, out] = pair(both)?;
                    state.value = next;
                    outs.push(out);
                }
                None => state.unchanged()?,
            },
            _ => return Err(Halt::malformed("a terminal that asked for nothing")),
        }
        Ok(match enough {
            true => Took::Enough,
            false => Took::More,
        })
    }

    /// Goes on after its function failed or was canceled, which a terminal
    /// that does not take it answers with.
    pub(crate) fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Took, Halt> {
        match self {
            Terminal::Table(table) => table.fail(cx, halt),
            _ => Err(halt),
        }
    }

    /// Its answer. `end` is how the run ended, or `None` when the terminal
    /// had enough.
    pub(crate) fn over(self, cx: &mut Cx<'_>, end: Option<bool>) -> Result<Made, Halt> {
        let prelude = &cx.program.prelude;
        Ok(Made::Value(match self {
            Terminal::Collect(items, into) => match into {
                Into::List => list(items),
                Into::Vector => Value::Vector(items.into()),
                Into::Reversed => Value::List(List::onto(items.into_iter().rev(), List::EMPTY)),
                Into::Sorted(order) => return Ok(Made::Sort(Box::new(Sorting::new(items, order)))),
            },
            Terminal::Join { text, .. } => cx.gathered(text.unwrap_or_default()),
            Terminal::Count(n) => Value::Int(n.into()),
            Terminal::Empty | Terminal::EachWhile(_) => Value::Bool(end == Some(true)),
            Terminal::First(found) | Terminal::Last(found) | Terminal::Get(_, found) => {
                prelude.option(found)
            }
            Terminal::Each(_) => Value::Unit,
            Terminal::Test {
                all,
                signals,
                decided,
                ..
            } => Value::Bool(match (decided, end) {
                (Some(decided), _) => decided,
                // A source that says it was stopped says that an element
                // decided.
                (None, Some(end)) if !signals => end == all,
                (None, _) => all,
            }),
            Terminal::Find { held, found, .. } => prelude.option(found.then_some(held)),
            Terminal::Partition { parts, .. } => nomi_rt::tuple(parts.map(list)),
            Terminal::Reduce { state, .. } => state.value,
            Terminal::MapReduce { state, outs, .. } => nomi_rt::tuple([state.value, list(outs)]),
            Terminal::Table(table) => {
                table.over(cx);
                Value::Unit
            }
            Terminal::Keyed(keyed) => match keyed.makes {
                Makes::Set => prelude.set(keyed.into),
                Makes::Map => Value::Map(keyed.into),
                Makes::Groups { groups, .. } => {
                    // The groups are in the order their keys were first put.
                    let groups = groups.into_iter().map(list).collect();
                    Value::Map(keyed.into.with_values(groups))
                }
            },
        }))
    }
}

impl Keyed {
    fn item(&mut self, cx: &mut Cx<'_>, item: Value) -> Result<Took, Halt> {
        let [key, value] = match &mut self.makes {
            Makes::Set => [item, Value::Bool(true)],
            Makes::Map => pair(item)?,
            Makes::Groups { function, held, .. } => {
                *held = item.clone();
                return call(cx, function, [item]);
            }
        };
        self.put(cx, key, value)
    }

    fn answer(&mut self, cx: &mut Cx<'_>, answer: Value) -> Result<Took, Halt> {
        match self.find.is_some() {
            true => self.search(cx, Some(answer)),
            // It is the key of a group.
            false => self.put(cx, answer, Value::Unit),
        }
    }

    fn put(&mut self, cx: &mut Cx<'_>, key: Value, value: Value) -> Result<Took, Halt> {
        let find = Find::new(*hash_key(), take(&mut self.into), key);
        self.find = Some((find, value));
        self.search(cx, None)
    }

    fn search(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Took, Halt> {
        let Some((mut find, mut value)) = self.find.take() else {
            return Err(Halt::malformed("a search for no key"));
        };
        let found = match find.step(cx.program, answer)? {
            Step::Done(found) => found,
            Step::Call(func, args) => {
                self.find = Some((find, value));
                cx.asks(func.into(), args);
                return Ok(Took::Call);
            }
        };
        if let Makes::Groups { held, groups, .. } = &mut self.makes {
            let group = found.position().unwrap_or(groups.len());
            if group == groups.len() {
                groups.push(Vec::new());
            }
            if let Some(group) = groups.get_mut(group) {
                group.push(take(held));
            }
            value = Value::Unit;
        }
        self.into = find.put(found, value);
        Ok(Took::More)
    }
}

fn call<const N: usize>(cx: &mut Cx<'_>, function: &Value, args: [Value; N]) -> Result<Took, Halt> {
    cx.asks_of(function, args)?;
    Ok(Took::Call)
}

/// The text of an operand or an element of a `String.join`.
fn piece(value: &Value) -> Result<&Str, Halt> {
    let wrong = || Halt::malformed(format!("{value:?} in a String.join"));
    value.as_str().ok_or_else(wrong)
}
