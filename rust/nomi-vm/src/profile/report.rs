//! What is printed of a profile, and the file that pprof reads
//! (`WriteTable` and `WritePprof` in internal/vm/profile.go).

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::time::Duration;

use nomi_crypto::compress::{encode, Encoding, Format};

use super::{Called, Shows, Standing, TICK};
use crate::debug::{base, shown_name};
use crate::program::Program;

/// How many functions and how many lines the tables have at most.
const FUNCTIONS: usize = 25;
const LINES: usize = 15;

/// A profile that has ended.
pub(super) struct Taken {
    /// When it began, in nanoseconds since 1970.
    pub(super) began: i64,
    pub(super) elapsed: Duration,
    pub(super) stacks: HashMap<Standing, u64>,
}

/// What a call is of, as a reader knows it.
struct Named {
    name: String,
    file: String,
    line: i32,
    col: i32,
    is_std: bool,
    is_engine: bool,
}

impl Named {
    fn of(program: &Program, called: &Called) -> Named {
        let func = match called {
            Called::Nomi(func) => *func,
            Called::Engine(name) => {
                return Named {
                    name: without_module(name).to_owned(),
                    file: String::new(),
                    line: 0,
                    col: 0,
                    is_std: false,
                    is_engine: true,
                }
            }
        };
        let pos = program.image[func].pos;
        Named {
            name: without_module(&shown_name(program, func)).to_owned(),
            file: program.str(pos.file).to_string(),
            line: pos.line,
            col: pos.col,
            is_std: pos.stdlib,
            is_engine: false,
        }
    }

    fn is_lambda(&self) -> bool {
        self.name == "<lambda>"
    }

    fn place(&self, shown: Shows) -> String {
        if self.is_engine {
            return "(host)".to_owned();
        }
        if self.file.is_empty() {
            return String::new();
        }
        let mut at = self.line.to_string();
        if self.is_lambda() {
            at += &format!(":{}", self.col);
        }
        match self.is_std {
            true => format!("std {}:{at}", base(&self.file)),
            false => format!("{}:{at}", shown(&self.file)),
        }
    }
}

/// A function's name as a reader writes it: `iter.Iter.sum` starts with its
/// module, which the owner after it names already.
fn without_module(name: &str) -> &str {
    let is_module = |x: &str| {
        let mut chars = x.chars();
        chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
    };
    match name.split_once('.') {
        Some((module, rest))
            if is_module(module) && rest.starts_with(|c: char| c.is_ascii_uppercase()) =>
        {
            rest
        }
        _ => name,
    }
}

fn seconds(ticks: u64) -> String {
    format!("{:.2}s", TICK.as_secs_f64() * ticks as f64)
}

impl Taken {
    fn all(&self) -> u64 {
        self.stacks.values().sum()
    }

    fn share(&self, ticks: u64) -> String {
        format!("{:.1}%", 100.0 * ticks as f64 / self.all().max(1) as f64)
    }

    /// The functions by the time in their own code, and the lines where the
    /// innermost calls were.
    pub(super) fn table(&self, program: &Program, shown: Shows) -> String {
        let all = self.all();
        let mut out = format!(
            "nomi profile: {} sampled over {:.2}s, one sample every 1ms\n",
            seconds(all),
            self.elapsed.as_secs_f64()
        );
        // A value is freed when the last that holds it goes, so the time that
        // takes is in the functions.
        out += "garbage collector: 0.00s of CPU over 0 cycles, on threads beside the program\n\n";
        if all == 0 {
            return out + "no samples: the program finished before the first one\n";
        }
        self.functions(program, shown, &mut out);
        self.lines(program, shown, &mut out);
        out
    }

    fn functions(&self, program: &Program, shown: Shows, out: &mut String) {
        // The time in each function's own code, and with what it calls.
        let mut times: HashMap<&Called, (u64, u64)> = HashMap::new();
        for (standing, &ticks) in &self.stacks {
            if let Some(innermost) = standing.calls.first() {
                times.entry(innermost).or_default().0 += ticks;
            }
            for called in standing.calls.iter().collect::<HashSet<_>>() {
                times.entry(called).or_default().1 += ticks;
            }
        }
        let rows = times.into_iter().map(|(called, (own, whole))| {
            let of = Named::of(program, called);
            (Reverse((own, whole)), of.name.clone(), of.place(shown))
        });
        let mut rows: Vec<_> = rows.collect();
        rows.sort();
        let all = self.all();
        // One with little of its own, and little with what it calls, says
        // nothing that a reader acts on.
        let tells = |own: u64, whole: u64| own * 200 >= all || whole * 20 >= all;
        rows.retain(|(Reverse((own, whole)), ..)| tells(*own, *whole));
        let _ = writeln!(
            out,
            "{:>8} {:>7} {:>8} {:>7}  function",
            "self", "", "total", ""
        );
        for (Reverse((own, whole)), name, place) in rows.iter().take(FUNCTIONS) {
            let _ = writeln!(
                out,
                "{:>8} {:>7} {:>8} {:>7}  {name}  {place}",
                seconds(*own),
                self.share(*own),
                seconds(*whole),
                self.share(*whole)
            );
        }
    }

    fn lines(&self, program: &Program, shown: Shows, out: &mut String) {
        let mut times: BTreeMap<(String, i32, String), u64> = BTreeMap::new();
        for (standing, &ticks) in &self.stacks {
            let (file, line, is_std) = standing.at;
            let file: &str = program.str(file);
            let file = if is_std { base(file) } else { shown(file) }.to_owned();
            let Some(innermost) = standing.calls.first().filter(|_| !file.is_empty()) else {
                continue;
            };
            let name = Named::of(program, innermost).name;
            *times.entry((file, line, name)).or_default() += ticks;
        }
        let mut rows: Vec<_> = times.into_iter().collect();
        rows.sort_by_key(|(_, ticks)| Reverse(*ticks));
        let _ = writeln!(out, "\n{:>8} {:>7}  line", "self", "");
        for ((file, line, name), ticks) in rows.iter().take(LINES) {
            let _ = writeln!(
                out,
                "{:>8} {:>7}  {}:{line}  {name}",
                seconds(*ticks),
                self.share(*ticks),
                file
            );
        }
    }

    /// A gzipped profile.proto, whose samples are of time on the clock.
    pub(super) fn pprof(&self, program: &Program) -> Vec<u8> {
        let mut texts = Texts::default();
        let mut out = Message::default();
        texts.of("");
        let wall = [texts.of("wall"), texts.of("nanoseconds")];
        for [kind, unit] in [[texts.of("samples"), texts.of("count")], wall] {
            out.message(1, &Message::of(&[(1, kind), (2, unit)]));
        }
        let tick = TICK.as_nanos() as u64;
        // A place for each function, at the line it starts at, and one for each
        // line that an innermost call was at.
        let mut functions: Numbers<&Called> = Numbers::default();
        let mut places: Numbers<(u64, i32)> = Numbers::default();
        let mut stacks: Vec<_> = self.stacks.iter().collect();
        stacks.sort_by_key(|(standing, _)| (standing.at, standing.calls.len()));
        for (standing, &ticks) in stacks {
            let calls = standing.calls.iter().enumerate().map(|(i, called)| {
                let line = match called {
                    Called::Engine(_) => 0,
                    Called::Nomi(_) if i == 0 && standing.at.1 > 0 => standing.at.1,
                    Called::Nomi(func) => program.image[*func].pos.line,
                };
                places.of((functions.of(called), line))
            });
            let calls: Vec<u64> = calls.collect();
            let mut sample = Message::default();
            sample.numbers(1, &calls);
            sample.numbers(2, &[ticks, ticks * tick]);
            out.message(2, &sample);
        }
        for (at, (function, line)) in places.in_order() {
            let mut place = Message::of(&[(1, at)]);
            place.message(4, &Message::of(&[(1, function), (2, line.max(0) as u64)]));
            out.message(4, &place);
        }
        for (at, called) in functions.in_order() {
            let of = Named::of(program, called);
            // Only its place tells one lambda from another.
            let name = match of.is_lambda() {
                true => format!("<lambda {}:{}:{}>", base(&of.file), of.line, of.col),
                false => of.name,
            };
            let (name, file) = (texts.of(&name), texts.of(&of.file));
            let line = of.line.max(0) as u64;
            let function = [(1, at), (2, name), (3, name), (4, file), (5, line)];
            out.message(5, &Message::of(&function));
        }
        out.number(9, self.began.max(0) as u64);
        out.number(10, self.elapsed.as_nanos() as u64);
        out.message(11, &Message::of(&[(1, wall[0]), (2, wall[1])]));
        out.number(12, tick);
        for text in texts.list {
            out.octets(6, text.as_bytes());
        }
        let encoding = Encoding {
            format: Format::Gzip,
            level: -1,
            name: "",
            comment: "",
            modified: 0,
            os: 255,
            dictionary: None,
        };
        encode(&encoding, &out.0)
    }
}

/// Numbers things from 1 on, in the order they are first asked for.
struct Numbers<T>(HashMap<T, u64>);

impl<T> Default for Numbers<T> {
    fn default() -> Numbers<T> {
        Numbers(HashMap::new())
    }
}

impl<T: Eq + std::hash::Hash + Copy> Numbers<T> {
    fn of(&mut self, thing: T) -> u64 {
        let next = self.0.len() as u64 + 1;
        *self.0.entry(thing).or_insert(next)
    }

    fn in_order(&self) -> Vec<(u64, T)> {
        let mut all: Vec<_> = self.0.iter().map(|(&x, &at)| (at, x)).collect();
        all.sort_by_key(|(at, _)| *at);
        all
    }
}

/// The texts of a profile, which the rest names by their place.
#[derive(Default)]
struct Texts {
    places: HashMap<String, u64>,
    list: Vec<String>,
}

impl Texts {
    fn of(&mut self, text: &str) -> u64 {
        if let Some(&at) = self.places.get(text) {
            return at;
        }
        let at = self.list.len() as u64;
        self.places.insert(text.to_owned(), at);
        self.list.push(text.to_owned());
        at
    }
}

/// A protocol buffer's message, of the two kinds of field that a profile has.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn of(numbers: &[(u64, u64)]) -> Message {
        let mut message = Message::default();
        for &(field, value) in numbers {
            message.number(field, value);
        }
        message
    }

    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    /// A field that is 0 is left out, which reads as 0.
    fn number(&mut self, field: u64, value: u64) {
        if value != 0 {
            self.varint(field << 3);
            self.varint(value);
        }
    }

    fn octets(&mut self, field: u64, octets: &[u8]) {
        self.varint(field << 3 | 2);
        self.varint(octets.len() as u64);
        self.0.extend_from_slice(octets);
    }

    fn message(&mut self, field: u64, message: &Message) {
        self.octets(field, &message.0);
    }

    fn numbers(&mut self, field: u64, values: &[u64]) {
        let mut inner = Message::default();
        for &value in values {
            inner.varint(value);
        }
        self.message(field, &inner);
    }
}

#[test]
fn only_a_std_functions_module_is_left_out() {
    for (name, wanted) in [
        ("iter.Iter.sum", "Iter.sum"),
        ("Iter<Int>.sum", "Iter<Int>.sum"),
        ("Map.get", "Map.get"),
        ("timer.sleep", "timer.sleep"),
        ("hot", "hot"),
    ] {
        assert_eq!(without_module(name), wanted);
    }
}
