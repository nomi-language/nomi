//! The protocol: which message gets which answer.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;

use nomi_lsp::library::Library;
use nomi_lsp::recover::caught;
use nomi_lsp::rpc::{response, Error};
use nomi_text::quote::quote;
use serde_json::{json, Value};

use crate::arguments::Arguments;
use crate::language::Language;
use crate::search::Index;
use crate::text::indented;
use crate::tools::{Tool, TOOLS};

/// The versions of the protocol that this server speaks, the newest first. A
/// client that asks for another gets the newest.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INVALID_PARAMS: i64 = -32602;

/// Room for the deepest text the parser takes.
const STACK: usize = 256 << 20;

const INSTRUCTIONS: &str =
    "Nomi's compiler. Positions are 1-based lines and 1-based byte columns, as `nomi check` \
     prints them. Paths may be absolute or relative to the server's working directory.";

pub struct Options {
    /// The `nomi` that checks and tests.
    pub nomi: PathBuf,
    /// The folder that paths are read from.
    pub root: PathBuf,
    /// What the server says that its version is.
    pub version: String,
}

/// What the tools of one client share.
pub struct Server {
    pub options: Options,
    /// Std, once a tool has read it.
    library: OnceLock<Result<Arc<Library>, String>>,
    /// The functions of std, once a tool has looked for one.
    index: OnceLock<Index>,
    /// The language server, once a tool has asked it.
    pub language: Mutex<Option<Language>>,
}

/// Answers the messages of `from` until it ends and every answer is written.
pub fn serve(options: Options, mut from: impl BufRead, to: impl Write + Send) -> io::Result<()> {
    let server = &Server {
        options,
        library: OnceLock::new(),
        index: OnceLock::new(),
        language: Mutex::default(),
    };
    let to = &Mutex::new(to);
    let send = move |message: Value| {
        let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
        // A client that reads no more sends no more, and that ends the server.
        _ = writeln!(to, "{message}").and_then(|()| to.flush());
    };
    thread::scope(|scope| {
        let mut line = Vec::new();
        loop {
            line.clear();
            if from.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            let text = line.strip_suffix(b"\n").unwrap_or(&line);
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            if text.is_empty() {
                continue;
            }
            let Request { id, method, params } = match read(text) {
                Ok(Some(request)) => request,
                Ok(None) => continue,
                Err(why) => {
                    send(response(Value::Null, Err(Error::new(Error::PARSE, why))));
                    continue;
                }
            };
            let thread = thread::Builder::new().stack_size(STACK);
            thread.spawn_scoped(scope, move || {
                let answer = caught(|| server.answer(&method, &params));
                let broken = |x| Err(Error::new(Error::INTERNAL, format!("{x}")));
                send(response(id, answer.unwrap_or_else(broken)));
            })?;
        }
    })
}

struct Request {
    id: Value,
    method: String,
    /// `None` when the message has none.
    params: Option<Value>,
}

/// The request that a line is. `None` for a notification, and for the answer
/// to a request, which gets none.
fn read(line: &[u8]) -> Result<Option<Request>, String> {
    let message: Value = serde_json::from_slice(line).map_err(|x| x.to_string())?;
    let Value::Object(mut message) = message else {
        return Err("a message is an object".to_string());
    };
    let mut text = |name: &str| match message.remove(name) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text),
        Some(other) => Err(format!("`{name}` is not a string: {other}")),
    };
    text("jsonrpc")?;
    let method = text("method")?;
    let (id, params) = (message.remove("id"), message.remove("params"));
    let id = id.filter(|_| !method.is_empty());
    Ok(id.map(|id| Request { id, method, params }))
}

impl Server {
    pub fn library(&self) -> Result<&Arc<Library>, String> {
        let load = || Library::load().map(Arc::new).map_err(|x| x.to_string());
        self.library
            .get_or_init(load)
            .as_ref()
            .map_err(String::clone)
    }

    pub fn index(&self) -> Result<&Index, String> {
        let library = self.library()?;
        Ok(self.index.get_or_init(|| Index::of(&library.view())))
    }

    fn answer(&self, method: &str, params: &Option<Value>) -> Result<Value, Error> {
        match method {
            "initialize" => {
                let asked = params.as_ref().map(|x| &x["protocolVersion"]);
                let is_it = |x: &&&str| asked.is_some_and(|asked| asked == **x);
                let version = VERSIONS.iter().find(is_it).unwrap_or(&VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "nomi", "version": self.options.version},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => {
                let tools = TOOLS.iter().map(|x| {
                    let schema = (x.schema)();
                    json!({"name": x.name, "description": x.description, "inputSchema": schema})
                });
                Ok(json!({"tools": tools.collect::<Vec<_>>()}))
            }
            "tools/call" => {
                let invalid = |why: String| Error::new(INVALID_PARAMS, why);
                let params = params.as_ref();
                let params = params.ok_or_else(|| invalid("a call has no params".to_string()))?;
                let call = Arguments::of(params).map_err(invalid)?;
                let name = call.text("name").map_err(invalid)?.unwrap_or_default();
                let tool = TOOLS.iter().find(|x| x.name == name);
                let unknown = || invalid(format!("unknown tool {}", quote(name.as_bytes())));
                Ok(self.call(tool.ok_or_else(unknown)?, &params["arguments"]))
            }
            _ => {
                let method = quote(method.as_bytes());
                let why = format!("method {method} not found");
                Err(Error::new(Error::METHOD_NOT_FOUND, why))
            }
        }
    }

    fn call(&self, tool: &Tool, given: &Value) -> Value {
        match Arguments::of(given).and_then(|x| (tool.run)(self, &x)) {
            Ok(answer) => {
                let text = indented(&answer, tool.first);
                json!({"content": [{"type": "text", "text": text}], "structuredContent": answer})
            }
            Err(why) => json!({"content": [{"type": "text", "text": why}], "isError": true}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(lines: &str) -> Vec<Value> {
        let options = Options {
            nomi: PathBuf::new(),
            root: PathBuf::from("/"),
            version: "v1".to_string(),
        };
        let mut out = Vec::new();
        serve(options, lines.as_bytes(), &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        out.lines()
            .map(|x| serde_json::from_str(x).unwrap())
            .collect()
    }

    #[test]
    fn a_request_is_answered_and_a_notification_is_not() {
        let said = said(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\n\
             {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\
             {\"jsonrpc\":\"2.0\",\"id\":\"a\",\"method\":\"ping\"}\r\n",
        );
        assert_eq!(said, [json!({"jsonrpc": "2.0", "id": "a", "result": {}})]);
    }

    #[test]
    fn what_is_no_message() {
        for line in ["{", "[]", "3", "{\"id\":1,\"method\":3}"] {
            let said = said(line);
            assert_eq!(said.len(), 1, "{line}");
            assert_eq!(said[0]["error"]["code"], json!(Error::PARSE), "{line}");
            assert_eq!(said[0]["id"], Value::Null, "{line}");
        }
    }
}
