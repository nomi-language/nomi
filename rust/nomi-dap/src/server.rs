//! The session's loop, and the requests that need no program
//! (internal/dap/server.go).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use nomi_lsp::library::Library;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::client::{Answer, Client, Next, Request, Requests};
use crate::launch::{launch, Config};
use crate::session::Session;
use crate::terminal::{self, Streams};

pub struct Server {
    client: Arc<Client>,
    requests: Requests,
    std: Arc<Library>,
    /// Whether the client can open a terminal.
    opens_terminals: bool,
    session: Option<Session>,
}

impl Server {
    pub fn new(
        from: impl Read + Send + 'static,
        to: impl Write + Send + 'static,
    ) -> Result<Server, String> {
        let std = Library::load().map_err(|why| why.at(Pos::default()).to_string())?;
        Ok(Server {
            client: Arc::new(Client::new(Box::new(to))),
            requests: Requests::new(from).map_err(|why| why.to_string())?,
            std: Arc::new(std),
            opens_terminals: false,
            session: None,
        })
    }

    pub fn run(mut self) -> Result<(), String> {
        loop {
            let rest = self.session.as_ref().and_then(Session::rest);
            match self.requests.next(rest) {
                Next::Request(request) => {
                    let is_last = request.command == "disconnect";
                    self.take(&request);
                    if is_last {
                        return Ok(());
                    }
                }
                Next::None => {
                    if let Some(session) = &mut self.session {
                        session.pump();
                    }
                }
                Next::End(end) => {
                    self.kill();
                    return end;
                }
            }
        }
    }

    fn kill(&mut self) {
        if let Some(session) = &mut self.session {
            session.kill();
        }
    }

    fn take(&mut self, request: &Request) {
        let command = &*request.command;
        let answer = match command {
            "initialize" => {
                let can = &request.arguments["supportsRunInTerminalRequest"];
                self.opens_terminals = can.as_bool().unwrap_or(false);
                Ok(capabilities())
            }
            "launch" => {
                let answer = self.launch(&request.arguments);
                let is_launched = answer.is_ok();
                self.client.answer(request, answer);
                if is_launched {
                    self.client.event("initialized", Value::Null);
                }
                return;
            }
            "attach" => Err(
                "nomi dap launches programs; attaching to a running one is not supported"
                    .to_string(),
            ),
            "disconnect" => {
                self.kill();
                Ok(Value::Null)
            }
            _ => match &mut self.session {
                Some(session) => session.answer(request),
                None => Err(format!("{command} before launch")),
            },
        };
        self.client.answer(request, answer);
        if let ("configurationDone", Some(session)) = (command, &mut self.session) {
            session.start();
        }
    }

    fn launch(&mut self, asked: &Value) -> Answer {
        if self.session.is_some() {
            return Err("this session already launched a program".to_string());
        }
        let config = Config::of(asked)?;
        let launched = launch(&self.std.sources, &config);
        let launched = launched.map_err(|why| why.trim_end_matches('\n').to_string())?;
        let streams = self.streams(&config, &launched.path);
        let client = self.client.clone();
        let session = Session::new(
            client,
            self.std.clone(),
            config,
            launched,
            streams,
            self.requests.waker(),
        );
        self.session = Some(session.map_err(|why| why.to_string())?);
        Ok(Value::Null)
    }

    /// The streams that a launch asks for, or the debug console when the
    /// client cannot give them.
    fn streams(&mut self, config: &Config, path: &Path) -> Streams {
        let console = Streams::Console(self.client.clone());
        let Some(kind) = config.terminal() else {
            return console;
        };
        let why = if self.opens_terminals {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let title = format!("nomi: {name}");
            let dir = path.parent().unwrap_or(Path::new(""));
            let dir = dir.display().to_string();
            match terminal::open(&self.client, &mut self.requests, kind, &title, &dir) {
                Ok(terminal) => return Streams::Terminal(terminal),
                Err(why) => format!("Could not open a terminal ({why})"),
            }
        } else if config.console.is_empty() {
            return console;
        } else {
            "This client cannot open a terminal".to_string()
        };
        let text = format!(
            "{why}, so the program's output goes to the debug console and it has no input.\n"
        );
        self.client.output("console", &text);
        console
    }
}

fn capabilities() -> Value {
    let filter = |name: &str, label: &str, is_default: Option<bool>, description: &str| {
        json!({
            "filter": name,
            "label": label,
            "default": is_default,
            "description": description,
        })
    };
    let filters = [
        filter(
            "trap",
            "Traps",
            Some(true),
            "Stop where a trap happens: a `must` on `None`, an index out of range, `todo`, a `case` with no arm.",
        ),
        filter(
            "assertion",
            "Failed assertions",
            Some(true),
            "Stop at a failed `assert`, `refute` or `testing.check`.",
        ),
        filter(
            "mainError",
            "Err from main",
            Some(true),
            "Stop when `main` returns `Err`, before it ends.",
        ),
        filter(
            "taskFailure",
            "Uncaught task failures",
            None,
            "Stop where a failed task's fault reaches the code awaiting it (`Task.await`).",
        ),
    ];
    json!({
        "exceptionBreakpointFilters": filters,
        "supportTerminateDebuggee": true,
        "supportsClipboardContext": true,
        "supportsConditionalBreakpoints": true,
        "supportsConfigurationDoneRequest": true,
        "supportsDelayedStackTraceLoading": true,
        "supportsEvaluateForHovers": true,
        "supportsExceptionInfoRequest": true,
        "supportsFunctionBreakpoints": true,
        "supportsHitConditionalBreakpoints": true,
        "supportsLogPoints": true,
        "supportsRestartFrame": true,
        "supportsStepBack": true,
        "supportsStepInTargetsRequest": true,
        "supportsTerminateRequest": true,
    })
}
