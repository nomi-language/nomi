//! The rows whose answers are texts, and why the ones that are not Go's are
//! not.

use std::collections::{BTreeSet, HashMap};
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

/// Why a hover at `at` in the program `id` is another than Go's, when the
/// reason is known.
pub fn of_hover(id: &str, at: &str, own: &Value, of_go: &Value) -> Option<String> {
    let theirs = of_go["text"].as_str();
    if theirs.is_some_and(|x| is_past(at, of_go["range"].as_str(), x)) {
        return Some("Go gives the last part of a type's name the length of the whole".into());
    }
    let Some(mine) = own["text"].as_str() else {
        return of_missing(theirs?).map(str::to_string);
    };
    let Some(theirs) = theirs else {
        return Some("Go has no answer for the name or the word there".to_string());
    };
    if mine == theirs {
        return Some("Go measures a literal by its value, and not by its text".to_string());
    }
    let lines = |x: &str| x.lines().map(String::from).collect::<BTreeSet<_>>();
    if mine.starts_with("```text\n") && lines(mine) == lines(theirs) {
        return Some("Go has the calls that need an effect in another order".to_string());
    }
    // An operator's hover says "Uses `impl Equatable for Int`".
    let is_effect =
        |x: &str| EFFECTS.iter().any(|y| x.starts_with(y)) && !x.starts_with("Uses `impl ");
    let parted = |x: &str| -> (Vec<String>, String) {
        let (effects, kept): (Vec<&str>, Vec<&str>) = x.split("\n\n").partition(|x| is_effect(x));
        let effects = effects.into_iter().map(String::from).collect();
        (effects, kept.join("\n\n"))
    };
    let ((effects, mine), (of_go_effects, kept)) = (parted(mine), parted(theirs));
    if kept == mine && own["range"] == of_go["range"] {
        return Some(of_effects(id, &effects, &of_go_effects).into());
    }
    of_texts(&mine, &kept).map(str::to_string)
}

/// Go answers of each open file as it lowers it, and this server once it has
/// lowered them all.
pub const EARLY: &str = "Go had not lowered every open file, and this server has";
/// Such as what comes after a `todo`.
pub const GO_LOWERS_NONE: &str = "Go lowers no program with this error, or not this code";
pub const LOWERS_NONE: &str = "this server's compiler does not lower the function";
pub const DEFAULTS: &str = "Go has the effects of a default with another declaration";
pub const FORMAT: &str = "Go counts `compiler.format` as acting, which is pure";
const OF_STD: &str = "Go counts the implementations that std has of an interface";

/// Whether the program `id` is one whose defaults act.
pub fn has_defaults(id: &str) -> bool {
    let all = ["testdata/defaults.nomi", "sibling_generic_member_default/"];
    all.iter().any(|x| id.contains(x))
}

/// Why the effects that a hover in the program `id` says are others than Go's.
fn of_effects(id: &str, own: &[String], of_go: &[String]) -> &'static str {
    let held = "Has effects on what it is passed.";
    let has = |start: &str| of_go.iter().any(|x| x.starts_with(start));
    if has_defaults(id) {
        return DEFAULTS;
    }
    match (own, of_go) {
        ([], _) if !id.starts_with("files/") => LOWERS_NONE,
        (_, []) if !id.starts_with("files/") => GO_LOWERS_NONE,
        ([], [only]) if only == held => FORMAT,
        _ if has("May have effects") || has(held) && !own.iter().any(|x| x == held) => OF_STD,
        _ => EARLY,
    }
}

/// Whether the place `at` is after the name of the type `Json.ShapeError` that
/// the text `theirs` declares, in a range that starts at the last part of it.
fn is_past(at: &str, range: Option<&str>, theirs: &str) -> bool {
    let mut words = first(theirs).split([' ', '\n', '<']);
    let is_type = |x: &str| ["struct", "enum", "type", "subtype", "interface"].contains(&x);
    let name = words.next().filter(|x| is_type(x)).and(words.next());
    let Some((_, part)) = name.and_then(|x| x.rsplit_once('.')) else {
        return false;
    };
    let column = |x: &str| x.rsplit(':').next()?.parse::<usize>().ok();
    let start = range.and_then(|x| column(x.split('-').next()?));
    column(at)
        .zip(start)
        .is_some_and(|x| x.0 >= x.1 + part.len())
}

/// Whether `theirs` is of a function that `std::html` writes a literal with.
fn is_of_template(theirs: &str) -> bool {
    let own = first(theirs);
    own.starts_with("fn assemble(")
        || own.starts_with("fn slot_")
        || own.starts_with("value: ") && theirs.contains("\n\na slot of the `Html` literal: ")
}

/// Why Go has the text `theirs` where there is no answer.
fn of_missing(theirs: &str) -> Option<&'static str> {
    if theirs.starts_with("```nomi\n_: ") {
        return Some("Go shows the wildcard that it makes of `..`");
    }
    if theirs.starts_with("```nomi\nfn contains?(") {
        return Some("Go shows the call that it makes of `in` on the bracket after it");
    }
    if theirs.contains("\n\nchecked as a") {
        return Some("Go measures a literal with a tag from its quote");
    }
    if is_of_template(theirs) {
        return Some("Go shows a function that an `Html` literal is written with");
    }
    let is_float = |x: &str| x.split_once(": ").is_some_and(|x| x.1 == "Float");
    if is_float(first(theirs)) {
        return Some("Go measures a literal by its value, and not by its text");
    }
    None
}

/// Why the documentation `mine` of an item of a completion is another than
/// `theirs`.
pub fn of_docs(mine: &str, theirs: &str) -> Option<&'static str> {
    if without(mine, "*impl* `") == theirs {
        return Some("Go leaves out the impls of a type in a text that does not check");
    }
    of_texts(mine, theirs)
}

fn of_texts(mine: &str, theirs: &str) -> Option<&'static str> {
    if without(mine, "More in the [reference]") == theirs {
        return Some("Go links a module of std where the import writes `std::`, and nowhere else");
    }
    if mine.starts_with("module `") && theirs.starts_with("```nomi\nfn f(value: self) ") {
        return Some("Go shows the word `self` in the import of an example");
    }
    if is_of_template(theirs) {
        return Some("Go shows a function that an `Html` literal is written with");
    }
    let is_from = |x: &str| x.contains("*from the expected type*");
    if is_from(mine) && is_from(theirs) && mine.starts_with(theirs) {
        return Some("Go shows no doc for a struct that the file does not name");
    }
    if theirs.contains("`value: base(") || theirs.contains("<?") || theirs.contains(", ?") {
        return Some("Go shows a type that its checker makes for itself");
    }
    if first(theirs).starts_with("__destr_") {
        return Some("Go shows a name that its parser makes for a parameter's pattern");
    }
    if theirs.starts_with("```nomi\nimport ") && !mine.starts_with("```nomi\nimport ") {
        return Some("Go shows the import for a name that a module takes from another");
    }
    let is_unbound = "It has no interface bounds, so this signature";
    if theirs.contains(is_unbound) && !mine.contains(is_unbound) {
        return Some("Go leaves out the bounds that a `where` clause gives a type parameter");
    }
    let has = |x: &str| theirs.contains(x) && !mine.contains(x);
    if without(theirs, "*converts*") == mine {
        return Some("Go says what a conversion costs, which the checker does not record");
    }
    let is_value = mine.starts_with("*typed literal*") && theirs.starts_with("```");
    if is_value || theirs.starts_with(&format!("{mine}\n\n---\n\n")) {
        return Some("Go shows the value of a literal, which it finds by running the program");
    }
    if has("**Text by locale**") || has("**Forms by locale**") {
        let is_word =
            mine.starts_with("```nomi\nphrase name(") || mine.starts_with("```nomi\nnoun name");
        return Some(match is_word {
            true => "Go shows the declaration for the word `phrase` or `noun`",
            false => "Go shows the texts of a phrase for its parameters",
        });
    }
    if theirs.contains("\n\nOpens `") {
        return Some("Go shows the impl it makes of a type's functions over the first of them");
    }
    if theirs.contains("$`") {
        return Some("Go shows a module that the text does not name");
    }
    if mine.contains("name `MessageFormat 2 text`") {
        return Some("Go has no answer for the name or the word there");
    }
    let is_main = mine.starts_with("```nomi\nif: ") && !theirs.starts_with("```nomi\nif: ")
        || theirs.starts_with("```nomi\nvalue is Pattern\n")
        || has("Declares a function. Every")
        || theirs.starts_with("```nomi\na or b\n")
        || theirs.starts_with("```nomi\nreturn value\n")
        || theirs.starts_with("```nomi\nPattern as name\n")
        || mine.starts_with("```nomi\nif … then ") && theirs.starts_with("```nomi\nif: ");
    if is_main {
        return Some("Go does not find the construct that a keyword is of");
    }
    if mine.starts_with("struct pattern: ") && theirs.starts_with("struct pattern: matches a ") {
        return Some("Go shows the enum for a variant that is named through a module");
    }
    if mine.contains("*declared at*") || has("*declared at*") {
        return Some("Go finds another place that writes the field of a record");
    }
    if mine.contains(" Here it leaves the ") && !theirs.contains(" Here it leaves the ") {
        return Some("Go does not say which callback a `break` leaves");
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
    // `A `List<Int>`, from argument 1 of `Pair`.`
    let makes = |x: &str| x.split_once("`, from argument 1 of `").is_some();
    let is_name = |x: &str| x.chars().all(|x| x.is_ascii_alphanumeric());
    let is_struct = is_from(mine) && own.starts_with(&format!("struct {of_go}\n"));
    if makes(mine) && makes(theirs) || is_struct || own.starts_with("tuple (") && is_name(of_go) {
        return Some("Go says that a type's constructor takes a value of the type it makes");
    }
    if let Some(why) = of_variants(own, of_go) {
        return Some(why);
    }
    if own.starts_with(&format!("{of_go}\n\nfn ")) {
        return Some("Go shows no signature for the parameter of a host function");
    }
    let named = |x: &str| Some(x.split_once(": ")?.0.to_string()).filter(|x| !x.contains(' '));
    if own.contains("\n\nfn ") && !of_go.contains('\n') && named(own) == named(of_go) {
        return Some("Go shows a type that a test narrows a value to");
    }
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
    if own == of_go && without(theirs, "*impl* `") == mine {
        return Some("Go says whose impl a function is of in some calls alone");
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
    if without(mine, "`impl ") == theirs || without(theirs, "`impl ") == mine {
        return Some("Go names the impl of an operator by the types it knows at the time");
    }
    if is_equality(mine) && mine.contains("Structural: ") && theirs.contains("Uses `impl Equatable")
    {
        return Some("Go names the impl of an operator by the types it knows at the time");
    }
    if theirs.starts_with("```nomi\nValue.Bool(Bool)\n") && own.starts_with("enum Bool\n") {
        return Some("Go shows a variant for the type that has its name");
    }
    let is_over = |x: &str| x.starts_with("```nomi\n") && x.contains("\n```\n\na `");
    if is_over(mine) && first(mine) == of_go && !own.contains('\n') {
        return Some("Go says what a named collection is over in some places alone");
    }
    if theirs == "discarded" && mine.ends_with("`, discarded") {
        return Some("Go shows `_` where the checker records a type");
    }
    let is_any = |x: &str| x.contains("discarded: matches any value");
    if is_any(theirs) && mine.contains("`, discarded: matches any `") || is_open(mine, theirs) {
        return Some("Go shows `_` where the checker records a type");
    }
    if is_open(theirs, mine) {
        return Some("Go names a type parameter inside another type, and shows it alone as `_`");
    }
    if mine.starts_with('`') && mine.contains("` → `") && theirs.contains("` → `") {
        return Some("Go puts other types in a generic signature, or none");
    }
    if theirs.ends_with(" when the program is compiled: ``") {
        return Some("Go shows no rule for a subtype that has none of its own");
    }
    if own == of_go && mine.starts_with(theirs) {
        return Some("Go says less of a field in some places");
    }
    if own == of_go && theirs.starts_with(mine) {
        return Some("Go shows the doc of a field that another struct of the name has");
    }
    let is_label = |x: &str| {
        x.split("\n\n")
            .nth(1)
            .is_some_and(|x| x.starts_with("parameter `"))
    };
    if own == of_go && is_label(mine) && is_label(theirs) {
        return Some("Go says less of a field in some places");
    }
    if own.starts_with('<') && of_go.starts_with('<') {
        return Some("Go names a bound of a type parameter twice");
    }
    let name = |x: &str| x.split_once(": ").map(|x| x.0.to_string());
    let is_value = !own.contains('\n')
        && !own.starts_with("fn ")
        && name(own).is_some_and(|x| !x.contains([' ', '*']) && x != "_");
    let rest = |x: &str| x.split_once("\n```").map(|x| x.1.to_string());
    if is_value && name(own) == name(of_go) && rest(mine) == rest(theirs) {
        return Some("Go shows a type that a test narrows a value to");
    }
    None
}

/// Why the first line of a variant's hover is another.
fn of_variants(own: &str, of_go: &str) -> Option<&'static str> {
    let parts = |x: &str| {
        let (name, held) = x.split_once('(')?;
        let is_name = name.contains('.') && !name.contains([' ', '\n']);
        is_name.then(|| (name.to_string(), held.to_string()))
    };
    let is_alias = own.contains('.') && !own.contains('\n') && of_go.starts_with("typealias ");
    let (own, of_go) = match (parts(own), parts(of_go)) {
        (Some(own), Some(of_go)) => (own, of_go),
        _ => return is_alias.then_some("Go shows the alias that a variant is named through"),
    };
    if own.0 != of_go.0 {
        let owner = |x: &str| x.split_once('.').map(|x| x.0.to_string());
        let is_alias = owner(&own.0) == owner(&of_go.0);
        return is_alias.then_some("Go shows the alias that a variant is named through");
    }
    let held = |x: &str| x.trim_matches(|x| x == '(' || x == ')').to_string();
    if held(&own.1) == held(&of_go.1) {
        return Some("Go puts the tuple that a variant holds in parentheses of its own");
    }
    let has_result = |x: &str| x.contains(") -> ");
    (!has_result(&own.1) && !has_result(&of_go.1))
        .then_some("Go names what a variant holds by its own name, and not as it is written")
}

/// `text` without the paragraphs that start with `what`.
fn without(text: &str, what: &str) -> String {
    let kept = text.split("\n\n").filter(|x| !x.starts_with(what));
    kept.collect::<Vec<_>>().join("\n\n")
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
        // A local that holds a function has the types of its parameters alone.
        let own_of = own["signatures"][0]["parameters"].as_array();
        let (own, of_go) = (label(own)?, label(of_go)?);
        let name = |x: &str| {
            let name = x.trim_start_matches("export ").trim_start_matches("fn ");
            let end = name.find(['(', '<']).unwrap_or(name.len());
            name[..end].to_string()
        };
        if name(&own) != name(&of_go) {
            return Some(
                "Go reads a string and a declaration as code, and finds a call in it".into(),
            );
        }
        if own.replace(", ..}", "}") == of_go {
            return Some("Go leaves out the `..` of a pattern that a parameter is".into());
        }
        if own_of
            .into_iter()
            .flatten()
            .all(|x| x.as_str().is_some_and(|x| !x.contains(": ")))
        {
            return Some(
                "Go looks a callee up by its bare name, and finds another of the name".into(),
            );
        }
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

/// Whether a hover is of `==` or `!=`.
fn is_equality(text: &str) -> bool {
    first(text).contains(" == ") || first(text).contains(" != ")
}
