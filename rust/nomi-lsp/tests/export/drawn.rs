//! The rows of what an editor draws over a whole document or a part of one:
//! the color of each name, the inlay hints, and the values beside the code of
//! a paused program. An answer has many items, and each is compared by itself,
//! so the list has how many of a program's differ for one reason.

use std::collections::{BTreeMap, BTreeSet};

use nomi_lsp::uri;
use nomi_syntax::ast::{Block, Call, Node, NodeKind};
use nomi_syntax::shape::{cast, walk, Field, View};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::{texts, Client, Failed, Names, Row, Text};

/// The kinds, each with its method.
pub const DRAWN: [(&str, &str); 3] = [
    ("tokens", "textDocument/semanticTokens/full"),
    ("hints", "textDocument/inlayHint"),
    ("inline_values", "textDocument/inlineValue"),
];

/// Asks the `rows` of one kind.
pub fn ask(
    client: &mut Client,
    id: &str,
    (kind, method): (&'static str, &str),
    rows: Vec<Value>,
) -> Result<Vec<Row>, Failed> {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
        let (path, own) = own(client, (kind, method), &row)?;
        let text = client.names.text(&path);
        let written_as = Syntax::of(&text);
        let at = Asked {
            kind,
            id,
            path: &path,
            text: &text,
            syntax: &written_as,
        };
        let mut of_go = keyed(
            kind,
            row["answer"].as_array().into_iter().flatten().cloned(),
        );
        for (place, own) in keyed(kind, own.into_iter()) {
            let theirs = of_go.remove(&place);
            let why = why(&at, &place, Some(&own), theirs.as_ref());
            *counts.entry(why).or_default() += 1;
        }
        for (place, theirs) in of_go {
            let why = why(&at, &place, None, Some(&theirs));
            *counts.entry(why).or_default() += 1;
        }
    }
    let row = |(why, count)| Row {
        kind,
        name: kind.to_string(),
        why,
        count,
    };
    Ok(counts.into_iter().map(row).collect())
}

/// What the server answers to a `row` of one kind, and the document that it is
/// about.
pub fn own(
    client: &mut Client,
    (kind, method): (&str, &str),
    row: &Value,
) -> Result<(String, Vec<Value>), Failed> {
    let names = &client.names;
    let asked = row["at"].as_str().unwrap_or(&names.document);
    // A place is a range, `2:1-2:1`, after the file when that is another.
    let (path, stopped) = match asked.rsplit_once('-') {
        Some((start, _)) if kind == "inline_values" => names.place_of(start),
        _ => (asked.to_string(), String::new()),
    };
    let text = names.text(&path);
    let mut params = json!({"textDocument": {"uri": uri::of(&names.path(&path))}});
    if let Some(range) = row["range"].as_str() {
        params["range"] = names.range(&path, range).ok_or("no range in a row")?;
    }
    if kind == "inline_values" {
        let start = names.position(&path, &stopped).ok_or("no place in a row")?;
        let stopped = json!({"start": start, "end": start});
        params["context"] = json!({"frameId": 1, "stoppedLocation": stopped});
    }
    let answer = client.ask(method, params)?;
    Ok((path, written(kind, &text, &answer)))
}

/// The items of an answer by where each is.
fn keyed(kind: &str, items: impl Iterator<Item = Value>) -> BTreeMap<String, Value> {
    let place = |x: &Value| match kind {
        "tokens" => {
            let range = x[0].as_str().unwrap_or_default();
            range.split('-').next().unwrap_or_default().to_string()
        }
        "hints" => x["at"].as_str().unwrap_or_default().to_string() + " " + &x["kind"].to_string(),
        _ => x.to_string(),
    };
    items.map(|x| (place(&x), x)).collect()
}

/// The items of an answer as the export writes them.
fn written(kind: &str, text: &Text, answer: &Value) -> Vec<Value> {
    match kind {
        "tokens" => tokens(text, answer),
        "hints" => hints(text, answer),
        _ => {
            let one = |x: &Value| {
                let line = x["range"]["start"]["line"].as_u64().unwrap_or_default() + 1;
                json!([line.to_string(), x["variableName"]])
            };
            answer.as_array().into_iter().flatten().map(one).collect()
        }
    }
}

/// Each token as its range, its type and its modifiers.
fn tokens(text: &Text, answer: &Value) -> Vec<Value> {
    let legend = nomi_lsp::tokens::provider()["legend"].take();
    let data = answer["data"].as_array().into_iter().flatten();
    let data: Vec<u64> = data.filter_map(Value::as_u64).collect();
    let (mut line, mut start) = (0, 0);
    let mut out = Vec::new();
    for token in data.chunks_exact(5) {
        if token[0] > 0 {
            start = 0;
        }
        (line, start) = (line + token[0], start + token[1]);
        let place = |character: u64| json!({"line": line, "character": character});
        let range = json!({"start": place(start), "end": place(start + token[2])});
        let mut item = vec![
            Value::from(text.written(&range)),
            legend["tokenTypes"][token[3] as usize].clone(),
        ];
        let modifiers = legend["tokenModifiers"].as_array().into_iter().flatten();
        let has = |x: &(usize, &Value)| token[4] & (1 << x.0) != 0;
        item.extend(modifiers.enumerate().filter(has).map(|x| x.1.clone()));
        out.push(Value::Array(item));
    }
    out
}

/// Each hint as the export has it, which leaves out what is not so.
fn hints(text: &Text, answer: &Value) -> Vec<Value> {
    let one = |x: &Value| {
        let range = json!({"start": x["position"], "end": x["position"]});
        let at = text.written(&range);
        let at = at.split('-').next().unwrap_or_default();
        let mut out = json!({"at": at, "label": x["label"], "kind": x["kind"]});
        for (from, to) in [
            ("tooltip", "tooltip"),
            ("paddingLeft", "left"),
            ("paddingRight", "right"),
        ] {
            if !x[from].is_null() {
                out[to] = x[from].clone();
            }
        }
        out
    };
    answer.as_array().into_iter().flatten().map(one).collect()
}

/// What a row asks, and of what.
struct Asked<'a> {
    kind: &'a str,
    id: &'a str,
    path: &'a str,
    text: &'a Text,
    syntax: &'a Syntax,
}

/// What the Go server's walk for hints makes of the syntax of a text.
struct Syntax {
    /// The parts that it does not go into, from the first place to the last.
    passed: Vec<(Pos, Pos)>,
    /// Where each argument starts that it takes to be at its operator, and
    /// where the operator is.
    operators: BTreeSet<Pos>,
    marks: BTreeSet<Pos>,
}

/// The fields that `walkNode` (internal/lsp/inlay_hints.go) leaves out.
const PASSED: [(&str, &str); 23] = [
    ("ConcurrentBlock", "body"),
    ("Defer", "call"),
    ("RangeLit", "start"),
    ("RangeLit", "end"),
    ("Break", "value"),
    ("Continue", "value"),
    ("PatternDestructure", "value"),
    // The condition of an arm, in a `case` with no value.
    ("CaseBranch", "pattern"),
    ("StructLit", "spread"),
    ("StructLit", "positional"),
    ("MapLit", "spreads"),
    ("Param", "default"),
    ("StructField", "default"),
    ("StructDef", "rule"),
    ("TypeDef", "rule"),
    ("InterfaceMethod", "body"),
    ("InterfaceMethod", "params"),
    ("Call", "func"),
    ("TestDecl", "clock"),
    ("TestDecl", "boot"),
    ("TestDecl", "subtests"),
    ("Todo", "reason"),
    ("Unreachable", "reason"),
];

impl Syntax {
    fn of(text: &Text) -> Syntax {
        let mut out = Syntax {
            passed: Vec::new(),
            operators: BTreeSet::new(),
            marks: BTreeSet::new(),
        };
        let nodes = nomi_lsp::document::parse(&text.text).nodes;
        for node in &nodes {
            walk(node.view(), &mut |_, shape| {
                shape.fields(&mut |field, view| {
                    if PASSED.contains(&(shape.name(), field)) {
                        out.passed.extend(extent(view));
                    }
                });
                if let Some(block) = cast::<Block>(shape) {
                    let of_function = |x: &&Node| matches!(x.kind, NodeKind::FuncDef(_));
                    let nested = block.stmts.iter().filter(of_function);
                    out.passed.extend(nested.filter_map(|x| extent(x.view())));
                }
                if let Some(call) = cast::<Call>(shape) {
                    let of_operator = |x: &&Node| matches!(x.kind, NodeKind::Binary(_));
                    let args = call.args.iter().filter(of_operator);
                    out.marks.extend(args.clone().map(|x| x.head.pos));
                    out.operators
                        .extend(args.filter_map(|x| Some(extent(x.view())?.0)));
                }
                true
            });
        }
        out
    }
}

/// The first and the last place in a node.
fn extent(view: View) -> Option<(Pos, Pos)> {
    let mut places = Vec::new();
    walk(view, &mut |head, _| {
        let own = head.map(|x| [x.pos, x.span.start, x.span.end]);
        places.extend(
            own.into_iter()
                .flatten()
                .filter(|x| x.is_known() && x.col > 0),
        );
        true
    });
    Some((*places.iter().min()?, *places.iter().max()?))
}

/// Why an item is another than Go's, or "" when it is the same.
fn why(at: &Asked, place: &str, own: Option<&Value>, of_go: Option<&Value>) -> String {
    let Asked {
        kind,
        id,
        path,
        text,
        ..
    } = *at;
    if own == of_go {
        return String::new();
    }
    let known = match kind {
        "tokens" => of_token(id, path, text, place, own, of_go),
        "hints" => of_hint(at, place, own, of_go),
        _ => of_value(at, of_go),
    };
    let is_wrong = ["broken/", "snippets/"].iter().any(|x| id.starts_with(x))
        || text.contains("// expect type-error");
    let shown = std::env::var("NOMI_LSP_SHOW");
    let is_shown = |x: &str| known.map_or(x == kind || x == "drawn", |why| x == why);
    if shown.is_ok_and(|x| x.split('|').any(is_shown)) {
        let line = place.split(':').next().and_then(|x| x.parse().ok());
        let line = text.line(line.unwrap_or(1));
        let show = |x: Option<&Value>| x.map_or("nothing".to_string(), Value::to_string);
        println!(
            "{kind} {id} {path}:{place} | {line} | own {} | go {}",
            show(own),
            show(of_go)
        );
    }
    let known = known.unwrap_or(match is_wrong {
        true => "a program with an error, which Go goes on past another way",
        false => "another answer",
    });
    known.to_string()
}

fn of_hint(
    at: &Asked,
    place: &str,
    own: Option<&Value>,
    of_go: Option<&Value>,
) -> Option<&'static str> {
    let (pos, kind) = place.split_once(' ')?;
    let (line, col) = pos.split_once(':')?;
    let pos = Pos::new(line.parse().ok()?, col.parse().ok()?);
    let after = at
        .text
        .line(pos.line as usize)
        .get(pos.col as usize - 1..)?;
    let label = |x: Option<&Value>| {
        x.and_then(|x| x["label"].as_str())
            .unwrap_or_default()
            .to_string()
    };
    let (own_label, label) = (label(own), label(of_go));
    let is_name = kind == "2";
    match (own, of_go) {
        _ if at.path.starts_with("_fixtures/") => {
            Some("a fixture of std's tests, which this server's std does not have")
        }
        (Some(_), None) if at.syntax.passed.iter().any(|x| x.0 <= pos && pos <= x.1) => {
            Some("Go does not look into a `concurrent`, a range, a spread, a condition, a default or a nested function")
        }
        (Some(_), None) if is_name && at.syntax.operators.contains(&pos) => {
            Some("Go writes the name of a parameter at the operator of its argument")
        }
        (Some(_), None) if is_name => Some("Go names no parameter of the function that an interface gives a type"),
        (None, Some(_)) if label.starts_with("__destr_") => {
            Some("Go shows a name that it makes for a parameter taken apart")
        }
        (None, Some(_)) if is_name && at.syntax.marks.contains(&pos) => {
            Some("Go writes the name of a parameter at the operator of its argument")
        }
        (None, Some(_)) if !is_name && after.starts_with(':') => {
            Some("Go repeats the type that a binding is written with")
        }
        (Some(_), Some(_)) if is_name => {
            Some("Go names an argument by its place, and not by the parameter that it fills")
        }
        (None, Some(_)) if is_name => {
            Some("Go takes a function that is a parameter for the one that has the parameter")
        }
        (_, Some(_)) if label.contains('?') => Some("Go leaves a type open"),
        (Some(_), None) if !own_label.starts_with(':') => Some("Go leaves a type open"),
        (Some(_), Some(_)) if own_label.starts_with(&format!("{label}<")) => {
            Some("Go leaves out what a type parameter is when that is its default")
        }
        (_, Some(_)) if label.contains("NonNegative") || label.contains("NonEmpty") || label.contains("Positive") => {
            Some("Go keeps a subtype where the pipe ends in a place for its base")
        }
        _ => None,
    }
}

fn of_value(at: &Asked, of_go: Option<&Value>) -> Option<&'static str> {
    if at.path.starts_with("_fixtures/") {
        return Some("a fixture of std's tests, which this server's std does not have");
    }
    let name = of_go?[1].as_str()?;
    if name == "subtype literal" {
        return Some("Go shows a name that it makes for the rule of a subtype");
    }
    let line = of_go?[0].as_str()?.parse().ok()?;
    let is_phrase = ["phrase ", "noun "]
        .iter()
        .any(|x| at.text.line(line).contains(x));
    if is_phrase {
        return Some("Go takes a phrase for a function that a program can pause in");
    }
    let is_type = name.starts_with(|x: char| x.is_ascii_uppercase());
    is_type.then_some("Go takes what it does not find for a variable")
}

fn of_token(
    id: &str,
    path: &str,
    text: &Text,
    place: &str,
    own: Option<&Value>,
    of_go: Option<&Value>,
) -> Option<&'static str> {
    if path.starts_with("_fixtures/") {
        return Some("a fixture of std's tests, which this server's std does not have");
    }
    let (line, col) = place.split_once(':')?;
    let line = text.line(line.parse().ok()?);
    let (before, after) = line.split_at_checked(col.parse::<usize>().ok()?.checked_sub(1)?)?;
    let first = line.trim_start().trim_start_matches("pub ");
    let first = first.split(' ').next().unwrap_or_default();
    let Some(theirs) = of_go.and_then(Value::as_array) else {
        let is_in_type = ["type", "subtype", "typealias", "impl", "derive"].contains(&first);
        return match own?[1].as_str()? {
            _ if before.ends_with('.') => Some("Go has no token for some names after a dot"),
            "parameter" if line.contains("host fn ") => {
                Some("Go has no token for a parameter of a host function")
            }
            "type" | "interface" if is_in_type || first == "fn" => {
                Some("Go has no token for some uses of a type's or an impl's parameter, or for its bound")
            }
            _ if id.starts_with("files/std/") => {
                Some("Go leaves out some names in the files of std")
            }
            "function" => Some("the checker records a use where the text has no name"),
            _ => None,
        };
    };
    let range = theirs[0].as_str().and_then(|x| x.split_once('-'))?;
    if range.0 == range.1 {
        return Some("Go has a token of no length for what the text does not write");
    }
    if theirs[1] == "variable" && own.is_none_or(|x| x[1] != "variable") {
        return Some("Go takes what it does not find for a variable");
    }
    let Some(own) = own else {
        let mut parts = after.split(|x: char| !x.is_alphanumeric() && x != '.');
        let is_dotted = parts.next().is_some_and(|x| x.matches('.').count() > 1);
        return match after.starts_with("Options") && first == "derive" {
            true => Some("the checker records no use of the options that a derive names"),
            false => is_dotted.then_some(
                "Go colors the first part of a type's dotted name, and this server the last",
            ),
        };
    };
    if own[0] != theirs[0] {
        return Some("Go measures a name by another's length");
    }
    if own[1] == "enum" && theirs[1] == "enumMember" {
        return Some("Go takes a type for the variant that has its name");
    }
    if after.starts_with("Json.DecodeError") && theirs[1] == "struct" {
        return Some("Go colors the first part of a dotted name as the whole");
    }
    let is_kept = |x: &&Value| **x != json!("effect");
    let left = |of: &[Value]| -> Vec<Value> { of.iter().filter(is_kept).cloned().collect() };
    let own = own.as_array()?;
    let is_more = own.len() > theirs.len();
    (left(own) == left(theirs)).then_some(match id.starts_with("files/") {
        _ if texts::has_defaults(id) => texts::DEFAULTS,
        true if is_more => texts::EARLY,
        true => texts::FORMAT,
        false if is_more => texts::GO_LOWERS_NONE,
        false => texts::LOWERS_NONE,
    })
}

impl Names {
    /// The file and the place of `main.nomi:12:8` or of `12:8`.
    pub fn place_of(&self, at: &str) -> (String, String) {
        match at.rmatch_indices(':').nth(1) {
            Some((colon, _)) => (at[..colon].to_string(), at[colon + 1..].to_string()),
            None => (self.document.clone(), at.to_string()),
        }
    }

    /// The range that `12:8-12:13` is in the document at `path`.
    pub fn range(&self, path: &str, range: &str) -> Option<Value> {
        let (start, end) = range.split_once('-')?;
        let (start, end) = (self.position(path, start)?, self.position(path, end)?);
        Some(json!({"start": start, "end": end}))
    }
}
