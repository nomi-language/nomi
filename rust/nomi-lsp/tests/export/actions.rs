//! The rows of code actions, and what becomes of a text that one is applied
//! to.
//!
//! An answer has several actions, and a row has each reason that one of them
//! is another than Go's. Beside being Go's, an action has to be right: its
//! edits must leave a text that parses, and a fix one without the diagnostic
//! that it is for. That is tried on every action, as the kind
//! `applied_edits`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_compile::load::Reading;
use nomi_compile::std::locale_data;
use nomi_lsp::actions::position;
use nomi_lsp::diagnostics::Shown;
use nomi_lsp::document::parse;
use nomi_lsp::inputs::Kind;
use nomi_lsp::library::Library;
use nomi_lsp::position::Lines;
use nomi_lsp::uri;
use nomi_lsp::view::View;
use nomi_phrase::Catalog;
use nomi_project::{Manifest, Settings, Workspace};
use serde_json::{json, Value};

use crate::{Client, Failed, Names, Row};

const KINDS: [&str; 2] = ["code_action", "applied_edits"];

/// Asks the `rows` of the program `id`. The edits are `applied` when that kind
/// is asked for.
pub fn ask(
    client: &mut Client,
    id: &str,
    rows: Vec<Value>,
    applied: bool,
) -> Result<Vec<Row>, Failed> {
    let mut counts = BTreeMap::<(&str, String), usize>::new();
    let mut problems = HashMap::new();
    for row in rows {
        let names = &client.names;
        let at = row["at"].as_str().unwrap_or_default();
        let of_go = row["answer"].as_array().cloned().unwrap_or_default();
        let (start, _) = at.rsplit_once('-').ok_or("no range in a row")?;
        let (path, start) = names.place_of(start);
        let answer = offered(client, &row)?;
        let names = &client.names;
        let own: Vec<Value> = answer.iter().map(|x| names.action(x)).collect();
        let why = match own == of_go {
            true => String::new(),
            false => {
                if std::env::var_os("NOMI_LSP_SHOW").is_some() {
                    println!(
                        "{id} code_action {}\n  own {}\n  go  {}",
                        row["at"],
                        json!(own),
                        json!(of_go)
                    );
                }
                {
                    let text = names.text(&path);
                    let line = start.split(':').next().and_then(|x| x.parse().ok());
                    known(&path, &text, text.line(line.unwrap_or(1)), &own, &of_go)
                }
            }
        };
        *counts.entry((KINDS[0], why)).or_default() += 1;
        if applied {
            let apply = Applied {
                names,
                library: &client.library,
                document: names.path(&path),
            };
            for action in &answer {
                let why = known_wrong(apply.wrong(action, &mut problems));
                if !why.is_empty() && std::env::var_os("NOMI_LSP_SHOW").is_some() {
                    println!("{id} applied_edits {} {why}\n  {action}", row["at"]);
                }
                *counts.entry((KINDS[1], why)).or_default() += 1;
            }
        }
    }
    let row = |((kind, why), count): ((&'static str, String), usize)| Row {
        kind,
        name: kind.to_string(),
        why,
        count,
    };
    Ok(counts.into_iter().map(row).collect())
}

/// The actions that the server offers for a `row`.
fn offered(client: &mut Client, row: &Value) -> Result<Vec<Value>, Failed> {
    let names = &client.names;
    let at = row["at"].as_str().unwrap_or_default();
    let (start, end) = at.rsplit_once('-').ok_or("no range in a row")?;
    let (path, start) = names.place_of(start);
    let range = names.range(&path, &format!("{start}-{end}"));
    let range = range.ok_or("no range in a row")?;
    let shown = row["diagnostics"].as_array().into_iter().flatten();
    let shown = shown.map(|x| {
        let mut out = x.clone();
        let range = x["range"].as_str().and_then(|x| names.range(&path, x));
        out["range"] = range.unwrap_or_default();
        out
    });
    let shown: Value = shown.collect();
    let params = json!({
        "textDocument": {"uri": uri::of(&names.path(&path))},
        "range": range,
        "context": {"diagnostics": shown, "only": row["only"]},
    });
    let answer = client.ask("textDocument/codeAction", params)?;
    Ok(answer.as_array().cloned().unwrap_or_default())
}

/// The actions for a `row`, each with what is `wrong` with the text that it
/// leaves, when something is.
pub fn own(client: &mut Client, row: &Value) -> Result<Value, Failed> {
    let answer = offered(client, row)?;
    let names = &client.names;
    let at = row["at"].as_str().unwrap_or_default();
    let (path, _) = names.place_of(at.rsplit_once('-').ok_or("no range in a row")?.0);
    let apply = Applied {
        names,
        library: &client.library,
        document: names.path(&path),
    };
    let mut problems = HashMap::new();
    let one = |x: &Value| {
        let mut out = names.action(x);
        let wrong = known_wrong(apply.wrong(x, &mut problems));
        if !wrong.is_empty() {
            out["wrong"] = wrong.into();
        }
        out
    };
    Ok(answer.iter().map(one).collect())
}

/// How the titles start that name something without a quote.
const NAMING: [&str; 8] = [
    "Add import",
    "Add missing arm ",
    "Allow",
    "Remove std::",
    "Move std::",
    "Pattern match on the result of",
    "Write effects",
    "Write \"",
];

/// A title without what it names.
fn about(action: &Value) -> String {
    let title = action["title"].as_str().unwrap_or_default();
    if let Some(start) = NAMING.iter().find(|x| title.starts_with(**x)) {
        return format!("{start}…");
    }
    let mut out = String::new();
    for (i, part) in title.split(['`', '\'']).enumerate() {
        out += match i % 2 {
            0 => part,
            _ => "…",
        };
    }
    out
}

/// Why the actions of a row are others than Go's, where that is known.
fn known(path: &str, text: &str, line: &str, own: &[Value], of_go: &[Value]) -> String {
    if path.starts_with("_fixtures/") {
        return "a fixture of std's tests, which this server's std does not have".into();
    }
    // What Go makes for a declaration of a keyword is past the end of the text,
    // where a line is at the byte 0 to it.
    let makes = ["derive ", "phrase ", "noun "];
    let makes = text.lines().any(|x| makes.iter().any(|y| x.contains(y)));
    let writes = |what: &str| {
        let edits = own.iter().map(|x| x["edits"].to_string());
        edits.into_iter().any(|x| x.contains(what))
    };
    let removes = |x: &Value| {
        let edits = x["edits"].as_array().into_iter().flatten();
        x["title"]
            .as_str()
            .is_some_and(|x| x.starts_with("Fix all"))
            && edits.into_iter().all(|x| x[1] == "")
    };
    // A line of a doc example, and code that is outside its comment.
    let is_example = |x: &str| x.trim_start().starts_with("//!");
    let breaks = |x: &Value| {
        let edits = x["edits"].as_array().into_iter().flatten();
        let mut lines = edits.flat_map(|x| x[1].as_str().unwrap_or_default().lines());
        is_example(line) && lines.any(|x| !is_example(x))
    };
    // The `T` of the parameter that the call is the argument for.
    let is_undeclared = |x: &Value| {
        let text = x["edits"][0][1].as_str().unwrap_or_default();
        let result = text.lines().find_map(|x| x.split_once(" -> "));
        result.is_some_and(|x| x.1.split(|x: char| !x.is_alphanumeric()).any(|x| x == "T"))
    };
    let why = reason(own, of_go).into_iter().map(|x| {
        let (what, title) = x.split_once(": ").unwrap_or(("", &x));
        let starts = |all: &[&str]| all.iter().any(|y| title.starts_with(y));
        let of = match what {
            "Go has no" if makes && starts(&["Fix all", "Organize"]) => {
                "Go finds a declaration between the imports of a file where it makes one"
            }
            "Go has no" if starts(&["Inline"]) && writes("old + ") => {
                "Go takes `old` for a name of the place it is in"
            }
            "Go has no" if starts(&["Inline"]) => "Go sees a name that is bound further down",
            "another edit" if starts(&["Pattern match"]) => {
                "Go sees a name that is bound further down"
            }
            "only Go has" | "another edit"
                if starts(&["Generate"]) && of_go.iter().any(is_undeclared) =>
            {
                "Go gives a generated function a type parameter that nothing declares"
            }
            "only Go has" if starts(&["Fix all", "Organize"]) && of_go.iter().any(removes) => {
                "Go takes out an import that leads nowhere"
            }
            "only Go has" | "another edit" if starts(&["Fix all"]) => {
                "Go imports a type of std for a name that the file has from elsewhere"
            }
            "only Go has" if starts(&["Convert", "Pattern match"]) && of_go.iter().any(breaks) => {
                "Go writes a change of a doc example outside its comment"
            }
            "only Go has" if starts(&["Call "]) => "Go tells a function to call itself",
            "only Go has" if starts(&["Annotate "]) => {
                "the checker does not say yet which annotation would help"
            }
            "only Go has" if starts(&["Add missing arms"]) => {
                "Go takes the first of two types with one name, and this server the last"
            }
            _ => return x,
        };
        of.to_string()
    });
    let why: BTreeSet<String> = why.collect();
    why.into_iter().collect::<Vec<_>>().join("; ")
}

/// Why an action leaves a text as it does, where that is known.
fn known_wrong(why: String) -> String {
    let of = match why.split_once(": ") {
        Some(("the diagnostic is there still", x)) if x.starts_with("Add import") => {
            "an import for a name in a statement that has no place in a file, which the diagnostic is of"
        }
        Some(("the diagnostic is there still", x)) if x.starts_with("Implement") => {
            "an impl without an `end`, which takes that of the function below it"
        }
        _ => return why,
    };
    of.to_string()
}

/// In what way each of the actions of a row is another than Go's.
fn reason(own: &[Value], of_go: &[Value]) -> BTreeSet<String> {
    let mut why = BTreeSet::new();
    let titles = |x: &[Value]| x.iter().map(|x| x["title"].clone()).collect::<Vec<_>>();
    let (mine, theirs) = (titles(own), titles(of_go));
    for x in own {
        match of_go.iter().find(|y| x["title"] == y["title"]) {
            Some(y) if x == y => {}
            Some(y) if x["edits"] == y["edits"] => {
                _ = why.insert(format!("another field: {}", about(x)))
            }
            Some(_) => _ = why.insert(format!("another edit: {}", about(x))),
            None => _ = why.insert(format!("Go has no: {}", about(x))),
        }
    }
    for x in of_go {
        if !mine.contains(&x["title"]) {
            why.insert(format!("only Go has: {}", about(x)));
        }
    }
    if why.is_empty() {
        why.insert(match mine.len() == theirs.len() {
            true => "another order".to_string(),
            false => "another number".to_string(),
        });
    }
    why
}

impl Names {
    /// An action as the export writes it.
    fn action(&self, x: &Value) -> Value {
        let mut edits: Vec<Value> = Vec::new();
        for (uri, of) in changes(x) {
            let file = self.file(uri);
            if x["edit"]["changes"].is_null() {
                edits.push(json!([file]));
            }
            let text = self.text(&file);
            let mut of = of;
            of.sort_by_key(|x| position(&x["range"]["start"]));
            edits.extend(of.into_iter().map(|x| {
                let at = text.written(&x["range"]);
                let at = match file == self.document {
                    true => at,
                    false => format!("{file}:{at}"),
                };
                json!([at, x["newText"]])
            }));
        }
        let mut out = json!({"title": x["title"], "kind": x["kind"], "edits": edits});
        if x["isPreferred"] == json!(true) {
            out["preferred"] = json!(true);
        }
        out
    }
}

/// The edits of an action, by their file. One that makes a file edits it alone.
fn changes(action: &Value) -> Vec<(&String, Vec<&Value>)> {
    fn all(x: &Value) -> Vec<&Value> {
        x.as_array().into_iter().flatten().collect()
    }
    let edit = &action["edit"];
    if let Some(files) = edit["changes"].as_object() {
        let mut files: Vec<_> = files.iter().map(|x| (x.0, all(x.1))).collect();
        files.sort_by_key(|x| x.0);
        return files;
    }
    let made = &edit["documentChanges"][1];
    match &made["textDocument"]["uri"] {
        Value::String(uri) => vec![(uri, all(&made["edits"]))],
        _ => Vec::new(),
    }
}

/// Tries the actions of one document.
struct Applied<'c> {
    names: &'c Names,
    library: &'c Arc<Library>,
    document: PathBuf,
}

type Texts = HashMap<PathBuf, String>;

impl Applied<'_> {
    fn text(&self, edited: &Texts, path: &Path) -> std::io::Result<String> {
        if let Some(text) = edited.get(path) {
            return Ok(text.clone());
        }
        let open = path.strip_prefix(&self.names.root).ok();
        let open = open.and_then(|x| self.names.open.get(x.to_str()?));
        match open {
            Some(text) => Ok(text.clone()),
            None => std::fs::read_to_string(path),
        }
    }

    /// What the document's diagnostics say, once `edited` is what it says.
    fn said(&self, edited: &Texts) -> Vec<String> {
        let reading = Reading {
            settings: Settings {
                is_strict: false,
                ..Settings::of_command(locale_data)
            },
            bound: Some(&self.names.root),
            text: &|path| self.text(edited, path),
            takes_broken: true,
            kept: None,
        };
        let entry = std::slice::from_ref(&self.document);
        let stop: nomi_check::source::Stop = Arc::new(|| false);
        let Ok(view) = View::check(self.library, entry, &reading, None, &stop) else {
            return vec!["no program".into()];
        };
        let shown = Shown {
            view: &view,
            takes_related: true,
            said: None,
        };
        let Some(file) = view.file(&self.document) else {
            return Vec::new();
        };
        let all = shown.of(file, None).into_iter();
        all.map(|x| x["message"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// Whether `text` is one that the file at `path` can have.
    fn reads(&self, path: &Path, text: &str) -> bool {
        let settings = Settings::of_command(locale_data);
        match Kind::of(path) {
            Kind::Source => parse(text).errors.is_empty(),
            Kind::Package => Manifest::parse(path, text, &settings).is_ok(),
            Kind::Workspace => Workspace::problem(path, text, &settings).is_none(),
            Kind::Other => Catalog::read(text).problems().is_empty(),
        }
    }

    /// What is wrong with the text that `action` leaves, or "".
    fn wrong(&self, action: &Value, before: &mut HashMap<PathBuf, Vec<String>>) -> String {
        let mut edited = Texts::new();
        let makes = action["edit"]["changes"].is_null();
        for (uri, edits) in changes(action) {
            let Some(path) = uri::path(uri) else {
                return "an edit of a file that is no file's".into();
            };
            let text = match self.text(&Texts::new(), &path) {
                Ok(_) if makes => return "a file made that is there".into(),
                Ok(text) => text,
                Err(_) if makes => String::new(),
                Err(_) => return "an edit of a file that is not there".into(),
            };
            let lines = Lines::new(&text);
            let place = |x: &Value| lines.offset(lines.pos(position(x)));
            let edits = edits.into_iter();
            let mut edits: Vec<_> = edits
                .map(|x| {
                    (
                        place(&x["range"]["start"]),
                        place(&x["range"]["end"]),
                        &x["newText"],
                    )
                })
                .collect();
            edits.sort_by_key(|x| (x.0, x.1));
            if edits.windows(2).any(|x| x[0].1 > x[1].0) {
                return format!("edits over each other: {}", about(action));
            }
            let mut new = text.clone();
            for (start, end, with) in edits.into_iter().rev() {
                new.replace_range(start..end, with.as_str().unwrap_or_default());
            }
            if self.reads(&path, &text) && !self.reads(&path, &new) {
                return format!("a text that does not parse: {}", about(action));
            }
            edited.insert(path, new);
        }
        let shown = action["diagnostics"].as_array().into_iter().flatten();
        let shown: Vec<&str> = { shown }.filter_map(|x| x["message"].as_str()).collect();
        if shown.is_empty() {
            return String::new();
        }
        let head = |x: &str| x.split('\n').next().unwrap_or_default().to_string();
        let before = before.entry(self.document.clone());
        let before = before.or_insert_with(|| self.said(&Texts::new()));
        let after = self.said(&edited);
        let count = |all: &[String], of: &str| all.iter().filter(|x| head(x) == head(of)).count();
        let stays = shown
            .iter()
            .any(|x| count(&after, x) >= count(before, x).max(1));
        match stays {
            true => format!("the diagnostic is there still: {}", about(action)),
            false => String::new(),
        }
    }
}
