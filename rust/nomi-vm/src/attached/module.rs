//! The program that `nomi build` attached to a module of WebAssembly, which has
//! no executable to read a trailer from. The image is one more part of the
//! module's memory, past what the module had at first, and [`SLOT`] says where
//! it is, so a program starts with no file to open.

use std::hint::black_box;

/// How large a page of memory is.
const PAGE: usize = 1 << 16;

/// Where the image is. A build finds it in the module by its first field, which
/// nothing else in the module may hold, and writes the second one there as an
/// address and a length.
#[repr(C)]
struct Slot {
    magic: [u8; 16],
    image: &'static [u8],
}

static SLOT: Slot = Slot {
    magic: *b"nomi:image-slot\x01",
    image: &[],
};

/// The image attached to this module, or `None` when it has none.
pub fn attached_to_module() -> Option<&'static [u8]> {
    Some(black_box(&SLOT).image).filter(|x| !x.is_empty())
}

/// `module` with `image` attached, or `None` when it is no module of this
/// engine, or has no room for the image.
pub fn attach_to_module(module: &[u8], image: &[u8]) -> Option<Vec<u8>> {
    let mut out = module.strip_prefix(b"\0asm\x01\0\0\0")?;
    let mut sections = Vec::new();
    while !out.is_empty() {
        let (&id, rest) = out.split_first()?;
        let mut rest = Reader(rest);
        let length = rest.number()?;
        sections.push((id, rest.take(length)?.to_vec()));
        out = rest.0;
    }
    let of = |id: u8| sections.iter().position(|x| x.0 == id);
    let (memory, data, counted) = (of(5)?, of(11)?, of(12));

    let mut read = Reader(&sections[memory].1);
    let (count, flags, pages) = (read.number()?, read.number()?, read.number()?);
    let all = pages.checked_add(image.len().div_ceil(PAGE))?;
    let most = if flags & 1 == 1 {
        Some(read.number()?)
    } else {
        None
    };
    if count != 1 || flags > 1 || all > most.unwrap_or(PAGE) {
        return None;
    }
    let numbers = [Some(1), Some(flags), Some(all), most];
    let numbers = numbers.into_iter().flatten().map(number);
    sections[memory].1 = numbers.collect::<Vec<_>>().concat();

    let held = &mut sections[data].1;
    let magic = &SLOT.magic;
    let found = held.windows(magic.len()).enumerate();
    let mut found = found.filter(|x| x.1 == magic).map(|x| x.0);
    let (slot, None) = (found.next()? + magic.len(), found.next()) else {
        return None;
    };
    let at = u32::try_from(pages * PAGE).ok()?;
    let filled = [at.to_le_bytes(), (image.len() as u32).to_le_bytes()].concat();
    held.get_mut(slot..slot + 8)?.copy_from_slice(&filled);
    let mut read = Reader(held);
    let count = read.number()?;
    // A part of memory 0, at an `i32.const`.
    let part = [
        &[0, 0x41],
        &*signed(at as i32),
        &[0x0b],
        &number(image.len()),
    ]
    .concat();
    let parts = [&number(count + 1), read.0, &part, image].concat();
    sections[data].1 = parts;
    if let Some(counted) = counted {
        sections[counted].1 = number(count + 1);
    }

    let mut out = module[..8].to_vec();
    for (id, held) in sections {
        out.push(id);
        out.extend(number(held.len()));
        out.extend(held);
    }
    Some(out)
}

/// `n` as a module writes a length.
pub fn number(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while n > 0x7f {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

fn signed(mut n: i32) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = n as u8 & 0x7f;
        n >>= 7;
        if (n == 0 && low & 0x40 == 0) || (n == -1 && low & 0x40 != 0) {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}

struct Reader<'m>(&'m [u8]);

impl<'m> Reader<'m> {
    fn number(&mut self) -> Option<usize> {
        let (mut out, mut shift) = (0u64, 0);
        loop {
            let (&next, rest) = self.0.split_first()?;
            self.0 = rest;
            out |= u64::from(next & 0x7f) << shift;
            shift += 7;
            if next & 0x80 == 0 {
                return usize::try_from(out).ok();
            }
            if shift > 28 {
                return None;
            }
        }
    }

    fn take(&mut self, length: usize) -> Option<&'m [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with one page of memory, `most` at most, and the slot in it.
    fn module(most: usize) -> Vec<u8> {
        let slot = [&SLOT.magic[..], &[1, 0, 0, 0, 0, 0, 0, 0]].concat();
        let data = [&[1, 0, 0x41, 8, 0x0b, slot.len() as u8], &*slot].concat();
        let section = |id: u8, held: &[u8]| [&[id], &*number(held.len()), held].concat();
        let memory = [&[1, 1, 1], &*number(most)].concat();
        let parts = [section(5, &memory), section(12, &[1]), section(11, &data)];
        [b"\0asm\x01\0\0\0".to_vec(), parts.concat()].concat()
    }

    #[test]
    fn an_image_is_a_part_of_the_memory() {
        let image = vec![7; PAGE + 1];
        let made = attach_to_module(&module(200), &image).unwrap();
        // Two more pages, of the 200, and the part after the first page.
        assert_eq!(made[8..14], [5, 5, 1, 1, 3, 200]);
        let slot = made.windows(16).position(|x| x == SLOT.magic).unwrap() + 16;
        assert_eq!(made[slot..slot + 8], [0, 0, 1, 0, 1, 0, 1, 0]);
        let head = [0, 0x41, 0x80, 0x80, 0x04, 0x0b, 0x81, 0x80, 0x04, 7];
        assert_eq!(made[slot + 8..slot + 18], head);
        assert!(made.ends_with(&image));
    }

    #[test]
    fn what_is_no_module_with_room_takes_none() {
        assert!(attach_to_module(&module(2), &[7; PAGE + 1]).is_none());
        assert!(attach_to_module(b"\0asm\x01\0\0\0", b"x").is_none());
        assert!(attach_to_module(&module(9)[..30], b"x").is_none());
        assert!(attach_to_module(b"#!/bin/sh", b"x").is_none());
        assert_eq!(attached_to_module(), None);
    }
}
