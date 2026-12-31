//! The client's end of a session: the messages that go to it, and the ones
//! that come from it.

use std::collections::VecDeque;
use std::io::{BufReader, Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use nomi_lsp::rpc;
use nomi_vm::Position;
use serde_json::{json, Value};

/// Writes to the client, from the thread that answers it and from what runs
/// under the debugger.
pub struct Client(Mutex<Out>);

struct Out {
    to: Box<dyn Write + Send>,
    /// The number of the last message.
    seq: i64,
}

impl Client {
    pub fn new(to: Box<dyn Write + Send>) -> Client {
        Client(Mutex::new(Out { to, seq: 0 }))
    }

    /// Writes a message and answers its number. A client that has gone hears
    /// nothing, and the end of what it sends ends the session.
    fn send(&self, mut message: Value) -> i64 {
        let mut out = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        out.seq += 1;
        message["seq"] = out.seq.into();
        _ = rpc::write(&mut out.to, &message);
        out.seq
    }

    /// Asks the client for something. [`Requests::answer`] waits for it.
    pub fn ask(&self, command: &str, arguments: Value) -> i64 {
        self.send(json!({"type": "request", "command": command, "arguments": arguments}))
    }

    pub fn event(&self, event: &str, body: Value) {
        self.send(set(json!({"type": "event", "event": event, "body": body})));
    }

    /// Writes `text` in the debug console.
    pub fn output(&self, category: &str, text: &str) {
        if !text.is_empty() {
            self.event("output", json!({"category": category, "output": text}));
        }
    }

    pub fn answer(&self, request: &Request, answer: Answer) {
        let mut message = json!({
            "type": "response",
            "request_seq": request.seq,
            "command": request.command,
            "success": answer.is_ok(),
        });
        match answer {
            Ok(Value::Null) => {}
            Ok(body) => message["body"] = set(body),
            Err(why) => {
                message["body"] = json!({"error": {"id": 1, "format": why, "showUser": true}});
                message["message"] = why.into();
            }
        }
        self.send(message);
    }
}

/// What a request comes to: the body of its response, null for none, or an
/// error that the client shows.
pub type Answer = Result<Value, String>;

/// `value` without the members that are null, which are not set.
fn set(value: Value) -> Value {
    match value {
        Value::Object(members) => {
            let members = members.into_iter().filter(|(_, x)| !x.is_null());
            members.map(|(name, x)| (name, set(x))).collect()
        }
        Value::Array(items) => items.into_iter().map(set).collect(),
        other => other,
    }
}

/// `text`, or null for "".
pub fn some(text: &str) -> Value {
    match text {
        "" => Value::Null,
        text => text.into(),
    }
}

/// `n`, or null for 0.
pub fn count(n: usize) -> Value {
    match n {
        0 => Value::Null,
        n => n.into(),
    }
}

/// The columns and lines of a range, without an end when `pos` is one place.
pub fn range(pos: &Position) -> Value {
    let mut out = json!({"line": pos.line, "column": pos.col});
    if pos.end_line > pos.line || pos.end_col > pos.col {
        out["endLine"] = pos.end_line.into();
        out["endColumn"] = pos.end_col.into();
    }
    out
}

/// A request of the client's.
#[derive(Clone, Debug)]
pub struct Request {
    pub seq: i64,
    pub command: String,
    pub arguments: Value,
}

impl Request {
    fn of(message: &Value) -> Request {
        Request {
            seq: message["seq"].as_i64().unwrap_or(0),
            command: message["command"].as_str().unwrap_or("").to_string(),
            arguments: message["arguments"].clone(),
        }
    }

    /// The number called `name` among the arguments, or 0.
    pub fn int(&self, name: &str) -> i64 {
        self.arguments[name].as_i64().unwrap_or(0)
    }

    /// The count or the place in a list called `name`, or 0.
    pub fn size(&self, name: &str) -> usize {
        self.int(name).try_into().unwrap_or(0)
    }

    /// The text called `name`, or "".
    pub fn text(&self, name: &str) -> &str {
        text(&self.arguments, name)
    }

    /// The items of the list called `name`.
    pub fn items(&self, name: &str) -> &[Value] {
        let items = self.arguments[name].as_array();
        items.map_or(&[], |x| x)
    }

    pub fn thread(&self) -> u32 {
        self.int("threadId").try_into().unwrap_or(0)
    }
}

/// The text called `name` in `of`, or "".
pub fn text<'a>(of: &'a Value, name: &str) -> &'a str {
    of[name].as_str().unwrap_or("")
}

/// What the client sends, which another thread reads.
pub struct Requests {
    came: Receiver<Came>,
    wakes: Weak<Sender<Came>>,
    /// Those that came before the answer that was waited for.
    held: VecDeque<Came>,
}

enum Came {
    Message(Value),
    /// A task of the program can go on again.
    Wake,
    /// The client's end closed, or broke.
    End(Result<(), String>),
}

/// What there is to do next.
pub enum Next {
    Request(Request),
    /// Nothing came in the time there was.
    None,
    End(Result<(), String>),
}

impl Requests {
    pub fn new(from: impl Read + Send + 'static) -> std::io::Result<Requests> {
        let (sends, came) = channel();
        // The thread that reads alone keeps the channel, which ends with the
        // client.
        let sends = Arc::new(sends);
        let wakes = Arc::downgrade(&sends);
        let mut from = BufReader::new(from);
        std::thread::Builder::new().spawn(move || loop {
            let next = match rpc::read(&mut from) {
                Ok(rpc::Read::Message(message)) => Came::Message(message),
                Ok(rpc::Read::Malformed(why)) => Came::End(Err(why)),
                Ok(rpc::Read::End) => Came::End(Ok(())),
                Err(why) => Came::End(Err(why.to_string())),
            };
            let is_over = matches!(next, Came::End(_));
            if sends.send(next).is_err() || is_over {
                return;
            }
        })?;
        Ok(Requests {
            came,
            wakes,
            held: VecDeque::new(),
        })
    }

    /// What has [`Requests::next`] answer at once that nothing came.
    pub fn waker(&self) -> impl Fn() + Send + Sync + 'static {
        let wakes = self.wakes.clone();
        // A server that is gone has nothing to wake.
        move || {
            if let Some(wakes) = wakes.upgrade() {
                _ = wakes.send(Came::Wake);
            }
        }
    }

    /// The next request, once there is one or `wait` has passed. Without a
    /// `wait` it may take forever.
    pub fn next(&mut self, wait: Option<Duration>) -> Next {
        let next = match (self.held.pop_front(), wait) {
            (Some(held), _) => held,
            (None, Some(Duration::ZERO)) => match self.came.try_recv() {
                Ok(next) => next,
                Err(TryRecvError::Empty) => return Next::None,
                Err(TryRecvError::Disconnected) => Came::End(Ok(())),
            },
            (None, Some(wait)) => match self.came.recv_timeout(wait) {
                Ok(next) => next,
                Err(RecvTimeoutError::Timeout) => return Next::None,
                Err(RecvTimeoutError::Disconnected) => Came::End(Ok(())),
            },
            (None, None) => self.came.recv().unwrap_or(Came::End(Ok(()))),
        };
        match next {
            Came::End(end) => Next::End(end),
            Came::Message(x) if x["type"] == "request" => Next::Request(Request::of(&x)),
            // Nothing waits for this answer any more.
            Came::Message(_) | Came::Wake => Next::None,
        }
    }

    /// Waits for the client's answer to the request numbered `asked`, which is
    /// its body or why it did not do it.
    pub fn answer(&mut self, asked: i64) -> Result<Value, String> {
        loop {
            let gone = Came::End(Ok(()));
            match self.came.recv().unwrap_or(gone) {
                Came::Message(x) if x["type"] == "response" && x["request_seq"] == asked => {
                    return match x["success"].as_bool() {
                        Some(true) => Ok(x["body"].clone()),
                        _ => Err(text(&x, "message").to_string()),
                    };
                }
                Came::End(end) => {
                    self.held.push_back(Came::End(end));
                    return Err("the client disconnected".to_string());
                }
                other => self.held.push_back(other),
            }
        }
    }
}
