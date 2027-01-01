//! A repository's archive, a tar that may be in gzip, written out as files, and
//! a release's, read into memory.
//!
//! Only files and directories are. A link is remembered, and is a problem for
//! the package that holds it alone. The archive comes from another machine, so
//! a path that leaves its directory and an archive of no end are refused.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use nomi_cache::hex;
use nomi_crypto::compress::{Decoder, Format, Step};
use nomi_text::path::has_drive;
use nomi_text::quote::quote;

use crate::cache::Entry;
use crate::paths::{clean, slashed};

/// The most octets that the files of an archive may have.
const MOST: u64 = 4 << 30;

/// The most octets that an entry about another may have.
const MOST_ABOUT: u64 = 1 << 20;

const BLOCK: usize = 512;

const CUT: &str = "unexpected EOF";
const WRONG: &str = "archive/tar: invalid tar header";

pub struct Archive {
    pub data: Vec<u8>,
    pub is_gzip: bool,
}

impl Archive {
    /// The files that are in the archive outside any directory, each with its
    /// name, which is how a release's archive has them.
    pub fn top_files(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut tar = self.entries()?;
        let mut out = Vec::new();
        let mut total = 0;
        while let Some(header) = tar.next()? {
            let name = String::from_utf8_lossy(&header.name).into_owned();
            let name = name.strip_prefix("./").unwrap_or(&name);
            let is_name = !name.is_empty() && !name.starts_with('.') && clean(name) == name;
            if header.kind != b'0' || !is_name || name.contains(['/', '\\', '\0', '\n']) {
                continue;
            }
            total += header.size;
            if total > MOST {
                return Err(format!("the archive extracts to more than {MOST} bytes"));
            }
            out.push((name.to_string(), tar.content(header.size)?));
        }
        Ok(out)
    }

    fn entries(&self) -> Result<Tar<'_>, String> {
        if self.is_gzip && self.data.is_empty() {
            return Err("EOF".to_string());
        }
        Ok(Tar {
            octets: Octets::of(self),
            left: 0,
            filler: 0,
        })
    }

    /// Writes what is in the one top directory of the archive into `into`,
    /// and answers the files and the links, in order.
    pub(crate) fn extract(&self, into: &Path) -> Result<Vec<Entry>, String> {
        let mut tar = self.entries()?;
        let mut top = String::new();
        let mut out = Vec::new();
        let mut total = 0;
        while let Some(header) = tar.next()? {
            if header.kind == b'g' {
                continue;
            }
            let whole = quote(&header.name);
            let name = String::from_utf8(header.name)
                .map_err(|_| format!("the archive holds {whole}, a name that is not UTF-8"))?;
            let name = name.strip_prefix("./").unwrap_or(&name);
            let (first, rest) = name.split_once('/').unwrap_or((name, ""));
            if top.is_empty() {
                top = first.to_string();
            } else if first != top {
                return Err(format!(
                    "the archive has two top directories, {top} and {first}"
                ));
            }
            let rest = rest.strip_suffix('/').unwrap_or(rest);
            if rest.is_empty() {
                continue;
            }
            // `C:a` is no name below a directory to Windows.
            let is_of_drive = cfg!(windows) && has_drive(rest);
            let is_above = rest == ".." || rest.starts_with("../");
            let leaves = rest.starts_with('/') || is_above || is_of_drive;
            if leaves || clean(rest) != rest || rest.contains(['\\', '\0', '\n']) {
                return Err(format!(
                    "the archive holds {whole}, a path that escapes its directory"
                ));
            }
            let path = into.join(rest);
            let failed = |why| format!("write {}: {why}", slashed(&path));
            let sum = match header.kind {
                b'5' => {
                    fs::create_dir_all(&path).map_err(failed)?;
                    continue;
                }
                b'0' => {
                    total += header.size;
                    if total > MOST {
                        return Err(format!("the archive extracts to more than {MOST} bytes"));
                    }
                    let data = tar.content(header.size)?;
                    let write = || {
                        fs::create_dir_all(path.parent().unwrap_or(into))?;
                        let mut file = File::create_new(&path)?;
                        file.write_all(&data)
                    };
                    write().map_err(failed)?;
                    Some(hex(&nomi_crypto::sha256(&data)))
                }
                b'1' | b'2' => None,
                _ => {
                    return Err(format!(
                        "the archive holds {rest}, which is not a file or a directory"
                    ))
                }
            };
            out.push(Entry {
                path: rest.to_string(),
                sum,
            });
        }
        if top.is_empty() {
            return Err("the archive is empty".to_string());
        }
        out.sort_by(|x, y| x.path.cmp(&y.path));
        Ok(out)
    }
}

/// The octets of the tar, one after the other.
struct Octets<'a> {
    /// What is there to read of a tar as it is, or None for one in gzip.
    plain: Option<&'a [u8]>,
    packed: Decoder,
    /// What was unpacked and is not read yet, from `at`.
    ready: Vec<u8>,
    at: usize,
}

impl<'a> Octets<'a> {
    fn of(archive: &'a Archive) -> Octets<'a> {
        let mut packed = Decoder::new(Format::Gzip, None);
        if archive.is_gzip {
            packed.feed(&archive.data);
            packed.end();
        }
        Octets {
            plain: (!archive.is_gzip).then_some(&*archive.data),
            packed,
            ready: Vec::new(),
            at: 0,
        }
    }

    /// The next octets, `most` or fewer, and none at the end.
    fn some(&mut self, most: usize) -> Result<&[u8], String> {
        if let Some(rest) = &mut self.plain {
            let (now, after) = rest.split_at(most.min(rest.len()));
            *rest = after;
            return Ok(now);
        }
        while self.at == self.ready.len() {
            self.at = 0;
            self.ready.clear();
            self.ready = match self.packed.step() {
                Step::Piece(piece) => piece,
                Step::End => return Ok(&[]),
                _ => return Err(self.packed.says().unwrap_or_else(|| CUT.to_string())),
            };
        }
        let from = self.at;
        self.at = self.ready.len().min(from.saturating_add(most));
        Ok(&self.ready[from..self.at])
    }

    /// Reads `count` octets into `into`, or as many as there are.
    fn read(&mut self, count: u64, into: &mut Vec<u8>) -> Result<(), String> {
        let mut left = count;
        while left > 0 {
            let piece = self.some(usize::try_from(left).unwrap_or(usize::MAX))?;
            if piece.is_empty() {
                break;
            }
            left -= piece.len() as u64;
            into.extend_from_slice(piece);
        }
        Ok(())
    }

    fn skip(&mut self, count: u64) -> Result<bool, String> {
        let mut left = count;
        while left > 0 {
            let piece = self.some(usize::try_from(left).unwrap_or(usize::MAX))?;
            if piece.is_empty() {
                return Ok(false);
            }
            left -= piece.len() as u64;
        }
        Ok(true)
    }
}

/// An entry's header.
struct Header {
    name: Vec<u8>,
    /// The letter of its kind: `0` a file, `1` and `2` links, `5` a directory,
    /// `g` what is said of the whole archive.
    kind: u8,
    size: u64,
}

struct Tar<'a> {
    octets: Octets<'a>,
    /// How much of the last entry's content is not read.
    left: u64,
    /// What follows the content, up to the next block.
    filler: u64,
}

impl Tar<'_> {
    /// The next entry, or None at the end.
    fn next(&mut self) -> Result<Option<Header>, String> {
        // What entries before it say of the next one.
        let mut long_name = None;
        let mut said = BTreeMap::new();
        loop {
            let Some(mut header) = self.header()? else {
                return Ok(None);
            };
            match header.kind {
                b'x' => said = records(&self.about(header.size)?)?,
                b'L' => {
                    let mut name = self.about(header.size)?;
                    name.truncate(name.iter().position(|x| *x == 0).unwrap_or(name.len()));
                    long_name = Some(name);
                }
                b'K' => _ = self.about(header.size)?,
                b'g' => {
                    records(&self.about(header.size)?)?;
                    return Ok(Some(header));
                }
                _ => {
                    let given = |key: &str| said.get(key.as_bytes()).filter(|x| !x.is_empty());
                    if let Some(name) =
                        given("path").or(long_name.as_ref().filter(|x| !x.is_empty()))
                    {
                        header.name.clone_from(name);
                    }
                    if let Some(size) = given("size") {
                        let size = std::str::from_utf8(size).ok().and_then(|x| x.parse().ok());
                        header.size = size.ok_or(WRONG)?;
                    }
                    // A file in the oldest form is a directory by its name.
                    if header.kind == 0 {
                        header.kind = if header.name.ends_with(b"/") {
                            b'5'
                        } else {
                            b'0'
                        };
                    }
                    self.has(match header.kind {
                        b'1'..=b'6' => 0,
                        _ => header.size,
                    });
                    return Ok(Some(header));
                }
            }
        }
    }

    /// Notes that a content of `size` octets follows.
    fn has(&mut self, size: u64) {
        self.left = size;
        self.filler = size.wrapping_neg() % BLOCK as u64;
    }

    /// The content of the entry that was just read.
    fn content(&mut self, size: u64) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        self.octets.read(size, &mut out)?;
        if (out.len() as u64) < size {
            return Err(CUT.to_string());
        }
        self.left = self.left.saturating_sub(size);
        Ok(out)
    }

    /// The content of an entry that is about another.
    fn about(&mut self, size: u64) -> Result<Vec<u8>, String> {
        if size > MOST_ABOUT {
            return Err("archive/tar: header field too long".to_string());
        }
        self.has(size);
        self.content(size)
    }

    fn header(&mut self) -> Result<Option<Header>, String> {
        if !self.octets.skip(std::mem::take(&mut self.left))? {
            return Err(CUT.to_string());
        }
        // An archive may end before the filler does.
        self.octets.skip(std::mem::take(&mut self.filler))?;
        let Some(block) = self.block()? else {
            return Ok(None);
        };
        if block.iter().all(|x| *x == 0) {
            return match self.block()? {
                Some(next) if next.iter().any(|x| *x != 0) => Err(WRONG.to_string()),
                _ => Ok(None),
            };
        }
        read_header(&block).map(Some)
    }

    fn block(&mut self) -> Result<Option<Vec<u8>>, String> {
        let mut out = Vec::with_capacity(BLOCK);
        self.octets.read(BLOCK as u64, &mut out)?;
        match out.len() {
            0 => Ok(None),
            BLOCK => Ok(Some(out)),
            _ => Err(CUT.to_string()),
        }
    }
}

/// Reads a header's block.
fn read_header(block: &[u8]) -> Result<Header, String> {
    let until_zero = |of: &[u8]| -> Vec<u8> {
        let end = of.iter().position(|x| *x == 0).unwrap_or(of.len());
        of[..end].to_vec()
    };
    // The sum is of the block with blanks where the sum is. Some writers take
    // the octets with a sign.
    let octets = || {
        { block.iter().enumerate() }.map(|(i, x)| match i {
            148..=155 => b' ',
            _ => *x,
        })
    };
    let sum: i64 = octets().map(i64::from).sum();
    let signed: i64 = octets().map(|x| i64::from(x as i8)).sum();
    let written = number(&block[148..156])? as i64;
    if written != sum && written != signed {
        return Err(WRONG.to_string());
    }
    let mut name = until_zero(&block[..100]);
    let prefix = until_zero(&block[345..500]);
    if &block[257..263] == b"ustar\0" && !prefix.is_empty() {
        name = [&prefix[..], b"/", &name].concat();
    }
    Ok(Header {
        name,
        kind: block[156],
        size: number(&block[124..136])?,
    })
}

/// A number of a header, in digits of base 8 or, for a large one, in octets.
fn number(field: &[u8]) -> Result<u64, String> {
    let wrong = || WRONG.to_string();
    if let [first @ 0x80..=0xff, rest @ ..] = field {
        let start = u64::from(first & 0x7f);
        // A size below zero, or one that no file has.
        let add = |x: u64, y: &u8| x.checked_mul(256)?.checked_add(u64::from(*y));
        let made = rest.iter().try_fold(start, add);
        return made.filter(|x| *x <= i64::MAX as u64).ok_or_else(wrong);
    }
    let text = String::from_utf8_lossy(field);
    match text.trim_matches([' ', '\0']) {
        "" => Ok(0),
        digits => u64::from_str_radix(digits, 8).map_err(|_| wrong()),
    }
}

/// The records of an extended header, `<length> <key>=<value>` and a line's
/// end, where the length is the record's own.
fn records(data: &[u8]) -> Result<BTreeMap<Vec<u8>, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    let mut rest = data;
    while !rest.is_empty() {
        let read = || {
            let blank = rest.iter().position(|x| *x == b' ')?;
            let length: usize = std::str::from_utf8(&rest[..blank]).ok()?.parse().ok()?;
            let record = rest.get(blank + 1..length)?.strip_suffix(b"\n")?;
            let equals = record.iter().position(|x| *x == b'=')?;
            Some((&record[..equals], &record[equals + 1..], length))
        };
        let (key, value, length) = read().ok_or(WRONG)?;
        out.insert(key.to_vec(), value.to_vec());
        rest = &rest[length..];
    }
    Ok(out)
}
