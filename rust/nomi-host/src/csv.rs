//! std's `csv/host`: records of comma-separated values, read and written as
//! Go's `encoding/csv` does (internal/stdcsv/csv.go).

use nomi_num::Int;
use nomi_rt::{Halt, Shared, Value};
use nomi_text::{codepoint, quote};

use crate::incoming::{next, Incoming, Pieces, Progress, Stop, Text, MALFORMED};
use crate::text::column;
use crate::value::Answer;
use crate::{argument, fault, Acting, Reply};

/// A decoded text: the records, the line each starts on, and why the reading
/// stopped as its kind, line and column, and in words.
type Decoded = (Vec<Vec<String>>, Vec<i64>, Vec<i64>, String);

/// How a text is read.
struct Options {
    delimiter: char,
    comment: Option<char>,
    trim: bool,
    lazy: bool,
    /// How many fields a record has. 0 is as many as the first, and below 0
    /// any number.
    fields: i64,
}

const BAD_OPTION: i64 = 3;

/// Reads the records of a text.
pub(crate) struct Records {
    text: Text,
    options: Options,
    /// Where the next record is looked for, and how many lines are before it.
    at: usize,
    line: usize,
}

/// A record's fields, and the line it starts on.
type Row = (Vec<String>, i64);

impl Records {
    pub(crate) fn new(
        text: Text,
        delimiter: char,
        comment: Option<char>,
        trim: bool,
        lazy: bool,
        fields: &Int,
    ) -> Records {
        Records {
            text,
            options: Options {
                delimiter,
                comment: comment.filter(|&c| c != '\0'),
                trim,
                lazy,
                fields: fields.saturated(),
            },
            at: 0,
            line: 0,
        }
    }
}

impl Options {
    /// Why no text can be read with them.
    fn wrong(&self) -> Option<Stop> {
        let bad_option = |message: String| Stop {
            kind: BAD_OPTION,
            message,
            ..Stop::default()
        };
        if self.comment == Some(self.delimiter) {
            let both = quote::quote_char(self.delimiter);
            let message = format!("the comment character and the delimiter are both {both}");
            return Some(bad_option(message));
        }
        if self.fields < -1 {
            let message = format!("the field count {} is negative", self.fields);
            return Some(bad_option(message));
        }
        let separates = |c: Option<char>| c.is_none_or(can_separate);
        let malformed = || Stop {
            kind: MALFORMED,
            line: 0,
            column: 1,
            message: "malformed CSV".into(),
        };
        let separate = separates(Some(self.delimiter)) && separates(self.comment);
        (!separate).then(malformed)
    }
}

impl Pieces for Records {
    const NAME: &'static str = "csv/host.Records";
    type Piece = Row;

    fn text(&mut self) -> &mut Text {
        &mut self.text
    }

    fn at(&self) -> usize {
        self.at
    }

    fn read(&mut self) -> Result<Result<Option<Row>, Stop>, Halt> {
        Ok(self.record())
    }

    fn forget(&mut self) {
        self.text.octets.drain(..self.at);
        self.at = 0;
    }

    fn answer(piece: Option<&Row>) -> Value {
        let fields = piece.map(|(fields, _)| fields.clone());
        fields.unwrap_or_default().answer()
    }
}

impl Records {
    fn record(&mut self) -> Result<Option<Row>, Stop> {
        let text = &self.text.octets[self.at..];
        let mut lines = Lines {
            text,
            number: self.line,
            whole: self.text.whole,
            short: false,
        };
        let record = lines.record(&self.options);
        if lines.short {
            return Ok(None);
        }
        let record = record.ok_or_else(Stop::default)?;
        let record = record.and_then(|record| record.of(self.options.fields));
        let fields = record.map_err(|wrong| wrong.stop(text, self.line))?;
        let line = fields.first().map_or(0, |field| field.line);
        let read = fields.into_iter().map(|field| field.text(text, self.line));
        let read: Vec<String> = read.collect::<Result<_, Stop>>()?;
        if self.options.fields == 0 {
            self.options.fields = read.len() as i64;
        }
        self.at = self.text.octets.len() - lines.text.len();
        self.line = lines.number;
        Ok(Some((read, line as i64)))
    }
}

/// `csv/host.open` and `csv/host.decode` before their first record.
fn start(records: Records) -> Progress<Records> {
    let wrong = records.options.wrong();
    let mut progress = Progress::new(records);
    progress.stop = wrong;
    progress
}

pub(crate) fn decode(
    data: &[u8],
    delimiter: char,
    comment: Option<char>,
    trim: bool,
    lazy: bool,
    fields: &Int,
) -> Result<Decoded, Halt> {
    let text = Text::held(data);
    let mut progress = start(Records::new(text, delimiter, comment, trim, lazy, fields));
    let (mut records, mut lines) = (Vec::new(), Vec::new());
    while progress.step()? && progress.stop.is_none() {
        if let Some((record, line)) = progress.last.take() {
            records.push(record);
            lines.push(line);
        }
    }
    let stop = progress.stop.unwrap_or_default();
    Ok((records, lines, stop.place(), stop.message))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    type Handle = Shared<Incoming<Records>>;
    Some(match name {
        "csv/host.open" => |_, a| {
            let comment: Option<char> = argument(a, 2)?;
            let (trim, lazy) = (argument(a, 3)?, argument(a, 4)?);
            let text = Text::default();
            let records = Records::new(text, argument(a, 1)?, comment, trim, lazy, argument(a, 5)?);
            let handle = Incoming::new(argument(a, 0)?, start(records));
            Ok(Reply::Value(handle.answer()))
        },
        "csv/host.next" => |cx, a| next(cx, argument::<Handle>(a, 0)?),
        "csv/host.line" => |_, a| {
            let line = argument::<Handle>(a, 0)?.with(|p| p.last.as_ref().map(|(_, line)| *line));
            Ok(Reply::Value(line.unwrap_or(0).answer()))
        },
        "csv/host.stopped" => |_, a| {
            Ok(Reply::Value(
                argument::<Handle>(a, 0)?.stop().place().answer(),
            ))
        },
        "csv/host.message" => |_, a| {
            Ok(Reply::Value(
                argument::<Handle>(a, 0)?.stop().message.answer(),
            ))
        },
        "csv/host.failure" => |_, a| argument::<Handle>(a, 0)?.failure("csv"),
        _ => return None,
    })
}

/// Whether a delimiter or a comment's mark may be `c`.
fn can_separate(c: char) -> bool {
    !matches!(c, '\0' | '"' | '\r' | '\n' | char::REPLACEMENT_CHARACTER)
}

/// One line without its end, which may be `\r\n`.
#[derive(Clone, Copy, Default)]
struct Line<'a> {
    octets: &'a [u8],
    /// Whether a line end was there.
    ended: bool,
}

impl<'a> Line<'a> {
    fn after(self, count: usize) -> Line<'a> {
        let octets = &self.octets[count..];
        Line { octets, ..self }
    }

    fn is_empty(&self) -> bool {
        self.octets.is_empty() && !self.ended
    }
}

/// The lines left to read, and the number of the last one read.
struct Lines<'a> {
    text: &'a [u8],
    number: usize,
    /// Nothing comes after the text.
    whole: bool,
    /// A line was asked for that has not come to its end.
    short: bool,
}

/// A field, and the line and the octet of it that it starts at, from 1.
struct Field {
    octets: Vec<u8>,
    line: usize,
    column: usize,
}

impl Field {
    /// Its text. `text` is what follows the first `before` lines.
    fn text(self, text: &[u8], before: usize) -> Result<String, Stop> {
        String::from_utf8(self.octets).map_err(|bad| {
            let valid = &bad.as_bytes()[..bad.utf8_error().valid_up_to()];
            let valid = String::from_utf8_lossy(valid).chars().count();
            Stop {
                kind: MALFORMED,
                line: self.line,
                column: column(text, self.line - before, self.column) + valid,
                message: "the text is not UTF-8".into(),
            }
        })
    }
}

/// The fields of a record, and the line it starts on.
struct Record {
    line: usize,
    fields: Vec<Field>,
}

impl Record {
    /// The fields, when they are as many as they have to be.
    fn of(self, count: i64) -> Result<Vec<Field>, Wrong> {
        let found = self.fields.len();
        if count <= 0 || found as i64 == count {
            return Ok(self.fields);
        }
        Err(Wrong {
            line: self.line,
            column: 1,
            message: format!("the record has {found} fields, not {count}"),
        })
    }
}

/// A mistake at an octet of a line.
struct Wrong {
    line: usize,
    column: usize,
    message: String,
}

impl Wrong {
    fn stop(self, text: &[u8], before: usize) -> Stop {
        Stop {
            kind: MALFORMED,
            line: self.line,
            column: column(text, self.line - before, self.column),
            message: self.message,
        }
    }
}

impl<'a> Lines<'a> {
    fn line(&mut self) -> Option<Line<'a>> {
        let end = self.text.iter().position(|&b| b == b'\n');
        if end.is_none() && !self.whole {
            self.short = true;
        }
        if self.text.is_empty() || self.short {
            return None;
        }
        self.number += 1;
        let octets = &self.text[..end.unwrap_or(self.text.len())];
        self.text = &self.text[end.map_or(self.text.len(), |end| end + 1)..];
        Some(Line {
            octets: octets.strip_suffix(b"\r").unwrap_or(octets),
            ended: end.is_some(),
        })
    }

    /// The next record. Lines with nothing on them and comments are none.
    fn record(&mut self, options: &Options) -> Option<Result<Record, Wrong>> {
        loop {
            let line = self.line()?;
            let comment = options
                .comment
                .is_some_and(|mark| after(line.octets, mark).is_some());
            if !comment && !line.octets.is_empty() {
                return Some(self.fields(line, options));
            }
        }
    }

    fn fields(&mut self, mut line: Line<'a>, options: &Options) -> Result<Record, Wrong> {
        let start = self.number;
        let mut fields = Vec::new();
        // Where the rest of the line begins.
        let mut column = 1;
        loop {
            if options.trim {
                let blank = blank(line.octets);
                column += blank;
                line = line.after(blank);
            }
            let field = |octets: &[u8]| Field {
                octets: octets.to_vec(),
                line: self.number,
                column,
            };
            if !line.octets.starts_with(b"\"") {
                let end = find(line.octets, options.delimiter);
                let octets = &line.octets[..end.unwrap_or(line.octets.len())];
                let mark = octets.iter().position(|&b| b == b'"');
                if let Some(mark) = mark.filter(|_| !options.lazy) {
                    return Err(Wrong {
                        line: self.number,
                        column: column + mark,
                        message: "a quote in a field that is not quoted; double it inside a \
                                  quoted field, or allow lazy quotes"
                            .into(),
                    });
                }
                fields.push(field(octets));
                let Some(end) = end else {
                    break;
                };
                let taken = end + options.delimiter.len_utf8();
                line = line.after(taken);
                column += taken;
                continue;
            }
            let mut quoted = field(b"");
            line = line.after(1);
            column += 1;
            let more = self.quoted(&mut line, &mut column, &mut quoted.octets, options);
            let more = more.map_err(|column| {
                let open = if start == self.number {
                    "a quoted field".into()
                } else {
                    format!("a quoted field that starts on line {start}")
                };
                Wrong {
                    line: self.number,
                    column,
                    message: format!(
                        "{open} is not closed, or has a quote in it that is not doubled"
                    ),
                }
            });
            fields.push(quoted);
            if !more? {
                break;
            }
        }
        Ok(Record {
            line: start,
            fields,
        })
    }

    /// Reads a field to its closing quote and answers whether another
    /// follows, or the column of the mistake.
    fn quoted(
        &mut self,
        line: &mut Line<'a>,
        column: &mut usize,
        out: &mut Vec<u8>,
        options: &Options,
    ) -> Result<bool, usize> {
        loop {
            if let Some(end) = line.octets.iter().position(|&b| b == b'"') {
                out.extend_from_slice(&line.octets[..end]);
                *line = line.after(end + 1);
                *column += end + 1;
                if line.octets.starts_with(b"\"") {
                    out.push(b'"');
                    *line = line.after(1);
                    *column += 1;
                } else if let Some(rest) = after(line.octets, options.delimiter) {
                    let taken = line.octets.len() - rest.len();
                    *line = line.after(taken);
                    *column += taken;
                    return Ok(true);
                } else if line.octets.is_empty() {
                    return Ok(false);
                } else if options.lazy {
                    out.push(b'"');
                } else {
                    return Err(*column - 1);
                }
                continue;
            }
            if line.is_empty() {
                return if options.lazy {
                    Ok(false)
                } else {
                    Err(*column)
                };
            }
            out.extend_from_slice(line.octets);
            *column += line.octets.len();
            if line.ended {
                out.push(b'\n');
                *column += 1;
            }
            let number = self.number;
            *line = self.line().unwrap_or_default();
            if line.is_empty() {
                // The mistake is told of on the line before.
                self.number = number;
            } else {
                *column = 1;
            }
        }
    }
}

/// What follows `c` at the start of `octets`.
fn after(octets: &[u8], c: char) -> Option<&[u8]> {
    octets.strip_prefix(c.encode_utf8(&mut [0; 4]).as_bytes())
}

fn find(octets: &[u8], c: char) -> Option<usize> {
    let mut buffer = [0; 4];
    let c = c.encode_utf8(&mut buffer).as_bytes();
    octets.windows(c.len()).position(|window| window == c)
}

/// How many octets of space `octets` begins with.
fn blank(octets: &[u8]) -> usize {
    let text = octets
        .utf8_chunks()
        .next()
        .map_or("", |chunk| chunk.valid());
    text.len() - text.trim_start_matches(codepoint::is_white_space).len()
}

/// One record as a line of text. A field is quoted when it has to be.
pub(crate) fn encode(fields: Vec<&str>, delimiter: char, crlf: bool) -> Result<String, Halt> {
    let end = if crlf { "\r\n" } else { "\n" };
    if fields == [""] {
        return Ok(format!("\"\"{end}"));
    }
    if !can_separate(delimiter) {
        let why = "csv: csv: invalid field or comment delimiter";
        return Err(fault(why));
    }
    let written = fields.into_iter().map(|field| {
        let special = [delimiter, '"', '\r', '\n'];
        let quoted = field == "\\."
            || field.contains(special)
            || field.starts_with(codepoint::is_white_space);
        if !quoted {
            return field.to_owned();
        }
        let field = field.replace('"', "\"\"");
        let field = if crlf {
            field.replace('\r', "").replace('\n', end)
        } else {
            field
        };
        format!("\"{field}\"")
    });
    let written: Vec<String> = written.collect();
    Ok(written.join(&delimiter.to_string()) + end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_field_holds_quotes_and_line_ends() {
        let text = "a,\"b\"\"c\r\nd\"\n";
        let decoded = decode(text.as_bytes(), ',', None, false, false, &Int::from(0i64));
        let (records, _, _, why) = decoded.unwrap_or_default();
        assert_eq!(records, [["a", "b\"c\nd"]]);
        assert_eq!(why, "");
    }

    #[test]
    fn a_record_is_written_as_it_is_read() {
        let written = encode(vec!["a b", "c,d", "\"", ""], ',', false);
        assert_eq!(written.ok().as_deref(), Some("a b,\"c,d\",\"\"\"\",\n"));
    }
}
