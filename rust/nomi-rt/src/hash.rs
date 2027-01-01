//! The process's hash key, the hash of a Decimal, and the index that finds a
//! value by its hash.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

use nomi_num::Decimal;
use nomi_text::hash::HashKey;

/// The key every keyed hash of this process uses: the one the text of
/// `NOMI_HASH_SEED` fixes when it is set, and a random one otherwise.
pub fn hash_key() -> &'static HashKey {
    static KEY: OnceLock<HashKey> = OnceLock::new();
    KEY.get_or_init(|| match std::env::var_os("NOMI_HASH_SEED") {
        Some(text) => HashKey::from_text(text.as_encoded_bytes()),
        None => {
            let random = RandomState::new();
            HashKey::from_seed(random.hash_one(0), random.hash_one(1))
        }
    })
}

/// Mixes a value's hash once more, for an index by hash: the hash of an Int is
/// its bits, whose order a program's input can decide.
#[derive(Clone, Default)]
pub(crate) struct Remix(u64);

impl BuildHasher for Remix {
    type Hasher = Remix;

    fn build_hasher(&self) -> Remix {
        Remix::default()
    }
}

impl Hasher for Remix {
    fn write_u64(&mut self, hash: u64) {
        self.0 = hash_key().mix(self.0, hash);
    }

    fn write(&mut self, octets: &[u8]) {
        self.write_u64(hash_key().string(octets));
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A Decimal's hash under `key`, alike for equal Decimals of any scale.
pub fn hash_decimal(key: &HashKey, d: &Decimal) -> u64 {
    let (mantissa, scale) = d.reduced();
    let mantissa = key.string(mantissa.to_string().as_bytes());
    key.mix(mantissa, scale as u64)
}
