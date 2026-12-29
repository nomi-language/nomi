//! The rows whose answers are texts, and why the ones that are not Go's are
//! not.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::{lines, Failed};

/// Puts the texts and the signatures that the `rows` of `kind` have by number
/// in their answers. Each is once in a file of the program's `dir`.
pub fn fill(dir: &Path, kind: &str, rows: &mut [Value]) -> Result<(), Failed> {
    let (file, field, held) = match kind {
        "hover" => ("texts.jsonl", "text", "text"),
        "signature" => ("signatures.jsonl", "signatures", "signatures"),
        _ => return Ok(()),
    };
    let all = lines(&dir.join(file))?.into_iter();
    let all: HashMap<u64, Value> = all
        .filter_map(|mut x| Some((x["n"].as_u64()?, x[held].take())))
        .collect();
    for row in rows {
        if let Some(n) = row["answer"][field].as_u64() {
            row["answer"][field] = all.get(&n).cloned().unwrap_or_default();
        }
    }
    Ok(())
}

/// How the lines start that Go adds from a lowering of the program.
const EFFECTS: [&str; 6] = [
    "Has effects",
    "May have effects",
    "Acts on ",
    "May act",
    "Uses `",
    "Sets `",
];

/// What Go says of a place in the text of a phrase or a noun.
const MESSAGE: [&str; 6] = [
    "**Text by locale**",
    "**Forms by locale**",
    "MessageFormat 2 requires",
    "Annotated by `.input",
    "plural category",
    "How many: a phrase that writes",
];

/// Why a hover is another than Go's, when the reason is known.
pub fn of_hover(own: &Value, of_go: &Value) -> Option<String> {
    let theirs = of_go["text"].as_str();
    let Some(mine) = own["text"].as_str() else {
        return of_missing(theirs?).map(str::to_string);
    };
    let Some(theirs) = theirs else {
        return Some("Go has no answer for the name or the word there".to_string());
    };
    if mine == theirs {
        return Some("Go measures a literal by its value, and not by its text".to_string());
    }
    let is_effect = |x: &str| EFFECTS.iter().any(|y| x.starts_with(y));
    let kept = theirs.split("\n\n").filter(|x| !is_effect(x));
    let kept = kept.collect::<Vec<_>>().join("\n\n");
    if kept == mine && own["range"] == of_go["range"] {
        return Some("Go says the effects, which it finds by lowering the program".into());
    }
    of_texts(mine, &kept).map(str::to_string)
}

/// Why Go has the text `theirs` where there is no answer.
fn of_missing(theirs: &str) -> Option<&'static str> {
    let is_message = MESSAGE.iter().any(|x| theirs.contains(x))
        || theirs.starts_with("```\n:")
        || theirs.starts_with("`.")
        || theirs.starts_with("`{")
        || theirs.starts_with('`') && theirs.contains(" is a variant of ")
        || theirs.contains("\n\nA parameter of `");
    if theirs.starts_with("```nomi\n_: ") {
        return Some("Go shows the wildcard that it makes of `..`");
    }
    if theirs.starts_with("```nomi\nfn contains?(") {
        return Some("Go shows the call that it makes of `in` on the bracket after it");
    }
    if theirs.contains("\n\nchecked as a") {
        return Some("Go measures a literal with a tag from its quote");
    }
    is_message.then_some("Go reads the text of a phrase or a noun")
}

fn of_texts(mine: &str, theirs: &str) -> Option<&'static str> {
    let has = |x: &str| theirs.contains(x) && !mine.contains(x);
    let paragraphs = |x: &'static str| {
        let kept = theirs.split("\n\n").filter(move |y| !y.starts_with(x));
        kept.collect::<Vec<_>>().join("\n\n")
    };
    if paragraphs("*converts*") == mine {
        return Some("Go says what a conversion costs, which the checker does not record");
    }
    let is_value = mine.starts_with("*typed literal*") && theirs.starts_with("```");
    if is_value || theirs.starts_with(&format!("{mine}\n\n---\n\n")) {
        return Some("Go shows the value of a literal, which it finds by running the program");
    }
    if has("**Text by locale**") || has("**Forms by locale**") {
        return Some("Go reads the text of a phrase or a noun");
    }
    if theirs.contains("\n\nOpens `") {
        return Some("Go shows the impl it makes of a type's functions over the first of them");
    }
    if has("(nomi.toml)") {
        return Some("Go says where nomi.toml has a package");
    }
    if theirs.contains("$`") {
        return Some("Go shows a module that the text does not name");
    }
    if mine.contains("name `MessageFormat 2 text`") {
        return Some("Go has no answer for the name or the word there");
    }
    let is_main = has("Declares a function. Every")
        || theirs.starts_with("```nomi\na or b\n")
        || theirs.starts_with("```nomi\nreturn value\n")
        || mine.starts_with("```nomi\nif … then ") && has("Branches on a `Bool`");
    if is_main {
        return Some("Go does not find the construct that a keyword is of");
    }
    if mine.starts_with("struct pattern: ") && theirs.starts_with("struct pattern: matches a ") {
        return Some("Go shows the enum for a variant that is named through a module");
    }
    if mine.contains("*declared at*") || has("*declared at*") {
        return Some("Go finds another place that writes the field of a record");
    }
    if mine.contains("Fills `") && !theirs.contains("Fills `") {
        return Some("Go does not say what a lambda fills in a call through a path");
    }
    if has("`OptionFrom`") {
        return Some("Go lists an impl that a rule gives a type of std");
    }
    if theirs.starts_with("module `std::") && !mine.starts_with("module `std::") {
        return Some("Go shows the path of a module where the text has its name");
    }
    let (own, of_go) = (first(mine), first(theirs));
    if of_go.starts_with(&format!("{own}\n\nstruct "))
        || of_go.starts_with(&format!("struct {own}\n"))
    {
        return Some("Go shows the fields of a struct with type arguments");
    }
    if own.starts_with(&format!("{of_go}\n\nstruct ")) {
        return Some("Go shows no fields of the struct");
    }
    if has("](https://nomi-lang.org/reference/") {
        return Some("Go links a module that is not of std to a page of std's");
    }
    let is_call = own.starts_with("fn ") && (of_go.starts_with("fn ") || of_go.contains(") ->"));
    if is_call || own.contains(") -> ") && of_go.contains('(') && !own.contains('\n') {
        return Some("Go puts other types in a generic signature, or none");
    }
    if mine.contains("*converts*")
        || mine.contains("(no expected type)") != theirs.contains("(no expected type)")
    {
        return Some("Go expects another type, or none");
    }
    if is_open(own, of_go) {
        return Some("Go shows `_` where the checker records a type");
    }
    let name = |x: &str| x.split_once(": ").map(|x| x.0.to_string());
    let is_value = !own.contains('\n')
        && !own.starts_with("fn ")
        && name(own).is_some_and(|x| !x.contains(' '));
    if is_value && name(own) == name(of_go) {
        return Some("Go shows a type that a test narrows a value to");
    }
    None
}

/// The code that a hover starts with.
fn first(text: &str) -> &str {
    let code = text.strip_prefix("```nomi\n").unwrap_or(text);
    code.split_once("\n```").map_or(code, |x| x.0)
}

/// Whether `theirs` is `mine` with `_` in place of some types.
fn is_open(mine: &str, theirs: &str) -> bool {
    let mut parts = theirs.split('_');
    let Some(mut left) = parts.next().and_then(|x| mine.strip_prefix(x)) else {
        return false;
    };
    let mut is_open = false;
    for part in parts {
        is_open = true;
        let at = if part.is_empty() {
            Some(left.len())
        } else {
            left.find(part)
        };
        let Some(at) = at else { return false };
        left = &left[at + part.len()..];
    }
    is_open && left.is_empty()
}

/// Why the help for a call is another than Go's, when the reason is known.
pub fn of_signature(own: &Value, of_go: &Value) -> Option<String> {
    let reason = if of_go.is_null() {
        "Go looks a callee up by its bare name in the file's scope, and finds no other"
    } else if own.is_null() {
        "Go answers in the parameters that a declaration writes, and for a broken call"
    } else if own["signatures"] == of_go["signatures"] {
        "Go counts the commas in a string, and leaves out the value that a pipe passes"
    } else {
        let label = |x: &Value| x["signatures"][0]["label"].as_str().map(str::to_string);
        let (own, of_go) = (label(own)?, label(of_go)?);
        // `fn print<T>(value: T)` beside `fn print(value: T)`.
        let (start, rest) = own.split_once('<')?;
        let (_, rest) = rest.split_once(">(")?;
        if format!("{start}({rest}") != of_go {
            return None;
        }
        "Go leaves out the type parameters of a host function"
    };
    Some(reason.to_string())
}
