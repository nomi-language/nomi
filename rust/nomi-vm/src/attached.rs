//! The program that `nomi build` attached to the engine's executable. After
//! the executable's own bytes come the image and a trailer of 24 bytes: where
//! the image starts, its length, each a `u64` with its low byte first, and
//! [`MAGIC`]. It is the trailer of an executable with the Go VM
//! (`vmrunner.Trailer`). A module of WebAssembly has the image in its memory
//! ([`attach_to_module`]).

use std::io::{self, Read, Seek, SeekFrom};

pub use module::{attach_to_module, attached_to_module, number as section_length};

mod module;

const MAGIC: [u8; 8] = *b"NOMIEXE\x01";
const TRAILER: u64 = 24;

/// What closes an executable of `engine` bytes with an image of `image` bytes
/// after them.
pub fn attached_trailer(engine: u64, image: u64) -> Vec<u8> {
    [engine.to_le_bytes(), image.to_le_bytes(), MAGIC].concat()
}

/// The image attached to an executable, or `None` when it has none.
pub fn attached_image(exe: &mut (impl Read + Seek)) -> Result<Option<Vec<u8>>, String> {
    find(exe).map_err(|e| format!("the program attached to this executable: {e}"))
}

fn find(exe: &mut (impl Read + Seek)) -> io::Result<Option<Vec<u8>>> {
    let size = exe.seek(SeekFrom::End(0))?;
    let Some(end) = size.checked_sub(TRAILER) else {
        return Ok(None);
    };
    exe.seek(SeekFrom::Start(end))?;
    let mut part = || {
        let mut part = [0; 8];
        exe.read_exact(&mut part).map(|()| part)
    };
    let [start, length, magic] = [part()?, part()?, part()?];
    if magic != MAGIC {
        return Ok(None);
    }
    let [start, length] = [start, length].map(u64::from_le_bytes);
    if start.checked_add(length) != Some(end) {
        let damaged = format!("its trailer is damaged ({start}, {length}, {size})");
        return Err(io::Error::new(io::ErrorKind::InvalidData, damaged));
    }
    exe.seek(SeekFrom::Start(start))?;
    let mut image = Vec::with_capacity(usize::try_from(length).unwrap_or_default());
    exe.take(length).read_to_end(&mut image)?;
    Ok(Some(image))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn executable(engine: &[u8], image: &[u8], start: u64) -> Vec<u8> {
        let trailer = attached_trailer(start, image.len() as u64);
        [engine, image, &trailer].concat()
    }

    fn attached(exe: &[u8]) -> Result<Option<Vec<u8>>, String> {
        attached_image(&mut Cursor::new(exe))
    }

    #[test]
    fn the_image_is_what_stands_before_the_trailer() {
        let one = executable(b"the engine", b"an image", 10);
        assert_eq!(attached(&one), Ok(Some(b"an image".to_vec())));
        // An executable that holds a program may be the engine of another.
        let two = executable(&one, b"another", one.len() as u64);
        assert_eq!(attached(&two), Ok(Some(b"another".to_vec())));
    }

    #[test]
    fn an_engine_alone_has_none() {
        for exe in [&b""[..], b"short", &[0; 24], &[7; 100]] {
            assert_eq!(attached(exe), Ok(None));
        }
    }

    #[test]
    fn a_trailer_that_does_not_fit_the_file_is_an_error() {
        for start in [9, 11, u64::MAX] {
            let error = attached(&executable(b"the engine", b"an image", start)).unwrap_err();
            assert!(error.contains("trailer is damaged"), "{error}");
        }
    }
}
