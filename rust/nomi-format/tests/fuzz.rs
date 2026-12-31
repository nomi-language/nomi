//! `nomi fmt` never changes what a program means. For each file of an input
//! that parses:
//!
//! * formatting it does not panic or refuse it, and the text that comes of it
//!   parses;
//! * the text has the tree and the comments of the source
//!   (`nomi_format::same_meaning`);
//! * formatting the text again changes nothing;
//! * when that changed a file, the checker takes the formatted program exactly
//!   when it takes the source. It reads parentheses, which the trees are
//!   compared without.
//!
//! The inputs are the repository's programs and the generator's, most of them
//! laid out another way, and some with a mistake. [`GAPS`] has the breaks of
//! the rule that are known.
//!
//! ```text
//! NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-format --test fuzz -- --nocapture
//! ```

use std::path::Path;

use nomi_compile::command::program::{checked, read};
use nomi_format::{format, same_meaning};

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::layout::{varied, with_a_comment};
use fuzz::mutate::mutated;
use fuzz::programs::program;
use fuzz::seeds::ALL;
use fuzz::{generate, numbered, replay, Files, Held};

const TARGET: &str = "FuzzFormatKeepsMeaning";

/// A known break of the rule, which is too large to mend where it was found.
struct Gap {
    /// What is wrong, and what the input is.
    about: &'static str,
    /// What the message of the break holds, in this order.
    says: &'static [&'static str],
    source: &'static str,
}

const GAPS: &[Gap] = &[
    // The parser takes an `else` that starts the next line for a binding of
    // any pattern but a name, since a name always matches and that `else` is
    // an enclosing `if`'s. A name in parentheses reads as a pattern there. The
    // formatter drops the parentheses, and where the value's layout keeps the
    // `else` on a line of its own, that `else` is then no part of the binding.
    // The checker rejects the source: the pattern always matches.
    Gap {
        about: "a name in parentheses is bound with an `else` on the next line",
        says: &["the formatted text does not parse: ", "unexpected `else`"],
        source: "fn f(o: Option<Int>) -> Int\n    (n) =\n        o\n        |> Option.map(fn x -> x)\n    else\n        return 1\n    end\n\n    n\nend\n",
    },
    // The formatter drops the `begin` and the `end` of an arm's body. A comment
    // that ends the body is then above the next arm, which the next format
    // takes it to be of.
    Gap {
        about: "a comment ends the `begin` block of an arm that another follows",
        says: &["changes it again, first at line ", "// ", "` became ``"],
        source: "fn f(o: Option<Int>) -> Int\n    case o\n        Some(y) -> begin\n            z = y\n            z + 1\n            // a\n        end\n        None -> 1\n    end\nend\n",
    },
    // The formatter drops the parentheses around a literal and a negated
    // literal, but decides whether a call's arguments fit on its line while
    // they are still there. A line that fits only without them is broken, with
    // an inline `if` made a block, and the next format, which measures the
    // text without them, joins it again.
    Gap {
        about: "redundant parentheses push a line past the width",
        says: &["changes it again, first at line ", " became `", "if ", " then ", " else "],
        source: "fn peeking_shell(tick_rather_long_rather_long_rather_long_rather_long: Int) -> Int\n    move((140), if (far?(tick_rather_long_rather_long_rather_long_rather_long)) then -(50) else -(125))\nend\n",
    },
];

impl Gap {
    fn is(&self, why: &str) -> bool {
        let mut rest = Some(why);
        for part in self.says {
            rest = rest.and_then(|x| Some(x.split_once(part)?.1));
        }
        rest.is_some()
    }
}

/// How formatting the text of one file breaks the rule.
fn broken(source: &str, formatted: &str) -> Option<String> {
    if let Err(why) = same_meaning(source, formatted) {
        return Some(why);
    }
    let again = match format(formatted.as_bytes()) {
        Ok(again) => again,
        Err(why) => return Some(format!("formatting the formatted text fails: {why}")),
    };
    let again = String::from_utf8_lossy(&again);
    let (mut old, mut new) = (formatted.split('\n'), again.split('\n'));
    let both = std::iter::from_fn(|| match (old.next(), new.next()) {
        (None, None) => None,
        both => Some(both),
    });
    let changed = both.zip(1..).find(|((old, new), _)| old != new);
    changed.map(|((old, new), line)| {
        let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
        format!("formatting the formatted text changes it again, first at line {line}: `{old}` became `{new}`")
    })
}

fn rule(dir: &Path, text: &[u8]) -> Held {
    let Some(source) = Files::of(text) else {
        return Ok("no input");
    };
    let mut formatted = source.clone();
    let (mut parsed, mut is_changed) = (0, false);
    for (name, text) in &mut formatted.0 {
        let Some(new) = name
            .ends_with(".nomi")
            .then(|| format(text))
            .and_then(Result::ok)
        else {
            continue;
        };
        parsed += 1;
        let shown = String::from_utf8_lossy(&new);
        if let Some(why) = broken(&String::from_utf8_lossy(text), &shown) {
            return match GAPS.iter().any(|x| x.is(&why)) {
                true => Ok("a known gap"),
                false => Err(format!("{name}: {why}\nformatted:\n{}", numbered(&shown))),
            };
        }
        is_changed |= new != *text;
        *text = new;
    }
    if parsed == 0 {
        return Ok("does not parse");
    }
    // What is bound to Go is checked with the Go toolchain.
    if !is_changed || source.0.iter().any(|x| x.0.ends_with(".go")) {
        return Ok("as it was");
    }
    let refused = |of: &str, files: &Files| {
        let entry = files.write(&dir.join(of));
        read(&entry).and_then(checked).err().map(|why| why.lines())
    };
    let (before, after) = (refused("before", &source), refused("after", &formatted));
    let says = |x: &Option<String>| x.clone().unwrap_or_else(|| "nothing".into());
    match before.is_some() == after.is_some() {
        true => Ok("changed"),
        false => Err(format!(
            "the checker says of the source: {}\nand of the formatted program: {}\nformatted:\n{}",
            says(&before),
            says(&after),
            numbered(&String::from_utf8_lossy(&formatted.text()))
        )),
    }
}

#[test]
fn the_saved_inputs_keep_their_meaning() {
    let tally = replay(TARGET, |dir, text: &Vec<u8>| rule(dir, text));
    assert!(
        tally.contains_key("changed"),
        "no input is one that the formatter changes"
    );
}

#[test]
fn new_inputs_keep_their_meaning() {
    let made = |n: u64| {
        let mut input = match n % 4 {
            0 => program(n),
            1 => return mutated(n),
            _ => ALL[(n as usize * 97) % ALL.len()].clone(),
        };
        input.name = format!("{n}, a variant of {}", input.name);
        input.text = match n % 3 {
            0 => with_a_comment(&input.text, n),
            _ => varied(&input.text, n),
        };
        input
    };
    generate(TARGET, made, |dir, text| rule(dir, text));
}

#[test]
fn each_known_gap_is_still_one() {
    for gap in GAPS {
        let formatted = format(gap.source.as_bytes()).expect("the source parses");
        let formatted = String::from_utf8(formatted).expect("the text is UTF-8");
        let why = broken(gap.source, &formatted).unwrap_or_default();
        assert!(
            gap.is(&why),
            "{}: it is no gap, or another one: {why}\n{formatted}",
            gap.about
        );
    }
}
