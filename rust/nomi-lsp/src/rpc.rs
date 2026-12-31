//! JSON-RPC over a stream, each message after its `Content-Length`.

use std::io::{self, BufRead, Read as _, Write};

use serde_json::{json, Value};

/// What is next in the stream.
pub enum Read {
    Message(Value),
    /// A message that is no JSON.
    Malformed(String),
    End,
}

/// Why a request has no answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub code: i64,
    pub message: String,
}

impl Error {
    pub const PARSE: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INTERNAL: i64 = -32603;
    pub const NOT_INITIALIZED: i64 = -32002;
    pub const CANCELED: i64 = -32800;
    pub const CONTENT_MODIFIED: i64 = -32801;
    /// A request that is understood and cannot be done.
    pub const REFUSED: i64 = -32803;

    pub fn new(code: i64, message: impl Into<String>) -> Error {
        Error {
            code,
            message: message.into(),
        }
    }
}

/// Reads one message. A stream that ends inside one, or whose header has no
/// length, is an error: nothing says where the next message starts.
pub fn read(from: &mut impl BufRead) -> io::Result<Read> {
    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why);
    let mut length = None;
    let mut line = String::new();
    loop {
        line.clear();
        if from.read_line(&mut line)? == 0 {
            return Ok(Read::End);
        }
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').unwrap_or((header, ""));
        if name.eq_ignore_ascii_case("content-length") {
            let value = value.trim().parse::<u64>();
            length = Some(value.map_err(|_| bad("a Content-Length that is no number"))?);
        }
    }
    let length = length.ok_or_else(|| bad("a message with no Content-Length"))?;
    // The length is the client's word, so no room is made for it beforehand.
    let mut body = Vec::new();
    from.take(length).read_to_end(&mut body)?;
    if (body.len() as u64) < length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(match serde_json::from_slice(&body) {
        Ok(message) => Read::Message(message),
        Err(why) => Read::Malformed(why.to_string()),
    })
}

pub fn write(to: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(to, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    to.flush()
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

pub fn request(id: &str, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// The answer to the request `id`.
pub fn response(id: Value, answer: Result<Value, Error>) -> Value {
    match answer {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(why) => {
            let error = json!({"code": why.code, "message": why.message});
            json!({"jsonrpc": "2.0", "id": id, "error": error})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_of_messages() {
        let mut stream = Vec::new();
        let sent = notification("a", json!({"text": "é\r\n\r\n"}));
        write(&mut stream, &sent).unwrap();
        stream.extend(b"content-length: 1\r\nContent-Type: x\r\n\r\n{");
        write(&mut stream, &sent).unwrap();
        let mut from = &stream[..];
        assert!(matches!(read(&mut from).unwrap(), Read::Message(x) if x == sent));
        assert!(matches!(read(&mut from).unwrap(), Read::Malformed(_)));
        assert!(matches!(read(&mut from).unwrap(), Read::Message(x) if x == sent));
        assert!(matches!(read(&mut from).unwrap(), Read::End));
    }

    #[test]
    fn a_stream_that_stops_making_sense() {
        for text in [
            "Content-Length: 9\r\n\r\n{}",
            "Content-Length: x\r\n\r\n{}",
            "Other: 1\r\n\r\n{}",
        ] {
            assert!(read(&mut text.as_bytes()).is_err(), "{text:?}");
        }
    }
}
