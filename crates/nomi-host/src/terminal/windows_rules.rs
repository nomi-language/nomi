//! What a console of Windows is asked for and what it says of a key, as far as
//! that needs no system.

use std::collections::VecDeque;

use super::Mode;

/// Of standard input: Ctrl-C and Ctrl-Break stop the program.
const SIGNALS: u32 = 0x1;
/// It gives whole lines.
const LINES: u32 = 0x2;
/// It shows what is typed.
const ECHO: u32 = 0x4;
/// It gives a key that is no character as the sequence that a terminal sends.
const KEYS_AS_SEQUENCES: u32 = 0x200;

/// Of standard output: a line feed and a tab do what they are for.
const PROCESSED: u32 = 0x1;
/// It does what a sequence says, and does not show it.
const TAKES_SEQUENCES: u32 = 0x4;

/// The mode of standard input that `mode` is, from the one it is in.
pub(super) fn input(mode: Mode, before: u32) -> u32 {
    match mode {
        Mode::Hidden => before & !(ECHO | KEYS_AS_SEQUENCES) | LINES | SIGNALS,
        Mode::Raw { signals: true, .. } => before & !(ECHO | LINES) | KEYS_AS_SEQUENCES,
        Mode::Raw { signals: false, .. } => before & !(ECHO | LINES | SIGNALS) | KEYS_AS_SEQUENCES,
    }
}

/// The mode of standard output that takes sequences.
pub(super) fn output(before: u32) -> u32 {
    before | PROCESSED | TAKES_SEQUENCES
}

/// Whether standard input in this mode gives each key as it is typed.
pub(super) fn gives_keys(input: u32) -> bool {
    input & LINES == 0
}

/// A key that went down or came up.
pub(super) struct Key {
    pub(super) is_down: bool,
    /// The number that Windows has for the key, or 0 for a part of a sequence.
    pub(super) code: u16,
    /// What was typed with it, in UTF-16, or 0.
    pub(super) unit: u16,
    pub(super) count: u16,
}

/// What was typed and no read has taken, as the octets a terminal sends.
pub(super) struct Typed {
    octets: VecDeque<u8>,
    /// The first half of a character that comes as two keys.
    half: Option<u16>,
}

impl Typed {
    pub(super) const NOTHING: Typed = Typed {
        octets: VecDeque::new(),
        half: None,
    };

    pub(super) fn is_empty(&self) -> bool {
        self.octets.is_empty()
    }

    pub(super) fn add(&mut self, key: &Key) {
        /// The Alt key. A character that is typed by its number comes as Alt
        /// is let go.
        const ALT: u16 = 0x12;
        let is_typed = match (key.is_down, key.unit) {
            // Ctrl-Space is a 0, and a key that types nothing has a number.
            (true, 0) => key.code == 0,
            (true, _) => true,
            (false, unit) => key.code == ALT && unit != 0,
        };
        if !is_typed {
            return;
        }
        if matches!(key.unit, 0xD800..0xDC00) {
            self.half = Some(key.unit);
            return;
        }
        let units = self.half.take().into_iter().chain([key.unit]);
        let typed: String = char::decode_utf16(units)
            .map(|x| x.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        for _ in 0..key.count.max(1) {
            self.octets.extend(typed.as_bytes());
        }
    }

    /// Takes as much as there is room for.
    pub(super) fn take(&mut self, into: &mut [u8]) -> usize {
        let count = into.len().min(self.octets.len());
        for (to, octet) in into.iter_mut().zip(self.octets.drain(..count)) {
            *to = octet;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a console has before a program changes it: its lines, its echo, its
    /// signals, the mouse and the editing of a line.
    const FOUND: u32 = 0x1F7;

    fn raw(signals: bool) -> Mode {
        Mode::Raw {
            signals,
            lines: false,
            output: false,
        }
    }

    #[test]
    fn a_mode_changes_what_it_is_for_and_leaves_the_rest() {
        assert_eq!(input(raw(false), FOUND), 0x3F0);
        assert_eq!(input(raw(true), FOUND), 0x3F1);
        // One in another keeps what that one took away.
        assert_eq!(input(raw(true), input(raw(false), FOUND)), 0x3F0);
        assert_eq!(input(Mode::Hidden, FOUND), 0x1F3);
        assert_eq!(input(Mode::Hidden, input(raw(false), FOUND)), 0x1F3);
        assert!(gives_keys(input(raw(true), FOUND)));
        assert!(!gives_keys(input(Mode::Hidden, FOUND)) && !gives_keys(FOUND));
        assert_eq!([output(0x3), output(0x10)], [0x7, 0x15]);
    }

    fn octets(keys: &[(bool, u16, u16, u16)]) -> Vec<u8> {
        let mut typed = Typed::NOTHING;
        for &(is_down, code, unit, count) in keys {
            typed.add(&Key {
                is_down,
                code,
                unit,
                count,
            });
        }
        let mut read = [0; 16];
        let count = typed.take(&mut read);
        assert!(typed.is_empty());
        read[..count].to_vec()
    }

    #[test]
    fn a_key_is_the_octets_that_a_terminal_sends() {
        // Shift and `a`, each down and up.
        let a = [
            (true, 0x10, 0, 1),
            (true, 0x41, 0x41, 1),
            (false, 0x41, 0x41, 1),
            (false, 0x10, 0, 1),
        ];
        assert_eq!(octets(&a), b"A");
        // An arrow, whose sequence comes as three keys.
        let up = [0x1b, 0x5b, 0x41].map(|unit| (true, 0, unit, 1));
        assert_eq!(octets(&up), b"\x1b[A");
        assert_eq!(octets(&[(true, 0x45, 0xE9, 3)]), "ééé".as_bytes());
        // Alt and the number of a character.
        assert_eq!(octets(&[(false, 0x12, 0xE9, 1)]), "é".as_bytes());
        // Ctrl-Space, and Ctrl-C where it is no signal.
        assert_eq!(octets(&[(true, 0, 0, 1), (true, 0x43, 3, 1)]), [0, 3]);
    }

    #[test]
    fn a_character_in_two_halves_is_one() {
        let halves = [(true, 0, 0xD83D, 1), (true, 0, 0xDE00, 1)];
        assert_eq!(octets(&halves), "😀".as_bytes());
        // A half with no other is no character.
        let lost = octets(&[(true, 0, 0xD83D, 1), (true, 0x41, 0x61, 1)]);
        assert_eq!(lost, "\u{FFFD}a".as_bytes());
        assert_eq!(octets(&[(true, 0, 0xDE00, 1)]), "\u{FFFD}".as_bytes());
    }

    #[test]
    fn a_read_takes_what_it_has_room_for() {
        let mut typed = Typed::NOTHING;
        typed.add(&Key {
            is_down: true,
            code: 0x45,
            unit: 0xE9,
            count: 1,
        });
        let mut one = [0];
        assert_eq!((typed.take(&mut one), one), (1, [0xC3]));
        assert!(!typed.is_empty());
        assert_eq!((typed.take(&mut one), one), (1, [0xA9]));
        assert_eq!(typed.take(&mut one), 0);
    }
}
