//! What the server says that it has, and what it holds to whatever the client
//! does.

use super::*;

/// Every request about a document or a place in one.
pub const REQUESTS: &[&str] = &[
    "textDocument/documentSymbol",
    "textDocument/codeLens",
    "textDocument/documentLink",
    "textDocument/formatting",
    "textDocument/hover",
    "textDocument/completion",
    "textDocument/signatureHelp",
    "textDocument/definition",
    "textDocument/typeDefinition",
    "textDocument/implementation",
    "textDocument/references",
    "textDocument/documentHighlight",
    "textDocument/prepareRename",
    "textDocument/rename",
    "textDocument/prepareCallHierarchy",
    "textDocument/semanticTokens/full",
    "textDocument/inlayHint",
    "textDocument/inlineValue",
    "textDocument/codeAction",
];

/// The others, which are about what an answer had or about the folder.
const OTHERS: &[&str] = &[
    "completionItem/resolve",
    "callHierarchy/incomingCalls",
    "callHierarchy/outgoingCalls",
    "workspace/symbol",
    "workspace/willRenameFiles",
];

/// What each request reads its own from.
pub fn params(uri: &str, (line, character): (u32, u32)) -> Value {
    let place = json!({"line": line, "character": character});
    let range = json!({"start": {"line": 0, "character": 0}, "end": place});
    json!({
        "textDocument": {"uri": uri},
        "position": place,
        "range": range,
        "context": {
            "diagnostics": [],
            "includeDeclaration": true,
            "triggerKind": 1,
            "isRetrigger": false,
            "frameId": 1,
            "stoppedLocation": range,
        },
        "newName": "renamed",
        "options": {"tabSize": 4, "insertSpaces": true},
        "item": {"uri": uri, "name": "x", "kind": 12, "range": range, "selectionRange": range},
        "label": "x",
        "query": "",
        "files": [],
    })
}

/// The capability that each request is asked under, and no other.
#[test]
fn every_request_that_is_offered_is_answered() {
    let main = format!("import std::io\n{MAIN}");
    let folder = Folder::new("every", &[("main.nomi", &main), ("shapes.nomi", SHAPES)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::start();
    let params_of = json!({"rootUri": uri::of(&folder.0), "capabilities": {}});
    let offered = session.ask("initialize", params_of).unwrap();
    let offered = &offered["capabilities"];
    session.tell("initialized", json!({}));

    // The files that a client says are changed on the disk.
    let watch = session.next(|x| x["method"] == "client/registerCapability");
    let watch = &watch["params"]["registrations"][0];
    assert_eq!(watch["method"], "workspace/didChangeWatchedFiles");
    let globs = watch["registerOptions"]["watchers"].as_array().unwrap();
    let globs: Vec<&str> = { globs.iter() }
        .map(|x| x["globPattern"].as_str().unwrap())
        .collect();
    assert_eq!(globs, ["**/*.nomi", "**/*.toml", "**/nomi.lock"]);

    let of = |x: &&str| {
        let name = x.trim_start_matches("textDocument/");
        let name = match name.trim_end_matches("/full") {
            "formatting" => "documentFormatting",
            "prepareRename" => "rename",
            "prepareCallHierarchy" => "callHierarchy",
            name => name,
        };
        format!("{name}Provider")
    };
    let mut has: Vec<String> = REQUESTS.iter().map(of).collect();
    has.push("workspaceSymbolProvider".into());
    has.sort();
    has.dedup();
    let said = offered.as_object().unwrap().keys();
    let mut said: Vec<&String> = said.filter(|x| x.ends_with("Provider")).collect();
    said.sort();
    assert_eq!(said, has.iter().collect::<Vec<_>>());
    assert_eq!(offered["renameProvider"]["prepareProvider"], true);
    assert_eq!(offered["completionProvider"]["resolveProvider"], true);
    let triggers = &offered["completionProvider"]["triggerCharacters"];
    assert!(
        triggers.as_array().unwrap().contains(&json!(".")),
        "{triggers}"
    );
    let renamed = &offered["workspace"]["fileOperations"]["willRename"]["filters"];
    assert!(!renamed.as_array().unwrap().is_empty());

    session.open(&uri, &main);
    for method in REQUESTS.iter().chain(OTHERS) {
        if let Err(why) = session.ask(method, params(&uri, (0, 0))) {
            let is_wrong = [-32603, -32602, -32601].map(|x| why["code"] == x);
            assert_eq!(is_wrong, [false; 3], "{method}: {why}");
        }
    }
    assert_eq!(
        code(session.ask("textDocument/nothing", json!({}))),
        Some(-32601)
    );
}

/// A client that reads nothing for a while. The server takes all that it says,
/// and has written the answers when the client reads again.
#[test]
fn a_client_that_stops_reading() {
    let line = "    undefined_name\n".repeat(400);
    let wrong = format!("fn main()\n{line}end\n");
    let folder = Folder::new("silent", &[("main.nomi", &wrong)]);
    let uri = folder.uri("main.nomi");
    let (reads, silence) = channel();
    let none: [(&str, &str); 0] = [];
    let mut session = Session::started(none, Some(silence));
    let params_of = json!({"rootUri": uri::of(&folder.0), "capabilities": {}});
    let first = session.start_asking("initialize", params_of);
    session.tell("initialized", json!({}));
    session.open(&uri, &wrong);
    // More than what the pipe and its buffers have room for, each way.
    let asked: Vec<Value> = (0..200)
        .map(|n| {
            session.edit(&uri, &format!("{wrong}// {n}\n"));
            session.start_asking("textDocument/semanticTokens/full", params(&uri, (0, 0)))
        })
        .collect();
    session.close(&uri);
    let last = session.start_asking("workspace/symbol", json!({"query": "main"}));
    drop(reads);
    for id in [&first].into_iter().chain(&asked).chain([&last]) {
        if let Err(why) = session.answer(id) {
            assert_eq!(why["code"], -32801, "{why}");
        }
    }
    assert_eq!(session.ask("shutdown", Value::Null), Ok(Value::Null));
    assert_eq!(session.exit(), 0);
}

/// A request that is canceled while it waits for a check is answered with that.
#[test]
fn a_request_that_is_canceled() {
    let folder = Folder::new("canceled", &[("main.nomi", MAIN), ("shapes.nomi", SHAPES)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::here(&folder.0, LIMIT);
    session.open(&uri, MAIN);
    session.rest();
    // The check of an edit comes some time after it.
    session.edit(&uri, &format!("{MAIN}\n"));
    let hover = session.start_asking("textDocument/hover", params(&uri, (3, 5)));
    session.tell("$/cancelRequest", json!({"id": hover}));
    // It may be answered before the cancel is read.
    if let Err(why) = session.answer(&hover) {
        assert_eq!(why["code"], -32800, "{why}");
    }
    // One that is over, and one that never was.
    session.tell("$/cancelRequest", json!({"id": hover}));
    session.tell("$/cancelRequest", json!({"id": "none"}));
    let found = session.ask("textDocument/hover", params(&uri, (3, 5)));
    assert!(found.unwrap().to_string().contains("area"));
}

/// An error that names another place has it as a place for a client that shows
/// those, and in its message for any other.
#[test]
fn what_a_client_can_show() {
    let text = "fn count() -> Int\n    \"three\"\nend\n\nfn main()\n    _ = count()\nend\n";
    let folder = Folder::new("related", &[("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    for takes_related in [true, false] {
        let mut session = Session::start();
        let publish = json!({"publishDiagnostics": {"relatedInformation": takes_related}});
        let capabilities = json!({"textDocument": publish});
        let of = json!({"rootUri": uri::of(&folder.0), "capabilities": capabilities});
        session.ask("initialize", of).unwrap();
        session.tell("initialized", json!({}));
        session.open(&uri, text);
        session.published(&uri);
        let found = &session.last[&uri][0];
        let places = found["relatedInformation"].as_array().map_or(0, Vec::len);
        let message = found["message"].as_str().unwrap();
        assert_eq!(
            (places > 0, message.contains("note: ")),
            (takes_related, !takes_related),
            "{found}"
        );
    }
}

/// The range of each name of an outline holds the name and what is below it.
/// An editor refuses an outline where one does not.
#[test]
fn the_outlines_of_std() {
    fn holds(outer: &Value, inner: &Value) -> bool {
        let place = |x: &Value| (x["line"].as_u64(), x["character"].as_u64());
        place(&outer["start"]) <= place(&inner["start"])
            && place(&inner["end"]) <= place(&outer["end"])
    }
    fn look(path: &Path, all: &Value) -> usize {
        let one = |x: &Value| {
            assert!(holds(&x["range"], &x["selectionRange"]), "{path:?}: {x}");
            let below = x["children"].as_array().into_iter().flatten();
            for y in below {
                assert!(holds(&x["range"], &y["range"]), "{path:?}: {y} in {x}");
            }
            1 + look(path, &x["children"])
        };
        all.as_array().into_iter().flatten().map(one).sum()
    }
    let std = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let folder = Folder::new("outlines", &[]);
    let mut session = Session::here(&folder.0, LIMIT);
    let mut names = 0;
    for file in fs::read_dir(std).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|x| x != "nomi") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let uri = folder.uri(path.file_name().unwrap().to_str().unwrap());
        session.open(&uri, &text);
        let found = session.ask("textDocument/documentSymbol", params(&uri, (0, 0)));
        names += look(&path, &found.unwrap());
        session.close(&uri);
    }
    assert!(names > 1000, "{names}");
}
