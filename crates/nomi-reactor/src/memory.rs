//! The memory that a host and the reactor hand each other. Each piece is one
//! that is held here under its address until the host frees it, so a host's
//! number is only ever looked up.

use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    static HELD: RefCell<BTreeMap<u32, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
}

/// Keeps `octets` for the host, and answers their address.
pub fn hold(mut octets: Vec<u8>) -> u32 {
    // An address of its own for one that is empty.
    octets.reserve(1);
    let at = octets.as_mut_ptr().expose_provenance() as u32;
    HELD.with_borrow_mut(|held| held.insert(at, octets));
    at
}

pub fn free(at: u32) {
    HELD.with_borrow_mut(|held| held.remove(&at));
}

/// What a host wrote in `length` bytes at `at`. None for what is not in a piece
/// of [`hold`]. No bytes may be anywhere.
pub fn read(at: u32, length: i32) -> Option<Vec<u8>> {
    let length = usize::try_from(length).ok()?;
    if length == 0 {
        return Some(Vec::new());
    }
    HELD.with_borrow(|held| {
        let (start, octets) = held.range(..=at).next_back()?;
        let from = (at - start) as usize;
        Some(octets.get(from..)?.get(..length)?.to_vec())
    })
}

/// Keeps an answer for the host: its address in the high half, and its length
/// in the low one.
pub fn packed(answer: String) -> u64 {
    let length = answer.len() as u64;
    u64::from(hold(answer.into_bytes())) << 32 | length
}
