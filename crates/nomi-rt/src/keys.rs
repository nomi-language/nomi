//! What a Map key and a Set member take part in: the structural hash and
//! finding a key by it, as resumable walks.
//!
//! Two values that are equal hash alike. A NaN hashes as every NaN does and
//! `-0.0` as `0.0`.

use nomi_num::{BigInt, Int};
use nomi_text::hash::{self, HashKey};

use crate::desc::{short_type_name, RecordKind, VariantShape};
use crate::equal::{embedded, equal_scalars};
use crate::hash::hash_decimal;
use crate::stack::Stack;
use crate::{Elements, Equality, Halt, Map, Record, Step, Value};

/// The program's own `Equatable` and `Hashable` impls.
pub trait KeyHooks {
    /// A function the engine can call.
    type Body;

    /// The impl that compares values of `record`'s type, when the program
    /// wrote one. A box is asked about by its own name.
    fn equal_body(&self, record: Record) -> Result<Option<Self::Body>, Halt>;

    /// The impl that hashes them.
    fn hash_body(&self, record: Record) -> Result<Option<Self::Body>, Halt>;
}

/// The impls of a program that wrote none.
impl KeyHooks for () {
    type Body = std::convert::Infallible;

    fn equal_body(&self, _: Record) -> Result<Option<Self::Body>, Halt> {
        Ok(None)
    }

    fn hash_body(&self, _: Record) -> Result<Option<Self::Body>, Halt> {
        Ok(None)
    }
}

/// One hash in progress.
pub struct Hashing {
    key: HashKey,
    /// What is still to do, the next piece last.
    pending: Stack<Pending>,
    /// The hashes no piece has folded yet.
    done: Stack<u64>,
}

enum Pending {
    Value(Value),
    /// A hash that is known.
    Hash(u64),
    /// Folds the last hash into the one before it.
    Mix,
    /// Adds the last hash to the one before it.
    Add,
    /// Folds the hash of each element into the last hash.
    Elements(Elements),
    /// Adds each entry from this position on to the last hash.
    Entries(Map, usize),
}

/// What each kind of sequence's fold starts from.
const LIST_SEED: u64 = 0x100;
const VECTOR_SEED: u64 = 0x200;

/// What an Int outside 64 bits starts from.
const BIG_SEED: u64 = 0x6a09_e667_f3bc_c909;

impl Hashing {
    pub fn new(key: HashKey, value: Value) -> Hashing {
        Hashing {
            key,
            pending: Stack::of(Pending::Value(value)),
            done: Stack::default(),
        }
    }

    /// Goes on until the hash is known or an impl must run. `answer` is what
    /// the impl the last step asked for answered.
    pub fn step<H: KeyHooks>(
        &mut self,
        hooks: &H,
        answer: Option<Value>,
    ) -> Result<Step<u64, H::Body>, Halt> {
        match answer {
            Some(Value::Int(n)) => self.done.push(int(&self.key, &n)),
            Some(other) => {
                let what = format!("a Hashable impl answered {other:?}");
                return Err(Halt::malformed(what));
            }
            None => {}
        }
        while let Some(next) = self.pending.pop() {
            match next {
                Pending::Hash(h) => self.done.push(h),
                Pending::Mix => {
                    let (a, b) = self.last_two();
                    self.done.push(self.key.mix(a, b));
                }
                Pending::Add => {
                    let (a, b) = self.last_two();
                    self.done.push(a.wrapping_add(b));
                }
                Pending::Elements(mut rest) => {
                    if let Some(first) = rest.next() {
                        self.pending.push(Pending::Elements(rest));
                        self.pending.push(Pending::Mix);
                        self.pending.push(Pending::Value(first));
                    }
                }
                Pending::Entries(map, at) => {
                    if let Some((key, value)) = map.entry(at) {
                        let (key, value) = (key.clone(), value.clone());
                        self.pending.push(Pending::Entries(map, at + 1));
                        self.pending.push(Pending::Add);
                        self.pending.push(Pending::Mix);
                        self.pending.push(Pending::Value(value));
                        self.pending.push(Pending::Value(key));
                    }
                }
                Pending::Value(value) => {
                    let value = embedded(&value);
                    let Some(record) = value.as_record() else {
                        self.leaf(value);
                        continue;
                    };
                    if let Some(body) = hooks.hash_body(record)? {
                        return Ok(Step::Call(body, vec![value.unboxed().clone()]));
                    }
                    if hooks.equal_body(record)?.is_some() {
                        // Two values an impl calls equal must hash alike, and
                        // nothing says which those are, so all of them do.
                        self.done.push(self.text(&record.desc().name));
                    } else if value.is_boxed() {
                        self.pending.push(Pending::Value(value.unboxed().clone()));
                    } else {
                        self.record(record);
                    }
                }
            }
        }
        Ok(Step::Done(self.done.pop().unwrap_or_default()))
    }

    fn last_two(&mut self) -> (u64, u64) {
        let b = self.done.pop().unwrap_or_default();
        (self.done.pop().unwrap_or_default(), b)
    }

    fn text(&self, text: &str) -> u64 {
        self.key.string(text.as_bytes())
    }

    /// Hashes a value that is no record, leaving its parts pending.
    fn leaf(&mut self, value: &Value) {
        if let Some(h) = scalar(&self.key, value) {
            return self.done.push(h);
        }
        let h = match value {
            Value::List(xs) => {
                self.pending
                    .push(Pending::Elements(Elements::List(xs.clone())));
                LIST_SEED
            }
            Value::Vector(xs) => {
                self.pending
                    .push(Pending::Elements(Elements::Vector(xs.clone(), 0)));
                VECTOR_SEED
            }
            // A sum, since the order of the entries does not tell two maps
            // apart.
            Value::Map(m) => {
                self.pending.push(Pending::Entries(m.clone(), 0));
                0
            }
            Value::Handle(handle) => match handle.key() {
                Some(key) => {
                    self.pending.push(Pending::Mix);
                    self.pending.push(Pending::Value(key));
                    self.text(short_type_name(handle.type_name()))
                }
                None => 0,
            },
            _ => 0,
        };
        self.done.push(h);
    }

    /// An enum's name and a variant's.
    fn head(&self, short: &str, variant: &str) -> u64 {
        head(&self.key, short, variant)
    }

    /// Hashes a record by its shape, leaving its parts pending.
    fn record(&mut self, r: Record) {
        let desc = r.desc();
        let Some(v) = r.variant_desc() else {
            match desc.kind {
                RecordKind::Tuple => {
                    self.fold(r);
                    self.pending.push(Pending::Hash(hash::TUPLE_SEED));
                }
                RecordKind::Distinct => {
                    self.fold(r);
                    self.pending.push(Pending::Hash(self.text(&desc.short)));
                }
                _ => self.fields(r, &desc.short),
            }
            return;
        };
        let head = self.head(&desc.short, &v.name);
        match v.shape {
            VariantShape::Embedded => {
                let payload = r.payload().cloned().unwrap_or_default();
                self.pending.push(Pending::Value(payload));
                return;
            }
            VariantShape::Fields => {
                self.pending.push(Pending::Mix);
                self.fields(r, short_type_name(&v.name));
            }
            _ => self.fold(r),
        }
        self.pending.push(Pending::Hash(head));
    }

    /// Folds the fields in order into the hash that comes next.
    fn fold(&mut self, r: Record) {
        for field in r.fields().iter().rev() {
            self.pending.push(Pending::Mix);
            self.pending.push(Pending::Value(field.clone()));
        }
    }

    /// A name and the sum of the named fields, whose order does not count.
    fn fields(&mut self, r: Record, short: &str) {
        let names = &r.layout().fields;
        for (name, field) in names.iter().zip(r.fields()).rev() {
            self.pending.push(Pending::Add);
            self.pending.push(Pending::Mix);
            self.pending.push(Pending::Value(field.clone()));
            self.pending.push(Pending::Hash(self.text(name)));
        }
        self.pending.push(Pending::Hash(self.text(short)));
    }
}

/// The hash of a value with no parts, or `None` for one of another kind.
fn scalar(key: &HashKey, value: &Value) -> Option<u64> {
    Some(match value {
        Value::Unit => hash::UNIT,
        Value::Bool(b) => head(key, "Bool", if *b { "True" } else { "False" }),
        Value::Int(n) => int(key, n),
        Value::Float(x) => hash::float(*x),
        Value::Byte(b) => u64::from(*b),
        Value::Decimal(d) => hash_decimal(key, d),
        Value::String(s) => key.string(s.as_bytes()),
        Value::Bytes(octets) => key.string(octets),
        _ => return None,
    })
}

fn int(key: &HashKey, n: &Int) -> u64 {
    match n.as_big() {
        None => hash::int(n.saturated()),
        Some(z) => big(key, z, n.is_negative()),
    }
}

fn big(key: &HashKey, z: &BigInt, negative: bool) -> u64 {
    let seed = if negative { !BIG_SEED } else { BIG_SEED };
    z.iter_u64_digits().fold(seed, |h, word| key.mix(h, word))
}

fn head(key: &HashKey, short: &str, variant: &str) -> u64 {
    let text = |text: &str| key.string(text.as_bytes());
    key.mix(text(short), text(variant))
}

/// Where a key is in a Map.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    hash: u64,
    at: Option<usize>,
}

impl Found {
    /// The position of the entry whose key equals the one sought.
    pub fn position(&self) -> Option<usize> {
        self.at
    }
}

/// One search for a key in a Map. A key with no parts, a number or a text, is
/// hashed and compared without a walk.
pub struct Find {
    map: Map,
    key: Value,
    state: State,
}

enum State {
    Hashing(Hashing),
    Hashed(u64),
    /// Asking whether the key at this position equals the one sought.
    Comparing {
        hash: u64,
        at: usize,
        walk: Equality,
    },
}

impl Find {
    pub fn new(hash_key: HashKey, map: Map, key: Value) -> Find {
        let state = match scalar(&hash_key, &key) {
            Some(hash) => State::Hashed(hash),
            None => State::Hashing(Hashing::new(hash_key, key.clone())),
        };
        Find { map, key, state }
    }

    /// Goes on until the answer is known or an impl must run. `answer` is
    /// what the impl the last step asked for answered.
    pub fn step<H: KeyHooks>(
        &mut self,
        hooks: &H,
        mut answer: Option<Value>,
    ) -> Result<Step<Found, H::Body>, Halt> {
        loop {
            let (hash, mut next) = match &mut self.state {
                State::Hashed(hash) => (*hash, self.map.last_of(*hash)),
                State::Hashing(walk) => match walk.step(hooks, answer.take())? {
                    Step::Done(hash) => (hash, self.map.last_of(hash)),
                    Step::Call(body, args) => return Ok(Step::Call(body, args)),
                },
                State::Comparing { hash, at, walk } => match walk.step(hooks, answer.take())? {
                    Step::Done(true) => {
                        let (hash, at) = (*hash, Some(*at));
                        return Ok(Step::Done(Found { hash, at }));
                    }
                    Step::Done(false) => (*hash, self.map.before(*at)),
                    Step::Call(body, args) => return Ok(Step::Call(body, args)),
                },
            };
            let (at, held) = loop {
                let entry = next.and_then(|at| Some((at, self.map.entry(at)?.0)));
                let Some((at, held)) = entry else {
                    return Ok(Step::Done(Found { hash, at: None }));
                };
                match equal_scalars(held, &self.key) {
                    Some(true) => return Ok(Step::Done(Found { hash, at: Some(at) })),
                    Some(false) => next = self.map.before(at),
                    None => break (at, held),
                }
            };
            let walk = Equality::new(held.clone(), self.key.clone());
            self.state = State::Comparing { hash, at, walk };
        }
    }

    /// The value the key found has.
    pub fn value(&self, found: Found) -> Option<&Value> {
        found.at.and_then(|at| Some(self.map.entry(at)?.1))
    }

    /// The map with `value` for the key.
    pub fn put(self, found: Found, value: Value) -> Map {
        let mut map = self.map;
        map.put(found.at, found.hash, self.key, value);
        map
    }

    /// The map without the key.
    pub fn remove(self, found: Found) -> Map {
        match found.at {
            Some(found) => self.map.filter(|at| at != found),
            None => self.map,
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_num::Decimal;

    use super::*;
    use crate::{Layout, List, Prelude, Shared, Str, TypeDesc, VariantDesc};

    fn key() -> HashKey {
        HashKey::from_text(hash::TEST_SEED.as_bytes())
    }

    fn int(n: i64) -> Value {
        Value::Int(n.into())
    }

    fn hash_of(value: Value) -> u64 {
        match Hashing::new(key(), value).step(&(), None) {
            Ok(Step::Done(h)) => h,
            other => panic!("no hook was given, and got {other:?}"),
        }
    }

    fn put(map: &Map, k: Value, v: Value) -> Map {
        let mut find = Find::new(key(), map.clone(), k);
        match find.step(&(), None) {
            Ok(Step::Done(found)) => find.put(found, v),
            other => panic!("no hook was given, and got {other:?}"),
        }
    }

    fn map(entries: &[(Value, Value)]) -> Map {
        let entries = entries.iter().cloned();
        entries.fold(Map::default(), |map, (k, v)| put(&map, k, v))
    }

    fn record(desc: impl Into<Shared<TypeDesc>>, fields: Vec<Value>) -> Value {
        Record::new(desc.into(), fields).unwrap()
    }

    /// The folds, written out.
    #[test]
    fn each_shape_folds_its_parts() {
        let k = key();
        let text = |t: &str| k.string(t.as_bytes());
        let [one, a] = [int(1), Value::string("a")];
        let list = Value::List(List::onto([one.clone(), a.clone()], List::EMPTY));
        assert_eq!(hash_of(list), k.mix(k.mix(0x100, 1), text("a")));
        let vector = Value::Vector(vec![one.clone(), a.clone()].into());
        assert_eq!(hash_of(vector), k.mix(k.mix(0x200, 1), text("a")));
        let tuple = record(TypeDesc::tuple(2), vec![one.clone(), a.clone()]);
        assert_eq!(hash_of(tuple), k.mix(k.mix(hash::TUPLE_SEED, 1), text("a")));
        let layout = |names: &[&str]| Layout {
            fields: names.iter().map(|n| (*n).into()).collect(),
        };
        let point = TypeDesc::structure("m.P".into(), Str::default(), layout(&["x", "y"]));
        let sum = |short: &str| {
            text(short)
                .wrapping_add(k.mix(text("x"), 1))
                .wrapping_add(k.mix(text("y"), text("a")))
        };
        assert_eq!(
            hash_of(record(point, vec![one.clone(), a.clone()])),
            sum("P")
        );
        let distinct = TypeDesc::distinct("m.Id".into(), Str::default(), false);
        assert_eq!(
            hash_of(record(distinct, vec![one.clone()])),
            k.mix(text("Id"), 1)
        );
        let head = |variant: &str| k.mix(text("Option"), text(variant));
        let prelude = Prelude::default();
        assert_eq!(hash_of(prelude.option(None)), head("None"));
        assert_eq!(
            hash_of(prelude.option(Some(one.clone()))),
            k.mix(head("Some"), 1)
        );
        let fields = VariantDesc::fields("At".into(), layout(&["x", "y"]));
        let shape = TypeDesc::enumeration("m.Shape".into(), Str::default(), vec![fields]);
        let at = Record::variant(Shared::new(shape), 0, vec![one, a]).unwrap();
        let want = k.mix(k.mix(text("Shape"), text("At")), sum("At"));
        assert_eq!(hash_of(at), want);
        assert_eq!(
            hash_of(Value::Bool(true)),
            k.mix(text("Bool"), text("True"))
        );
        let entries = map(&[(int(1), int(2)), (int(3), int(4))]);
        assert_eq!(
            hash_of(Value::Map(entries)),
            k.mix(1, 2).wrapping_add(k.mix(3, 4))
        );
    }

    /// The hashes of some values with this seed, which a program can print.
    #[test]
    fn a_value_of_every_kind_has_its_recorded_hash() {
        let structure = |name: &str, fields: Vec<(&str, Value)>| {
            let (names, values): (Vec<&str>, Vec<Value>) = fields.into_iter().unzip();
            let layout = Layout {
                fields: names.into_iter().map(Str::from).collect(),
            };
            record(
                TypeDesc::structure(name.into(), Str::default(), layout),
                values,
            )
        };
        let variants = vec![
            VariantDesc::bare("Dot".into()),
            VariantDesc::positional("At".into(), true),
        ];
        let shape = Shared::new(TypeDesc::enumeration(
            "h.Shape".into(),
            Str::default(),
            variants,
        ));
        let shape = |tag, payload| Record::variant(shape.clone(), tag, payload).unwrap();
        let list = |xs: Vec<Value>| Value::List(List::onto(xs, List::EMPTY));
        let [a, b] = ["a", "b"].map(Value::string);
        let yes = Value::Bool(true);
        let prelude = Prelude::default();

        let pair = record(TypeDesc::tuple(2), vec![int(1), a.clone()]);
        let at = shape(1, vec![pair.clone()]);
        let point = structure("h.Point", vec![("x", int(1)), ("y", a.clone())]);
        let members = map(&[(int(1), yes.clone()), (int(2), yes.clone())]);
        let decimal = Decimal::parse_lexeme("1.50").unwrap();
        let k = structure(
            "h.K",
            vec![
                ("list", list(vec![int(1), int(2)])),
                ("vector", Value::Vector(vec![int(1), int(2)].into())),
                ("map", Value::Map(map(&[(int(1), a.clone()), (int(2), b)]))),
                ("set", prelude.set(members)),
                ("pair", pair),
                ("point", point.clone()),
                ("shapes", list(vec![shape(0, vec![]), at.clone()])),
                (
                    "big",
                    Value::Int(Int::parse("18446744073709551617").unwrap()),
                ),
                (
                    "some",
                    list(vec![prelude.option(Some(int(1))), prelude.option(None)]),
                ),
                ("decimal", Value::Decimal(Shared::new(decimal))),
                ("flag", yes),
                ("float", Value::Float(-0.0)),
            ],
        );
        let hashes = [point, at, k].map(|value| hash_of(value) as i64);
        assert_eq!(
            hashes,
            [-737749155920545286, -73223138630565130, 1108701168360814894]
        );
    }

    #[test]
    fn equal_numbers_hash_alike() {
        let nan = |bits| hash_of(Value::Float(f64::from_bits(bits)));
        assert_eq!(nan(0x7ff8_0000_0000_0001), nan(0xfff0_0000_0000_0001));
        assert_eq!(hash_of(Value::Float(-0.0)), hash_of(Value::Float(0.0)));
        let decimal = |t| {
            let d = Decimal::parse_lexeme(t).unwrap();
            hash_of(Value::Decimal(Shared::new(d)))
        };
        assert_eq!(decimal("1.50"), decimal("1.5"));
        assert_ne!(decimal("1.50"), decimal("15"));
        let scaled = |mantissa: i64, scale| {
            let d = Decimal::new(mantissa.into(), scale);
            hash_of(Value::Decimal(Shared::new(d)))
        };
        assert_eq!(scaled(1, -2), decimal("100"));
        assert_eq!(scaled(-10, -1), decimal("-100.0"));
        assert_eq!(scaled(0, -2), decimal("0.00"));
        assert_ne!(scaled(1, -2), decimal("10"));
        assert_eq!(scaled(10, i32::MIN), scaled(10, i32::MIN));
        assert_ne!(scaled(10, i32::MIN), scaled(1, i32::MIN));
        let big = |t| hash_of(Value::Int(Int::parse(t).unwrap()));
        let k = key();
        assert_eq!(big("18446744073709551617"), k.mix(k.mix(BIG_SEED, 1), 1));
        assert_eq!(big("-18446744073709551617"), k.mix(k.mix(!BIG_SEED, 1), 1));
    }

    #[test]
    fn a_map_holds_one_entry_for_equal_keys() {
        let nan = || Value::Float(f64::NAN);
        let m = map(&[
            (nan(), int(1)),
            (Value::Float(0.0), int(2)),
            (Value::Float(-0.0), int(3)),
            (nan(), int(4)),
        ]);
        assert_eq!(
            format!("{:?}", m.iter().collect::<Vec<_>>()),
            "[(NaN, 4), (-0, 3)]"
        );
        let mut find = Find::new(key(), m, nan());
        let Ok(Step::Done(found)) = find.step(&(), None) else {
            panic!("no hook was given");
        };
        assert_eq!(format!("{:?}", find.value(found)), "Some(4)");
        let rest = find.remove(found);
        assert_eq!(
            format!("{:?}", rest.iter().collect::<Vec<_>>()),
            "[(-0, 3)]"
        );
    }

    #[test]
    fn a_map_holds_one_entry_for_equal_decimals() {
        let decimal = |mantissa: i64, scale| {
            Value::Decimal(Shared::new(Decimal::new(mantissa.into(), scale)))
        };
        let m = map(&[
            (decimal(100, 0), int(1)),
            (decimal(1, -2), int(2)),
            (decimal(1000, 1), int(3)),
            (decimal(10, 0), int(4)),
        ]);
        let values: Vec<_> = m.iter().map(|(_, value)| format!("{value:?}")).collect();
        assert_eq!(values, ["3", "4"]);
    }

    /// An Int's hash is the number itself, and here a text and a tuple are
    /// put under the same one.
    #[test]
    fn a_key_with_no_parts_is_told_from_others_of_its_hash() {
        let mut m = Map::default();
        let tuple = record(TypeDesc::tuple(1), vec![int(7)]);
        for k in [Value::string("seven"), int(7), tuple] {
            m.put(None, 7, k, Value::Unit);
        }
        let found = |k| match Find::new(key(), m.clone(), k).step(&(), None) {
            Ok(Step::Done(found)) => found.position(),
            other => panic!("no hook was given, and got {other:?}"),
        };
        assert_eq!(found(int(7)), Some(1));
        assert_eq!(found(int(8)), None);
        assert_eq!(found(Value::string("seven")), None);
    }

    /// Keys of one hash that are not equal are told apart, and one of them
    /// can be taken away.
    #[test]
    fn keys_of_one_hash_are_told_apart() {
        struct Named;
        impl KeyHooks for Named {
            type Body = &'static str;
            fn equal_body(&self, r: Record) -> Result<Option<&'static str>, Halt> {
                Ok((*r.desc().name == *"m.Id").then_some("equal"))
            }
            fn hash_body(&self, _: Record) -> Result<Option<&'static str>, Halt> {
                Ok(None)
            }
        }
        let id = |n| {
            let desc = TypeDesc::distinct("m.Id".into(), Str::default(), false);
            record(desc, vec![int(n)])
        };
        let find = |map: &Map, k: Value| {
            let mut find = Find::new(key(), map.clone(), k);
            let mut answer = None;
            loop {
                match find.step(&Named, answer.take()).unwrap() {
                    Step::Done(found) => return (find, found),
                    Step::Call(_, args) => {
                        let inner = |v: &Value| format!("{:?}", v.as_record().unwrap().fields());
                        answer = Some(Value::Bool(inner(&args[0]) == inner(&args[1])));
                    }
                }
            }
        };
        let mut m = Map::default();
        for n in [1, 2, 3, 2] {
            let (search, found) = find(&m, id(n));
            m = search.put(found, int(n));
        }
        assert_eq!(m.len(), 3);
        let (search, found) = find(&m, id(2));
        assert_eq!(found.position(), Some(1));
        let m = search.remove(found);
        assert_eq!(find(&m, id(1)).1.position(), Some(0));
        assert_eq!(find(&m, id(2)).1.position(), None);
    }

    #[test]
    fn a_deep_value_hashes_without_deep_calls() {
        let mut value = int(1);
        for _ in 0..200_000 {
            value = Value::List(List::cons(value, List::EMPTY));
        }
        hash_of(value);
    }
}
