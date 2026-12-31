//! A compiled program, a `.nomic` file, which is what `nomi build --no-vm`
//! writes for an engine that does not have it: a header and then the image
//! (vmrunner/imagefile.go).
//!
//! ```text
//! 0     8  "NOMIC" and three zeros
//! 8     4  the version of the image's format
//! 12    4  flags; bit 0 is set when the program uses std::compiler
//! 16    2  n, the length of what the writer calls itself
//! 18    n  that
//! 18+n  8  the length of the image, and the image after it
//! ```
//!
//! A number has its low byte first.

use nomi_cache::version;
use nomi_image::FORMAT_VERSION;

use crate::answered::HostCalls;
use crate::instance::NO_MAIN;
use crate::program::Program;
use crate::run::Outcome;

/// What a compiled program starts with.
pub const COMPILED: [u8; 8] = *b"NOMIC\0\0\0";

/// The one flag.
const COMPILES: u32 = 1;

/// The longest image that a header may say.
const LONGEST: u64 = 1 << 32;

const NOTHING: &str =
    "the compiled program has no `fn main` and no `export fn`, so there is nothing to run or call";

/// The header of a compiled program with an image of `length` bytes, which
/// `compiles` when it uses `std::compiler`.
pub fn compiled_head(length: usize, compiles: bool) -> Vec<u8> {
    let name = version::name().as_bytes();
    let name = &name[..name.len().min(usize::from(u16::MAX))];
    let mut out = COMPILED.to_vec();
    out.extend((FORMAT_VERSION as u32).to_le_bytes());
    out.extend(u32::from(compiles).to_le_bytes());
    out.extend((name.len() as u16).to_le_bytes());
    out.extend(name);
    out.extend((length as u64).to_le_bytes());
    out
}

/// The image of the compiled program `data`, or why this engine does not run
/// it. `name` is what it calls the program there.
pub fn compiled_image<'a>(name: &str, data: &'a [u8]) -> Result<&'a [u8], String> {
    let not = "not a compiled Nomi program (.nomic)";
    let cut = || format!("{name} ends inside its header");
    if data.is_empty() {
        return Err(format!("{name} is empty: {not}"));
    }
    if !data.starts_with(&COMPILED) {
        return Err(match data.len() < 18 {
            true => format!("{name}: {not}"),
            false => format!(
                r#"{name} does not start with "NOMIC\x00\x00\x00": {not} (`nomi build --no-vm` writes one)"#
            ),
        });
    }
    let mut rest = &data[COMPILED.len()..];
    let format = u32::from_le_bytes(taken(&mut rest).ok_or_else(cut)?);
    let flags = u32::from_le_bytes(taken(&mut rest).ok_or_else(cut)?);
    let writer = u16::from_le_bytes(taken(&mut rest).ok_or_else(cut)?);
    let (writer, after) = rest.split_at_checked(writer.into()).ok_or_else(cut)?;
    rest = after;
    let length = u64::from_le_bytes(taken(&mut rest).ok_or_else(cut)?);
    let is = rest.len() as u64;
    if length > LONGEST {
        return Err(format!(
            "{name} claims a program of {length} bytes; its header is damaged"
        ));
    }
    if is < length {
        return Err(format!(
            "{name} is truncated: its header says {length} program bytes and {is} follow"
        ));
    }
    if is > length {
        let more = is - length;
        return Err(format!(
            "{name} has {more} bytes after its program; a .nomic file ends with its program"
        ));
    }
    let (writer, own) = (String::from_utf8_lossy(writer), version::name());
    if u64::from(format) != FORMAT_VERSION {
        return Err(format!("{name} was written by nomi {writer} in program format {format}, and this nomi-vm (nomi {own}) reads format {FORMAT_VERSION}. Rebuild it with `nomi build --no-vm` from this nomi-vm's nomi, or run it with nomi {writer}'s nomi-vm"));
    }
    if flags & !COMPILES != 0 {
        return Err(format!("{name} was written by nomi {writer} with flags {flags:#x}, which this nomi-vm (nomi {own}) does not know"));
    }
    if flags & COMPILES != 0 && !nomi_host::can_compile() {
        return Err(format!("{name} imports std/compiler, whose hosts this nomi-vm does not link. Run it with the nomi-vm `nomi build-vm --compiler` writes"));
    }
    Ok(rest)
}

/// The program of a compiled one's `image`, for a `host` that calls what it
/// exports and answers its `host fn`s, and else for its `main`. Or why it is
/// none.
pub fn compiled_program(image: &[u8], host: Option<HostCalls>) -> Result<Program, String> {
    let mut program = Program::load(image).map_err(|halt| {
        let why = Outcome::from(halt).end().1.unwrap_or_default();
        format!("the compiled program cannot be read: {why}")
    })?;
    program.answered_by(host)?;
    let image = &program.image;
    let is_called = host.is_some();
    match (image.has_main, is_called && !image.exports.is_empty()) {
        (false, false) if is_called => Err(NOTHING.to_owned()),
        (false, false) => Err(format!(
            "{NO_MAIN}. Load it into the reactor `nomi build-vm --reactor` writes"
        )),
        _ => Ok(program),
    }
}

fn taken<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
    let (out, rest) = from.split_first_chunk()?;
    *from = rest;
    Some(*out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(data: &[u8]) -> String {
        compiled_image("x.nomic", data).unwrap_err()
    }

    #[test]
    fn an_image_is_read_back() {
        let whole = [&*compiled_head(5, false), b"image"].concat();
        assert_eq!(compiled_image("x.nomic", &whole), Ok(&b"image"[..]));
    }

    #[test]
    fn what_is_no_compiled_program_says_so() {
        let whole = [&*compiled_head(5, false), b"image"].concat();
        let not = "not a compiled Nomi program (.nomic)";
        assert_eq!(refused(b""), format!("x.nomic is empty: {not}"));
        assert_eq!(refused(b"short"), format!("x.nomic: {not}"));
        assert_eq!(
            refused(&[b'x'; 40]),
            format!(
                r#"x.nomic does not start with "NOMIC\x00\x00\x00": {not} (`nomi build --no-vm` writes one)"#
            )
        );
        for end in 8..whole.len() - 5 {
            assert_eq!(refused(&whole[..end]), "x.nomic ends inside its header");
        }
        let cut = "x.nomic is truncated: its header says 5 program bytes and 4 follow";
        assert_eq!(refused(&whole[..whole.len() - 1]), cut);
        let more = "x.nomic has 1 bytes after its program; a .nomic file ends with its program";
        assert_eq!(refused(&[&*whole, b"!"].concat()), more);
        let with = |at: usize, to: u8| {
            let mut other = whole.clone();
            other[at] = to;
            refused(&other)
        };
        assert!(with(8, 1).contains(" in program format 1, and this nomi-vm "));
        assert!(with(12, 2).contains(" with flags 0x2, which this nomi-vm "));
        assert!(with(12, 1).starts_with("x.nomic imports std/compiler, whose hosts "));
        let at = whole.len() - 6;
        assert!(with(at, 1).contains(" claims a program of "));
    }
}
