//! `http/host`'s messages as a program reads them from its own readers and
//! writes them to its own writers (internal/stdhttp/wire.go).

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, Operation, Turn};
use crate::connection::answer;
use crate::http1::{
    asks_for_gzip, dump_request, flat, rarely_has_body, read_request, read_response, request_head,
    says, text, unsendable, with_agent, write_request, write_response, Decoder, Encoding, Head,
    Outgoing, Piece, ANY,
};
use crate::io_error::{Did, IoError};
use crate::streams::{Chunks, Reader, Stage, CHUNK};
use crate::url::Url;
use crate::value::{Answer, Tried};
use crate::writers::{Coder, Then, Writer, Writing};
use crate::{argument, Acting, Context, Reply};

/// `http/host`'s `Handle` of a message that was read whole.
struct Message {
    /// Its method, its target, its version, its host, its length, whether it
    /// closes the connection, and its status.
    first: Vec<String>,
    head: Head,
    trailers: Vec<String>,
    body: Bytes,
}

impl Opaque for Message {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

impl Message {
    fn parts(&self) -> Result<Vec<Vec<String>>, Halt> {
        let chunked = self.head.chunked.then(|| "chunked".to_owned());
        Ok(vec![
            self.first.clone(),
            flat(&self.head.headers)?,
            self.trailers.clone(),
            chunked.into_iter().collect(),
        ])
    }
}

/// The read of one message. It takes no octet past its end.
struct Read {
    from: Chunks,
    held: Vec<u8>,
    ended: bool,
    /// The method of the request a response answers, or `None` when it is a
    /// request that is read.
    method: Option<String>,
    /// The message but for its body, once its head is read.
    head: Option<(Vec<String>, Head, Decoder)>,
    body: Vec<u8>,
}

impl Read {
    /// Reads the head when it is all there, or says why it is none.
    fn head(&mut self) -> Result<Result<(), String>, Halt> {
        let read = match &self.method {
            None => read_request(&self.held, self.ended, ANY).map(|read| {
                read.map(|(request, count)| {
                    let first = (request.method, request.target, request.host, 0);
                    (first, request.head, count)
                })
            }),
            Some(method) => read_response(&self.held, self.ended, method).map(|read| {
                read.map(|(response, count)| {
                    let first = (String::new(), Vec::new(), Vec::new(), response.status);
                    (first, response.head, count)
                })
            }),
        };
        let ((method, target, host, status), head, count) = match read {
            Ok(Some(read)) => read,
            Ok(None) => return Ok(Ok(())),
            Err(bad) => return Ok(Err(bad.text())),
        };
        self.held.drain(..count);
        let (major, minor) = head.version;
        let first = vec![
            method,
            text(&target)?,
            major.to_string(),
            minor.to_string(),
            text(&host)?,
            head.length.to_string(),
            head.closes.to_string(),
            status.to_string(),
        ];
        let body = Decoder::new(head.body, ANY);
        self.head = Some((first, head, body));
        Ok(Ok(()))
    }

    /// Goes on with what is held, and answers how many octets to read next,
    /// or `None` when the message is read.
    fn step(&mut self) -> Result<Result<Option<usize>, String>, Halt> {
        // A head is whole at the end of a line alone.
        if self.head.is_none() && (self.ended || self.held.ends_with(b"\n")) {
            if let Err(why) = self.head()? {
                return Ok(Err(why));
            }
        }
        let Some((_, _, body)) = &mut self.head else {
            return Ok(Ok(Some(1)));
        };
        Ok(loop {
            match body.next(&mut self.held, self.ended, CHUNK) {
                Ok(Piece::Octets(octets)) => self.body.extend(octets),
                Ok(Piece::End) => break Ok(None),
                Ok(Piece::More) => {
                    let left = body
                        .left()
                        .map(|left| usize::try_from(left).unwrap_or(CHUNK));
                    break Ok(Some(left.unwrap_or(1).min(CHUNK)));
                }
                Err(error) => break Err(says(&error)),
            }
        })
    }
}

impl Operation for Read {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        let failed = |why: String| Turn::Done(Tried::<(), _>(Err(why)).answer());
        // The first time it is there to read.
        let mut max = 1;
        loop {
            match self.from.next(cx, max, answer.take())? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Ok(Some(octets))) => self.held.extend(octets),
                Turn::Done(Ok(None)) => self.ended = true,
                Turn::Done(Err(error)) => return Ok(failed(error.says()?)),
            }
            max = match self.step()? {
                Ok(Some(more)) => more,
                Ok(None) => break,
                Err(why) => return Ok(failed(why)),
            };
        }
        let gone = || Halt::malformed("a message with no head");
        let (first, head, body) = self.head.take().ok_or_else(gone)?;
        let message = Message {
            first,
            head,
            trailers: flat(body.trailers())?,
            body: Bytes::from(&self.body[..]),
        };
        Ok(Turn::Done(
            Tried::<_, ()>(Ok(Shared::new(message))).answer(),
        ))
    }
}

fn read(cx: &mut dyn Context, a: &[Value], method: Option<String>) -> Result<Reply, Halt> {
    let read = Read {
        from: Chunks::of(argument(a, 0)?),
        held: Vec::new(),
        ended: false,
        method,
        head: None,
        body: Vec::new(),
    };
    begin(cx, read)
}

/// A message on its way to a program's writer.
struct Write(Writing);

impl Operation for Write {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        Ok(match self.0.step(cx, answer)? {
            Turn::Wait(wants) => Turn::Wait(wants),
            Turn::Done(Ok(())) => Turn::Done(Tried::<_, ()>(Ok("")).answer()),
            Turn::Done(Err(error)) => Turn::Done(Tried::<(), _>(Err(error.says()?)).answer()),
        })
    }
}

/// Writes the octets to the writer, or answers them as text. An error is
/// `Err`'s.
fn send(
    cx: &mut dyn Context,
    to: Option<Shared<Writer>>,
    written: Result<Vec<u8>, String>,
) -> Result<Reply, Halt> {
    let octets = match (written, to) {
        (Err(why), _) => return answer(Tried::<(), _>(Err(why))),
        (Ok(octets), None) => return answer(Tried::<_, ()>(Ok(text(&octets)?))),
        (Ok(octets), Some(to)) => Writing::start(to, octets, Then::Nothing)?,
    };
    match octets {
        Ok(writing) => begin(cx, Write(writing)),
        Err(error) => answer(Tried::<(), _>(Err(error.says()?))),
    }
}

fn wire_request(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let op = argument::<&Int>(a, 0)?.saturated();
    let target: &str = argument(a, 3)?;
    let url = match Url::parse(target.as_bytes(), false) {
        Ok(url) => url,
        Err(why) => {
            let target = nomi_text::quote::quote(target.as_bytes());
            return answer(Tried::<(), _>(Err(format!("parse {target}: {why}"))));
        }
    };
    let (given, encodings): (Vec<&str>, Vec<&str>) = (argument(a, 4)?, argument(a, 7)?);
    let (trailers, body): (Vec<&str>, &[u8]) = (argument(a, 9)?, argument(a, 10)?);
    let host = match argument::<&str>(a, 5)? {
        "" => text(&url.host)?,
        host => host.to_owned(),
    };
    let headers = match op {
        2 | 3 => given,
        _ => with_agent(given),
    };
    let encoding = Encoding::of(&encodings);
    let mut out = Outgoing {
        method: argument(a, 2)?,
        headers: &headers,
        trailers: &trailers,
        length: match argument::<&Int>(a, 6)?.saturated() {
            ..=-1 if encoding == Encoding::None => body.len() as i64,
            length => length,
        },
        encoding,
        closes: argument(a, 8)?,
    };
    match op {
        0 | 1 => {
            let to = Some(argument(a, 1)?);
            let written = write_request(&url, &host, &mut out, op == 1, "", body)?;
            send(cx, to, written)
        }
        4 | 5 => {
            if let Some(why) = unsendable(&url, &out) {
                return send(cx, None, Err(why));
            }
            let extra = match asks_for_gzip(&out) {
                true => "Accept-Encoding: gzip\r\n",
                false => "",
            };
            let written = match op == 4 || body.is_empty() {
                true => write_request(&url, &host, &mut out, false, extra, body)?,
                false => {
                    // Go sends one of the length the request says in its place,
                    // which is none where the request says none.
                    let looks = out.length == 0 && out.encoding == Encoding::None;
                    let method = out.method;
                    out.frame(!(looks && (method.is_empty() || rarely_has_body(method))));
                    request_head(&url, &host, &out, false, extra)?.map(String::into_bytes)
                }
            };
            send(cx, None, written)
        }
        2 | 3 => {
            let body = (op == 2).then_some(body);
            let dump = dump_request(&url, &host, &out, &encodings, body)?;
            send(cx, None, Ok(dump))
        }
        _ => Err(Halt::malformed("a request written in no way there is")),
    }
}

fn wire_response(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let op = int(0)?;
    let (headers, encodings): (Vec<&str>, Vec<&str>) = (argument(a, 5)?, argument(a, 7)?);
    let (trailers, body): (Vec<&str>, &[u8]) = (argument(a, 9)?, argument(a, 10)?);
    let encoding = Encoding::of(&encodings);
    let out = Outgoing {
        method: argument(a, 11)?,
        headers: &headers,
        trailers: &trailers,
        length: match int(6)? {
            ..=-1 if encoding == Encoding::None => body.len() as i64,
            length => length,
        },
        encoding,
        closes: argument(a, 8)?,
    };
    let to = if op == 0 { Some(argument(a, 1)?) } else { None };
    let body = (op < 2).then_some(body);
    let written = write_response(int(2)?, (int(3)?, int(4)?), out, body);
    send(cx, to, written)
}

const CHUNKED: &str = "<chunked>";

/// What a stream in chunks holds.
struct Unchunked {
    from: Chunks,
    held: Vec<u8>,
    ended: bool,
    chunks: Decoder,
}

impl Stage for Unchunked {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        // An answer is of the read that waited for it.
        let mut reads = answer.is_some();
        loop {
            if reads {
                match self.from.next(cx, CHUNK, answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(Ok(Some(octets))) => self.held.extend(octets),
                    Turn::Done(Ok(None)) => self.ended = true,
                    Turn::Done(Err(error)) => return Ok(Turn::Done(Err(error))),
                }
            }
            let next = self.chunks.next(&mut self.held, self.ended, CHUNK);
            return Ok(Turn::Done(match next {
                Ok(Piece::Octets(octets)) => Ok(Some(octets)),
                Ok(Piece::End) => Ok(None),
                Ok(Piece::More) => {
                    reads = true;
                    continue;
                }
                Err(error) => Err(match IoError::of("read", CHUNKED, &error) {
                    IoError::Other { .. } => IoError::Corrupt {
                        path: CHUNKED.into(),
                        reason: "the chunked encoding is malformed".into(),
                    },
                    error => error,
                }),
            }));
        }
    }
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.wire_read_request" => |cx, a| read(cx, a, None),
        "http/host.wire_read_response" => |cx, a| {
            let method = argument::<&str>(a, 1)?.to_owned();
            read(cx, a, Some(method))
        },
        "http/host.wire_parts" => |_, a| {
            let message: Shared<Message> = argument(a, 0)?;
            answer(message.parts()?)
        },
        "http/host.wire_body" => |_, a| {
            let message: Shared<Message> = argument(a, 0)?;
            answer(message.body.clone())
        },
        "http/host.wire_request" => wire_request,
        "http/host.wire_response" => wire_response,
        "http/host.chunked_reader" => |_, a| {
            let unchunked = Unchunked {
                from: Chunks::of(argument(a, 0)?),
                held: Vec::new(),
                ended: false,
                chunks: Decoder::chunks(),
            };
            answer(Reader::through(CHUNKED, unchunked))
        },
        "http/host.chunked_writer" => {
            |_, a| answer(Writer::encoded(Coder::Chunked, argument(a, 0)?))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    #[test]
    fn what_is_written_in_chunks_is_read_from_them() {
        let mut cx = Caller::default();
        let to = Writer::memory();
        let writer = cx.call("http/host.chunked_writer", &[to.clone().answer()]);
        let one = std::slice::from_ref(&writer);
        cx.must("io.Writer.write_text", &[writer.clone(), "some ".answer()]);
        cx.must("io.Writer.write_text", &[writer.clone(), "text".answer()]);
        cx.must("io.Writer.flush", one);
        cx.must("io.Writer.flush", one);
        cx.must("io.Writer.write_text", &[writer.clone(), "s".answer()]);
        cx.must("io.Writer.close", one);
        let written = to.collected();
        assert_eq!(&written[..], b"9\r\nsome text\r\n1\r\ns\r\n0\r\n");
        // The end of the trailers is the program's to write.
        let whole = [&written[..], b"\r\n"].concat();
        let reader = Reader::held("", &whole).answer();
        let reader = cx.call("http/host.chunked_reader", &[reader]);
        let read = cx.must("io.Reader.read_all", &[reader]);
        assert_eq!(
            shown(&read),
            shown(&Bytes::from(&b"some texts"[..]).answer())
        );
    }

    #[test]
    fn a_reader_that_fails_is_named_in_the_reason() {
        let mut cx = Caller::default();
        let reader = Reader::held("a", b"").answer();
        cx.call("io.Reader.close", std::slice::from_ref(&reader));
        let read = cx.call("http/host.wire_read_request", &[reader]);
        assert_eq!(shown(&read), "Err(\"io.Error  \")");
    }
}
