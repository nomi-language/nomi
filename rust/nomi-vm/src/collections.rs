//! The operations over collections that hash or compare values, or call a
//! function for each one (maphosts.go, sethosts.go, listhosts.go and
//! comparehosts.go in internal/vm).

use std::cmp::Ordering;

use nomi_rt::{rank, Elements, Find, Found, Halt, Hashing, Map, Prelude, Step, Value};

use crate::compare::Comparing;
use crate::function::ask;
use crate::native::{Answer, Cx, Native, Next};

/// Finds `key` in `map` and answers what `then` makes of where it is.
pub(crate) fn seek<F>(cx: &mut Cx<'_>, map: Map, key: Value, then: F) -> Result<Answer, Halt>
where
    F: FnOnce(&Prelude, Find, Found) -> Value + 'static,
{
    let find = Find::new(cx.hash_key, map, key);
    cx.start(Seek(Some((find, then))))
}

struct Seek<F>(Option<(Find, F)>);

impl<F: FnOnce(&Prelude, Find, Found) -> Value> Native for Seek<F> {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let Some((mut find, then)) = self.0.take() else {
            return Err(Halt::malformed("a search that is over"));
        };
        Ok(match find.step(cx.program, answer)? {
            Step::Done(found) => Step::Done(then(&cx.program.prelude, find, found)),
            Step::Call(func, args) => {
                self.0 = Some((find, then));
                Step::Call(func.into(), args)
            }
        })
    }
}

/// Puts entries into a Map, in order. A later entry of an equal key takes the
/// earlier one's place.
pub(crate) struct Puts {
    into: Map,
    entries: std::vec::IntoIter<(Value, Value)>,
    /// Answers the key to put for each entry's own, where there is one.
    renamed: Option<Value>,
    /// The value of the entry whose key that function was asked for.
    asked: Option<Value>,
    /// The key being put, and its value.
    find: Option<(Find, Value)>,
    /// The answer is the Set of the keys.
    set: bool,
}

impl Puts {
    pub(crate) fn new(into: Map, entries: Vec<(Value, Value)>, set: bool) -> Puts {
        Puts {
            into,
            entries: entries.into_iter(),
            renamed: None,
            asked: None,
            find: None,
            set,
        }
    }

    /// The entries of `map`, with the key `function` answers for each.
    pub(crate) fn renamed(map: &Map, function: Value) -> Puts {
        Puts {
            renamed: Some(function),
            ..Puts::new(Map::default(), entries(map), false)
        }
    }
}

pub(crate) fn entries(map: &Map) -> Vec<(Value, Value)> {
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

impl Native for Puts {
    fn resume(&mut self, cx: &mut Cx<'_>, mut answer: Option<Value>) -> Result<Next, Halt> {
        loop {
            if let Some((mut find, value)) = self.find.take() {
                match find.step(cx.program, answer.take())? {
                    Step::Done(found) => self.into = find.put(found, value),
                    Step::Call(func, args) => {
                        self.find = Some((find, value));
                        return Ok(Step::Call(func.into(), args));
                    }
                }
            }
            let (key, value) = match (self.asked.take(), answer.take()) {
                (Some(value), Some(key)) => (key, value),
                _ => match (self.entries.next(), &self.renamed) {
                    (Some((key, value)), Some(function)) => {
                        self.asked = Some(value);
                        return ask(function, vec![key]);
                    }
                    (Some(entry), None) => entry,
                    (None, _) => {
                        let map = std::mem::take(&mut self.into);
                        return Ok(Step::Done(match self.set {
                            true => cx.program.prelude.set(map),
                            false => Value::Map(map),
                        }));
                    }
                },
            };
            let find = Find::new(cx.hash_key, std::mem::take(&mut self.into), key);
            self.find = Some((find, value));
        }
    }
}

/// What a walk of one Set asks of another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Question {
    Intersection,
    Difference,
    Subset,
}

/// Looks each member of one Set up in another.
pub(crate) struct Sift {
    members: Map,
    other: Map,
    question: Question,
    /// Whether the other holds each member asked about so far.
    held: Vec<bool>,
    find: Option<Find>,
}

impl Sift {
    pub(crate) fn new(members: Map, other: Map, question: Question) -> Sift {
        Sift {
            members,
            other,
            question,
            held: Vec::new(),
            find: None,
        }
    }
}

impl Native for Sift {
    fn resume(&mut self, cx: &mut Cx<'_>, mut answer: Option<Value>) -> Result<Next, Halt> {
        loop {
            if let Some(find) = &mut self.find {
                match find.step(cx.program, answer.take())? {
                    Step::Done(found) => self.held.push(found.position().is_some()),
                    Step::Call(func, args) => return Ok(Step::Call(func.into(), args)),
                }
                if self.question == Question::Subset && self.held.last() == Some(&false) {
                    return Ok(Step::Done(Value::Bool(false)));
                }
            }
            let Some((member, _)) = self.members.entry(self.held.len()) else {
                break;
            };
            let (other, member) = (self.other.clone(), member.clone());
            self.find = Some(Find::new(cx.hash_key, other, member));
        }
        let wanted = match self.question {
            Question::Subset => return Ok(Step::Done(Value::Bool(true))),
            Question::Intersection => true,
            Question::Difference => false,
        };
        let keep = |at: usize| self.held.get(at) == Some(&wanted);
        Ok(Step::Done(
            cx.program.prelude.set(self.members.filter(keep)),
        ))
    }
}

/// `Map.map_values`: the function's answer for each value.
pub(crate) struct MapValues {
    map: Map,
    function: Value,
    values: Vec<Value>,
}

impl MapValues {
    pub(crate) fn new(map: Map, function: Value) -> MapValues {
        MapValues {
            map,
            function,
            values: Vec::new(),
        }
    }
}

impl Native for MapValues {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        self.values.extend(answer);
        match self.map.entry(self.values.len()) {
            Some((_, value)) => ask(&self.function, vec![value.clone()]),
            None => {
                let values = std::mem::take(&mut self.values);
                Ok(Step::Done(Value::Map(self.map.with_values(values))))
            }
        }
    }
}

/// `Hashable.hash` of a value that hashes by its shape.
pub(crate) struct HashValue(pub(crate) Hashing);

impl Native for HashValue {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        Ok(match self.0.step(cx.program, answer)? {
            Step::Done(hash) => Step::Done(Value::Int((hash as i64).into())),
            Step::Call(func, args) => Step::Call(func.into(), args),
        })
    }
}

/// `List.contains?` and `Vector.contains?`: whether an element equals
/// `sought`.
pub(crate) struct Contains {
    /// The elements after the one being compared.
    rest: Elements,
    sought: Value,
    comparing: Option<Comparing>,
}

impl Contains {
    pub(crate) fn new(elements: Elements, sought: Value) -> Contains {
        Contains {
            rest: elements,
            sought,
            comparing: None,
        }
    }
}

impl Native for Contains {
    fn resume(&mut self, cx: &mut Cx<'_>, mut answer: Option<Value>) -> Result<Next, Halt> {
        loop {
            if let Some(comparing) = &mut self.comparing {
                let next = comparing.resume(cx, answer.take())?;
                if !matches!(next, Step::Done(Value::Bool(false))) {
                    return Ok(next);
                }
            }
            let Some(element) = self.rest.next() else {
                return Ok(Step::Done(Value::Bool(false)));
            };
            self.comparing = Some(Comparing::new(element, self.sought.clone(), false));
        }
    }
}

/// `List.compare` and `Vector.compare`: the first pair of elements that
/// differ decide, and then the lengths.
pub(crate) struct Lexical {
    a: Elements,
    b: Elements,
    comparator: Value,
}

impl Lexical {
    pub(crate) fn new(a: Elements, b: Elements, comparator: Value) -> Lexical {
        Lexical { a, b, comparator }
    }
}

impl Native for Lexical {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        if let Some(answer) = answer {
            if ordering(&answer)? != Ordering::Equal {
                return Ok(Step::Done(answer));
            }
        }
        let order = match (self.a.next(), self.b.next()) {
            (Some(a), Some(b)) => return ask(&self.comparator, vec![a, b]),
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
        };
        Ok(Step::Done(cx.program.prelude.ordering(order)))
    }
}

/// What a comparator answered.
pub(crate) fn ordering(answer: &Value) -> Result<Ordering, Halt> {
    rank(answer).ok_or_else(|| Halt::malformed(format!("a comparator answered {answer:?}")))
}
