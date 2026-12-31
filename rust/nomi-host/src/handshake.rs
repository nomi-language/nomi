//! The opening handshake of a WebSocket as its client runs it
//! (internal/websocket/handshake.go).

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};

use nomi_num::Int;
use nomi_rt::{Halt, Shared, Value};
use nomi_text::quote::quote;

use crate::ask::{begin, Operation, Turn, Wants};
use crate::connection::{conn, parts, wall_clock, Line, Put, Way};
use crate::encoding::base64_encode;
use crate::http::{extensions, headers_wire, is_window, ws_accept_key, Extension, DEFLATE};
use crate::http1::{has_body, lists, read_response, text, with_agent, Decoder, Response, ANY};
use crate::inbox::{Body, Inbox};
use crate::mime::values;
use crate::random::drawn;
use crate::reply::is;
use crate::value::{Answer, Tried};
use crate::websocket::{Rules, Socket, Times};
use crate::{argument, Context, Reply};

const OFFER: &str = "permessage-deflate; client_no_context_takeover; server_no_context_takeover";

/// How much is read of a refusal's body, and for how long.
const EXPLAINS: usize = 1024;
const EXPLAINS_WITHIN: i64 = 1_000_000_000;

/// The headers that the handshake writes itself.
const OWN: [&str; 7] = [
    "Host",
    "Upgrade",
    "Connection",
    "Sec-Websocket-Key",
    "Sec-Websocket-Version",
    "Sec-Websocket-Protocol",
    "Sec-Websocket-Extensions",
];

/// What the client asks for.
struct Asked {
    host: String,
    key: String,
    protocols: Vec<String>,
    compress: bool,
}

struct Shakes {
    line: Shared<Line>,
    asked: Asked,
    max: i64,
    times: Times,
    put: Option<Put>,
    inbox: Inbox,
    /// The response that refuses, and what was read of its body.
    refused: Option<(Response, Body, Vec<u8>)>,
}

/// The name and the fields of a `websocket.Error`.
type Parts = Vec<String>;

/// What a response agrees to: compression, and a subprotocol.
type Agreed = (bool, String);

impl Shakes {
    /// The socket, or why there is none, once that is known.
    fn look(&mut self) -> Result<Option<Result<Shared<Socket>, Parts>>, Halt> {
        let lost = |shakes: &Shakes, way: &str, error: &Error| {
            let says = || shakes.line.says(way, error);
            let mut lost = vec!["Network".to_owned()];
            lost.extend(parts("websocket", &shakes.asked.host, error, says));
            Ok(Some(Err(lost)))
        };
        if let Some(put) = &mut self.put {
            match put.go() {
                None => return Ok(None),
                Some(Ok(())) => self.put = None,
                Some(Err(error)) => return lost(self, "write", &error),
            }
        }
        while self.refused.is_none() {
            match self.inbox.fill(&self.line) {
                Ok(true) => {}
                Ok(false) => return Ok(None),
                Err(error) => return lost(self, "read", &error),
            }
            let Inbox { held, ended } = &self.inbox;
            let (response, count) = match read_response(held, *ended, "GET") {
                Ok(Some(found)) => found,
                Ok(None) => continue,
                Err(bad) => {
                    let host = &*self.asked.host;
                    let why = ["Network", "Other", "websocket", host, &bad.text()];
                    return Ok(Some(Err(why.map(str::to_owned).to_vec())));
                }
            };
            self.inbox.held.drain(..count);
            let mut inbox = std::mem::take(&mut self.inbox);
            if response.status == 101 {
                let (deflate, protocol) = match self.asked.check(&response)? {
                    Ok(agreed) => agreed,
                    Err(why) => return Ok(Some(Err(refusal(&response, why)))),
                };
                // Its first frames may have come along.
                self.line.unread(&std::mem::take(&mut inbox.held));
                let rules = Rules {
                    client: true,
                    deflate,
                    max: self.max,
                };
                let socket = Socket::over(self.line.clone(), rules, self.times, protocol)?;
                return Ok(Some(Ok(socket)));
            }
            self.line.until(Way::Read, wall_clock() + EXPLAINS_WITHIN);
            let framing = Decoder::new(response.head.body, ANY);
            let body = Body::new(&self.line, inbox, framing, None);
            self.refused = Some((response, body, Vec::new()));
        }
        let Some((response, body, read)) = &mut self.refused else {
            return Ok(None);
        };
        while has_body(response.status) && read.len() < EXPLAINS {
            match body.next(EXPLAINS - read.len()) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(None),
                Ok(octets) if !octets.is_empty() => read.extend(octets),
                _ => break,
            }
        }
        let mut why = text(&response.said)?;
        let explained = std::str::from_utf8(read).unwrap_or_default().trim();
        if !explained.is_empty() {
            why = format!("{why}: {explained}");
        }
        Ok(Some(Err(refusal(response, why))))
    }
}

fn refusal(response: &Response, why: String) -> Parts {
    vec!["Handshake".to_owned(), response.status.to_string(), why]
}

impl Asked {
    /// What a response that switches protocols agrees to, or why the client
    /// does not take it.
    fn check(&self, response: &Response) -> Result<Result<Agreed, String>, Halt> {
        let headers = &response.head.headers;
        let named = |name: &'static str| values(headers, name).next().unwrap_or_default();
        let refuse = |why: &str| Ok(Err(why.to_owned()));
        if !named("Upgrade").eq_ignore_ascii_case(b"websocket") {
            return refuse("the response does not upgrade to websocket");
        }
        if !lists(values(headers, "Connection"), "upgrade") {
            return refuse("the response's Connection header lacks upgrade");
        }
        if named("Sec-Websocket-Accept") != ws_accept_key(&self.key).as_bytes() {
            return refuse("the response's Sec-WebSocket-Accept does not match the key");
        }
        let chosen = values(headers, "Sec-Websocket-Extensions");
        let chosen = chosen.map(text).collect::<Result<Vec<_>, _>>()?;
        let deflate = !chosen.is_empty();
        if deflate {
            let list = chosen.join(", ");
            if !self.compress {
                let why = format!("the server chose an extension that was not offered: {list}");
                return Ok(Err(why));
            }
            let chosen = extensions(chosen.iter().map(String::as_str));
            if let Err(why) = chosen.and_then(|chosen| check_deflate(&chosen, &list)) {
                return Ok(Err(why));
            }
        }
        let protocol = text(named("Sec-Websocket-Protocol"))?;
        if !protocol.is_empty() && !self.protocols.contains(&protocol) {
            let why = "the server chose a subprotocol that was not offered";
            return Ok(Err(format!("{why}: {protocol}")));
        }
        Ok(Ok((deflate, protocol)))
    }
}

/// Why the extensions a server chose, listed in `list`, do not answer
/// [`OFFER`].
fn check_deflate(chosen: &[Extension], list: &str) -> Result<(), String> {
    let deflate = match chosen {
        [one] if one.name == DEFLATE => one,
        _ => {
            let why = "the server chose extensions that were not offered";
            return Err(format!("{why}: {list}"));
        }
    };
    let mut seen = BTreeSet::new();
    for (name, value) in &deflate.parameters {
        if !seen.insert(&**name) {
            return Err(format!("the server named {name} twice"));
        }
        match &**name {
            "server_no_context_takeover" | "client_no_context_takeover" => {
                if !value.is_empty() {
                    return Err(format!("the server gave {name} a value"));
                }
            }
            "server_max_window_bits" => {
                if !is_window(value) {
                    let value = quote(value.as_bytes());
                    return Err(format!("the server's {name} {value} is not 8 to 15"));
                }
            }
            _ => {
                return Err(format!(
                    "the server answered permessage-deflate with {name}, which was not offered"
                ))
            }
        }
    }
    match seen.contains("server_no_context_takeover") {
        true => Ok(()),
        false => Err(
            "the server took permessage-deflate without server_no_context_takeover, \
             which was offered"
                .to_owned(),
        ),
    }
}

impl Operation for Shakes {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let Some(shaken) = self.look()? else {
            let waker = &cx.waker();
            return Ok(Turn::Wait(Wants::Outside(match &self.put {
                Some(put) => put.wait(waker),
                None => self.line.wait(Way::Read, waker),
            })));
        };
        if shaken.is_err() {
            self.line.close();
        }
        Ok(Turn::Done(Tried(shaken).answer()))
    }
}

/// `http/host.ws_connect`.
pub(crate) fn connect(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let number = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let line = conn(a)?.line.clone();
    let (host, target): (&str, &str) = (argument(a, 1)?, argument(a, 2)?);
    let protocols: Vec<&str> = argument(a, 4)?;
    let compress = argument(a, 5)?;
    let key = base64_encode(&drawn::<16>()?, true);

    // A user agent of "" asks for none.
    let given = with_agent(argument(a, 3)?);
    let given = given.chunks_exact(2);
    let kept = given.filter(|pair| {
        let is_own = OWN.iter().any(|own| is(pair[0], own));
        !(is_own || pair[1].is_empty() && is(pair[0], "User-Agent"))
    });
    let mut headers: Vec<&str> = kept.flatten().copied().collect();
    let list = protocols.join(", ");
    headers.extend(["Upgrade", "websocket", "Connection", "Upgrade"]);
    headers.extend(["Sec-WebSocket-Key", &key, "Sec-WebSocket-Version", "13"]);
    if !protocols.is_empty() {
        headers.extend(["Sec-WebSocket-Protocol", &list]);
    }
    if compress {
        headers.extend(["Sec-WebSocket-Extensions", OFFER]);
    }
    let target = if target.is_empty() { "/" } else { target };
    let headers = headers_wire(headers, Vec::new());
    let head = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n");
    let shakes = Shakes {
        put: Some(Put::new(&line, head.into_bytes())),
        line,
        asked: Asked {
            host: host.to_owned(),
            key,
            protocols: protocols.into_iter().map(str::to_owned).collect(),
            compress,
        },
        max: number(6)?,
        times: Times {
            ping: number(7)?,
            idle: number(8)?,
        },
        inbox: Inbox::default(),
        refused: None,
    };
    begin(cx, shakes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(extensions: &str) -> Result<Agreed, String> {
        let asked = Asked {
            host: String::new(),
            key: "dGhlIHNhbXBsZSBub25jZQ==".to_owned(),
            protocols: Vec::new(),
            compress: true,
        };
        // The key and its answer are those of RFC 6455.
        let head = format!(
            "HTTP/1.1 101 Go on\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n{extensions}\r\n"
        );
        let read = read_response(head.as_bytes(), false, "GET");
        let (response, _) = read.ok().flatten().expect("a response");
        asked.check(&response).expect("text")
    }

    #[test]
    fn a_response_agrees_to_what_was_offered() {
        assert_eq!(checked(""), Ok((false, String::new())));
        let chosen = |list: &str| checked(&format!("Sec-WebSocket-Extensions: {list}\r\n"));
        let kept = "permessage-deflate; server_no_context_takeover";
        assert_eq!(chosen(kept), Ok((true, String::new())));
        let twice = chosen(&format!("{kept}; server_no_context_takeover"));
        assert!(twice.is_err_and(|why| why.contains("twice")));
        let bare = chosen("permessage-deflate");
        assert!(bare.is_err_and(|why| why.contains("without server_no_context_takeover")));
        let other = chosen("other");
        assert!(other.is_err_and(|why| why.contains("were not offered: other")));
    }
}
