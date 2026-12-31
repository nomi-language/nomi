//! The hashes a program asks for by name.

use nomi_num::Decimal;
use nomi_rt::{hash_decimal, hash_key};

/// `String.hash` and `Bytes.hash`.
pub(crate) fn octets(octets: &[u8]) -> i64 {
    hash_key().string(octets) as i64
}

/// `Decimal.hash`.
pub(crate) fn decimal(d: &Decimal) -> i64 {
    hash_decimal(hash_key(), d) as i64
}
