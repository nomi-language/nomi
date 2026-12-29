//! The breakpoints of lines and functions, and what one decides when the
//! program comes to it (internal/dap/breakpoints.go and funcbreak.go), in this
//! order:
//!
//! 1. The condition. When it is false the breakpoint does nothing. One that
//!    cannot be evaluated stops the program and says why.
//! 2. The hit count, of the times that the condition held: `N` and `== N` stop
//!    at one, `>= N`, `> N`, `<= N` and `< N` at each that compares so, and
//!    `% N` at every Nth.
//! 3. The log message, which goes to the debug console, and the program does
//!    not stop. `{expression}` in it is the expression's value, and `{{` and
//!    `}}` are braces.
//!
//! An expression that cannot be evaluated at all is said on the breakpoint,
//! which is then not set.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use nomi_lsp::library::Library;
use nomi_vm::{
    Arrival, Breakpoint, Decides, FunctionBreakpoint, Hit, Inspected, Named, Position, Stop, Typed,
};
use serde_json::{json, Value};

use crate::client::{range, text, Client, Request};
use crate::evaluate::{At, Expressions};
use crate::inspect::source;
use crate::launch::position_name;
use crate::session::Session;

/// The numbers of the breakpoints that are set.
#[derive(Default)]
pub struct Breakpoints {
    /// How many were set.
    last: usize,
    /// Each file's, with the line where each stops.
    lines: HashMap<String, Vec<(usize, i32)>>,
    /// The functions', in the order that the debugger has them.
    functions: Vec<usize>,
}

impl Breakpoints {
    fn number(&mut self) -> usize {
        self.last += 1;
        self.last
    }

    /// The breakpoints that a stop is of.
    pub fn of(&self, stop: &Stop) -> Vec<usize> {
        let lines = self.lines.get(&stop.pos.file).into_iter().flatten();
        let lines = lines.filter(|(_, line)| stop.at_line && *line == stop.pos.line);
        let functions = stop.functions.iter();
        let functions = functions.filter_map(|&at| self.functions.get(at).copied());
        lines.map(|x| x.0).chain(functions).collect()
    }
}

impl Session {
    pub fn set_breakpoints(&mut self, request: &Request) -> Value {
        let of = &request.arguments["source"];
        let file = position_name(&self.std.sources, text(of, "path"));
        // An older client sends the lines alone.
        let lines = request.items("lines").iter();
        let lines: Vec<Value> = lines.map(|line| json!({"line": line})).collect();
        let asked = match request.items("breakpoints") {
            [] => &lines[..],
            asked => asked,
        };
        let line_of = |x: &Value| x["line"].as_i64().and_then(|x| i32::try_from(x).ok());
        let mut out = Vec::new();
        let (mut set, mut at) = (Vec::new(), Vec::new());
        for asked in asked {
            let line = line_of(asked).unwrap_or(0);
            let mut answer = json!({"verified": false, "line": line, "source": of});
            match self.decides(asked, line, || self.debugger.names_on(&file, line)) {
                Ok(decides) => {
                    set.push(Breakpoint { line, decides });
                    at.push(out.len());
                }
                Err(why) => answer["message"] = why.into(),
            }
            out.push(answer);
        }
        if self.config.no_debug {
            return json!({"breakpoints": out});
        }
        let landed = self.debugger.set_breakpoints(&file, set);
        let mut lines = Vec::new();
        for (at, landed) in at.into_iter().zip(landed) {
            let id = self.breakpoints.number();
            out[at]["id"] = id.into();
            match landed {
                Some(line) => {
                    out[at]["verified"] = true.into();
                    out[at]["line"] = line.into();
                    lines.push((id, line));
                }
                None => out[at]["message"] = "no statement on or after this line".into(),
            }
        }
        self.breakpoints.lines.insert(file, lines);
        json!({"breakpoints": out})
    }

    pub fn set_function_breakpoints(&mut self, request: &Request) -> Value {
        let mut out = Vec::new();
        let (mut set, mut at) = (Vec::new(), Vec::new());
        for asked in request.items("breakpoints") {
            let mut answer = json!({"verified": false});
            let name = text(asked, "name").trim().to_string();
            // A function's has no message.
            let asked = json!({
                "condition": asked["condition"],
                "hitCondition": asked["hitCondition"],
            });
            match self.decides(&asked, 0, || self.debugger.names_in(&name)) {
                Ok(decides) => {
                    set.push(FunctionBreakpoint { name, decides });
                    at.push(out.len());
                }
                Err(why) => answer["message"] = why.into(),
            }
            out.push(answer);
        }
        if self.config.no_debug {
            return json!({"breakpoints": out});
        }
        let names: Vec<String> = set.iter().map(|x| x.name.clone()).collect();
        let found = self.debugger.set_function_breakpoints(set);
        self.breakpoints.functions.clear();
        for ((at, name), found) in at.into_iter().zip(names).zip(found) {
            let id = self.breakpoints.number();
            self.breakpoints.functions.push(id);
            out[at]["id"] = id.into();
            match found.pos.as_ref().filter(|_| !found.functions.is_empty()) {
                Some(pos) => {
                    out[at]["verified"] = true.into();
                    out[at]["source"] = source(&self.std, &pos.file);
                    out[at]["line"] = range(pos)["line"].take();
                    out[at]["message"] = stops_in(&found.functions);
                }
                None => out[at]["message"] = unknown(&name, &found).into(),
            }
        }
        json!({"breakpoints": out})
    }

    /// What a breakpoint decides, or `None` for one that always stops. `line`
    /// is where the client has it, and `there` finds where it stops and the
    /// names there, for which its expressions are checked.
    fn decides(
        &self,
        asked: &Value,
        line: i32,
        there: impl FnOnce() -> Option<(Position, Vec<Typed>)>,
    ) -> Result<Option<Decides>, String> {
        let condition = text(asked, "condition").trim().to_string();
        let count = Count::of(text(asked, "hitCondition"))?;
        let message = match text(asked, "logMessage") {
            "" => None,
            message => Some(parts(message)?),
        };
        if condition.is_empty() && count.is_none() && message.is_none() {
            return Ok(None);
        }
        if let Some((pos, names)) = there().filter(|_| !self.config.no_debug) {
            let check = |what: &str, text: &str| {
                let ty = self.expressions.check(&pos.file, &names, text);
                ty.map_err(|why| format!("{what} does not compile: {why}"))
            };
            if !condition.is_empty() {
                match &*check("the condition", &condition)? {
                    "Bool" => {}
                    ty => return Err(not_a_bool(ty)),
                }
            }
            for part in message.iter().flatten() {
                if let Part::Expression(text) = part {
                    check(&format!("{{{text}}} in the log message"), text)?;
                }
            }
        }
        let decision = Decision {
            client: self.client.clone(),
            std: self.std.clone(),
            expressions: self.expressions.clone(),
            line,
            condition,
            count,
            message,
            hits: Mutex::default(),
        };
        Ok(Some(Arc::new(move |arrival: &Arrival<'_>| {
            decision.at(arrival)
        })))
    }
}

/// The message of a function breakpoint that stops in several functions: each
/// instance of a generic one, or each impl of an interface's.
fn stops_in(functions: &[String]) -> Value {
    let mut distinct: Vec<&str> = Vec::new();
    for function in functions {
        if !distinct.contains(&&**function) {
            distinct.push(function);
        }
    }
    let count = functions.len();
    match &distinct[..] {
        _ if count < 2 => Value::Null,
        [one] => format!("stops in each of the {count} instances of `{one}`").into(),
        all => format!("stops in {count} functions: `{}`", all.join("`, `")).into(),
    }
}

fn unknown(name: &str, found: &Named) -> String {
    let text = format!("no function named `{name}` in this program");
    match &found.similar[..] {
        [] => text,
        [one] => format!("{text}; did you mean `{one}`?"),
        all => format!("{text}; did you mean one of `{}`?", all.join("`, `")),
    }
}

fn not_a_bool(ty: &str) -> String {
    let is_vowel = ty.starts_with(|c| "AEIOUaeiou".contains(c));
    let article = if is_vowel { "an" } else { "a" };
    format!("the condition is {article} {ty}, not a Bool")
}

struct Decision {
    client: Arc<Client>,
    std: Arc<Library>,
    expressions: Arc<Expressions>,
    line: i32,
    condition: String,
    count: Option<Count>,
    message: Option<Vec<Part>>,
    hits: Mutex<Hits>,
}

/// How many times the condition held in a run of the program. Going back runs
/// it again, and the count starts again.
#[derive(Default)]
struct Hits {
    run: u64,
    count: i64,
}

impl Decision {
    fn at(&self, arrival: &Arrival<'_>) -> Hit {
        match self.holds(arrival) {
            Ok(true) => {}
            Ok(false) => return Hit::default(),
            Err(why) => {
                let condition = &self.condition;
                let text = format!(
                    "The breakpoint's condition `{condition}` could not be evaluated: {why}"
                );
                if !arrival.replays {
                    self.client.output("console", &format!("{text}\n"));
                }
                return Hit { stops: true, text };
            }
        }
        let count = {
            let mut hits = self.hits.lock().unwrap_or_else(PoisonError::into_inner);
            if hits.run != arrival.run {
                *hits = Hits {
                    run: arrival.run,
                    count: 0,
                };
            }
            hits.count += 1;
            hits.count
        };
        if self.count.as_ref().is_some_and(|x| !x.stops(count)) {
            return Hit::default();
        }
        if let Some(message) = &self.message {
            // What the program does again was logged before.
            if !arrival.replays {
                self.log(message, arrival);
            }
            return Hit::default();
        }
        Hit {
            stops: true,
            text: String::new(),
        }
    }

    fn holds(&self, arrival: &Arrival<'_>) -> Result<bool, String> {
        if self.condition.is_empty() {
            return Ok(true);
        }
        let value = self.value(arrival, &self.condition)?;
        match &*value.type_name() {
            "Bool" => Ok(value.text() == "True"),
            ty => Err(not_a_bool(ty)),
        }
    }

    fn value(&self, arrival: &Arrival<'_>, text: &str) -> Result<Inspected, String> {
        let at = At {
            file: &arrival.pos.file,
            names: arrival.names,
            standing: arrival.standing,
        };
        Ok(self.expressions.evaluate(&at, text, false)?.value)
    }

    fn log(&self, message: &[Part], arrival: &Arrival<'_>) {
        let mut line = String::new();
        for part in message {
            match part {
                Part::Text(text) => line += text,
                Part::Expression(x) => match self.value(arrival, x) {
                    // A String is its characters, as a line of a log has it.
                    Ok(x) => line += &x.characters().unwrap_or_else(|| x.text()),
                    Err(why) => line += &format!("<{why}>"),
                },
            }
        }
        line.push('\n');
        self.client.event(
            "output",
            json!({
                "category": "console",
                "output": line,
                "source": source(&self.std, &arrival.pos.file),
                "line": self.line,
            }),
        );
    }
}

/// A test of how many times a breakpoint was hit.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Count {
    how: &'static str,
    of: i64,
}

impl Count {
    fn of(text: &str) -> Result<Option<Count>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let mut signs = [">=", "<=", "==", ">", "<", "%"].into_iter();
        let signed = signs.find_map(|sign| Some((sign, text.strip_prefix(sign)?)));
        let (how, of) = signed.unwrap_or(("==", text));
        let of = of.trim().parse::<i64>().ok();
        let of = of.filter(|&of| of > 0 || of == 0 && how != "%");
        let why = "the hit count is not understood: write N, == N, >= N, > N, <= N, < N or % N";
        Ok(Some(Count {
            how,
            of: of.ok_or(why)?,
        }))
    }

    fn stops(self, hits: i64) -> bool {
        match self.how {
            ">=" => hits >= self.of,
            "<=" => hits <= self.of,
            ">" => hits > self.of,
            "<" => hits < self.of,
            "%" => hits % self.of == 0,
            _ => hits == self.of,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Expression(String),
}

fn parts(message: &str) -> Result<Vec<Part>, String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = message;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if matches!(c, '{' | '}') && rest.starts_with(c) {
            text.push(c);
            rest = &rest[1..];
            continue;
        }
        if c != '{' {
            text.push(c);
            continue;
        }
        let mut depth = 1;
        let end = rest.find(|c| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            depth == 0
        });
        let end =
            end.ok_or("the log message has a `{` with no closing `}`; write `{{` for a brace")?;
        let expression = rest[..end].trim();
        if expression.is_empty() {
            return Err("the log message has an empty `{}`".to_string());
        }
        if !text.is_empty() {
            out.push(Part::Text(std::mem::take(&mut text)));
        }
        out.push(Part::Expression(expression.to_string()));
        rest = &rest[end + 1..];
    }
    if !text.is_empty() || out.is_empty() {
        out.push(Part::Text(text));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_counts() {
        let stops = |text: &str| -> Vec<i64> {
            let count = Count::of(text).unwrap().unwrap();
            (1..=6).filter(|&n| count.stops(n)).collect()
        };
        assert_eq!(stops("3"), [3]);
        assert_eq!(stops("== 3"), [3]);
        assert_eq!(stops(">= 5"), [5, 6]);
        assert_eq!(stops(">5"), [6]);
        assert_eq!(stops("<= 2"), [1, 2]);
        assert_eq!(stops("< 2"), [1]);
        assert_eq!(stops(" % 2 "), [2, 4, 6]);
        assert!(stops("0").is_empty());
        assert_eq!(Count::of("  "), Ok(None));
        for bad in ["every other", "% 0", "-1", ">= "] {
            assert!(Count::of(bad).unwrap_err().contains("not understood"));
        }
    }

    #[test]
    fn log_messages() {
        let text = |x: &str| Part::Text(x.to_string());
        let expression = |x: &str| Part::Expression(x.to_string());
        let read = parts("é {a} {{b}} { P{x: 1} }").unwrap();
        let want = [
            text("é "),
            expression("a"),
            text(" {b} "),
            expression("P{x: 1}"),
        ];
        assert_eq!(read, want);
        assert_eq!(parts("}"), Ok(vec![text("}")]));
        assert!(parts("{a").unwrap_err().contains("no closing"));
        assert!(parts("{ }").unwrap_err().contains("empty"));
    }
}
