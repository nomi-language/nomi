//! The process's hash key, and the hash of a Decimal (rt/hashkey.go).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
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

/// A Decimal's hash under `key`, alike for equal Decimals of any scale.
pub fn hash_decimal(key: &HashKey, d: &Decimal) -> u64 {
    let d = d.normalize();
    let mantissa = key.string(d.mantissa().to_string().as_bytes());
    key.mix(mantissa, u64::from(d.scale() as u32))
}
