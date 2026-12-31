//! The codes that color text at a terminal (rt/color.go). Whether to color is
//! `nomi_host::is_colored`'s to say.

pub const BOLD: &str = "\x1b[1m";
pub const DIM: &str = "\x1b[2m";
pub const RED: &str = "\x1b[31m";
pub const GREEN: &str = "\x1b[32m";
pub const YELLOW: &str = "\x1b[33m";
pub const BLUE: &str = "\x1b[34m";
pub const MAGENTA: &str = "\x1b[35m";
pub const CYAN: &str = "\x1b[36m";
pub const BOLD_RED: &str = "\x1b[1m\x1b[31m";
pub const BOLD_YELLOW: &str = "\x1b[1m\x1b[33m";

/// `text` in the color of `code`, or as it is when one of them is empty.
pub fn paint(code: &str, text: &[u8]) -> Vec<u8> {
    if code.is_empty() || text.is_empty() {
        return text.to_vec();
    }
    [code.as_bytes(), text, b"\x1b[0m"].concat()
}

/// [`paint`] of a string.
pub fn painted(code: &str, text: &str) -> String {
    if code.is_empty() || text.is_empty() {
        return text.to_string();
    }
    format!("{code}{text}\x1b[0m")
}
