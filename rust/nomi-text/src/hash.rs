//! The structural hash of the values with no parts, and the fold that hashes
//! the parts of the rest (rt/hash.go, rt/hashkey.go).
//!
//! Every hash but an Int's, a Float's and Unit's is keyed by the process's
//! [`HashKey`]. A String's and a Bytes' octets go through SipHash-1-3, and a
//! composite folds its parts' hashes with [`HashKey::mix`]. This module draws
//! no key and reads no environment: the host makes the key once, from the
//! text of `NOMI_HASH_SEED` when it is set, and from random bits otherwise.

/// The seed text a Go test binary takes when `NOMI_HASH_SEED` is unset.
pub const TEST_SEED: &str = "nomi-test";

/// What a tuple's fold starts from: `mix(mix(TUPLE_SEED, h0), h1)`.
pub const TUPLE_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

/// Unit's hash.
pub const UNIT: u64 = 1;

/// A process's hash key: SipHash's two words and [`HashKey::mix`]'s two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HashKey {
    pub sip0: u64,
    pub sip1: u64,
    pub mix0: u64,
    pub mix1: u64,
}

impl HashKey {
    /// The key `NOMI_HASH_SEED` fixes when it holds `text`. Any text fixes
    /// one, the empty text too.
    pub fn from_text(text: &[u8]) -> HashKey {
        HashKey::from_seed(sip_hash13(0, 0, text), sip_hash13(0, 1, text))
    }

    /// The key a 128-bit seed gives, `s0` its first eight bytes read
    /// little-endian and `s1` its last eight. A process whose seed is not
    /// fixed draws the seed at random.
    pub fn from_seed(s0: u64, s1: u64) -> HashKey {
        HashKey {
            sip0: s0,
            sip1: s1,
            mix0: split_mix64(s0 ^ 0x243f_6a88_85a3_08d3),
            mix1: split_mix64(s1 ^ 0x1319_8a2e_0370_7344),
        }
    }

    /// `HashString` and `HashBytes`: the hash of a String's or a Bytes'
    /// octets. `String.hash` is these bits as an `i64`.
    pub fn string(&self, octets: &[u8]) -> u64 {
        sip_hash13(self.sip0, self.sip1, octets)
    }

    /// `HashMix`: folds `b` into `a`, in that order.
    pub fn mix(&self, a: u64, b: u64) -> u64 {
        let product = u128::from(a ^ self.mix0) * u128::from(b ^ self.mix1);
        (product >> 64) as u64 ^ product as u64
    }
}

/// `HashInt`: the bits of an Int that fits in 64.
pub fn int(v: i64) -> u64 {
    v as u64
}

/// `HashFloat`: a Float's bits, with every NaN alike and -0.0 as 0.0.
pub fn float(v: f64) -> u64 {
    if v.is_nan() {
        0x7ff8_0000_0000_0001
    } else if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

pub fn split_mix64(x: u64) -> u64 {
    let x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ x >> 31
}

/// SipHash-1-3 of `p` under the key `(k0, k1)`.
pub fn sip_hash13(k0: u64, k1: u64, p: &[u8]) -> u64 {
    sip_hash::<1, 3>(k0, k1, p)
}

/// SipHash with `C` compression rounds per 8-byte block and `D` finalization
/// rounds.
fn sip_hash<const C: usize, const D: usize>(k0: u64, k1: u64, p: &[u8]) -> u64 {
    let mut v = [
        k0 ^ 0x736f_6d65_7073_6575,
        k1 ^ 0x646f_7261_6e64_6f6d,
        k0 ^ 0x6c79_6765_6e65_7261,
        k1 ^ 0x7465_6462_7974_6573,
    ];
    let mut compress = |m: u64| {
        v[3] ^= m;
        for _ in 0..C {
            sip_round(&mut v);
        }
        v[0] ^= m;
    };
    let blocks = p.chunks_exact(8);
    let tail = word(blocks.remainder());
    blocks.for_each(|block| compress(word(block)));
    compress((p.len() as u64) << 56 | tail);
    v[2] ^= 0xff;
    for _ in 0..D {
        sip_round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

/// Up to eight bytes read little-endian.
fn word(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |w, &b| w << 8 | u64::from(b))
}

fn sip_round(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(13) ^ v[0];
    v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(16) ^ v[2];
    v[0] = v[0].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(21) ^ v[0];
    v[2] = v[2].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(17) ^ v[2];
    v[2] = v[2].rotate_left(32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// The SipHash paper's vectors, which are of SipHash-2-4, checked over
    /// the same code with other round counts.
    #[test]
    fn sip_hash_gives_the_papers_vectors() {
        let (k0, k1) = (0x0706_0504_0302_0100, 0x0f0e_0d0c_0b0a_0908);
        assert_eq!(sip_hash::<2, 4>(k0, k1, &[]), 0x726f_db47_dd0e_0e31);
        assert_eq!(sip_hash::<2, 4>(k0, k1, &[0]), 0x74f8_39c5_93dc_67fd);
        let fifteen: Vec<u8> = (0..15).collect();
        assert_eq!(sip_hash::<2, 4>(k0, k1, &fifteen), 0xa129_ca61_49be_45e5);
    }

    /// Pairs of strings, each pair reaching one FNV-1a state from the state
    /// the pairs before it leave.
    const COLLIDING_PAIRS: [[&str; 2]; 10] = [
        ["7UJ11UOLvvF", "nlPV-ow8BSJ"],
        ["gw4M9OcDRAM", "8qSbnMuSPJC"],
        ["6_I3LT98utM", "wvV-zYhb2HK"],
        ["XVTwttVnsFE", "I023KJZqtFO"],
        ["jo9v4IwyIcE", "FSlEiYAJqjL"],
        ["XbiZIGo-ENI", "P3x9ePB0qpK"],
        ["xD7v4oWDKIH", "uJluIM2JlyJ"],
        ["4xmuYjU3mND", "MotFFe6cC1F"],
        ["dKvZsBQa_HA", "vRwDE5wwzHM"],
        ["1gFAyaQMo2J", "n79R-zv38EA"],
    ];

    #[test]
    fn fnv_collisions_do_not_collide() {
        let mut keys = vec![String::new()];
        for pair in COLLIDING_PAIRS {
            keys = keys
                .iter()
                .flat_map(|k| pair.map(|p| format!("{k}{p}")))
                .collect();
        }
        let fnv = |s: &String| {
            s.bytes().fold(14695981039346656037u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(1099511628211)
            })
        };
        assert_eq!(keys.iter().map(fnv).collect::<HashSet<_>>().len(), 1);
        for key in [HashKey::from_text(b"nomi-test"), HashKey::from_seed(1, 2)] {
            let hashes: HashSet<u64> = keys.iter().map(|k| key.string(k.as_bytes())).collect();
            assert_eq!(hashes.len(), 1024);
        }
    }

    #[test]
    fn a_key_decides_every_keyed_hash_and_mix_is_ordered() {
        let one = HashKey::from_text(TEST_SEED.as_bytes());
        let two = HashKey::from_text(b"");
        assert_ne!(one, two);
        assert_ne!(one.string(b"a"), two.string(b"a"));
        assert_ne!(one.mix(1, 2), two.mix(1, 2));
        assert_ne!(one.mix(1, 2), one.mix(2, 1));
    }

    #[test]
    fn equal_floats_hash_alike() {
        assert_eq!(float(-0.0), float(0.0));
        assert_eq!(
            float(-f64::NAN),
            float(f64::from_bits(0x7ff0_0000_0000_0001))
        );
        assert_eq!(float(1.0), 1.0f64.to_bits());
        assert_eq!(int(-1), u64::MAX);
    }
}
