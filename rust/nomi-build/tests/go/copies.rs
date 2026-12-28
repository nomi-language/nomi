//! The text of a function with its copies taken out. Where a value is copied
//! is each builder's own choice: this one copies what may be written again
//! while it is needed, and Go by the path that lowered the expression. What
//! either copies has the value of what it is a copy of, so each use of the
//! copy is read as one of that, and what is left is numbered in the order it
//! is met.
//!
//! A value made for nothing is no difference either: Go evaluates some
//! arguments twice, and makes the tuple of `case a, b` to take it apart.
//!
//! A copy stays when it has another type than what it copies, or when its
//! temporary is written in more than one place, as the value of an `if` is.

use std::collections::HashMap;

/// A line in parts: its text, and the temporaries between them.
struct Line<'a> {
    text: Vec<&'a str>,
    temps: Vec<u32>,
}

impl<'a> Line<'a> {
    /// Text in quotes holds no temporary, nor does the type one is of.
    fn read(line: &'a str) -> Line<'a> {
        let bytes = line.as_bytes();
        let (mut text, mut temps) = (Vec::new(), Vec::new());
        let (mut at, mut from, mut quoted) = (0, 0, false);
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        while at < bytes.len() {
            match bytes[at] {
                b'\\' if quoted => at += 1,
                b'"' => quoted = !quoted,
                b't' if !quoted && (at == 0 || !word(bytes[at - 1])) => {
                    let digits = bytes[at + 1..].iter().take_while(|b| b.is_ascii_digit());
                    let end = at + 1 + digits.count();
                    let number = line[at + 1..end].parse();
                    if let (Ok(number), false) = (number, bytes.get(end).is_some_and(|&b| word(b)))
                    {
                        text.push(&line[from..at]);
                        temps.push(number);
                        from = end;
                        if line.starts_with(TYPE) {
                            break;
                        }
                        at = end;
                        continue;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        text.push(&line[from..]);
        Line { text, temps }
    }

    /// The temporary the line writes.
    fn written(&self) -> Option<u32> {
        let first = self.text.first()?;
        let writes =
            first.starts_with("    ") && first.ends_with(" dst=") || first.ends_with(" slot=");
        self.temps.first().copied().filter(|_| writes)
    }
}

const TYPE: &str = "  type ";

/// What does nothing but write its temporary.
const PURE: [&str; 5] = [
    "    Const ",
    "    Ref ",
    "    Proj ",
    "    Make ",
    "    FuncValue ",
];

/// What `t` is a copy of. A copy is made after what it copies.
fn root(same: &HashMap<u32, u32>, mut t: u32) -> u32 {
    while let Some(&of) = same.get(&t).filter(|&&of| of != t) {
        t = of;
    }
    t
}

/// The temporary a line writes and the one it only repeats: a copy, or a part
/// of a tuple made here.
fn copied(
    line: &Line,
    tuples: &HashMap<u32, Vec<u32>>,
    same: &HashMap<u32, u32>,
) -> Option<(u32, u32)> {
    let &[dst, src] = &*line.temps else {
        return None;
    };
    match *line.text.first()? {
        "    Copy dst=" => Some((dst, src)),
        "    Proj dst=" => {
            let rest = line.text.get(2)?.strip_prefix(" kind=ProjSlot ")?;
            let index = rest.strip_prefix("idx=").and_then(|r| r.split(' ').next());
            let index: usize = index.map_or(Some(0), |n| n.parse().ok())?;
            Some((dst, *tuples.get(&root(same, src))?.get(index)?))
        }
        _ => None,
    }
}

/// The texts of `name` and of the functions that are made values of in it,
/// which are numbered again in the order they are met.
pub fn group(name: &str, all: Vec<(String, String)>) -> HashMap<String, String> {
    let texts: HashMap<String, String> = all.into_iter().collect();
    let mut out = HashMap::new();
    let mut work = vec![(name.to_string(), name.to_string())];
    while let Some((had, name)) = work.pop() {
        let Some(text) = texts.get(&had) else {
            continue;
        };
        let text = without(&text.replacen(&had, &name, 1));
        let inside = format!("body={had}/");
        let mut parts = text.split(&*inside);
        let mut made: Vec<&str> = Vec::new();
        let mut now = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let (number, rest) = part.split_once(' ').unwrap_or((part, ""));
            let at = made.iter().position(|n| *n == number);
            let at = at.unwrap_or_else(|| {
                made.push(number);
                work.push((format!("{had}/{number}"), format!("{name}/{}", made.len())));
                made.len() - 1
            });
            now += &format!("body={name}/{} {rest}", at + 1);
        }
        out.insert(name, now);
    }
    out
}

fn without(function: &str) -> String {
    let lines: Vec<Line> = function.lines().map(Line::read).collect();
    let mut types = HashMap::new();
    let mut writes: HashMap<u32, usize> = HashMap::new();
    for line in &lines {
        if let (Some(&TYPE), Some(&t)) = (line.text.first(), line.temps.first()) {
            types.insert(t, line.text[1]);
        }
        if let Some(t) = line.written() {
            *writes.entry(t).or_default() += 1;
        }
    }
    let mut tuples: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut same: HashMap<u32, u32> = HashMap::new();
    let mut kept = Vec::new();
    for line in lines {
        if line.text.get(1) == Some(&" kind=MakeTuple ops=[") {
            tuples.insert(line.temps[0], line.temps[1..].to_vec());
        }
        if let Some((dst, src)) = copied(&line, &tuples, &same) {
            if writes.get(&dst) == Some(&1) && types.get(&dst) == types.get(&src) {
                same.insert(dst, src);
                continue;
            }
        }
        kept.push(line);
    }
    kept.retain(|line| line.text.first() != Some(&TYPE));
    // Go evaluates some arguments twice and reads them once.
    loop {
        let mut reads: HashMap<u32, usize> = HashMap::new();
        for line in &kept {
            for t in line.temps.iter().skip(line.written().map_or(0, |_| 1)) {
                *reads.entry(root(&same, *t)).or_default() += 1;
            }
        }
        let before = kept.len();
        kept.retain(|line| {
            let idle = line.written().is_some_and(|t| !reads.contains_key(&t));
            !(idle && PURE.iter().any(|p| line.text[0].starts_with(p)))
        });
        if kept.len() == before {
            break;
        }
    }
    let mut numbers: HashMap<u32, usize> = HashMap::new();
    let mut out = String::new();
    let mut typed = Vec::new();
    for line in &kept {
        for (i, text) in line.text.iter().enumerate() {
            out.push_str(text);
            let Some(&t) = line.temps.get(i) else {
                continue;
            };
            let t = root(&same, t);
            let next = numbers.len() + 1;
            let number = *numbers.entry(t).or_insert(next);
            if number == next {
                typed.push(types.get(&t).copied().unwrap_or_default());
            }
            out.push_str(&format!("t{number}"));
        }
        out.push('\n');
    }
    for (i, ty) in typed.iter().enumerate() {
        out.push_str(&format!("{TYPE}t{}{ty}\n", i + 1));
    }
    out
}

#[test]
fn a_copy_is_what_it_is_of() {
    let copied = "func f (%\"a\".1 t1)\n    Copy dst=t2 src=t1 @1:1\n    Call dst=t3 args=[t2 t1] text=\"t2\"\n  type t1 Int\n  type t2 Int\n  type t3 t9\n";
    let bare = "func f (%\"a\".1 t1)\n    Call dst=t2 args=[t1 t1] text=\"t2\"\n  type t1 Int\n  type t2 t9\n";
    assert_eq!(without(copied), without(bare));
    let other = copied.replace("type t2 Int", "type t2 Any");
    assert_ne!(without(&other), without(bare));
}
