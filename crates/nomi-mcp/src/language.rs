//! The tools that ask what an editor asks, of a language server in this
//! process.
//!
//! A file that a tool names is opened in the server from the disk. Before each
//! question the server is told what changed on the disk since the last one, as
//! an editor tells it: the text of each open file, and which others of the
//! files that the answer is read from are another than they were
//! ([`Language::look`]). So an answer is of the disk as it is at the question.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use nomi_compile::command::files::of_a_program;
use nomi_compile::command::watch::{stamps, Stamps};
use nomi_lsp::index;
use nomi_lsp::library::Library;
use nomi_lsp::position::{Lines, Position};
use nomi_lsp::rpc::{notification, request};
use nomi_lsp::uri;
use nomi_project::files::{self, slashed};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::arguments::Arguments;
use crate::server::Server;

/// How long an answer waits for the check of a program. An editor asks again
/// when it gets nothing, and a model does not, so this is long.
const WAIT: Duration = Duration::from_secs(600);

/// The question whose answer is read from every file of the project.
const REFERENCES: &str = "textDocument/references";

pub struct Language {
    server: nomi_lsp::server::Server,
    from: Receiver<Value>,
    /// The text of each file that is open, by its URI.
    open: HashMap<String, String>,
    /// The other files that an answer was read from, as they were then.
    seen: Stamps,
    asked: u64,
}

impl Language {
    fn start(library: Arc<Library>, root: &Path) -> Language {
        let (to, from) = channel();
        let mut server = nomi_lsp::server::Server::new(library, to);
        server.wait = WAIT;
        let mut language = Language {
            server,
            from,
            open: HashMap::new(),
            seen: Stamps::new(),
            asked: 0,
        };
        let params = json!({"rootUri": uri::of(root), "capabilities": {}});
        // It is new, so it takes the request.
        _ = language.ask("initialize", params);
        language.tell("initialized", json!({}));
        language
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.server.handle(notification(method, params));
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.asked += 1;
        let id = format!("mcp-{}", self.asked);
        self.server.handle(request(&id, method, params));
        loop {
            let ended = "the language server ended";
            let mut said = self.from.recv().map_err(|_| ended.to_string())?;
            // What it publishes and asks of an editor is for no tool.
            if said["id"] != id.as_str() || said.get("method").is_some() {
                continue;
            }
            return match said["error"]["message"].as_str() {
                Some(why) => Err(why.to_string()),
                None => Ok(said["result"].take()),
            };
        }
    }

    /// Tells the language server how the disk is now, before a question whose
    /// answer is read from `files` and the ones that are open. A file that it
    /// was told nothing of is new, since the server may have read it before.
    fn look(&mut self, files: Vec<PathBuf>) {
        let open: Vec<String> = self.open.keys().cloned().collect();
        for uri in open {
            let text = uri::path(&uri).and_then(|x| fs::read_to_string(x).ok());
            if let Some(text) = text {
                self.sync(&uri, &text);
                continue;
            }
            self.open.remove(&uri);
            let document = json!({"uri": uri});
            self.tell("textDocument/didClose", json!({"textDocument": document}));
        }
        let files = files.into_iter().chain(self.seen.keys().cloned());
        let files = files.filter(|x| !self.open.contains_key(&uri::of(x)));
        let now = stamps(files.collect());
        let changes = now.iter().filter_map(|(file, stamp)| {
            let before = self.seen.get(file);
            // The kinds of a change that the protocol has.
            let kind = match (before, stamp) {
                (Some(before), _) if before == stamp => return None,
                (_, None) => 3,
                (Some(Some(_)), Some(_)) => 2,
                (_, Some(_)) => 1,
            };
            Some(json!({"uri": uri::of(file), "type": kind}))
        });
        let changes: Vec<Value> = changes.collect();
        self.seen = now;
        if !changes.is_empty() {
            let params = json!({"changes": changes});
            self.tell("workspace/didChangeWatchedFiles", params);
        }
    }

    /// Gives the language server the text of a file, which is open from then on.
    fn sync(&mut self, uri: &str, text: &str) {
        let before = self.open.insert(uri.to_string(), text.to_string());
        match before {
            None => {
                let document =
                    json!({"uri": uri, "languageId": "nomi", "version": 1, "text": text});
                self.tell("textDocument/didOpen", json!({"textDocument": document}));
            }
            Some(before) if before != text => {
                let document = json!({"uri": uri});
                let changes = json!([{"text": text}]);
                let params = json!({"textDocument": document, "contentChanges": changes});
                self.tell("textDocument/didChange", params);
            }
            Some(_) => {}
        }
    }
}

impl Server {
    /// The path that a client means by `path`.
    pub fn path(&self, path: &str) -> PathBuf {
        match Path::new(path).is_absolute() {
            true => PathBuf::from(path),
            false => files::joined(&self.options.root, path),
        }
    }

    /// The file that a client names, and what is in it.
    pub fn read(&self, path: &str) -> Result<(PathBuf, Vec<u8>), String> {
        let path = self.path(path);
        let text = fs::read(&path).map_err(|why| {
            let did = if path.is_dir() { "read" } else { "open" };
            format!("{did} {}: {}", slashed(&path), nomi_host::words(&why))
        })?;
        Ok((path, text))
    }

    /// What the language server answers `method` at the place that is given.
    fn at(&self, given: &Arguments, method: &str) -> Result<Value, String> {
        let file = given.text("file")?.unwrap_or_default();
        let (line, col) = (given.number("line")?, given.number("col")?);
        if file.is_empty() {
            return Err("a file is needed".to_string());
        }
        let library = self.library();
        let (path, text) = self.read(&file)?;
        let text = String::from_utf8(text);
        let text = text.map_err(|_| format!("{} is not UTF-8", slashed(&path)))?;
        let uri = uri::of(&path);
        let mut held = self.language.lock().unwrap_or_else(PoisonError::into_inner);
        let start = || Language::start(library.clone(), &self.options.root);
        let language = held.get_or_insert_with(start);
        let mut files = of_a_program(&path);
        if method == REFERENCES {
            let root = files::root_of(&path, Some(&self.options.root));
            files.extend(index::files(&root));
        }
        language.look(files);
        language.sync(&uri, &text);
        let place = Lines::new(&text).position(place(&text, line, col)?);
        let params = json!({
            "textDocument": {"uri": uri},
            "position": {"line": place.line, "character": place.character},
            // Only a request for references reads it.
            "context": {"includeDeclaration": true},
        });
        language.ask(method, params)
    }
}

/// The place `line` and `col`, when `text` has it.
fn place(text: &str, line: i64, col: i64) -> Result<Pos, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let at = usize::try_from(line).ok().and_then(|x| x.checked_sub(1));
    let Some(own) = at.and_then(|x| lines.get(x)) else {
        let count = lines.len();
        return Err(format!(
            "line {line} is outside the file, which has {count} lines"
        ));
    };
    let count = own.len();
    if col < 1 || col > count as i64 + 1 {
        return Err(format!(
            "column {col} is outside line {line}, which has {count} bytes"
        ));
    }
    Ok(Pos::new(line as u32, col as u32))
}

pub fn type_at(server: &Server, given: &Arguments) -> Result<Value, String> {
    let hover = server.at(given, "textDocument/hover")?;
    let text = hover["contents"]["value"].as_str().unwrap_or_default();
    Ok(json!({"found": !hover.is_null(), "text": text}))
}

pub fn definition(server: &Server, given: &Arguments) -> Result<Value, String> {
    locations(server.at(given, "textDocument/definition")?)
}

pub fn references(server: &Server, given: &Arguments) -> Result<Value, String> {
    locations(server.at(given, REFERENCES)?)
}

/// The spans of the protocol's `found`, which is one, a list or nothing, with
/// each column in bytes.
fn locations(found: Value) -> Result<Value, String> {
    let found = match found {
        Value::Null => return Ok(json!({"locations": null})),
        Value::Array(all) => all,
        one => vec![one],
    };
    let mut texts: HashMap<PathBuf, String> = HashMap::new();
    let spans = found.iter().filter_map(|x| {
        let path = uri::path(x["uri"].as_str()?)?;
        let read = |x: &PathBuf| fs::read(x).unwrap_or_default();
        let text = texts.entry(path.clone());
        let text = text.or_insert_with_key(|x| String::from_utf8_lossy(&read(x)).into_owned());
        let lines = Lines::new(text);
        let pos = |end: &str| {
            let end = &x["range"][end];
            let part = |name: &str| end[name].as_u64().map(|x| x as u32);
            let (line, character) = (part("line")?, part("character")?);
            Some(lines.pos(Position { line, character }))
        };
        let (start, end) = (pos("start")?, pos("end")?);
        Some(json!({
            "file": slashed(&path),
            "line": start.line,
            "col": start.col,
            "end_line": end.line,
            "end_col": end.col,
        }))
    });
    Ok(json!({"locations": spans.collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_in_the_text() {
        let text = "ab\né\n";
        assert_eq!(place(text, 1, 3), Ok(Pos::new(1, 3)));
        assert_eq!(place(text, 3, 1), Ok(Pos::new(3, 1)));
        for (line, col, want) in [
            (0, 1, "line 0 is outside the file, which has 3 lines"),
            (4, 1, "line 4 is outside the file, which has 3 lines"),
            (2, 4, "column 4 is outside line 2, which has 2 bytes"),
            (1, 0, "column 0 is outside line 1, which has 2 bytes"),
        ] {
            assert_eq!(place(text, line, col), Err(want.to_string()));
        }
    }
}
