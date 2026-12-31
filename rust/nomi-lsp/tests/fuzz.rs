//! The server under edits. There are four targets:
//!
//! * `FuzzLSPSurvivesEdits`: a server takes the edits of one file and has an
//!   answer to each request, whatever the text is by then. Nothing panics;
//! * `FuzzIncrementalMatchesFull`: after each edit of a file of a project, the
//!   server says of every file what one that starts then says, and answers as
//!   that does. What it keeps of the check before is the trees of the files
//!   that did not change, the last programs and what was published;
//! * `FuzzOpenFromRecordMatchesFull`: it does so too when it has the project's
//!   program and one file changes, on the disk or in the editor, before the
//!   others are opened;
//! * `FuzzCheckFromInterfacesMatchesFull`: the check of a file with the bodies
//!   of no other, which is published first, says nothing that the check of the
//!   whole program does not say. Go checks a file against the stored interfaces
//!   of the others. Here nothing is stored, and this is the check that reads
//!   what the others declare alone.
//!
//! The first edits the repository's programs and the generator's, and the
//! others the repository's projects.
//!
//! ```text
//! NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-lsp --test fuzz -- --nocapture
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use nomi_check::source::Stop;
use nomi_compile::load::Reading;
use nomi_compile::std::locale_data;
use nomi_lsp::diagnostics::Shown;
use nomi_lsp::library::Library;
use nomi_lsp::position::Lines;
use nomi_lsp::rpc::{self, Error};
use nomi_lsp::server::Server;
use nomi_lsp::uri;
use nomi_lsp::view::View;
use nomi_project::Settings;
use serde_json::{json, Value};

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::mutate::mutated;
use fuzz::programs::program;
use fuzz::projects::{edited, of_text, place, steps, Edited};
use fuzz::random::Random;
use fuzz::seeds::ALL;
use fuzz::{generate, replay, Files, Held};

/// How long an answer may take. Only a server that says nothing takes it.
const LIMIT: Duration = Duration::from_secs(120);

/// The codes of what is wrong in the server or in the compiler, and not in the
/// document.
const OWN_ERRORS: &[&str] = &["internal-compiler-error", "internal-language-server-error"];

static LIBRARY: LazyLock<Arc<Library>> = LazyLock::new(|| Arc::new(Library::load()));

/// The requests about a place in a document.
const AT_A_PLACE: &[&str] = &[
    "textDocument/hover",
    "textDocument/definition",
    "textDocument/typeDefinition",
    "textDocument/implementation",
    "textDocument/documentHighlight",
    "textDocument/prepareRename",
    "textDocument/signatureHelp",
    "textDocument/references",
    "textDocument/rename",
    "textDocument/prepareCallHierarchy",
    "textDocument/completion",
    "textDocument/codeAction",
];

/// Those about a document.
const OF_A_DOCUMENT: &[&str] = &[
    "textDocument/documentSymbol",
    "textDocument/semanticTokens/full",
    "textDocument/formatting",
    "textDocument/inlayHint",
    "textDocument/codeLens",
    "textDocument/documentLink",
    "textDocument/codeAction",
];

/// A server, and the editor that it is for.
struct Editor {
    server: Server,
    messages: Receiver<Value>,
    /// The open documents by their path, in the order they were opened.
    open: Vec<(PathBuf, String)>,
    /// What was published last of each file, when that is something.
    shown: BTreeMap<String, Value>,
}

impl Editor {
    fn new(folder: &Path) -> Editor {
        let (out, messages) = channel();
        let mut server = Server::new(LIBRARY.clone(), out);
        server.wait = LIMIT;
        let publish = json!({"publishDiagnostics": {"relatedInformation": true}});
        let params = json!({
            "rootUri": uri::of(folder),
            "capabilities": {"textDocument": publish},
        });
        server.handle(rpc::request("start", "initialize", params));
        server.handle(rpc::notification("initialized", json!({})));
        Editor {
            server,
            messages,
            open: Vec::new(),
            shown: BTreeMap::new(),
        }
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.server.handle(rpc::notification(method, params));
    }

    /// Gives the document at `path` a text, and opens it when it is closed.
    fn write(&mut self, path: &Path, text: &str) {
        let uri = uri::of(path);
        match self.open.iter_mut().find(|x| x.0 == path) {
            Some(open) => {
                open.1 = text.to_string();
                let params = json!({
                    "textDocument": {"uri": uri, "version": 2},
                    "contentChanges": [{"text": text}],
                });
                self.tell("textDocument/didChange", params);
            }
            None => {
                self.open.push((path.to_path_buf(), text.to_string()));
                let document =
                    json!({"uri": uri, "languageId": "nomi", "version": 1, "text": text});
                self.tell("textDocument/didOpen", json!({"textDocument": document}));
            }
        }
    }

    fn text(&self, path: &Path) -> &str {
        let open = self.open.iter().find(|x| x.0 == path);
        open.map_or("", |x| &x.1)
    }

    /// Says that something else wrote the file at `path`.
    fn on_disk(&mut self, path: &Path) {
        let change = json!({"uri": uri::of(path), "type": 2});
        self.tell(
            "workspace/didChangeWatchedFiles",
            json!({"changes": [change]}),
        );
    }

    /// Reads a message that is no answer.
    fn take(&mut self, mut message: Value) -> Result<(), String> {
        if message["method"] != "textDocument/publishDiagnostics" {
            return Ok(());
        }
        let uri = message["params"]["uri"].as_str().unwrap_or_default();
        let (uri, found) = (uri.to_string(), message["params"]["diagnostics"].take());
        let all = found.as_array().into_iter().flatten();
        let codes = all.map(|x| (x["code"].as_str().unwrap_or_default(), &x["message"]));
        if let Some((_, why)) = { codes }.find(|x| OWN_ERRORS.contains(&x.0)) {
            return Err(format!("{uri}: {why}"));
        }
        match found == json!([]) {
            true => _ = self.shown.remove(&uri),
            false => _ = self.shown.insert(uri, found),
        }
        Ok(())
    }

    /// The answer to a request, or the code of the error that it is.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.server.handle(rpc::request("asked", method, params));
        loop {
            let message = self.messages.recv_timeout(LIMIT);
            let mut message = message.map_err(|_| format!("{method} has no answer"))?;
            if message["id"] != "asked" {
                self.take(message)?;
                continue;
            }
            return match &message["error"] {
                Value::Null => Ok(message["result"].take()),
                x if x["code"] == Error::INTERNAL => Err(format!("{method}: {}", x["message"])),
                x => Ok(x["code"].clone()),
            };
        }
    }

    /// Waits until the server has nothing to do.
    fn rest(&mut self) -> Result<(), String> {
        // Its answer comes once the files of the folder are read.
        self.ask("workspace/symbol", json!({"query": ""}))?;
        if !self.server.rest() {
            return Err("the server comes to no rest".into());
        }
        while let Ok(message) = self.messages.try_recv() {
            self.take(message)?;
        }
        Ok(())
    }

    /// Asks `method` about the document at `path`, and about the byte `at` when
    /// the method is of a place.
    fn ask_of(&mut self, method: &str, path: &Path, at: Option<usize>) -> Result<Value, String> {
        let text = self.text(path);
        let lines = Lines::new(text);
        let place = |at: usize| {
            let at = lines.position(lines.at(at));
            json!({"line": at.line, "character": at.character})
        };
        let (start, end) = (at.unwrap_or(0), at.unwrap_or(text.len()));
        let mut params = json!({
            "textDocument": {"uri": uri::of(path)},
            "range": {"start": place(start), "end": place(end)},
            "options": {"tabSize": 4, "insertSpaces": true},
            "context": {"diagnostics": [], "includeDeclaration": true},
            "newName": "renamed",
        });
        if let Some(at) = at {
            params["position"] = place(at);
        }
        self.ask(method, params)
    }

    /// Every answer about the document at `path` and the place `at` in it, each
    /// with what was asked.
    fn answers(&mut self, path: &Path, at: usize) -> Result<Vec<(String, Value)>, String> {
        let mut out = Vec::new();
        for (methods, at) in [(AT_A_PLACE, Some(at)), (OF_A_DOCUMENT, None)] {
            for method in methods {
                let mut answer = self.ask_of(method, path, at)?;
                let more: &[&str] = match *method {
                    "textDocument/prepareCallHierarchy" => {
                        &["callHierarchy/incomingCalls", "callHierarchy/outgoingCalls"]
                    }
                    _ => &[],
                };
                for more in more.iter().filter(|_| answer[0].is_object()) {
                    let answer = self.ask(more, json!({"item": answer[0]}))?;
                    out.push((more.to_string(), answer));
                }
                if *method == "textDocument/completion" {
                    let items = answer["items"].as_array_mut().into_iter().flatten();
                    let mut items: Vec<&mut Value> = items.collect();
                    if let Some(first) = items.first() {
                        let mut answer = self.ask("completionItem/resolve", (*first).clone())?;
                        answer["data"].take();
                        out.push(("completionItem/resolve".into(), answer));
                    }
                    // Which list of the server's an item is from.
                    for item in &mut items {
                        item["data"].take();
                    }
                }
                out.push((format!("{method} at {at:?}"), answer));
            }
        }
        Ok(out)
    }

    /// What an editor asks at each key.
    fn key(&mut self, path: &Path, at: usize) -> Result<(), String> {
        for method in ["textDocument/completion", "textDocument/signatureHelp"] {
            self.ask_of(method, path, Some(at))?;
        }
        Ok(())
    }

    /// How this server, which has seen every edit, and one of the same `folder`
    /// that starts now differ in what they say of its files, and in what they
    /// answer about the document at `path` and the place `at` in it.
    fn is_fresh(&mut self, folder: &Path, path: &Path, at: usize) -> Result<(), String> {
        self.rest()?;
        let mut fresh = Editor::new(folder);
        for (path, text) in &self.open {
            fresh.write(path, text);
        }
        fresh.rest()?;
        let differs = |what: &str, own: &Value, new: &Value| {
            format!(
                "{what}: after the edits it is\n{own:#}\nand of a server that starts now\n{new:#}"
            )
        };
        let files: BTreeSet<&String> = self.shown.keys().chain(fresh.shown.keys()).collect();
        for file in files {
            let of = |x: &Editor| x.shown.get(file).cloned().unwrap_or(json!([]));
            let (own, new) = (of(self), of(&fresh));
            if own != new {
                return Err(differs(&format!("what is wrong in {file}"), &own, &new));
            }
        }
        let own = self.answers(path, at)?;
        for ((what, own), (_, new)) in own.iter().zip(fresh.answers(path, at)?) {
            if *own != new {
                return Err(differs(what, own, &new));
            }
        }
        Ok(())
    }
}

/// The edits of one text, with what an editor asks as they are made. The last
/// of them is the text again.
fn survives(dir: &Path, text: &[u8]) -> Held {
    let (Some(files), Ok(_)) = (Files::of(text), std::str::from_utf8(text)) else {
        return Ok("no input");
    };
    let entry = files.write(dir);
    let text = String::from_utf8_lossy(&files.0[0].1).into_owned();
    let mut random = of_text(&text);
    let mut editor = Editor::new(dir);
    for (what, text) in steps(&text, &mut random) {
        let after = |why| format!("{what}: {why}\nthe text then:\n{}", fuzz::numbered(&text));
        editor.write(&entry, &text);
        let at = place(&text, &mut random);
        editor.key(&entry, at).map_err(after)?;
        editor.answers(&entry, at).map_err(after)?;
    }
    editor.write(&entry, &text);
    let at = place(&text, &mut random);
    editor.is_fresh(dir, &entry, at)?;
    Ok(match editor.shown.contains_key(&uri::of(&entry)) {
        true => "something is wrong",
        false => "nothing is wrong",
    })
}

/// The class of a project that the texts of `edited` were tried in.
fn class(is_clean: bool) -> &'static str {
    match is_clean {
        true => "clean after an edit",
        false => "wrong after each edit",
    }
}

/// The edits of a file of a project, of which the entry is open too.
fn follows(dir: &Path, edited: &Edited) -> Held {
    let entry = edited.project.files.write(dir);
    let path = dir.join(&edited.file);
    let mut editor = Editor::new(dir);
    let first = edited.project.text(&edited.file).to_string();
    editor.write(&entry, edited.project.text(&edited.project.files.0[0].0));
    editor.write(&path, &first);
    editor.is_fresh(dir, &path, 0)?;
    let mut random = of_text(&edited.text);
    let mut is_clean = false;
    for (what, text) in edited.texts() {
        editor.write(&path, &text);
        let at = place(&text, &mut random);
        let held = editor.is_fresh(dir, &path, at);
        held.map_err(|why| format!("{what}: {why}\nthe text then:\n{}", fuzz::numbered(&text)))?;
        is_clean |= text != first && editor.shown.is_empty();
    }
    Ok(class(is_clean))
}

/// An edit of a project whose program the server has, and then the rest of its
/// files opened. What is written to the disk is held before that, since a file
/// that opens has its text with it.
fn opens(dir: &Path, edited: &Edited) -> Held {
    let entry = edited.project.files.write(dir);
    let path = dir.join(&edited.file);
    let mut editor = Editor::new(dir);
    editor.write(&entry, edited.project.text(&edited.project.files.0[0].0));
    editor.rest()?;
    match edited.on_disk {
        // What an editor has open is its own.
        Some(true) => {
            std::fs::write(&path, &edited.text).map_err(|x| x.to_string())?;
            editor.on_disk(&path);
        }
        _ => editor.write(&path, &edited.text),
    }
    let held = editor.is_fresh(dir, &entry, 0);
    held.map_err(|why| format!("before the others open: {why}"))?;
    for (name, _) in edited.project.files.0.iter().skip(1) {
        let path = dir.join(name);
        if name.ends_with(".nomi") && editor.text(&path).is_empty() {
            let text = std::fs::read_to_string(&path).map_err(|x| x.to_string())?;
            editor.write(&path, &text);
        }
    }
    let at = place(editor.text(&path), &mut of_text(&edited.text));
    editor.is_fresh(dir, &path, at)?;
    Ok(class(editor.shown.is_empty()))
}

/// The program that starts in `entry`, with `text` in the file at `edited`, and
/// with the bodies of that file alone when `is_alone`.
fn checked(
    entry: &Path,
    (edited, text): (&Path, &str),
    is_alone: bool,
    kept: Option<&View>,
) -> Option<View> {
    let reading = Reading {
        settings: Settings::of_command(locale_data),
        bound: None,
        text: &|path| match path == edited {
            true => Ok(text.to_string()),
            false => std::fs::read_to_string(path),
        },
        takes_broken: true,
        kept: kept.map(|x| &x.sources),
    };
    let never: Stop = Arc::new(|| false);
    let only = is_alone.then_some(edited);
    View::check(&LIBRARY, &[entry.to_path_buf()], &reading, only, &never).ok()
}

/// Each text of a file, checked with the bodies of no other file and the trees
/// of the check before, as the server does it.
fn says_no_more(dir: &Path, edited: &Edited) -> Held {
    let entry = edited.project.files.write(dir);
    let path = dir.join(&edited.file);
    let said = |view: &View, said: Option<&[Value]>| {
        let shown = Shown {
            view,
            takes_related: true,
            said,
        };
        let file = view.file(&path);
        file.map_or(Vec::new(), |x| shown.of(x, None))
    };
    let first = edited.project.text(&edited.file);
    let Some(mut before) = checked(&entry, (&path, first), false, None) else {
        return Ok("no program");
    };
    if before.file(&path).is_none() {
        return Ok("the program does not reach the file");
    }
    let mut is_clean = false;
    for (what, text) in edited.texts() {
        let early = checked(&entry, (&path, &text), true, Some(&before));
        let whole = checked(&entry, (&path, &text), false, None);
        let (Some(early), Some(whole)) = (early, whole) else {
            return Err(format!("{what}: the program is not read"));
        };
        let (early, all) = (said(&early, Some(&[])), said(&whole, None));
        if let Some(more) = early.iter().find(|x| !all.contains(x)) {
            let text = fuzz::numbered(&text);
            return Err(format!(
                "{what}: the check of the file alone says\n{more:#}\nand that of the program none of it, but\n{all:#?}\nthe text then:\n{text}"
            ));
        }
        is_clean |= text != first && all.is_empty();
        before = whole;
    }
    Ok(class(is_clean))
}

#[test]
fn the_server_survives_the_edits_of_the_saved_inputs() {
    let target = "FuzzLSPSurvivesEdits";
    let tally = replay(target, |dir, text: &Vec<u8>| survives(dir, text));
    assert!(tally.contains_key("something is wrong"));
}

#[test]
fn the_server_survives_new_edits() {
    let made = |n: u64| match n % 4 {
        0 => program(n),
        1 => mutated(n),
        _ => ALL[(n as usize * 97) % ALL.len()].clone(),
    };
    generate("FuzzLSPSurvivesEdits", made, |dir, text| {
        survives(dir, text)
    });
}

#[test]
fn the_saved_edits_leave_what_a_new_server_has() {
    let tally = replay("FuzzIncrementalMatchesFull", follows);
    assert!(tally.contains_key("clean after an edit"));
}

#[test]
fn new_edits_leave_what_a_new_server_has() {
    generate("FuzzIncrementalMatchesFull", edited, follows);
}

#[test]
fn a_saved_change_before_the_files_open_is_seen() {
    replay("FuzzOpenFromRecordMatchesFull", opens);
}

#[test]
fn a_new_change_before_the_files_open_is_seen() {
    let made = |n: u64| {
        let mut input = edited(n);
        input.text.on_disk = Some(Random::new(!n).chance(0.5));
        input
    };
    generate("FuzzOpenFromRecordMatchesFull", made, opens);
}

#[test]
fn an_early_check_of_the_saved_edits_makes_nothing_up() {
    let tally = replay("FuzzCheckFromInterfacesMatchesFull", says_no_more);
    assert!(tally.contains_key("clean after an edit"));
}

#[test]
fn an_early_check_of_new_edits_makes_nothing_up() {
    generate("FuzzCheckFromInterfacesMatchesFull", edited, says_no_more);
}
