//! The pieces of a message, which an editor colors as it is typed. For each
//! text, whatever it is:
//!
//! * nothing panics;
//! * the pieces are in the order of the text, none is empty, and no two share a
//!   byte;
//! * each is whole characters of the text.
//!
//! ```text
//! NOMI_FUZZ=1000000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-phrase --test fuzz -- --nocapture
//! ```

use std::path::Path;

use nomi_phrase::pieces;

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::projects::place;
use fuzz::random::Random;
use fuzz::{generate, replay, Held, Input};

const TARGET: &str = "FuzzTokens";

const TEXTS: &[&str] = &[
    "Hello, ", "é", "żółw ", "🎉", "\\{", "\\\\", "\\|", "a.b", "\u{2067}", "\u{3000}", "\n", "|",
];

const NAMES: &[&str] = &["count", "żółw", "x-1", "a.b", "\u{2068}n\u{2069}", "_"];

const LITERALS: &[&str] = &[
    "one", "other", "2", "-1.5", "1e3", "|a b|", "|\\||", "||", "|é\\\\|", "żółw",
];

const FUNCTIONS: &[&str] = &[
    "integer",
    "number",
    "string",
    "date",
    "nomi:noun",
    "test:select",
];

/// What belongs in no message, or not where it lands.
const NOISE: &[&str] = &[
    "{", "}", "{{", "}}", "|", "\\", "$", ":", "@", "#", "/", "=", ".", "*", "\0", "\u{2069}",
    "\"", ".other", ".match",
];

fn rule(_: &Path, text: &[u8]) -> Held {
    let Ok(text) = std::str::from_utf8(text) else {
        return Ok("no text");
    };
    let pieces = pieces(text);
    let mut before = 0;
    for piece in &pieces {
        let span = piece.span;
        if span.start < before || text.get(span.start..span.end).is_none_or(str::is_empty) {
            return Err(format!("{piece:?} is out of its place, after {before}"));
        }
        before = span.end;
    }
    Ok(match pieces.is_empty() {
        true => "no pieces",
        false => "pieces",
    })
}

fn literal(random: &mut Random) -> String {
    random.pick(LITERALS).to_string()
}

fn variable(random: &mut Random) -> String {
    format!("${}", random.pick(NAMES))
}

/// What is in the braces of a placeholder.
fn expression(random: &mut Random) -> String {
    let mut out = match random.below(5) {
        0 => format!("#{}", random.pick(NAMES)),
        1 => format!("/{}", random.pick(NAMES)),
        2 => literal(random),
        _ => variable(random),
    };
    let is_markup = out.starts_with(['#', '/']);
    if !is_markup && random.chance(0.6) {
        out.push_str(&format!(" :{}", random.pick(FUNCTIONS)));
    }
    if is_markup || out.contains(':') {
        for _ in 0..random.below(3) {
            let value = match random.chance(0.5) {
                true => variable(random),
                false => literal(random),
            };
            out.push_str(&format!(" {}={value}", random.pick(NAMES)));
        }
    }
    if random.chance(0.2) {
        out.push_str(&format!(" @{}={}", random.pick(NAMES), literal(random)));
    }
    if out.starts_with('#') && random.chance(0.3) {
        out.push_str(" /");
    }
    out
}

fn pattern(random: &mut Random) -> String {
    let count = random.below(5);
    let part = |_| match random.chance(0.5) {
        true => random.pick(TEXTS).to_string(),
        false => format!("{{{}}}", expression(random)),
    };
    (0..count).map(part).collect()
}

/// A message, and one time in three something in it that is wrong.
fn message(n: u64) -> Input {
    let mut random = Random::new(n);
    let random = &mut random;
    let mut text = String::new();
    for _ in 0..random.below(3) {
        let (name, function) = (variable(random), *random.pick(FUNCTIONS));
        text.push_str(&match random.chance(0.5) {
            true => format!(".input {{{name} :{function}}}\n"),
            false => format!(".local {name} = {{{}}} ", expression(random)),
        });
    }
    if random.chance(0.3) {
        text.push_str(&format!(".match {}", variable(random)));
        for _ in 0..random.below(3) {
            text.push_str(&format!(" {} {{{{{}}}}}", literal(random), pattern(random)));
        }
        text.push_str(&format!(" * {{{{{}}}}}", pattern(random)));
    } else if text.is_empty() {
        text = pattern(random);
    } else {
        text.push_str(&format!("{{{{{}}}}}", pattern(random)));
    }
    if random.chance(0.33) {
        let (one, other) = (place(&text, random), place(&text, random));
        let end = if random.chance(0.5) {
            one
        } else {
            one.max(other)
        };
        text.replace_range(one.min(end)..end, random.pick::<&str>(NOISE));
    }
    Input {
        name: format!("message {n}"),
        text: text.into_bytes(),
    }
}

#[test]
fn the_pieces_of_the_saved_messages_are_in_order() {
    let tally = replay(TARGET, |dir, text: &Vec<u8>| rule(dir, text));
    assert!(tally.contains_key("pieces"), "no message has a piece");
}

#[test]
fn the_pieces_of_new_messages_are_in_order() {
    generate(TARGET, message, |dir, text| rule(dir, text));
}
