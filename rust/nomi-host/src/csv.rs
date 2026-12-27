//! std's `csv/host`: records of comma-separated values, read and written as
//! Go's `encoding/csv` does (internal/stdcsv/csv.go).

use nomi_num::Int;
use nomi_rt::{Fault, Halt};
use nomi_text::{codepoint, quote};

use crate::text::column;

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

/// Why the reading stopped, and where. A column counts code points from 1.
#[derive(Default)]
struct Stop {
    kind: i64,
    line: usize,
    column: usize,
    message: String,
}

/// The kinds of a [`Stop`].
const MALFORMED: i64 = 1;
const BAD_OPTION: i64 = 3;

pub(crate) fn decode(
    data: &[u8],
    delimiter: char,
    comment: Option<char>,
    trim: bool,
    lazy: bool,
    fields: &Int,
) -> Decoded {
    let text = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let options = Options {
        delimiter,
        comment: comment.filter(|&c| c != '\0'),
        trim,
        lazy,
        fields: fields.saturated(),
    };
    let (mut records, mut lines) = (Vec::new(), Vec::new());
    let stop = match read_all(text, options, &mut records, &mut lines) {
        Ok(()) => Stop::default(),
        Err(stop) => stop,
    };
    let place = vec![stop.kind, stop.line as i64, stop.column as i64];
    (records, lines, place, stop.message)
}

fn read_all(
    text: &[u8],
    mut options: Options,
    records: &mut Vec<Vec<String>>,
    lines: &mut Vec<i64>,
) -> Result<(), Stop> {
    let bad_option = |message: String| Stop {
        kind: BAD_OPTION,
        message,
        ..Stop::default()
    };
    if options.comment == Some(options.delimiter) {
        let both = quote::quote_char(options.delimiter);
        let message = format!("the comment character and the delimiter are both {both}");
        return Err(bad_option(message));
    }
    if options.fields < -1 {
        let message = format!("the field count {} is negative", options.fields);
        return Err(bad_option(message));
    }
    let separates = |c: Option<char>| c.is_none_or(can_separate);
    if !separates(Some(options.delimiter)) || !separates(options.comment) {
        return Err(Stop {
            kind: MALFORMED,
            line: 0,
            column: 1,
            message: "malformed CSV".into(),
        });
    }
    let mut lines_left = Lines { text, number: 0 };
    while let Some(record) = lines_left.record(&options) {
        let record = record.and_then(|record| record.of(options.fields));
        let fields = record.map_err(|wrong| wrong.stop(text))?;
        if options.fields == 0 {
            options.fields = fields.len() as i64;
        }
        let line = fields.first().map_or(0, |field| field.line);
        let fields: Result<Vec<String>, Stop> =
            fields.into_iter().map(|field| field.text(text)).collect();
        records.push(fields?);
        lines.push(line as i64);
    }
    Ok(())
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
}

/// A field, and the line and the octet of it that it starts at, from 1.
struct Field {
    octets: Vec<u8>,
    line: usize,
    column: usize,
}

impl Field {
    fn text(self, text: &[u8]) -> Result<String, Stop> {
        String::from_utf8(self.octets).map_err(|bad| {
            let valid = &bad.as_bytes()[..bad.utf8_error().valid_up_to()];
            let before = String::from_utf8_lossy(valid).chars().count();
            Stop {
                kind: MALFORMED,
                line: self.line,
                column: column(text, self.line, self.column) + before,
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
    fn stop(self, text: &[u8]) -> Stop {
        Stop {
            kind: MALFORMED,
            line: self.line,
            column: column(text, self.line, self.column),
            message: self.message,
        }
    }
}

impl<'a> Lines<'a> {
    fn line(&mut self) -> Option<Line<'a>> {
        if self.text.is_empty() {
            return None;
        }
        self.number += 1;
        let end = self.text.iter().position(|&b| b == b'\n');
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
        return Err(Halt::Fault(Fault::new(why)));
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
        let (records, _, _, why) =
            decode(text.as_bytes(), ',', None, false, false, &Int::from(0i64));
        assert_eq!(records, [["a", "b\"c\nd"]]);
        assert_eq!(why, "");
    }

    #[test]
    fn a_record_is_written_as_it_is_read() {
        let written = encode(vec!["a b", "c,d", "\"", ""], ',', false);
        assert_eq!(written.ok().as_deref(), Some("a b,\"c,d\",\"\"\"\",\n"));
    }
}
