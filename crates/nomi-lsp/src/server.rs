//! What the server does with each message.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use nomi_compile::load::Reading;
use nomi_compile::std::locale_data;
use nomi_complete::Completion;
use nomi_project::files::root_of;
use nomi_project::Settings;
use serde_json::{json, Value};

use crate::actions;
use crate::calls;
use crate::catalogs;
use crate::checker::{Change, Checker, Task, Unread, KEPT};
use crate::completion::{self, Completions};
use crate::definition::definition;
use crate::document::Document;
use crate::file_rename;
use crate::hints::inlay_hints;
use crate::hover::{hover, signature_help};
use crate::implementation::implementation;
use crate::index::{covers, Index, Read};
use crate::inline_values::inline_values;
use crate::inputs::{self, Kind, Reads};
use crate::lenses::lenses;
use crate::library::Library;
use crate::links::{self, links};
use crate::lowering::{self, Lowerer, Lowerings};
use crate::manifests::{self, Reaches};
use crate::reading::{At, Reader};
use crate::recover::caught;
use crate::references::{highlights, references};
use crate::rename::{self, rename};
use crate::rpc::{self, Error};
use crate::settings::Hints;
use crate::symbols::outline;
use crate::tokens;
use crate::type_definition::type_definition;
use crate::uri;
use crate::view::{View, Views};

/// Room for the deepest text the parser takes, and for what walks its tree.
const STACK: usize = 256 << 20;

/// [`Server::wait`] for an editor.
const WAIT: Duration = Duration::from_secs(2);

/// Whether the client may still send something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Read,
    /// The process ends, with this status.
    Exit(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    New,
    Running,
    ShutDown,
}

/// One client's server. Its messages are handled one at a time and in order.
/// Each request that reads something runs on a thread of its own, over the
/// documents as they are when it comes, so it holds up no edit.
pub struct Server {
    library: Arc<Library>,
    settings: Settings,
    /// Where every message to the client goes, in the order it is to be read.
    out: Sender<Value>,
    stage: Stage,
    /// The folder the editor opened.
    folder: Option<PathBuf>,
    documents: HashMap<String, Arc<Document>>,
    /// The manifests and the catalogs that are open.
    inputs: HashMap<String, Arc<Document>>,
    index: Arc<Index>,
    views: Arc<Views>,
    lowerings: Arc<Lowerings>,
    reaches: Arc<Reaches>,
    /// The threads that work behind the requests, once the client is there.
    workers: Option<Workers>,
    requests: Requests,
    completions: Arc<Completions>,
    /// Whether the client takes an edit that makes a file.
    makes_files: bool,
    /// The inlay hints that the editor wants.
    pub hints: Hints,
    /// How long a request waits for what the server has not worked out yet,
    /// before it answers from what there is. One that edits the text, or that
    /// there is no program for yet, waits for its program until it is checked.
    pub wait: Duration,
}

struct Workers {
    checker: Sender<Task>,
    unread: Unread,
    index: Sender<Read>,
}

impl Workers {
    fn check(&self, task: Task) {
        self.unread.sent(&task);
        // A checker that has stopped takes nothing.
        _ = self.checker.send(task);
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.check(Task::End);
    }
}

/// The requests that have no answer yet, by id, each with whether the client
/// took it back.
type Requests = Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>;

fn held(requests: &Requests) -> MutexGuard<'_, HashMap<String, Arc<AtomicBool>>> {
    requests.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    pub fn new(library: Arc<Library>, out: Sender<Value>) -> Server {
        Server {
            library,
            settings: Settings {
                // An editor takes the packages there are.
                is_strict: false,
                ..Settings::of_command(locale_data)
            },
            out,
            stage: Stage::New,
            folder: None,
            documents: HashMap::new(),
            inputs: HashMap::new(),
            index: Arc::default(),
            views: Arc::new(Views::new(KEPT)),
            lowerings: Arc::default(),
            reaches: Arc::default(),
            workers: None,
            requests: Requests::default(),
            completions: Arc::default(),
            makes_files: false,
            hints: Hints::default(),
            wait: WAIT,
        }
    }

    pub fn handle(&mut self, message: Value) -> Next {
        let method = message["method"].as_str();
        let params = &message["params"];
        match (method, message.get("id")) {
            (Some(method), Some(id)) => self.request(id.clone(), method, params),
            (Some("exit"), None) => {
                return Next::Exit(u8::from(self.stage != Stage::ShutDown));
            }
            (Some(method), None) if self.stage == Stage::Running => {
                self.notification(method, params);
            }
            // The client's answer to a request, and what comes too early or
            // too late.
            _ => {}
        }
        Next::Read
    }

    /// Says that a message was no JSON.
    pub fn malformed(&self, why: String) {
        self.send(rpc::response(
            Value::Null,
            Err(Error::new(Error::PARSE, why)),
        ));
    }

    fn send(&self, message: Value) {
        // Nothing reads it once the client is gone.
        _ = self.out.send(message);
    }

    fn request(&mut self, id: Value, method: &str, params: &Value) {
        let answer = match (method, self.stage) {
            ("initialize", Stage::New) => Ok(self.initialize(params)),
            (_, Stage::New) => Err(Error::new(
                Error::NOT_INITIALIZED,
                "the server is not initialized",
            )),
            (_, Stage::ShutDown) => Err(Error::new(
                Error::INVALID_REQUEST,
                "the server is shut down",
            )),
            ("initialize", Stage::Running) => Err(Error::new(
                Error::INVALID_REQUEST,
                "the server is initialized already",
            )),
            ("shutdown", Stage::Running) => {
                self.stage = Stage::ShutDown;
                self.workers = None;
                Ok(Value::Null)
            }
            (_, Stage::Running) => match Asked::new(method) {
                Some(asked) => return self.start(id, asked, params),
                None => Err(Error::new(
                    Error::METHOD_NOT_FOUND,
                    format!("method not supported: {method}"),
                )),
            },
        };
        self.send(rpc::response(id, answer));
    }

    fn initialize(&mut self, params: &Value) -> Value {
        self.stage = Stage::Running;
        self.folder = params["rootUri"].as_str().and_then(uri::path);
        self.hints.apply(&params["initializationOptions"]);
        self.completions = Arc::new(Completions::new(&params["capabilities"]));
        let edits = &params["capabilities"]["workspace"]["workspaceEdit"];
        let kinds = edits["resourceOperations"].as_array();
        self.makes_files = edits["documentChanges"] == json!(true)
            && kinds.is_some_and(|x| x.contains(&json!("create")));
        let publish = &params["capabilities"]["textDocument"]["publishDiagnostics"];
        let tokens = &params["capabilities"]["workspace"]["semanticTokens"];
        let refreshes = tokens["refreshSupport"] == json!(true);
        let (jobs, of_lowerer) = channel();
        let checker = Checker::new(
            self.library.clone(),
            self.settings.clone(),
            self.folder.clone(),
            publish["relatedInformation"] == json!(true),
            self.views.clone(),
            Lowerer::new(
                jobs,
                self.lowerings.clone(),
                self.reaches.clone(),
                refreshes,
            ),
            self.out.clone(),
        );
        let unread = checker.unread();
        let (tasks, of_checker) = channel();
        let (reaches, ends) = (self.reaches.clone(), tasks.clone());
        spawn("lowering", move || {
            lowering::run(&reaches, &of_lowerer, &ends)
        });
        spawn("checker", move || checker.run(&of_checker));
        let (reads, of_index) = channel();
        let (index, to_checker) = (self.index.clone(), tasks.clone());
        spawn("index", move || index.run(&of_index, &to_checker));
        self.workers = Some(Workers {
            checker: tasks,
            unread,
            index: reads,
        });
        json!({
            "capabilities": {
                "textDocumentSync": {
                    "openClose": true,
                    // The whole text at each edit.
                    "change": 1,
                    "save": {"includeText": false},
                },
                "documentSymbolProvider": true,
                "workspaceSymbolProvider": true,
                "codeLensProvider": {},
                "documentLinkProvider": {},
                "documentFormattingProvider": true,
                "hoverProvider": true,
                "completionProvider": {
                    "triggerCharacters": completion::TRIGGERS,
                    "resolveProvider": true,
                },
                "signatureHelpProvider": {
                    "triggerCharacters": ["(", ","],
                    "retriggerCharacters": [",", " "],
                },
                "definitionProvider": true,
                "typeDefinitionProvider": true,
                "implementationProvider": true,
                "referencesProvider": true,
                "documentHighlightProvider": true,
                "renameProvider": {"prepareProvider": true},
                "callHierarchyProvider": true,
                "codeActionProvider": actions::provider(),
                "semanticTokensProvider": tokens::provider(),
                "inlayHintProvider": true,
                "inlineValueProvider": true,
                "workspace": {"fileOperations": {"willRename": {"filters": file_rename::filters()}}},
            },
            "serverInfo": {"name": "nomi", "version": nomi_cache::version::name()},
        })
    }

    fn notification(&mut self, method: &str, params: &Value) {
        let document = &params["textDocument"];
        let uri = document["uri"].as_str();
        match (method, uri) {
            ("initialized", _) => self.initialized(),
            ("$/cancelRequest", _) => {
                if let Some(request) = held(&self.requests).get(&params["id"].to_string()) {
                    request.store(true, Ordering::Relaxed);
                }
            }
            ("workspace/didChangeConfiguration", _) => {
                self.hints.apply(&params["settings"]);
                // An editor asks for them again only when it is told to.
                let method = "workspace/inlayHint/refresh";
                self.send(rpc::request("nomi-2", method, Value::Null));
            }
            ("workspace/didChangeWatchedFiles", _) => self.changed(&params["changes"]),
            ("textDocument/didOpen", Some(uri)) => {
                let text = document["text"].as_str().unwrap_or_default();
                self.hold(uri, text, Task::Open);
            }
            ("textDocument/didChange", Some(uri)) => {
                let changes = params["contentChanges"].as_array();
                let last = changes.and_then(|x| x.last());
                if let Some(text) = last.and_then(|x| x["text"].as_str()) {
                    self.hold(uri, text, Task::Edit);
                }
            }
            ("textDocument/didClose", Some(uri)) => self.close(uri),
            // One that the server does nothing for, which is no error.
            _ => {}
        }
    }

    fn initialized(&self) {
        let watchers = ["**/*.nomi", "**/*.toml", "**/nomi.lock"];
        let watchers = watchers.map(|x| json!({"globPattern": x}));
        let watcher = json!({
            "id": "nomi-file-watcher",
            "method": "workspace/didChangeWatchedFiles",
            "registerOptions": {"watchers": watchers},
        });
        let params = json!({"registrations": [watcher]});
        self.send(rpc::request("nomi-1", "client/registerCapability", params));
        if let Some(folder) = &self.folder {
            self.read(Read::Folder(folder.clone()));
        }
    }

    /// Waits until nothing is left to check, to publish or to lower, for as
    /// long as a request waits. Says whether that came. An editor asks for
    /// nothing like it.
    pub fn rest(&self) -> bool {
        let (answer, answers) = channel();
        self.check(Task::Rest(answer));
        answers.recv_timeout(self.wait).is_ok()
    }

    fn check(&self, task: Task) {
        if let Some(workers) = &self.workers {
            workers.check(task);
        }
    }

    fn read(&self, read: Read) {
        if let Some(workers) = &self.workers {
            _ = workers.index.send(read);
        }
    }

    fn hold(&mut self, uri: &str, text: &str, task: fn(Arc<Document>) -> Task) {
        // A text that is on no disk is known by its URI.
        let path = uri::path(uri).unwrap_or_else(|| PathBuf::from(uri));
        let document = Arc::new(Document::new(uri.to_string(), path, text.to_string()));
        let held = match Kind::of(&document.path).is_source() {
            true => &mut self.documents,
            false => &mut self.inputs,
        };
        held.insert(uri.to_string(), document.clone());
        self.edited(&document.path);
        self.check(task(document));
    }

    /// Reads the project by the text of the manifest at `path`, when it is one
    /// that an editor has or had.
    fn edited(&mut self, path: &Path) {
        if Kind::of(path).is_manifest() {
            self.settings.edited = inputs::edited(self.inputs.values());
        }
    }

    fn close(&mut self, uri: &str) {
        let document = self.documents.remove(uri);
        let Some(document) = document.or_else(|| self.inputs.remove(uri)) else {
            return;
        };
        self.edited(&document.path);
        self.reread(document.path.clone());
        self.check(Task::Close(document));
    }

    /// Reads a file of the folder again for the index.
    fn reread(&self, path: PathBuf) {
        if self.folder.as_ref().is_some_and(|x| covers(x, &path)) {
            self.read(Read::File(path));
        }
    }

    fn changed(&self, changes: &Value) {
        let changes = changes.as_array().into_iter().flatten();
        let changes = changes.filter_map(|x| {
            let uri = x["uri"].as_str()?;
            let path = uri::path(uri)?;
            // A manifest can change what every import leads to.
            let is_same_file = Kind::of(&path).is_source() && x["type"] == json!(2);
            Some(Change { path, is_same_file })
        });
        let changes: Vec<Change> = changes.collect();
        for change in &changes {
            self.reread(change.path.clone());
        }
        self.check(Task::Disk(changes));
    }

    /// Answers a request on a thread of its own.
    fn start(&mut self, id: Value, asked: Asked, params: &Value) {
        let Some(workers) = &self.workers else {
            return;
        };
        let uri = params["textDocument"]["uri"].as_str();
        let snapshot = Snapshot {
            reader: Reader {
                checker: workers.checker.clone(),
                views: self.views.clone(),
                library: self.library.clone(),
                wait: self.wait,
                takes_older: !asked.edits(),
            },
            document: uri.and_then(|x| self.documents.get(x).cloned()),
            open: self.documents.values().cloned().collect(),
            input: uri.and_then(|x| self.inputs.get(x).cloned()),
            inputs: self.inputs.values().cloned().collect(),
            index: self.index.clone(),
            lowerings: self.lowerings.clone(),
            reaches: self.reaches.clone(),
            library: self.library.clone(),
            settings: self.settings.clone(),
            hints: self.hints,
            folder: self.folder.clone(),
            completions: self.completions.clone(),
            makes_files: self.makes_files,
        };
        let key = id.to_string();
        let canceled = Arc::new(AtomicBool::new(false));
        held(&self.requests).insert(key.clone(), canceled.clone());
        let (params, out, requests) = (params.clone(), self.out.clone(), self.requests.clone());
        spawn("request", move || {
            let answer = match canceled.load(Ordering::Relaxed) {
                true => Ok(Value::Null),
                false => caught(|| snapshot.answer(asked, &params))
                    .unwrap_or_else(|x| Err(Error::new(Error::INTERNAL, x.to_string()))),
            };
            held(&requests).remove(&key);
            let answer = match canceled.load(Ordering::Relaxed) {
                true => Err(Error::new(Error::CANCELED, "request canceled")),
                false => answer,
            };
            _ = out.send(rpc::response(id, answer));
        });
    }
}

/// Runs `work` on a thread. When the system has none left, the process ends:
/// the editor starts the server again.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().name(name.into()).stack_size(STACK);
    if let Err(why) = thread.spawn(work) {
        eprintln!("nomi-lsp: no thread for the {name}: {why}");
        std::process::exit(1);
    }
}

/// A request that reads something.
#[derive(Clone, Copy)]
enum Asked {
    Outline,
    Lenses,
    Links,
    Formatting,
    Hover,
    Completion,
    CompletionItem,
    SignatureHelp,
    Search,
    Definition,
    TypeDefinition,
    Implementation,
    References,
    Highlights,
    PrepareRename,
    Rename,
    PrepareCalls,
    IncomingCalls,
    OutgoingCalls,
    FileRename,
    Tokens,
    InlayHints,
    InlineValues,
    CodeAction,
}

impl Asked {
    fn new(method: &str) -> Option<Asked> {
        Some(match method {
            "textDocument/documentSymbol" => Asked::Outline,
            "textDocument/codeLens" => Asked::Lenses,
            "textDocument/documentLink" => Asked::Links,
            "textDocument/formatting" => Asked::Formatting,
            "textDocument/hover" => Asked::Hover,
            "textDocument/completion" => Asked::Completion,
            "completionItem/resolve" => Asked::CompletionItem,
            "textDocument/signatureHelp" => Asked::SignatureHelp,
            "workspace/symbol" => Asked::Search,
            "textDocument/definition" => Asked::Definition,
            "textDocument/typeDefinition" => Asked::TypeDefinition,
            "textDocument/implementation" => Asked::Implementation,
            "textDocument/references" => Asked::References,
            "textDocument/documentHighlight" => Asked::Highlights,
            "textDocument/prepareRename" => Asked::PrepareRename,
            "textDocument/rename" => Asked::Rename,
            "textDocument/prepareCallHierarchy" => Asked::PrepareCalls,
            "callHierarchy/incomingCalls" => Asked::IncomingCalls,
            "callHierarchy/outgoingCalls" => Asked::OutgoingCalls,
            "workspace/willRenameFiles" => Asked::FileRename,
            "textDocument/semanticTokens/full" => Asked::Tokens,
            "textDocument/inlayHint" => Asked::InlayHints,
            "textDocument/inlineValue" => Asked::InlineValues,
            "textDocument/codeAction" => Asked::CodeAction,
            _ => return None,
        })
    }

    /// Whether the answer has edits of the text, or says where one would be.
    /// They are never of a text that has changed.
    fn edits(self) -> bool {
        match self {
            Asked::PrepareRename | Asked::Rename | Asked::FileRename | Asked::CodeAction => true,
            Asked::Outline
            | Asked::Lenses
            | Asked::Links
            | Asked::Formatting
            | Asked::Hover
            | Asked::Completion
            | Asked::CompletionItem
            | Asked::SignatureHelp
            | Asked::Search
            | Asked::Definition
            | Asked::TypeDefinition
            | Asked::Implementation
            | Asked::References
            | Asked::Highlights
            | Asked::PrepareCalls
            | Asked::IncomingCalls
            | Asked::OutgoingCalls
            | Asked::Tokens
            | Asked::InlayHints
            | Asked::InlineValues => false,
        }
    }
}

/// What a request reads: the documents as they were when it came, and through
/// the `reader` the program of one. What comes from a document's text alone is
/// always of the current one, and waits for no check.
struct Snapshot {
    reader: Reader,
    /// The one the request names, when it is open.
    document: Option<Arc<Document>>,
    open: Vec<Arc<Document>>,
    /// The manifest or the catalog that the request names, when it is open.
    input: Option<Arc<Document>>,
    inputs: Vec<Arc<Document>>,
    index: Arc<Index>,
    lowerings: Arc<Lowerings>,
    reaches: Arc<Reaches>,
    library: Arc<Library>,
    settings: Settings,
    hints: Hints,
    folder: Option<PathBuf>,
    completions: Arc<Completions>,
    makes_files: bool,
}

impl Snapshot {
    fn answer(&self, asked: Asked, params: &Value) -> Result<Value, Error> {
        if let Some(input) = &self.input {
            let answer = self.in_input(input, asked, params);
            return Ok(answer.unwrap_or(Value::Null));
        }
        let open: Vec<&Document> = self.open.iter().map(|x| &**x).collect();
        match asked {
            Asked::Search => {
                let query = params["query"].as_str().unwrap_or_default();
                return Ok(self.index.search(query, &open, self.reading()));
            }
            Asked::FileRename => {
                let moves = &params["files"];
                let folder = self.folder.as_deref();
                return file_rename::edits(&self.reader, &open, folder, &self.settings, moves);
            }
            Asked::CompletionItem => return Ok(self.completions.resolve(params)),
            Asked::IncomingCalls | Asked::OutgoingCalls => {
                return Ok(self.calls(asked, &params["item"]).unwrap_or(Value::Null));
            }
            _ => {}
        }
        let Some(document) = &self.document else {
            return Ok(Value::Null);
        };
        let position = &params["position"];
        let at = || self.reader.at(document, position);
        let of_place = |answer: &dyn Fn(&At) -> Value| at().map_or(Value::Null, |x| answer(&x));
        let of_own = |answer: &dyn Fn(&At) -> Value| {
            let own = self.reader.own(document);
            own.map_or(Value::Null, |x| answer(&x))
        };
        let lines = document.lines();
        let nodes = || &document.parsed().nodes;
        Ok(match asked {
            Asked::Outline => outline(nodes(), &lines),
            Asked::Lenses => lenses(&document.uri, nodes(), &lines),
            Asked::Links => links(
                &document.path,
                self.folder.as_deref(),
                &self.settings,
                &self.library,
                nodes(),
                &lines,
            ),
            Asked::Formatting => formatted(document),
            Asked::PrepareCalls => of_place(&calls::prepare),
            Asked::Search
            | Asked::FileRename
            | Asked::CompletionItem
            | Asked::IncomingCalls
            | Asked::OutgoingCalls => Value::Null,
            Asked::Completion => {
                let packages =
                    links::packages(&document.path, self.folder.as_deref(), &self.settings);
                let root = root_of(&document.path, self.folder.as_deref());
                let alone = || At::new(self.alone(&document.path)?, &document.path, position);
                let Some(at) = at().or_else(alone) else {
                    return Ok(Value::Null);
                };
                let is_outside = |x: &Path| at.view.file(x).is_none();
                let limit = self.reading();
                let outside = self.index.outside(&root, is_outside, &open, limit);
                let completions = &self.completions;
                completions.at(&at, document, &packages, &outside, params)
            }
            Asked::Hover => of_place(&|x| hover(x, &self.lowerings.marks(x))),
            Asked::SignatureHelp => of_place(&signature_help),
            Asked::Definition => of_place(&definition),
            Asked::TypeDefinition => of_place(&type_definition),
            Asked::Implementation => of_place(&implementation),
            Asked::Highlights => of_place(&highlights),
            Asked::Tokens => of_own(&|x| tokens::semantic_tokens(x, &self.lowerings.marks(x))),
            Asked::InlineValues => {
                let stopped = &params["context"]["stoppedLocation"];
                of_own(&|x| inline_values(x, &params["range"], stopped))
            }
            Asked::InlayHints => of_own(&|x| inlay_hints(x, self.hints, &params["range"])),
            Asked::References => {
                let with_definition = params["context"]["includeDeclaration"] == json!(true);
                of_place(&|at| references(&self.reader, at, &document.path, with_definition))
            }
            Asked::CodeAction => {
                let Some(at) = self.reader.at(document, &params["range"]["start"]) else {
                    let fixes = self.lowerings.fixes(&document.path);
                    let found = self.actions_in(document, params).carried(&fixes);
                    return Ok(found.unwrap_or_default());
                };
                if !at.is_current(document) {
                    return Err(rename::stale());
                }
                let asked = actions::Asked {
                    reader: &self.reader,
                    open: &open,
                    inputs: self.inputs.iter().map(|x| &**x).collect(),
                    lowerings: &self.lowerings,
                    makes_files: self.makes_files,
                    folder: self.folder.as_deref(),
                    range: &params["range"],
                    context: &params["context"],
                };
                actions::actions(&at, document, &asked)
            }
            Asked::PrepareRename | Asked::Rename => {
                let Some(at) = at() else {
                    return Ok(Value::Null);
                };
                if !at.is_current(document) {
                    return Err(rename::stale());
                }
                let (path, folder) = (&document.path, self.folder.as_deref());
                if let Asked::PrepareRename = asked {
                    return rename::prepare(&at, path, folder);
                }
                let to = params["newName"].as_str().unwrap_or_default();
                rename(&self.reader, &at, path, folder, &open, to)?
            }
        })
    }
}

impl Snapshot {
    /// How long a request waits for the index to have read the folder. Without
    /// one it reads nothing.
    fn reading(&self) -> Duration {
        let folder = self.folder.as_ref();
        folder.map_or(Duration::ZERO, |_| self.reader.wait)
    }

    /// The text of the file at `path`, which is the editor's of one that is
    /// open.
    fn text(&self, path: &Path) -> io::Result<String> {
        let mut open = self.open.iter().chain(&self.inputs);
        match open.find(|x| x.path == path) {
            Some(document) => Ok(document.text.clone()),
            None => fs::read_to_string(path),
        }
    }

    /// The answer to a request in `input`, a manifest or a catalog.
    fn in_input(&self, input: &Document, asked: Asked, params: &Value) -> Option<Value> {
        let view = |path: &Path| self.reader.view(path, None).or_else(|| self.alone(path));
        let reads = Reads {
            settings: &self.settings,
            reaches: &self.reaches,
            text: &|path| self.text(path),
            view: &view,
        };
        let pos = completion::place_of(input, &params["position"]);
        let is_manifest = Kind::of(&input.path).is_manifest();
        let reach = || reads.reach(input);
        match asked {
            Asked::Completion => {
                let items = reads.items(input, pos);
                let is_incomplete = false;
                let found = Completion {
                    items,
                    is_incomplete,
                };
                let is_some = !found.items.is_empty();
                is_some.then(|| self.completions.list(found, input))
            }
            Asked::Hover if is_manifest => manifests::hover(input, pos, &self.settings, &reach),
            Asked::Hover => reads.in_catalog(input, pos, &catalogs::hover),
            Asked::References if is_manifest => manifests::references(input, pos, &reach),
            Asked::Tokens => reads.in_catalog(input, pos, &|x| Some(tokens::of_catalog(x))),
            Asked::CodeAction => {
                let asked = self.actions_in(input, params);
                match is_manifest {
                    true => asked.carried(&self.lowerings.fixes(&input.path)),
                    false => reads.in_catalog(input, pos, &|x| asked.in_catalog(x)),
                }
            }
            _ => None,
        }
    }

    /// The request `params` for the actions in `document`, which has no program
    /// that is checked.
    fn actions_in<'r>(&'r self, document: &'r Document, params: &'r Value) -> actions::InInput<'r> {
        actions::InInput {
            document,
            open: self.open.iter().chain(&self.inputs).map(|x| &**x).collect(),
            range: &params["range"],
            context: &params["context"],
        }
    }

    /// The program of the package of the file at `path` alone, for a project
    /// that does not load. It is checked for each request.
    fn alone(&self, path: &Path) -> Option<Arc<View>> {
        let text = |path: &Path| self.text(path);
        let reading = Reading {
            settings: self.settings.clone(),
            bound: self.folder.as_deref(),
            text: &text,
            takes_broken: true,
            kept: None,
        };
        View::alone(&self.library, path, &reading).map(Arc::new)
    }

    /// The calls of the `item` of a hierarchy, or the ones that it makes. Its
    /// file may not be open.
    fn calls(&self, asked: Asked, item: &Value) -> Option<Value> {
        let uri = item["uri"].as_str()?;
        let path = uri::path(uri)?;
        let document = self.open.iter().find(|x| x.uri == uri);
        let text = document.map(|x| &*x.text);
        let start = &item["selectionRange"]["start"];
        let at = self.reader.at_place(&path, text, start)?;
        Some(match asked {
            Asked::IncomingCalls => {
                // A function of std or of another package is called here too.
                let place = self.folder.as_ref().unwrap_or(&path);
                calls::incoming(&self.reader, &at, place)
            }
            _ => calls::outgoing(&at),
        })
    }
}

/// The edit that formats the document, or null when it is formatted or does
/// not parse.
fn formatted(document: &Document) -> Value {
    let text = nomi_format::format(document.text.as_bytes());
    let text = text.ok().and_then(|x| String::from_utf8(x).ok());
    match text.filter(|x| *x != document.text) {
        Some(text) => json!([{"range": document.lines().whole().json(), "newText": text}]),
        None => Value::Null,
    }
}
