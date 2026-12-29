//! Draws the line that is typed, over as many rows of the terminal as it takes.

use std::ops::Range;

use nomi_host::display_width;

/// How many columns a tab takes.
const TAB: usize = 4;

/// What is on the terminal.
pub struct Shown<'a> {
    pub prompt: &'a str,
    pub text: &'a [char],
    /// The character that the cursor is on.
    pub at: usize,
    /// The characters that are underlined.
    pub marked: Range<usize>,
    /// What a row of its own says below the line.
    pub below: Option<String>,
}

/// Where the cursor was left, from the row that the prompt is on.
#[derive(Default)]
pub struct Screen {
    row: usize,
}

impl Screen {
    /// What a terminal of so many columns is told to show this in the place of
    /// what it shows now. One of 0 has no end.
    pub fn draw(&mut self, shown: &Shown, columns: usize) -> String {
        let columns = if columns == 0 { usize::MAX } else { columns };
        let mut out = self.leave();
        out += shown.prompt;
        let (mut row, mut column) = (0, display_width(shown.prompt));
        let mut cursor = (0, column);
        for (i, &c) in shown.text.iter().enumerate() {
            let text = match c {
                '\t' => " ".repeat(TAB),
                c => c.to_string(),
            };
            let width = display_width(&text);
            if column + width > columns {
                (row, column) = (row + 1, 0);
            }
            if i == shown.at {
                cursor = (row, column);
            }
            let is_marked = shown.marked.contains(&i);
            match is_marked {
                true => out += &format!("\x1b[4m{text}\x1b[0m"),
                false => out += &text,
            }
            column += width;
            if column == columns {
                (row, column) = (row + 1, 0);
            }
        }
        // A terminal goes to the next row only when it has something for it.
        if row > 0 && column == 0 {
            out += " \x08";
        }
        if shown.at >= shown.text.len() {
            cursor = (row, column);
        }
        if let Some(below) = &shown.below {
            out += &format!("\n{below}");
            row += 1 + display_width(below).saturating_sub(1) / columns;
            // It is no longer where the text ended.
            column = usize::MAX;
        }
        if (row, column) != cursor {
            if row > cursor.0 {
                out += &format!("\x1b[{}A", row - cursor.0);
            }
            out += "\r";
            if cursor.1 > 0 {
                out += &format!("\x1b[{}C", cursor.1);
            }
        }
        self.row = cursor.0;
        out
    }

    /// Takes what is shown away, and goes to where it started.
    pub fn leave(&mut self) -> String {
        match std::mem::take(&mut self.row) {
            0 => "\r\x1b[J".to_owned(),
            row => format!("\x1b[{row}A\r\x1b[J"),
        }
    }
}
