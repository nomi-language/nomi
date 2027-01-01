//! The contents of the files that a program embeds, which are read once the
//! program is made. A file that is not the one it was compiled with is refused.

use std::fs::File;
use std::io::Read;

use nomi_build::body::Embedded;
use nomi_cache::hex;
use nomi_host::words;

/// Adds the contents of `file` to `out`, whose end alone holds them.
pub fn read(file: &Embedded, out: &mut Vec<u8>) -> Result<(), String> {
    let source = &*file.source;
    let gone = |why| {
        let why = words(&why);
        format!("open {source}: {why}; it was removed or moved after the program was compiled. Run the program again")
    };
    let from = File::open(source).map_err(gone)?;
    let start = out.len();
    let was = u64::try_from(file.size).unwrap_or(0);
    out.reserve(usize::try_from(was).unwrap_or(0));
    // One byte more than it had says that it grew, and not by how much.
    let read = from.take(was.saturating_add(1)).read_to_end(out);
    let is = read.map_err(|why| format!("read {source}: {}", words(&why)))? as u64;
    let how = match is.cmp(&was) {
        std::cmp::Ordering::Greater => format!("it had {was} bytes and has more now"),
        std::cmp::Ordering::Less => format!("it had {was} bytes and has {is} now"),
        std::cmp::Ordering::Equal => {
            let sum = hex(&nomi_crypto::sha256(&out[start..]));
            if sum == *file.sum {
                return Ok(());
            }
            format!("its {is} bytes are not the ones it had")
        }
    };
    Err(format!("{source} changed after the program was compiled ({how}). An embedded file's contents are the ones the program was compiled with: run the program again"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_the_one_compiled_with_is_refused() {
        let at = std::env::temp_dir().join(format!("nomi-embedded-{}", std::process::id()));
        let source = at.display().to_string();
        let file = Embedded {
            path: "data.txt".into(),
            source: source.as_str().into(),
            size: 5,
            sum: hex(&nomi_crypto::sha256(b"first")).into(),
        };
        let read_as = |held: Option<&[u8]>| {
            match held {
                Some(held) => std::fs::write(&at, held).unwrap(),
                None => std::fs::remove_file(&at).unwrap(),
            }
            let mut out = b"before ".to_vec();
            read(&file, &mut out).map(|()| out)
        };
        assert_eq!(read_as(Some(b"first")).unwrap(), b"before first");
        for (held, how) in [
            (&b"other"[..], "its 5 bytes are not the ones it had"),
            (b"longer", "it had 5 bytes and has more now"),
            (b"", "it had 5 bytes and has 0 now"),
        ] {
            let why = read_as(Some(held)).unwrap_err();
            assert_eq!(why, format!("{source} changed after the program was compiled ({how}). An embedded file's contents are the ones the program was compiled with: run the program again"));
        }
        let why = read_as(None).unwrap_err();
        // 2 is a file that is not there, on every system.
        let gone = words(&std::io::Error::from_raw_os_error(2));
        assert_eq!(why, format!("open {source}: {gone}; it was removed or moved after the program was compiled. Run the program again"));
    }
}
