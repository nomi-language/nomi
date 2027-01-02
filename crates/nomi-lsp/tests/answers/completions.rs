//! A completion, and the documentation of an item.

use nomi_project::files::slashed;
use serde_json::{json, Map, Value};

use crate::{Client, Failed, Names};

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
        Some(text.replace(&format!("{}/", slashed(&self.root)), ""))
    }
}
