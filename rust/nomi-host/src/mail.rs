//! std's `mail/host`: the encodings a message is written in (rt/mail.go).

use nomi_num::Int;

use crate::gotime;
use crate::http::write_date;

/// The octets a line has at most, the `=` of a break in it included.
const LONGEST: usize = 76;

/// `text` as Go's `mime/quotedprintable` writes it: each line end as `\r\n`,
/// and an octet that is not to stand for itself as `=` and its number.
pub(crate) fn quoted_printable(text: &str) -> String {
    let mut out = Lines::default();
    let mut after_return = false;
    for &b in text.as_bytes() {
        match b {
            b'\n' if after_return => after_return = false,
            b'\n' | b'\r' => {
                after_return = b == b'\r';
                out.end();
            }
            b' ' | b'\t' | b'!'..=b'~' if b != b'=' => {
                out.make_room(1);
                out.line.push(b.into());
                after_return = false;
            }
            // Go's writer leaves the return it saw before one of these as it
            // was, so a line feed after them ends no line.
            _ => out.encode(b),
        }
    }
    out.close();
    out.done + &out.line
}

#[derive(Default)]
struct Lines {
    done: String,
    /// The line being written, whose characters are all ASCII.
    line: String,
}

impl Lines {
    /// Breaks the line when it has not `count` octets left.
    fn make_room(&mut self, count: usize) {
        if self.line.len() + count > LONGEST - 1 {
            self.line.push('=');
            self.next();
        }
    }

    fn next(&mut self) {
        self.done.push_str(&self.line);
        self.done.push_str("\r\n");
        self.line.clear();
    }

    fn encode(&mut self, b: u8) {
        self.make_room(3);
        self.line.push_str(&format!("={b:02X}"));
    }

    /// Writes a space at the end of the line as its number.
    fn close(&mut self) {
        if let Some(last @ (' ' | '\t')) = self.line.chars().next_back() {
            self.line.pop();
            self.encode(last as u8);
        }
    }

    fn end(&mut self) {
        self.close();
        self.next();
    }
}

/// A moment as a message's `Date` has it, in UTC.
pub(crate) fn date(nanos: &Int) -> String {
    write_date(&gotime::instant(nanos), "+0000")
}
