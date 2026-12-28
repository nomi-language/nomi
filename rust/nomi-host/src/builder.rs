//! `bytes.Builder` (rt/bytesbuilder.go): bytes built by appending, as a
//! value.

use std::sync::{Mutex, MutexGuard, PoisonError};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared};

use crate::fault;

/// The first bytes of a buffer that is only ever appended to. One that holds
/// all of it appends in place, and the values before it still hold what they
/// held. One that holds less of it, since another was appended to the same
/// value, copies what it holds. So appending costs constant time a byte, as
/// the buffer's does, however many values are kept.
pub(crate) struct Builder {
    buffer: Shared<Mutex<Vec<u8>>>,
    length: usize,
}

impl Opaque for Builder {
    fn type_name(&self) -> &str {
        "bytes.Builder"
    }
}

/// The most a capacity reserves before anything is written.
const MOST_RESERVED: usize = 64 << 20;

/// `Builder.new`.
pub(crate) fn new(capacity: &Int) -> Shared<Builder> {
    let capacity = usize::try_from(capacity.saturated()).unwrap_or(0);
    Builder::of(Vec::with_capacity(capacity.min(MOST_RESERVED)))
}

impl Builder {
    fn of(bytes: Vec<u8>) -> Shared<Builder> {
        Shared::new(Builder {
            length: bytes.len(),
            buffer: Shared::new(Mutex::new(bytes)),
        })
    }

    fn buffer(&self) -> MutexGuard<'_, Vec<u8>> {
        // Nothing that holds the lock can leave the bytes half changed.
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn len(&self) -> usize {
        self.length
    }

    pub(crate) fn to_bytes(&self) -> Bytes {
        Bytes::from(&self.buffer()[..self.length])
    }

    /// This one's bytes and `more`.
    pub(crate) fn push(&self, more: &[u8]) -> Shared<Builder> {
        let mut buffer = self.buffer();
        if buffer.len() > self.length {
            return Builder::of([&buffer[..self.length], more].concat());
        }
        buffer.extend_from_slice(more);
        Shared::new(Builder {
            buffer: self.buffer.clone(),
            length: buffer.len(),
        })
    }

    /// The low `width` bytes of `bits`, the most significant first.
    pub(crate) fn push_big(&self, bits: u64, width: usize) -> Shared<Builder> {
        self.push(&bits.to_be_bytes()[8 - width..])
    }

    /// The low `width` bytes of `bits`, the least significant first.
    pub(crate) fn push_little(&self, bits: u64, width: usize) -> Shared<Builder> {
        self.push(&bits.to_le_bytes()[..width])
    }

    /// `Builder.push_uvarint`: `n` in unsigned LEB128.
    pub(crate) fn push_uvarint(&self, n: &Int) -> Result<Shared<Builder>, Halt> {
        if n.is_negative() {
            let what = format!("Builder.push_uvarint: {n} is negative");
            return Err(fault(what));
        }
        let mut out = Vec::new();
        let mut groups = n.to_digits(&Int::from(128i64))?.into_iter().rev();
        let mut next = groups.next();
        while let Some(group) = next {
            next = groups.next();
            let more = if next.is_some() { 0x80 } else { 0 };
            out.push(group.low64() as u8 | more);
        }
        Ok(self.push(&out))
    }

    /// `Builder.push_varint`: the zigzag code of `n`, `2n` or `-2n - 1`, as
    /// [`Builder::push_uvarint`] writes it.
    pub(crate) fn push_varint(&self, n: &Int) -> Result<Shared<Builder>, Halt> {
        let half = if n.is_negative() { !n } else { n.clone() };
        let sign = i64::from(n.is_negative());
        self.push_uvarint(&(&half.shl(&Int::ONE)? | &Int::from(sign)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_keeps_what_it_holds_when_another_is_made_from_it() {
        let a = new(&Int::ZERO).push(b"a");
        let (b, c) = (a.push(b"b"), a.push(b"cc"));
        assert_eq!(&*a.to_bytes(), b"a");
        assert_eq!(&*b.to_bytes(), b"ab");
        assert_eq!(&*c.to_bytes(), b"acc");
        assert!(Shared::ptr_eq(&a.buffer, &b.buffer));
        assert!(!Shared::ptr_eq(&a.buffer, &c.buffer));
    }
}
