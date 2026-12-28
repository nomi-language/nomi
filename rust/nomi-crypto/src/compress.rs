//! `std::compress::host`: gzip, zlib and raw deflate.
//!
//! Decoding is exact: the output, each failure and its reason, how many bytes
//! a stream took, and the size of each piece a [`Decoder`] answers. Encoding
//! is held by round trip, since the compressor is `miniz_oxide`'s and finds
//! other matches than Go's. A gzip or zlib header and its checksum are exact.
//!
//! [`Decoder`] and [`Encoder`] are the streams (`host.reader`, `host.writer`
//! and `host.encoding_reader`). Neither reads or writes anything: the caller
//! moves the bytes, so a source or a sink that a program makes can be run by
//! the engine in between.

use crate::inflate::{Fault, Inflate, Input, Piece, Stop};
use miniz_oxide::deflate::core::{
    compress_to_output, create_comp_flags_from_zip_params, CompressionStrategy, CompressorOxide,
    TDEFLFlush,
};

/// A format as `std::compress` numbers it. Any other number is gzip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Gzip,
    Zlib,
    Deflate,
}

impl Format {
    pub fn from_number(number: i64) -> Format {
        match number {
            1 => Format::Zlib,
            2 => Format::Deflate,
            _ => Format::Gzip,
        }
    }

    pub fn number(self) -> i64 {
        self as i64
    }

    /// The name a stream's `io.Error` carries.
    pub fn stream_name(self) -> &'static str {
        match self {
            Format::Gzip => "<gzip>",
            Format::Zlib => "<zlib>",
            Format::Deflate => "<deflate>",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Format::Gzip => "gzip",
            Format::Zlib => "zlib",
            Format::Deflate => "raw deflate",
        }
    }
}

/// Why data could not be decoded. The kind, the format found and the reason
/// are what `std::compress` makes its `Error` from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Failure {
    Corrupt(String),
    Truncated,
    /// The data decodes to more than was asked for.
    TooLarge,
    /// The first bytes show another format.
    WrongFormat(Format),
}

impl Failure {
    /// The kind's number. 0 is no failure.
    pub fn kind(&self) -> i64 {
        match self {
            Failure::Corrupt(_) => 1,
            Failure::Truncated => 2,
            Failure::TooLarge => 3,
            Failure::WrongFormat(_) => 4,
        }
    }

    /// The number of the format the first bytes show, or -1.
    pub fn found(&self) -> i64 {
        match self {
            Failure::WrongFormat(format) => format.number(),
            _ => -1,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Failure::Corrupt(reason) => reason,
            _ => "",
        }
    }

    /// The reason a stream's `io.Corrupt` gives, or `None` for a stream cut
    /// short, which is `io.Truncated`.
    pub fn stream_reason(&self, format: Format) -> Option<String> {
        match self {
            Failure::Truncated => None,
            Failure::WrongFormat(found) => Some(format!(
                "the stream is {} data, not {}",
                found.name(),
                format.name()
            )),
            _ => Some(self.reason().to_string()),
        }
    }
}

/// The format a stream's first two bytes show.
fn sniff(start: &[u8]) -> Option<Format> {
    let &[a, b, ..] = start else {
        return None;
    };
    if [a, b] == [0x1f, 0x8b] {
        return Some(Format::Gzip);
    }
    zlib_header([a, b]).then_some(Format::Zlib)
}

fn zlib_header(start: [u8; 2]) -> bool {
    start[0] & 0x0f == 8 && start[0] >> 4 <= 7 && u16::from_be_bytes(start).is_multiple_of(31)
}

fn failure(fault: Fault, format: Format, start: &[u8]) -> Failure {
    let corrupt = |reason: &str| Failure::Corrupt(reason.to_string());
    if fault == Fault::Header || (format == Format::Deflate && matches!(fault, Fault::Corrupt(_))) {
        if let Some(found) = sniff(start).filter(|found| *found != format) {
            return Failure::WrongFormat(found);
        }
    }
    match fault {
        Fault::Truncated | Fault::Source => Failure::Truncated,
        Fault::Header => corrupt("the header is not valid"),
        Fault::Checksum => corrupt("the checksum does not match the data"),
        Fault::Dictionary => corrupt("the stream needs the preset dictionary it was written with"),
        Fault::Corrupt(at) => {
            Failure::Corrupt(format!("the compressed data is not valid at byte {at}"))
        }
        Fault::NoProgress => corrupt("multiple Read calls return no data or error"),
    }
}

/// What a gzip member's header says.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Header {
    pub name: String,
    pub comment: String,
    /// The modification time in Unix seconds, or 0 for none.
    pub modified: i64,
    pub os: i64,
}

/// What [`Decoder::step`] comes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// More of the source is needed: [`Decoder::feed`], [`Decoder::end`] or
    /// [`Decoder::source_failed`], and then `step` again.
    Need,
    /// A piece of the output, at most 32 KiB.
    Piece(Vec<u8>),
    End,
    Failed(Failure),
    /// The source failed, and its own error is the stream's.
    SourceFailed,
}

/// How many bytes of its source a stream reads at once.
pub const SOURCE_READ: usize = 4096;

/// How many times in a row a source may give nothing.
const EMPTY_READS: usize = 100;

enum Part {
    Header,
    Data(Box<Inflate>),
    Trailer,
}

/// A stream being decoded. It asks for more of its source only when what it
/// has does not decide the next piece.
pub struct Decoder {
    format: Format,
    dictionary: Vec<u8>,
    input: Input,
    /// The source's first two bytes, which show its format.
    start: Vec<u8>,
    empty_reads: usize,
    part: Part,
    /// Whether another gzip member may follow this one.
    members: bool,
    header: Header,
    check: Check,
    /// Output that is complete but for what its end's checks say.
    held: Vec<u8>,
    outcome: Option<Stop>,
    /// Whether a header has been read.
    started: bool,
}

impl Decoder {
    /// `host.reader`'s decoder. `dictionary` is zlib's or raw deflate's preset
    /// dictionary.
    pub fn new(format: Format, dictionary: Option<&[u8]>) -> Decoder {
        let dictionary = dictionary.unwrap_or_default().to_vec();
        Decoder {
            format,
            input: Input::default(),
            start: Vec::new(),
            empty_reads: 0,
            part: match format {
                Format::Deflate => Part::Data(Box::new(Inflate::new(&dictionary))),
                _ => Part::Header,
            },
            dictionary,
            members: true,
            header: Header::default(),
            check: Check::new(format),
            held: Vec::new(),
            outcome: None,
            started: format == Format::Deflate,
        }
    }

    /// The source's next bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        let missing = 2 - self.start.len();
        self.start
            .extend_from_slice(&bytes[..bytes.len().min(missing)]);
        self.input.feed(bytes);
        self.empty_reads = if bytes.is_empty() {
            self.empty_reads + 1
        } else {
            0
        };
        if self.empty_reads == EMPTY_READS {
            self.input.ended = Some(Fault::NoProgress);
        }
    }

    /// The source has no more.
    pub fn end(&mut self) {
        self.input.ended = Some(Fault::Truncated);
    }

    /// The source failed. A stream whose header is not read yet starts over
    /// when it is read again, and any other answers the failure from then on.
    pub fn source_failed(&mut self) {
        self.input.ended = Some(Fault::Source);
    }

    /// The next step of decoding.
    pub fn step(&mut self) -> Step {
        loop {
            match self.outcome {
                Some(_) if !self.held.is_empty() => {
                    return Step::Piece(std::mem::take(&mut self.held));
                }
                Some(Stop::Fault(Fault::Source)) => {
                    if !self.started {
                        self.outcome = None;
                        self.input = Input::default();
                    }
                    return Step::SourceFailed;
                }
                Some(Stop::Fault(fault)) => {
                    return Step::Failed(failure(fault, self.format, &self.start));
                }
                Some(_) => return Step::End,
                None => {}
            }
            let result = match &mut self.part {
                Part::Header => self.read_header(),
                Part::Data(_) => match self.read_data() {
                    (piece, None) => return Step::Piece(piece),
                    (piece, Some(Stop::End)) => {
                        self.held = piece;
                        self.part = Part::Trailer;
                        Ok(())
                    }
                    (piece, Some(stop)) => {
                        self.held = piece;
                        Err(stop)
                    }
                },
                Part::Trailer => self.read_trailer(),
            };
            match result {
                Err(Stop::Need) => return Step::Need,
                Err(stop) => self.outcome = Some(stop),
                Ok(()) if matches!(self.part, Part::Data(_)) && !self.held.is_empty() => {
                    return Step::Piece(std::mem::take(&mut self.held));
                }
                Ok(()) => {}
            }
        }
    }

    /// What Go's own reader of the format says of how the stream failed, which
    /// is what an HTTP client shows of a body. `None` when it has not, or when
    /// that is the source's to say.
    pub fn says(&self) -> Option<String> {
        let Some(Stop::Fault(fault)) = self.outcome else {
            return None;
        };
        let of_format = |what: &str| Some(format!("{}: invalid {what}", self.format.name()));
        match fault {
            Fault::Source => None,
            Fault::Truncated => Some("unexpected EOF".to_owned()),
            Fault::Header => of_format("header"),
            Fault::Checksum => of_format("checksum"),
            Fault::Dictionary => of_format("dictionary"),
            Fault::Corrupt(at) => Some(format!("flate: corrupt input before offset {at}")),
            Fault::NoProgress => Some("multiple Read calls return no data or error".to_owned()),
        }
    }

    fn read_data(&mut self) -> Piece {
        let Part::Data(inflate) = &mut self.part else {
            return (Vec::new(), None);
        };
        let read = inflate.read(&mut self.input);
        self.check.update(&read.0);
        read
    }

    /// Reads a member's header, whole or not at all.
    fn read_header(&mut self) -> Result<(), Stop> {
        let at = self.input.at;
        let result = match self.format {
            Format::Gzip if self.started && self.input.is_done() => Err(Stop::End),
            Format::Gzip => gzip_member(&mut self.input).map(|header| {
                self.header = header;
                Inflate::new(&[])
            }),
            _ => zlib_start(&mut self.input, &self.dictionary),
        };
        match result {
            Ok(inflate) => {
                self.part = Part::Data(Box::new(inflate));
                self.started = true;
                Ok(())
            }
            Err(stop) => {
                if stop == Stop::Need {
                    self.input.at = at;
                }
                Err(stop)
            }
        }
    }

    /// Reads what follows the data. A gzip stream goes on with the next
    /// member's header.
    fn read_trailer(&mut self) -> Result<(), Stop> {
        let at = self.input.at;
        match self.check.matches(&mut self.input) {
            Err(Stop::Need) => {
                self.input.at = at;
                Err(Stop::Need)
            }
            Err(stop) => Err(stop),
            Ok(false) => Err(Stop::Fault(Fault::Checksum)),
            Ok(true) if self.format == Format::Gzip && self.members => {
                self.check = Check::new(self.format);
                self.part = Part::Header;
                Ok(())
            }
            Ok(true) => Err(Stop::End),
        }
    }

    /// Everything the stream decodes to, when that is at most `max` bytes.
    fn read_all(&mut self, max: i64) -> Result<Vec<u8>, Failure> {
        // One byte past `max` is read, and shows that there is more.
        let limit = i128::from(max) + 1;
        let mut out = Vec::new();
        if limit <= 0 {
            // Go reads the header before it looks at the limit.
            let result = match self.part {
                Part::Header => self.read_header(),
                _ => Ok(()),
            };
            return Err(match result {
                Err(Stop::Fault(fault)) => failure(fault, self.format, &self.start),
                _ => Failure::TooLarge,
            });
        }
        loop {
            match self.step() {
                Step::Piece(piece) => {
                    out.extend_from_slice(&piece);
                    let length = out.len() as i128;
                    let failing = matches!(self.outcome, Some(Stop::Fault(_)));
                    if length > limit || (length == limit && !failing) {
                        return Err(Failure::TooLarge);
                    }
                }
                Step::End => return Ok(out),
                Step::Failed(failure) => return Err(failure),
                Step::Need | Step::SourceFailed => return Err(Failure::Truncated),
            }
        }
    }
}

/// A gzip member's header (RFC 1952 section 2.3), up to its data.
fn gzip_member(input: &mut Input) -> Result<Header, Stop> {
    let header = Stop::Fault(Fault::Header);
    let mut crc = crc32fast::Hasher::new();
    let fixed: [u8; 10] = input.take()?;
    if fixed[..3] != [0x1f, 0x8b, 8] {
        return Err(header);
    }
    crc.update(&fixed);
    let flags = fixed[3];
    let modified = u32::from_le_bytes([fixed[4], fixed[5], fixed[6], fixed[7]]);
    if flags & 0x04 != 0 {
        let size: [u8; 2] = input.take()?;
        crc.update(&size);
        for _ in 0..u16::from_le_bytes(size) {
            crc.update(&[input.byte()?]);
        }
    }
    let mut text = |present: bool| -> Result<String, Stop> {
        let mut text = String::new();
        if !present {
            return Ok(text);
        }
        // Go reads the text and the NUL after it into 512 bytes.
        for _ in 0..512 {
            let byte = input.byte()?;
            crc.update(&[byte]);
            if byte == 0 {
                return Ok(text);
            }
            text.push(char::from(byte));
        }
        Err(header)
    };
    let name = text(flags & 0x08 != 0)?;
    let comment = text(flags & 0x10 != 0)?;
    if flags & 0x02 != 0 {
        let stored: [u8; 2] = input.take()?;
        if u32::from(u16::from_le_bytes(stored)) != crc.finalize() & 0xffff {
            return Err(header);
        }
    }
    Ok(Header {
        name,
        comment,
        modified: i64::from(modified),
        os: i64::from(fixed[9]),
    })
}

/// A zlib stream's header (RFC 1950 section 2.2), and its data's decoder. The
/// dictionary is used only by a stream that names it.
fn zlib_start(input: &mut Input, dictionary: &[u8]) -> Result<Inflate, Stop> {
    let start: [u8; 2] = input.take()?;
    if !zlib_header(start) {
        return Err(Fault::Header.into());
    }
    if start[1] & 0x20 == 0 {
        return Ok(Inflate::new(&[]));
    }
    if u32::from_be_bytes(input.take()?) != adler2::adler32_slice(dictionary) {
        return Err(Fault::Dictionary.into());
    }
    Ok(Inflate::new(dictionary))
}

/// The check of the uncompressed data that a format's trailer holds.
enum Check {
    Gzip { crc: crc32fast::Hasher, size: u32 },
    Zlib(adler2::Adler32),
    None,
}

impl Check {
    fn new(format: Format) -> Check {
        match format {
            Format::Gzip => Check::Gzip {
                crc: crc32fast::Hasher::new(),
                size: 0,
            },
            Format::Zlib => Check::Zlib(adler2::Adler32::new()),
            Format::Deflate => Check::None,
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Check::Gzip { crc, size } => {
                crc.update(data);
                *size = size.wrapping_add(data.len() as u32);
            }
            Check::Zlib(adler) => adler.write_slice(data),
            Check::None => {}
        }
    }

    /// The trailer of the data so far.
    fn trailer(&self) -> Vec<u8> {
        match self {
            Check::Gzip { crc, size } => {
                let crc = crc.clone().finalize().to_le_bytes();
                [crc, size.to_le_bytes()].concat()
            }
            Check::Zlib(adler) => adler.checksum().to_be_bytes().to_vec(),
            Check::None => Vec::new(),
        }
    }

    /// Reads a trailer, and answers whether it is this data's.
    fn matches(&self, input: &mut Input) -> Result<bool, Stop> {
        let mut same = true;
        for byte in self.trailer() {
            same &= input.byte()? == byte;
        }
        Ok(same)
    }
}

/// What an encoder writes: the format, the level, gzip's header and zlib's or
/// raw deflate's preset dictionary.
#[derive(Clone, Debug)]
pub struct Encoding<'a> {
    pub format: Format,
    /// -1 to 9. Any other is -1, the default.
    pub level: i64,
    pub name: &'a str,
    pub comment: &'a str,
    pub modified: i64,
    pub os: i64,
    pub dictionary: Option<&'a [u8]>,
}

/// A stream being encoded (`host.writer`, and `host.encoding_reader` with a
/// flush after each read of its source). Each method answers the bytes to pass
/// on. The header comes with the first of them.
pub struct Encoder {
    /// Written before the first compressed byte, and empty after.
    header: Vec<u8>,
    compressor: Box<CompressorOxide>,
    check: Check,
}

impl Encoder {
    pub fn new(encoding: &Encoding) -> Encoder {
        let level = if (-1..=9).contains(&encoding.level) {
            encoding.level as i32
        } else {
            -1
        };
        let flags =
            create_comp_flags_from_zip_params(level, 0, CompressionStrategy::Default as i32);
        let mut encoder = Encoder {
            header: header(encoding, level),
            compressor: Box::new(CompressorOxide::new(flags)),
            check: Check::new(encoding.format),
        };
        let dictionary = encoding.dictionary.unwrap_or_default();
        if !dictionary.is_empty() && encoding.format != Format::Gzip {
            // The compressor has no preset dictionary, so it compresses the
            // dictionary first. What that writes ends on a byte, and is
            // dropped. Its window is what the data's matches reach into.
            let kept = &dictionary[dictionary.len().saturating_sub(1 << 15)..];
            encoder.compress(kept, TDEFLFlush::Sync);
        }
        encoder
    }

    fn compress(&mut self, data: &[u8], flush: TDEFLFlush) -> Vec<u8> {
        let mut out = Vec::new();
        compress_to_output(&mut self.compressor, data, flush, |bytes| {
            out.extend_from_slice(bytes);
            true
        });
        out
    }

    fn step(&mut self, data: &[u8], flush: TDEFLFlush) -> Vec<u8> {
        let mut out = std::mem::take(&mut self.header);
        self.check.update(data);
        out.extend(self.compress(data, flush));
        out
    }

    /// Compresses `data`, and answers what is ready.
    pub fn write(&mut self, data: &[u8]) -> Vec<u8> {
        self.step(data, TDEFLFlush::None)
    }

    /// Everything written so far, so that a decoder can answer all of it.
    pub fn flush(&mut self) -> Vec<u8> {
        self.step(&[], TDEFLFlush::Sync)
    }

    /// The rest of the stream. Nothing is written after it.
    pub fn close(&mut self) -> Vec<u8> {
        let mut out = self.step(&[], TDEFLFlush::Finish);
        out.extend(self.check.trailer());
        out
    }
}

fn header(encoding: &Encoding, level: i32) -> Vec<u8> {
    match encoding.format {
        Format::Deflate => Vec::new(),
        Format::Zlib => {
            let strength: u8 = match level {
                0 | 1 => 0,
                2..=5 => 1,
                7..=9 => 3,
                _ => 2,
            };
            let mut flags = strength << 6 | u8::from(encoding.dictionary.is_some()) << 5;
            flags += 31 - (u16::from_be_bytes([0x78, flags]) % 31) as u8;
            let mut out = vec![0x78, flags];
            if let Some(dictionary) = encoding.dictionary {
                out.extend(adler2::adler32_slice(dictionary).to_be_bytes());
            }
            out
        }
        Format::Gzip => {
            let name = latin1(encoding.name);
            let comment = latin1(encoding.comment);
            let flags = u8::from(!name.is_empty()) << 3 | u8::from(!comment.is_empty()) << 4;
            let modified = u32::try_from(encoding.modified).unwrap_or(0);
            let mut out = vec![0x1f, 0x8b, 8, flags];
            out.extend(modified.to_le_bytes());
            out.push(match level {
                9 => 2,
                1 => 4,
                _ => 0,
            });
            out.push(u8::try_from(encoding.os).unwrap_or(255));
            for text in [name, comment] {
                if !text.is_empty() {
                    out.extend(text);
                    out.push(0);
                }
            }
            out
        }
    }
}

/// `text` in ISO 8859-1, with `?` for each character a gzip header cannot
/// hold.
fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match u8::try_from(u32::from(c)) {
            Ok(0) | Err(_) => b'?',
            Ok(byte) => byte,
        })
        .collect()
}

/// `host.encode`: `data` compressed.
pub fn encode(encoding: &Encoding, data: &[u8]) -> Vec<u8> {
    let mut encoder = Encoder::new(encoding);
    let mut out = encoder.write(data);
    out.extend(encoder.close());
    out
}

/// `host.decode`: what `data` decodes to, when that is at most `max` bytes.
pub fn decode(
    format: Format,
    data: &[u8],
    max: i64,
    dictionary: Option<&[u8]>,
) -> Result<Vec<u8>, Failure> {
    whole(format, data, dictionary).read_all(max)
}

fn whole(format: Format, data: &[u8], dictionary: Option<&[u8]>) -> Decoder {
    let mut decoder = Decoder::new(format, dictionary);
    decoder.feed(data);
    decoder.end();
    decoder
}

/// `data` from `offset`, or its end when the offset is outside it.
fn tail(data: &[u8], offset: i64) -> &[u8] {
    usize::try_from(offset)
        .ok()
        .and_then(|offset| data.get(offset..))
        .unwrap_or_default()
}

/// `host.gzip_header`: the header of the gzip member at `offset` in `data`.
pub fn gzip_header(data: &[u8], offset: i64) -> Result<Header, Failure> {
    let mut decoder = whole(Format::Gzip, tail(data, offset), None);
    match decoder.read_header() {
        Ok(()) => Ok(decoder.header),
        Err(Stop::Fault(fault)) => Err(failure(fault, Format::Gzip, &decoder.start)),
        Err(_) => Err(Failure::Truncated),
    }
}

/// `host.decode_at`: what the stream at `offset` in `data` decodes to, a gzip
/// stream's first member only, and the offset just past its end.
pub fn decode_at(
    format: Format,
    data: &[u8],
    offset: i64,
    max: i64,
    dictionary: Option<&[u8]>,
) -> Result<(Vec<u8>, i64), Failure> {
    let rest = tail(data, offset);
    let mut decoder = whole(format, rest, dictionary);
    decoder.members = false;
    let out = decoder.read_all(max)?;
    let end = data.len() - rest.len() + decoder.input.at;
    Ok((out, end as i64))
}
