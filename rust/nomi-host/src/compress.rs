//! std's `compress`: gzip, zlib and raw deflate over `nomi-crypto`, whole or
//! as streams (internal/stdcompress).
//!
//! A reader of either kind is a [`Stage`] over the reader it reads, and the
//! writer is one that `writers` sends on through an [`Encoder`]. Each leaves
//! the stream below it open.

use nomi_crypto::compress::{self, Decoder, Encoder, Encoding, Failure, Format, Step, SOURCE_READ};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Shared, Value};

use crate::ask::Turn;
use crate::io_error::{At, Did, IoError};
use crate::streams::{Chunks, Reader, Stage};
use crate::value::{Answer, Outcome};
use crate::writers::{Coder, Writer};
use crate::{argument, four, two, Acting, Context, Pure, Reply};

/// How much an encoding reader takes of its source at once.
const PIECE: usize = 32 << 10;

/// What a stream of `format` that cannot be decoded fails with.
fn corrupt(format: Format, failure: &Failure) -> IoError {
    let name = format.stream_name();
    match failure.stream_reason(format) {
        Some(reason) => IoError::Corrupt {
            path: name.into(),
            reason: reason.into(),
        },
        None => IoError::at(At::Truncated, name),
    }
}

/// `host.reader`'s: what the bytes of a reader decompress to.
struct Decoding {
    format: Format,
    decoder: Decoder,
    from: Chunks,
    /// Whether a read of the source has not ended.
    waiting: bool,
    /// How the source failed.
    source: Option<IoError>,
    /// Why there is nothing more to decode.
    failed: Option<IoError>,
}

impl Stage for Decoding {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        // A read that was given up part-way is not taken up again.
        if std::mem::take(&mut self.waiting) && answer.is_none() {
            self.from.give_up();
            let name = self.format.stream_name();
            self.failed = Some(IoError::other("read", name, "EINTR"));
        }
        if let Some(error) = &self.failed {
            return Ok(Turn::Done(Err(error.clone())));
        }
        loop {
            match self.decoder.step() {
                Step::Piece(piece) => return Ok(Turn::Done(Ok(Some(piece)))),
                Step::End => return Ok(Turn::Done(Ok(None))),
                Step::Failed(failure) => {
                    let error = corrupt(self.format, &failure);
                    self.failed = Some(error.clone());
                    return Ok(Turn::Done(Err(error)));
                }
                Step::SourceFailed => {
                    let error = self.source.clone();
                    let error = error.ok_or_else(|| Halt::malformed("a source that failed"))?;
                    return Ok(Turn::Done(Err(error)));
                }
                Step::Need => match self.from.next(cx, SOURCE_READ, answer.take())? {
                    Turn::Wait(wants) => {
                        self.waiting = true;
                        return Ok(Turn::Wait(wants));
                    }
                    Turn::Done(Ok(Some(octets))) => self.decoder.feed(&octets),
                    Turn::Done(Ok(None)) => self.decoder.end(),
                    Turn::Done(Err(error)) => {
                        self.source = Some(error);
                        self.decoder.source_failed();
                    }
                },
            }
        }
    }
}

/// `host.encoding_reader`'s: the bytes of a reader compressed. Those of one
/// read can be decoded without the next.
struct Compressing {
    encoder: Encoder,
    from: Chunks,
    ended: bool,
}

impl Stage for Compressing {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        while !self.ended {
            let compressed = match self.from.next(cx, PIECE, answer.take())? {
                Turn::Done(Ok(Some(octets))) => {
                    let mut compressed = self.encoder.write(&octets);
                    compressed.extend(self.encoder.flush());
                    compressed
                }
                Turn::Done(Ok(None)) => {
                    self.ended = true;
                    self.encoder.close()
                }
                waits_or_failed => return Ok(waits_or_failed),
            };
            if !compressed.is_empty() {
                return Ok(Turn::Done(Ok(Some(compressed))));
            }
        }
        Ok(Turn::Done(Ok(None)))
    }
}

/// How to compress: what each of the functions that do takes around its
/// second argument.
fn encoding(a: &[Value]) -> Result<Encoding<'_>, Halt> {
    Ok(Encoding {
        format: Format::from_number(argument(a, 0)?),
        level: argument(a, 2)?,
        name: argument(a, 3)?,
        comment: argument(a, 4)?,
        modified: argument::<&Int>(a, 5)?.saturated(),
        os: argument::<&Int>(a, 6)?.saturated(),
        dictionary: argument(a, 7)?,
    })
}

/// A failure as `std::compress` reads it: its kind, 0 for none, the format
/// that was found and the reason.
fn parts(failure: Option<&Failure>) -> (i64, i64, String) {
    failure.map_or((0, -1, String::new()), |failure| {
        (failure.kind(), failure.found(), failure.reason().to_owned())
    })
}

fn decode(format: i64, data: &[u8], max: &Int, dictionary: Option<&[u8]>) -> impl Outcome {
    let format = Format::from_number(format);
    let decoded = compress::decode(format, data, max.saturated(), dictionary);
    let (kind, found, reason) = parts(decoded.as_ref().err());
    let octets = decoded.unwrap_or_default();
    (Bytes::from(&octets[..]), kind, found, reason)
}

fn decode_at(a: &[Value]) -> Result<Value, Halt> {
    let format = Format::from_number(argument(a, 0)?);
    let (offset, max): (&Int, &Int) = (argument(a, 2)?, argument(a, 3)?);
    let (offset, max) = (offset.saturated(), max.saturated());
    let decoded = compress::decode_at(format, argument(a, 1)?, offset, max, argument(a, 4)?);
    let (kind, found, reason) = parts(decoded.as_ref().err());
    let (octets, end) = decoded.unwrap_or_default();
    (Bytes::from(&octets[..]), end, kind, found, reason).outcome()
}

fn gzip_header(data: &[u8], offset: &Int) -> impl Outcome {
    let read = compress::gzip_header(data, offset.saturated());
    let (kind, found, reason) = parts(read.as_ref().err());
    let header = read.unwrap_or_default();
    let (modified, os) = (header.modified, header.os);
    (
        header.name,
        header.comment,
        modified,
        os,
        kind,
        found,
        reason,
    )
}

pub(crate) fn pure(name: &str) -> Option<Pure> {
    Some(match name {
        "compress/host.encode" => |a| {
            let encoded = compress::encode(&encoding(a)?, argument(a, 1)?);
            Bytes::from(&encoded[..]).outcome()
        },
        "compress/host.decode" => |a| four(a, decode),
        "compress/host.decode_at" => decode_at,
        "compress/host.gzip_header" => |a| two(a, gzip_header),
        _ => return None,
    })
}

/// The functions that make a stream over another.
pub(crate) fn acting(name: &str) -> Option<Acting> {
    fn reader(format: Format, stage: impl Stage + 'static) -> Result<Reply, Halt> {
        let reader = Reader::through(format.stream_name(), stage);
        Ok(Reply::Value(reader.answer()))
    }
    Some(match name {
        "compress/host.reader" => |_, a| {
            let format = Format::from_number(argument(a, 0)?);
            let decoding = Decoding {
                format,
                decoder: Decoder::new(format, argument(a, 2)?),
                from: Chunks::of(argument(a, 1)?),
                waiting: false,
                source: None,
                failed: None,
            };
            reader(format, decoding)
        },
        "compress/host.encoding_reader" => |_, a| {
            let encoding = encoding(a)?;
            let compressing = Compressing {
                encoder: Encoder::new(&encoding),
                from: Chunks::of(argument(a, 1)?),
                ended: false,
            };
            reader(encoding.format, compressing)
        },
        "compress/host.writer" => |_, a| {
            let sink: Shared<Writer> = argument(a, 1)?;
            let writer = Writer::encoded(
                Coder::Compressed(Box::new(Encoder::new(&encoding(a)?))),
                sink,
            );
            Ok(Reply::Value(writer.answer()))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::streams::locked;
    use crate::testing::{shown, Caller};
    use crate::value::Tried;
    use crate::writers::Sink;
    use crate::Wants;

    const TEXT: &str = "one line of text, and one line of text, and another";

    fn number(n: i64) -> Value {
        n.answer()
    }

    fn octets(data: &[u8]) -> Value {
        Bytes::from(data).answer()
    }

    /// `encode`'s arguments, or a stream's, around what it compresses.
    fn around(format: i64, of: Value) -> [Value; 8] {
        let none = None::<Bytes>.answer();
        let (name, comment) = ("a".answer(), "".answer());
        let level = number(-1);
        [
            number(format),
            of,
            level,
            name,
            comment,
            number(0),
            number(255),
            none,
        ]
    }

    fn reader(cx: &mut Caller, format: i64, source: Value) -> Value {
        let args = [number(format), source, None::<Bytes>.answer()];
        cx.call("compress/host.reader", &args)
    }

    fn decoded(cx: &mut Caller, format: i64, compressed: Value) -> Value {
        let Value::Bytes(data) = compressed else {
            panic!("no octets: {compressed:?}");
        };
        let reader = reader(cx, format, Reader::held("<bytes>", &data).answer());
        cx.must("io.Reader.read_all", &[reader])
    }

    #[test]
    fn a_stream_reads_back_what_was_written() {
        let mut cx = Caller::default();
        for format in 0..3 {
            let encoded = cx.call(
                "compress/host.encode",
                &around(format, octets(TEXT.as_bytes())),
            );
            let read = decoded(&mut cx, format, encoded);
            assert_eq!(shown(&read), shown(&octets(TEXT.as_bytes())));

            let source = Reader::held("<bytes>", TEXT.as_bytes()).answer();
            let encoding = cx.call("compress/host.encoding_reader", &around(format, source));
            let encoded = cx.must("io.Reader.read_all", &[encoding]);
            let read = decoded(&mut cx, format, encoded);
            assert_eq!(shown(&read), shown(&octets(TEXT.as_bytes())));
        }
    }

    /// The first half can be decoded once it is flushed, and the writer below
    /// takes more after the compressor is closed.
    #[test]
    fn a_writer_flushes_and_leaves_its_sink_open() {
        let mut cx = Caller::default();
        let sink = Writer::memory();
        let writer = cx.call("compress/host.writer", &around(2, sink.clone().answer()));
        let half = [writer.clone(), octets(b"first")];
        cx.must("io.Writer.write", &half);
        assert!(sink.collected().is_empty());
        cx.must("io.Writer.flush", std::slice::from_ref(&writer));
        // An empty last block is what the stream has yet to say.
        let first = octets(&[&sink.collected()[..], &[1, 0, 0, 0xff, 0xff]].concat());
        assert_eq!(shown(&decoded(&mut cx, 2, first)), shown(&octets(b"first")));

        cx.must("io.Writer.write", &[writer.clone(), octets(b" second")]);
        cx.must("io.Writer.close", std::slice::from_ref(&writer));
        let whole = sink.collected().answer();
        let read = decoded(&mut cx, 2, whole);
        assert_eq!(shown(&read), shown(&octets(b"first second")));
        cx.must("io.Writer.write", &[sink.answer(), octets(b"more")]);
        let closed = cx.call("io.Writer.write", &[writer, octets(b"x")]);
        assert_eq!(shown(&closed), "Err(Closed())");
    }

    /// Takes so many writes, and then fails.
    struct Failing(Arc<Mutex<usize>>);

    impl Sink for Failing {
        fn write(&mut self, _: i64, _: &[u8]) -> Did<()> {
            let mut left = locked(&self.0);
            *left = left.checked_sub(1).ok_or(IoError::at(At::NoSpace, "f"))?;
            Ok(())
        }

        fn commit(&mut self) -> Did<()> {
            Ok(())
        }
    }

    /// Nothing is compressed after what the sink refused, even when the sink
    /// would take more again.
    #[test]
    fn a_sink_that_fails_ends_the_writer() {
        let mut cx = Caller::default();
        // The header, and the first flush.
        let left = Arc::new(Mutex::new(2));
        let sink = Writer::over(Box::new(Failing(left.clone())), false);
        let writer = cx.call("compress/host.writer", &around(0, sink.answer()));
        let write = [writer.clone(), octets(b"a")];
        cx.must("io.Writer.write", &write);
        cx.must("io.Writer.flush", std::slice::from_ref(&writer));
        for name in ["io.Writer.flush", "io.Writer.flush", "io.Writer.close"] {
            cx.call("io.Writer.write", &write);
            let failed = cx.call(name, std::slice::from_ref(&writer));
            assert_eq!(shown(&failed), "Err(NoSpace(\"f\"))", "{name}");
            *locked(&left) = 9;
        }
    }

    #[test]
    fn a_stream_that_is_not_the_format_says_so() {
        let mut cx = Caller::default();
        let zlib = cx.call("compress/host.encode", &around(1, octets(b"text")));
        let Value::Bytes(zlib) = zlib else {
            panic!("no octets");
        };
        let mut failed = |format, data: &[u8]| {
            let source = Reader::held("<bytes>", data).answer();
            let reader = reader(&mut cx, format, source);
            shown(&cx.call("io.Reader.read_all", &[reader]))
        };
        let wrong = "the stream is zlib data, not gzip";
        let want = format!("Err(Corrupt(\"<gzip>\", {wrong:?}))");
        assert_eq!(failed(0, &zlib), want);
        let short = &zlib[..zlib.len() - 1];
        assert_eq!(failed(1, short), "Err(Truncated(\"<zlib>\"))");
    }

    /// The program's function is asked for the source, and the read is given
    /// up: the decoder is part-way, and no later read goes on with it.
    #[test]
    fn a_read_given_up_part_way_ends_the_reader() {
        let mut cx = Caller::default();
        let source = Reader::pulled("<fn>", Value::Unit).answer();
        let reader = reader(&mut cx, 0, source.clone());
        let ask = |cx: &mut Caller, from: &Value| match cx
            .begin("io.Reader.read_all", std::slice::from_ref(from))
        {
            Reply::Ask(ask) => ask,
            Reply::Value(value) => panic!("it answers {value:?}"),
        };
        let asked = ask(&mut cx, &reader);
        assert!(matches!(asked.wants(), Wants::Chunk(_)));
        drop(asked);
        let failed = cx.call("io.Reader.read_all", std::slice::from_ref(&reader));
        let want = r#"Err(Other("read", "<gzip>", "EINTR"))"#;
        assert_eq!(shown(&failed), want);

        // The source is free again, and answers another read.
        let asked = ask(&mut cx, &source);
        let end = Tried::<_, ()>(Ok(None::<Bytes>)).answer();
        let read = asked.answer(&mut cx, &end);
        assert!(matches!(read, Ok(Reply::Value(_))));
    }
}
