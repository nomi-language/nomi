//! What is typed at a terminal in raw mode, as keys (terminal.go in
//! github.com/chzyer/readline).

use std::io::{ErrorKind, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Interrupt,
    /// Deletes the character at the cursor, or ends the input when the line is
    /// empty.
    Delete,
    Backspace,
    Back,
    Forward,
    WordBack,
    WordForward,
    Start,
    End,
    Previous,
    Next,
    /// These keep what they delete, for `Yank`.
    KillToEnd,
    KillToStart,
    KillWord,
    KillWordBack,
    Yank,
    Transpose,
    SearchBack,
    SearchForward,
    /// Gives a search up.
    Cancel,
    Clear,
    Suspend,
    /// It does nothing here.
    Other,
}

/// The next key, or None at the end of the input.
pub fn next(input: &mut impl Read) -> Option<Key> {
    let mut c = character(input)?;
    while c == '\x1b' {
        c = match character(input)? {
            // One after another starts again.
            '\x1b' => '\x1b',
            '[' => return Some(sequence(input)?),
            'O' => return Some(named(character(input)?, "")),
            'b' => return Some(Key::WordBack),
            'f' => return Some(Key::WordForward),
            'd' => return Some(Key::KillWord),
            '\x7f' => return Some(Key::KillWordBack),
            other => other,
        };
        if c != '\x1b' {
            break;
        }
    }
    Some(match c {
        '\x01' => Key::Start,
        '\x02' => Key::Back,
        '\x03' => Key::Interrupt,
        '\x04' => Key::Delete,
        '\x05' => Key::End,
        '\x06' => Key::Forward,
        '\x07' => Key::Cancel,
        '\x08' | '\x7f' => Key::Backspace,
        '\n' | '\r' => Key::Enter,
        '\x0b' => Key::KillToEnd,
        '\x0c' => Key::Clear,
        '\x0e' => Key::Next,
        '\x10' => Key::Previous,
        '\x12' => Key::SearchBack,
        '\x13' => Key::SearchForward,
        '\x14' => Key::Transpose,
        '\x15' => Key::KillToStart,
        '\x17' => Key::KillWordBack,
        '\x19' => Key::Yank,
        '\x1a' => Key::Suspend,
        c if c.is_control() => Key::Other,
        c => Key::Char(c),
    })
}

/// The key of `ESC [`, numbers and a letter.
fn sequence(input: &mut impl Read) -> Option<Key> {
    let mut numbers = String::new();
    loop {
        match character(input)? {
            c if c == ';' || c.is_ascii_digit() => numbers.push(c),
            c => return Some(named(c, &numbers)),
        }
    }
}

fn named(letter: char, numbers: &str) -> Key {
    match letter {
        'A' => Key::Previous,
        'B' => Key::Next,
        'C' => Key::Forward,
        'D' => Key::Back,
        'H' => Key::Start,
        'F' => Key::End,
        '~' if numbers == "3" => Key::Delete,
        _ => Key::Other,
    }
}

/// The next character, or U+FFFD for bytes that are none.
fn character(input: &mut impl Read) -> Option<char> {
    let mut octets = vec![octet(input)?];
    let more = match octets[0] {
        0xC2..=0xDF => 1,
        0xE0..=0xEF => 2,
        0xF0..=0xF4 => 3,
        _ => 0,
    };
    for _ in 0..more {
        octets.push(octet(input)?);
    }
    let text = std::str::from_utf8(&octets).unwrap_or("\u{FFFD}");
    text.chars().next()
}

/// The next byte. None is read ahead: what follows a line may be for the
/// program that the line runs.
fn octet(input: &mut impl Read) -> Option<u8> {
    let mut octet = [0];
    loop {
        match input.read(&mut octet) {
            Ok(0) => return None,
            Ok(_) => return Some(octet[0]),
            Err(why) if why.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}
