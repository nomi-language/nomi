//! The rows that ask for a completion, and for the documentation of an item.
//! Items are compared as a set with their fields first, and in their order
//! after that.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::{lines, Client, Failed, Names, Row};

/// Asks the rows of the program `id` in `dir`: its completions, and of each
/// the items that `resolves` names.
pub fn ask(
    client: &mut Client,
    id: &str,
    dir: &Path,
    completions: Vec<Value>,
    resolves: Vec<Value>,
) -> Result<Vec<Row>, Failed> {
    if completions.is_empty() {
        return Ok(Vec::new());
    }
    let items = numbered(&dir.join("items.jsonl"), "item")?;
    let texts = numbered(&dir.join("texts.jsonl"), "text")?;
    let mut counts = BTreeMap::<(&'static str, String), usize>::new();
    let mut resolves = resolves.into_iter().peekable();
    for row in completions {
        let at = row["at"].as_str().unwrap_or_default();
        let (path, place) = client.names.asked(&row);
        let is_input = path.ends_with(".toml");
        let answer = asked(client, &row)?;
        let given = answer["items"].as_array().cloned().unwrap_or_default();
        let own: Vec<Value> = given
            .iter()
            .map(|x| client.names.offered(&path, x))
            .collect();
        let numbers: Vec<u64> = row["answer"]["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let whole = &row["answer"]["range"];
        let of_go = |n: &u64| {
            let mut item = items.get(n).cloned().unwrap_or_default();
            if item["range"].is_null() {
                item["range"] = whole.clone();
            }
            item
        };
        let theirs: Vec<Value> = numbers.iter().map(of_go).collect();
        // Go orders what is in a manifest or a catalog by a field that the
        // export lacks.
        let is_same = own == theirs || is_input && sorted(&own) == sorted(&theirs);
        let is_partial = |x: &Value| *x == json!(true);
        let why = if is_same {
            match is_partial(&answer["isIncomplete"]) == is_partial(&row["answer"]["incomplete"]) {
                true => String::new(),
                false => "another incomplete".to_string(),
            }
        } else {
            let before = client.names.before(&path, place).unwrap_or_default();
            let asked = Asked {
                root: &client.names.root,
                before,
            };
            asked.reason(&own, &theirs)
        };
        let shown = std::env::var("NOMI_LSP_SHOW");
        if !why.is_empty() && shown.is_ok_and(|x| x == "completion") {
            println!("## {why}\n@ {id} {at} {}", row["trigger"]);
            for (sign, all, others) in [("-", &theirs, &own), ("+", &own, &theirs)] {
                let new = all.iter().filter(|x| !others.contains(x));
                new.take(12).for_each(|x| println!("{sign} {x}"));
                let place = own.iter().zip(&theirs).position(|x| x.0 != x.1);
                if let Some(place) = place.filter(|_| why.contains("order")) {
                    let labels = all.iter().skip(place).take(6).map(|x| &x["label"]);
                    println!("{sign} {place} {:?}", labels.collect::<Vec<_>>());
                }
            }
        }
        *counts.entry(("completion", why)).or_default() += 1;

        while let Some(asked) = resolves.next_if(|x| {
            x["at"] == row["at"] && x["item"].as_u64().is_some_and(|x| numbers.contains(&x))
        }) {
            let wanted = asked["item"]
                .as_u64()
                .map(|x| of_go(&x))
                .unwrap_or_default();
            let same = own.iter().position(|x| *x == wanted);
            let why = match same.or_else(|| own.iter().position(|x| x["label"] == wanted["label"]))
            {
                None => "the list has another item".to_string(),
                Some(i) => {
                    let answer = client.ask("completionItem/resolve", given[i].clone())?;
                    let own = client.names.documented(&answer);
                    let of_go = asked["answer"].as_u64().and_then(|x| texts.get(&x));
                    of_docs(own.as_deref(), of_go.and_then(Value::as_str), &wanted)
                }
            };
            *counts.entry(("resolve", why)).or_default() += 1;
        }
    }
    let left = resolves.count();
    if left > 0 {
        *counts
            .entry(("resolve", "no completion of the row".into()))
            .or_default() += left;
    }
    let row = |((kind, why), count): ((&'static str, String), usize)| Row {
        kind,
        name: kind.to_string(),
        why,
        count,
    };
    Ok(counts.into_iter().map(row).collect())
}

/// What the server answers to a `row`.
fn asked(client: &mut Client, row: &Value) -> Result<Value, Failed> {
    let (path, place) = client.names.asked(row);
    let position = client.names.position(&path, place);
    let position = position.ok_or_else(|| format!("completion: no place in {row}"))?;
    let context = match row["trigger"].as_str() {
        Some(x) => json!({"triggerKind": 2, "triggerCharacter": x}),
        None => json!({"triggerKind": 1}),
    };
    let document = json!({"uri": nomi_lsp::uri::of(&client.names.path(&path))});
    let params = json!({"textDocument": document, "position": position, "context": context});
    client.ask("textDocument/completion", params)
}

/// The items for a `row`, in their order.
pub fn own(client: &mut Client, row: &Value) -> Result<(Vec<Value>, bool), Failed> {
    let answer = asked(client, row)?;
    let (path, _) = client.names.asked(row);
    let items = answer["items"].as_array().into_iter().flatten();
    let items = items.map(|x| client.names.offered(&path, x)).collect();
    Ok((items, answer["isIncomplete"] == json!(true)))
}

/// The documentation of the first item for a `row` that has the label `item`.
pub fn own_docs(client: &mut Client, row: &Value) -> Result<Value, Failed> {
    let answer = asked(client, row)?;
    let mut items = answer["items"].as_array().into_iter().flatten();
    let item = items.find(|x| x["label"] == row["item"]);
    let item = item.ok_or_else(|| format!("no item of {row}"))?;
    let answer = client.ask("completionItem/resolve", item.clone())?;
    Ok(client.names.documented(&answer).into())
}

fn numbered(path: &Path, field: &str) -> Result<HashMap<u64, Value>, Failed> {
    let all = lines(path)?.into_iter();
    let one = |mut x: Value| Some((x["n"].as_u64()?, x[field].take()));
    Ok(all.filter_map(one).collect())
}

impl Names {
    /// An item as the export writes it.
    fn offered(&self, path: &str, item: &Value) -> Value {
        let text = self.text(path);
        let mut out = Map::new();
        let mut put = |name: &str, x: &Value| {
            if !x.is_null() {
                out.insert(name.to_string(), x.clone());
            }
        };
        put("label", &item["label"]);
        put("kind", &item["kind"]);
        put("detail", &item["detail"]);
        put("text", &item["textEdit"]["newText"]);
        put("range", &text.written(&item["textEdit"]["range"]).into());
        put("indent", &item["insertTextMode"]);
        put("filter", &item["filterText"]);
        if item["insertTextFormat"] == json!(2) {
            put("snippet", &json!(true));
        }
        if let Some(edits) = item["additionalTextEdits"].as_array() {
            let edits = edits.iter();
            let edits = edits.map(|x| json!([text.written(&x["range"]), x["newText"]]));
            put("additional", &edits.collect());
        }
        Value::Object(out)
    }

    fn documented(&self, item: &Value) -> Option<String> {
        let text = item["documentation"]["value"].as_str()?;
        Some(text.replace(&format!("{}/", self.root.display()), ""))
    }
}

const FIELDS: [&str; 8] = [
    "kind",
    "detail",
    "text",
    "range",
    "indent",
    "filter",
    "snippet",
    "additional",
];

/// Whether `text` has `name` as a word.
fn has_word(text: &str, name: &str) -> bool {
    let part = |x: char| x.is_alphanumeric() || x == '_' || x == '?';
    text.split(|x| !part(x)).any(|x| x == name)
}

fn sorted(items: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = items.iter().map(Value::to_string).collect();
    out.sort();
    out
}

/// Where a completion was asked for.
struct Asked<'a> {
    root: &'a Path,
    /// The text before the cursor.
    before: String,
}

impl Asked<'_> {
    /// Why a list is another than Go's.
    fn reason(&self, own: &[Value], of_go: &[Value]) -> String {
        // Its types are kind 6, a variable, which none is.
        let is_variable =
            |x: &Value| x["kind"] == json!(6) && text(x, "label").starts_with(char::is_uppercase);
        if of_go.iter().any(is_variable) {
            return "Go knows no types in a file of std that does not check".into();
        }
        if sorted(own) == sorted(of_go) {
            return "the same items in another order".into();
        }
        if own.is_empty() || of_go.is_empty() {
            return match own.is_empty() {
                true => "no items",
                false => "Go has no items",
            }
            .into();
        }
        let mut why = BTreeSet::new();
        let left: Vec<&Value> = own.iter().filter(|x| !of_go.contains(x)).collect();
        let mut found = vec![false; left.len()];
        for item in of_go.iter().filter(|x| !own.contains(x)) {
            let key = |x: &Value| (x["label"].clone(), import_of(x));
            let same = left.iter().position(|x| key(x) == key(item));
            match same {
                Some(at) => {
                    found[at] = true;
                    let fields = FIELDS.iter().filter(|x| left[at][**x] != item[**x]);
                    why.extend(fields.map(|x| match *x {
                        "detail" => detail(left[at], item),
                        x => format!("another {x}"),
                    }));
                }
                None => _ = why.insert(self.lacks(item)),
            }
        }
        let new = left.iter().zip(&found).filter(|x| !x.1);
        why.extend(new.map(|x| adds(x.0, of_go)));
        let why: Vec<String> = why.into_iter().collect();
        why.join("; ")
    }

    /// Why only Go has `item`.
    fn lacks(&self, item: &Value) -> String {
        let label = text(item, "label");
        if item["kind"] == json!(6) && !has_word(&self.before, label) {
            return "Go has a name that is bound further down".into();
        }
        if label.contains('$') {
            return "Go has a name that the compiler adds".into();
        }
        let path = import_of(item).unwrap_or_else(|| label.to_string());
        let names: Vec<&str> = path.split("::").collect();
        let is_package = |n: usize| {
            let dir = self.root.join(names[..n].join("/"));
            dir.join("nomi.toml").is_file()
        };
        if (1..=names.len()).any(is_package) {
            return "Go offers what a package inside the package has".into();
        }
        if text(item, "detail").starts_with("example from ") {
            return NOT_IN_A_BODY.into();
        }
        format!("lacks {}", what(item))
    }
}

fn text<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default()
}

/// What the import of an item names, when it has one.
fn import_of(item: &Value) -> Option<String> {
    if item["additional"].is_null() {
        return None;
    }
    let (_, import) = text(item, "detail").rsplit_once("import ")?;
    Some(import.trim_end_matches(')').to_string())
}

const NOT_IN_A_BODY: &str = "Go leaves out the literals in the doc of a type's first function";
const NOT_NAMED: &str = "Go says nothing of a variant whose enum the file does not name";

/// Why the detail of the item `own` is another than that of `of_go`.
fn detail(own: &Value, of_go: &Value) -> String {
    let (own, of_go) = (text(own, "detail"), text(of_go, "detail"));
    let start = of_go
        .split("(import ")
        .next()
        .unwrap_or_default()
        .trim_end();
    if of_go.contains("(import ") && own.starts_with(start) {
        return "Go says less of a file that is not open".into();
    }
    if of_go.starts_with("variant of ") && !own.contains(' ') {
        return NOT_NAMED.into();
    }
    if of_go.contains("_>") || of_go.contains("_,") || of_go.contains("?1") {
        return "Go has a type that is not known yet".into();
    }
    "another detail".into()
}

/// Why Go, which has `of_go`, does not have `item`.
fn adds(item: &Value, of_go: &[Value]) -> String {
    if text(item, "detail").starts_with("example from ") {
        return NOT_IN_A_BODY.into();
    }
    let label = text(item, "label");
    if label.starts_with("ToJson.") || label.starts_with("Localize.") {
        return "Go leaves out the stages of ToJson and of Localize".into();
    }
    let module = label.split_once('.').map(|x| x.0).unwrap_or_default();
    let is_module = module.starts_with(char::is_lowercase) && item["additional"].is_null();
    let has_one = |x: &Value| text(x, "label").starts_with(&format!("{module}."));
    if is_module && !of_go.iter().any(has_one) {
        return "Go leaves out the functions of a module that is imported".into();
    }
    format!("adds {}", what(item))
}

/// What an item is, in the name of its kind.
fn what(item: &Value) -> String {
    let kind = match item["kind"].as_u64().unwrap_or_default() {
        2 => "a method",
        3 => "a function",
        5 => "a field",
        6 => "a variable",
        7 | 13 | 22 => "a type",
        8 => "an interface",
        9 => "a module",
        10 => "an argument",
        12 => "a value",
        14 => "a keyword",
        15 => "a snippet",
        17 | 19 => "a file",
        20 => "a variant",
        21 => "a constant",
        _ => "an item",
    };
    match item["additional"].is_null() {
        true => kind.to_string(),
        false => format!("{kind} with its import"),
    }
}

/// Why the documentation of an item is another than Go's, or nothing.
fn of_docs(own: Option<&str>, of_go: Option<&str>, item: &Value) -> String {
    if own == of_go {
        return String::new();
    }
    if std::env::var("NOMI_LSP_SHOW").is_ok_and(|x| x == "resolve") {
        println!("resolve {item}\n  own {own:?}\n  go  {of_go:?}");
    }
    match (own, of_go) {
        (None, _) => "no documentation",
        (_, None) if text(item, "detail").starts_with("variant of ") => NOT_NAMED,
        (_, None) => "Go has no documentation",
        (Some(own), Some(of_go)) => {
            crate::texts::of_docs(own, of_go).unwrap_or("another documentation")
        }
    }
    .into()
}
