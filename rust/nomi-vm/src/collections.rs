//! The operations over collections that hash or compare values, or call a
//! function for each one (maphosts.go, sethosts.go, listhosts.go and
//! comparehosts.go in internal/vm).

use std::cmp::Ordering;

use nomi_rt::{hash_key, rank, Elements, Find, Found, Halt, Hashing, Map, Prelude, Step, Value};

use crate::compare::Comparing;
use crate::control::Outcome;
use crate::function::ask;
use crate::native::{Answer, Cx, Native, Next};

/// Finds `key` in `map` and answers what `then` makes of where it is.
pub(crate) fn seek<F>(cx: &mut Cx<'_>, map: Map, key: Value, then: F) -> Result<Answer, Halt>
where
    F: FnOnce(&Prelude, Find, Found) -> Value + Send + 'static,
{
    let find = Find::new(*hash_key(), map, key);
    cx.start(Seek(Some((find, then))))
}

struct Seek<F>(Option<(Find, F)>);

impl<F: FnOnce(&Prelude, Find, Found) -> Value + Send> Native for Seek<F> {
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
    /// Answers the key to put for each entry's own, where there is one. Its
    /// `continue` leaves the entry out and its `break` those after it.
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
                (Some(value), Some(answer)) => {
                    let Outcome { value: key, stop } = Outcome::of(answer);
                    if stop {
                        self.entries = Vec::new().into_iter();
                    }
                    match key {
                        Some(key) => (key, value),
                        None => continue,
                    }
                }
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
            let find = Find::new(*hash_key(), std::mem::take(&mut self.into), key);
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
            self.find = Some(Find::new(*hash_key(), other, member));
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

/// `Map.map_values`: the function's answer for each value. Its `continue`
/// leaves the entry out and its `break` those after it.
pub(crate) struct MapValues {
    map: Map,
    function: Value,
    /// How many entries it has asked about.
    asked: usize,
    /// The positions of the entries it answered for, and the answers.
    kept: Vec<usize>,
    values: Vec<Value>,
}

impl MapValues {
    pub(crate) fn new(map: Map, function: Value) -> MapValues {
        MapValues {
            map,
            function,
            asked: 0,
            kept: Vec::new(),
            values: Vec::new(),
        }
    }
}

impl Native for MapValues {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let mut next = self.asked;
        if let Some(Outcome { value, stop }) = answer.map(Outcome::of) {
            if let Some(value) = value {
                self.kept.push(self.asked);
                self.values.push(value);
            }
            next = match stop {
                true => self.map.len(),
                false => self.asked + 1,
            };
        }
        self.asked = next;
        if let Some((_, value)) = self.map.entry(next) {
            return ask(&self.function, vec![value.clone()]);
        }
        let values = std::mem::take(&mut self.values);
        if values.len() < self.map.len() {
            let mut kept = self.kept.iter().peekable();
            self.map = self.map.filter(|at| kept.next_if(|&&k| k == at).is_some());
        }
        Ok(Step::Done(Value::Map(self.map.with_values(values))))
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

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, MakeKind, SymbolId, Temp, ValShape};

    use crate::testing::{Body, Build};

    /// A type `m.Tag` whose tags are equal by name, by its own impls, and a
    /// function that makes one. Each impl prints what it is asked.
    fn tags() -> (Build, SymbolId) {
        let mut b = Build::new();
        let [tag, equal, hash, make] = ["m.Tag", "equal?", "hash", "make"].map(|n| b.symbol(n));
        b.func(equal, 2, false, |f| {
            let [a, b] = [1, 2].map(|t| f.field(Temp(t), "name"));
            let asked = f.text("equal ");
            let asked = f.concat(&[asked, a, b]);
            f.intrinsic("io.print", &[asked]);
            let same = f.equal(ValShape::String, a, b);
            f.ret(same);
        });
        // Every tag has one hash, so that equality tells them apart.
        b.func(hash, 1, false, |f| {
            let name = f.field(Temp(1), "name");
            let asked = f.text("hash ");
            let asked = f.concat(&[asked, name]);
            f.intrinsic("io.print", &[asked]);
            let seven = f.int(7);
            f.ret(seven);
        });
        b.func(make, 2, false, |f| {
            let made = f.structure(tag, &["name", "note"], &[Temp(1), Temp(2)]);
            f.ret(made);
        });
        b.equates(tag, equal);
        b.hashes(tag, hash);
        (b, make)
    }

    fn ints<const N: usize>(f: &mut Body<'_>, ns: [i64; N]) -> [Temp; N] {
        ns.map(|n| f.int(n))
    }

    fn lines(out: &str) -> Vec<&str> {
        out.lines().collect()
    }

    #[test]
    fn a_map_asks_its_keys_own_impls() {
        let (b, make) = tags();
        let out = b.printed(|f| {
            let [a, b, again, c] =
                [("a", "1"), ("b", "2"), ("a", "3"), ("c", "4")].map(|(name, note)| {
                    let args = [name, note].map(|t| f.text(t));
                    f.call(make, &args)
                });
            let [one, two, three] = ints(f, [1, 2, 3]);
            let map = f.collection(MakeKind::Map, &[a, one, b, two]);
            f.show(map);
            let map = f.intrinsic("Map.put", &[map, again, three]);
            f.show(map);
            for key in [b, c] {
                let found = f.intrinsic("Map.get", &[map, key]);
                f.show(found);
            }
        });
        let shown: Vec<&str> = lines(&out)
            .into_iter()
            .filter(|l| !l.starts_with("hash ") && !l.starts_with("equal "))
            .collect();
        // The later key takes the earlier one's place.
        assert_eq!(
            shown,
            [
                "{Tag{name: a, note: 1} => 1, Tag{name: b, note: 2} => 2}",
                "{Tag{name: a, note: 3} => 3, Tag{name: b, note: 2} => 2}",
                "Some(2)",
                "None",
            ]
        );
        // Each key is hashed once, and the entries keep their hashes.
        let hashed: Vec<&str> = lines(&out)
            .into_iter()
            .filter(|l| l.starts_with("hash "))
            .collect();
        assert_eq!(hashed, ["hash a", "hash b", "hash a", "hash b", "hash c"]);
        assert!(out.contains("equal ab\n") || out.contains("equal ba\n"));
    }

    #[test]
    fn a_collection_hashes_and_compares_by_its_elements_own_impls() {
        let (b, make) = tags();
        let out = b.printed(|f| {
            let [name, one, two] = ["a", "1", "2"].map(|t| f.text(t));
            let [x, y] = [one, two].map(|note| f.call(make, &[name, note]));
            let [xs, ys] = [x, y].map(|tag| f.collection(MakeKind::Vector, &[tag]));
            let set = f.collection(MakeKind::Set, &[xs]);
            let held = f.intrinsic("Set.contains?", &[set, ys]);
            f.show(held);
            let held = f.intrinsic("Vector.contains?", &[xs, y]);
            f.show(held);
        });
        let want = ["hash a", "hash a", "equal aa", "True", "equal aa", "True"];
        assert_eq!(lines(&out), want);
    }

    #[test]
    fn a_fault_in_an_impl_leaves_through_the_map() {
        let mut b = Build::new();
        let [tag, hash] = ["m.Tag", "hash"].map(|n| b.symbol(n));
        b.func(hash, 1, false, |f| {
            f.line = 5;
            let never = f.unreachable("no hash");
            f.ret(never);
        });
        b.hashes(tag, hash);
        let out = b.printed(|f| {
            let name = f.text("a");
            let key = f.structure(tag, &["name"], &[name]);
            f.collection(MakeKind::Map, &[key, key]);
        });
        assert_eq!(out, "line 5: unreachable: no hash");
    }

    #[test]
    fn maps_keep_the_order_keys_were_first_put_in() {
        let mut b = Build::new();
        let [halve, double] = ["halve", "double"].map(|n| b.symbol(n));
        for (sym, op) in [(halve, ArithOp::Div), (double, ArithOp::Mul)] {
            b.func(sym, 1, false, |f| {
                let two = f.int(2);
                let answer = f.arith(op, Temp(1), two);
                f.ret(answer);
            });
        }
        let out = b.printed(|f| {
            let [one, two, three, four] = ints(f, [1, 2, 3, 4]);
            let map = f.collection(MakeKind::Map, &[three, one, two, two, three, four]);
            f.show(map);
            let other = f.collection(MakeKind::Map, &[four, four, two, one]);
            let merged = f.intrinsic("Map.merge", &[map, other]);
            f.show(merged);
            for name in ["Map.size", "Map.keys", "Map.values", "Map.map_next"] {
                let answer = f.intrinsic(name, &[merged]);
                f.show(answer);
            }
            let without = f.intrinsic("Map.remove", &[merged, three]);
            f.show(without);
            let halve = f.function(halve, false, &[]);
            let halved = f.intrinsic("Map.map_keys", &[merged, halve]);
            f.show(halved);
            let double = f.function(double, false, &[]);
            let doubled = f.intrinsic("Map.map_values", &[merged, double]);
            f.show(doubled);
        });
        let want = [
            "{3 => 4, 2 => 2}",
            "{3 => 4, 2 => 1, 4 => 4}",
            "3",
            "[3, 2, 4]",
            "[4, 1, 4]",
            "Some(((3, 4), {2 => 1, 4 => 4}))",
            "{2 => 1, 4 => 4}",
            "{1 => 1, 2 => 4}",
            "{3 => 8, 2 => 2, 4 => 8}",
        ];
        assert_eq!(lines(&out), want);
    }

    #[test]
    fn sets_combine_in_the_firsts_order() {
        let out = Build::new().printed(|f| {
            let ns = ints(f, [3, 1, 2, 5]);
            let a = f.collection(MakeKind::Set, &[ns[0], ns[1], ns[2], ns[1]]);
            let b = f.collection(MakeKind::Set, &[ns[3], ns[2], ns[0]]);
            for name in ["union", "intersection", "difference", "subset_of?"] {
                let answer = f.intrinsic(&format!("Set.{name}"), &[a, b]);
                f.show(answer);
            }
            let both = f.intrinsic("Set.intersection", &[a, b]);
            let within = f.intrinsic("Set.subset_of?", &[both, b]);
            f.show(within);
            let less = f.intrinsic("Set.remove", &[a, ns[1]]);
            f.show(less);
            let more = f.intrinsic("Set.insert", &[less, ns[1]]);
            let size = f.intrinsic("Set.size", &[more]);
            f.show(size);
            // Two sets are equal whatever order they were made in.
            let same = f.equal(ValShape::Container, a, more);
            f.show(same);
        });
        let want = [
            "Set[3, 1, 2, 5]",
            "Set[3, 2]",
            "Set[1]",
            "False",
            "True",
            "Set[3, 2]",
            "3",
            "True",
        ];
        assert_eq!(lines(&out), want);
    }

    #[test]
    fn a_string_has_one_hash_however_it_is_asked_for() {
        let out = Build::new().printed(|f| {
            let text = f.text("a");
            for name in ["vm.hash_value", "strings.String.hash"] {
                let hash = f.intrinsic(name, &[text]);
                f.show(hash);
            }
        });
        let want = (nomi_rt::hash_key().string(b"a") as i64).to_string();
        assert_eq!(lines(&out), [&want, &want]);
    }
}
