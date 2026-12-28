//! std's `hash` and `checksum`: digests and codes over the crates of
//! RustCrypto (internal/stdhash, rt/digest.go, rt/checksum.go).
//!
//! An `Algorithm` crosses as its place in the declaration.

use hmac::digest::core_api::BlockSizeUser;
use hmac::digest::{Digest, ExtendableOutput, Update, XofReader};
use hmac::{Mac, SimpleHmac};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared};

use crate::bytes::byte_count;
use crate::value::Tried;

/// A digest or an HMAC part way through what it reads.
trait State: Send + Sync {
    fn read(&mut self, data: &[u8]);
    fn finish(self: Box<Self>) -> Vec<u8>;
    fn copy(&self) -> Box<dyn State>;
}

#[derive(Clone)]
struct Plain<D>(D);

#[derive(Clone)]
struct Keyed<D: Digest + BlockSizeUser>(SimpleHmac<D>);

impl<D: Digest + Clone + Send + Sync + 'static> State for Plain<D> {
    fn read(&mut self, data: &[u8]) {
        Digest::update(&mut self.0, data);
    }

    fn finish(self: Box<Self>) -> Vec<u8> {
        self.0.finalize().to_vec()
    }

    fn copy(&self) -> Box<dyn State> {
        Box::new(self.clone())
    }
}

impl<D: Digest + BlockSizeUser + Clone + Send + Sync + 'static> State for Keyed<D> {
    fn read(&mut self, data: &[u8]) {
        Mac::update(&mut self.0, data);
    }

    fn finish(self: Box<Self>) -> Vec<u8> {
        self.0.finalize().into_bytes().to_vec()
    }

    fn copy(&self) -> Box<dyn State> {
        Box::new(self.clone())
    }
}

/// A state to read into, or why there is none.
type Started = Result<Box<dyn State>, Halt>;

/// One of std's `Algorithm`s.
struct Algorithm {
    name: &'static str,
    /// How many octets a digest has.
    size: usize,
    digest: fn() -> Box<dyn State>,
    /// The HMAC under a key.
    hmac: fn(&[u8]) -> Started,
}

type Blake2b256 = blake2::Blake2b<hmac::digest::consts::U32>;

fn algorithm(code: i64) -> Result<Algorithm, Halt> {
    Ok(match code {
        0 => of::<sha2::Sha256>("Sha256"),
        1 => of::<sha2::Sha512>("Sha512"),
        2 => of::<sha2::Sha384>("Sha384"),
        3 => of::<sha2::Sha224>("Sha224"),
        4 => of::<sha2::Sha512_256>("Sha512With256"),
        5 => of::<sha1::Sha1>("Sha1"),
        6 => of::<md5::Md5>("Md5"),
        7 => of::<sha3::Sha3_256>("Sha3With256"),
        8 => of::<sha3::Sha3_384>("Sha3With384"),
        9 => of::<sha3::Sha3_512>("Sha3With512"),
        10 => of::<Blake2b256>("Blake2b256"),
        11 => of::<blake2::Blake2b512>("Blake2b512"),
        12 => of::<blake2::Blake2s256>("Blake2s256"),
        _ => return Err(Halt::malformed(format!("a hash algorithm of code {code}"))),
    })
}

fn of<D>(name: &'static str) -> Algorithm
where
    D: Digest + BlockSizeUser + Clone + Send + Sync + 'static,
{
    Algorithm {
        name,
        size: <D as Digest>::output_size(),
        digest: || Box::new(Plain(D::new())),
        hmac: |key| {
            // HMAC takes a key of any length.
            let mac = <SimpleHmac<D> as Mac>::new_from_slice(key);
            let mac = mac.map_err(|_| Halt::malformed("an HMAC key"))?;
            Ok(Box::new(Keyed(mac)))
        },
    }
}

/// What a state ends as after these parts, one after another.
fn finished(mut state: Box<dyn State>, parts: &[&[u8]]) -> Vec<u8> {
    for part in parts {
        state.read(part);
    }
    state.finish()
}

/// A `hash.Hasher`. Its state is only ever copied, so one that a program
/// keeps can be read into twice.
pub(crate) struct Hasher(Box<dyn State>);

impl Opaque for Hasher {
    fn type_name(&self) -> &str {
        "hash.Hasher"
    }
}

/// `Hasher.new`.
pub(crate) fn hasher(code: i64) -> Result<Shared<Hasher>, Halt> {
    Ok(Shared::new(Hasher((algorithm(code)?.digest)())))
}

/// `Hasher.new_hmac`.
pub(crate) fn hmac_hasher(code: i64, key: &[u8]) -> Result<Shared<Hasher>, Halt> {
    Ok(Shared::new(Hasher((algorithm(code)?.hmac)(key)?)))
}

impl Hasher {
    pub(crate) fn update(&self, chunk: &[u8]) -> Shared<Hasher> {
        let mut state = self.0.copy();
        state.read(chunk);
        Shared::new(Hasher(state))
    }

    pub(crate) fn finish(&self) -> Bytes {
        bytes(self.0.copy().finish())
    }
}

/// `hash.shake128` and `hash.shake256`: the first `length` octets of what an
/// extendable function gives for `data`.
pub(crate) fn shake<X>(name: &str, data: &[u8], length: &Int) -> Result<Bytes, Halt>
where
    X: Default + Update + ExtendableOutput,
{
    let mut out = vec![0; byte_count(name, length)?];
    let mut shake = X::default();
    shake.update(data);
    shake.finalize_xof().read(&mut out);
    Ok(bytes(out))
}

pub(crate) fn sha1(data: &[u8]) -> Vec<u8> {
    sha1::Sha1::digest(data).to_vec()
}

pub(crate) fn sha256(data: &[u8]) -> Vec<u8> {
    sha2::Sha256::digest(data).to_vec()
}

fn bytes(octets: Vec<u8>) -> Bytes {
    Bytes::from(&octets[..])
}

pub(crate) fn digest(code: i64, data: &[u8]) -> Result<Bytes, Halt> {
    Ok(bytes(finished((algorithm(code)?.digest)(), &[data])))
}

pub(crate) fn hmac(code: i64, key: &[u8], data: &[u8]) -> Result<Bytes, Halt> {
    Ok(bytes(finished((algorithm(code)?.hmac)(key)?, &[data])))
}

/// `hash.hkdf_extract` (RFC 5869). No salt is a digest's length of zeros,
/// which is the key HMAC pads an empty one to.
pub(crate) fn hkdf_extract(code: i64, secret: &[u8], salt: &[u8]) -> Result<Bytes, Halt> {
    hmac(code, salt, secret)
}

/// `hash.hkdf_expand`, whose key is of at most 255 blocks.
pub(crate) fn hkdf_expand(
    code: i64,
    key: &[u8],
    info: &[u8],
    length: &Int,
) -> Result<Tried<Bytes, String>, Halt> {
    let algorithm = algorithm(code)?;
    let most = 255 * algorithm.size;
    let wanted = length.as_i64().and_then(|n| usize::try_from(n).ok());
    let Some(wanted) = wanted.filter(|&n| n <= most) else {
        return Ok(Tried(Err(format!(
            "an HKDF key over {} is at most {most} bytes, got {length}",
            algorithm.name
        ))));
    };
    let mut out: Vec<u8> = Vec::with_capacity(wanted + algorithm.size);
    let mut block = Vec::new();
    for number in 1..=u8::MAX {
        if out.len() >= wanted {
            break;
        }
        block = finished((algorithm.hmac)(key)?, &[&block, info, &[number]]);
        out.extend(&block);
    }
    out.truncate(wanted);
    Ok(Tried(Ok(bytes(out))))
}

/// `hash.hkdf`: both steps.
pub(crate) fn hkdf(
    code: i64,
    secret: &[u8],
    salt: &[u8],
    info: &[u8],
    length: &Int,
) -> Result<Tried<Bytes, String>, Halt> {
    hkdf_expand(code, &hkdf_extract(code, secret, salt)?, info, length)
}

/// `hash.pbkdf2_sha256` (RFC 8018).
pub(crate) fn pbkdf2_sha256(
    password: &[u8],
    salt: &[u8],
    iterations: &Int,
    length: &Int,
) -> Result<Bytes, Halt> {
    let fault = |why| crate::fault(format!("hash.pbkdf2_sha256: pbkdf2: {why}"));
    if length.sign() <= 0 {
        return Err(fault("keyLength must be larger than 0"));
    }
    // A block is of 32 bytes, and its number is a u32.
    let length = length.saturated() as usize;
    if length.div_ceil(32) > u32::MAX as usize {
        return Err(fault("keyLength too long"));
    }
    let rounds = u32::try_from(iterations.saturated().max(1));
    let rounds = rounds.map_err(|_| Halt::unsupported("PBKDF2 of more than 2^32 iterations"))?;
    let mut key = vec![0; length];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password, salt, rounds, &mut key);
    Ok(bytes(key))
}

/// `hash.equal_in_constant_time?`: the time it takes says how long the two
/// are and nothing of where they differ.
pub(crate) fn equal_in_constant_time(a: &[u8], b: &[u8]) -> bool {
    let differ = |all: u8, (a, b): (&u8, &u8)| std::hint::black_box(all | (a ^ b));
    a.len() == b.len() && a.iter().zip(b).fold(0, differ) == 0
}

/// `checksum.crc32` continued from `crc`.
pub(crate) fn crc32(crc: &Int, data: &[u8]) -> i64 {
    let mut hasher = crc32fast::Hasher::new_with_initial(crc.low64() as u32);
    hasher.update(data);
    hasher.finalize().into()
}

/// A CRC whose polynomial, with its bits reversed, is `POLYNOMIAL`, continued
/// from `crc` a byte at a time.
fn crc<const POLYNOMIAL: u64>(crc: u64, data: &[u8]) -> u64 {
    const fn table(polynomial: u64) -> [u64; 256] {
        let mut table = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            let mut crc = byte as u64;
            let mut bit = 0;
            while bit < 8 {
                crc = (crc >> 1) ^ (if crc & 1 == 1 { polynomial } else { 0 });
                bit += 1;
            }
            table[byte] = crc;
            byte += 1;
        }
        table
    }
    struct Of<const POLYNOMIAL: u64>;
    impl<const POLYNOMIAL: u64> Of<POLYNOMIAL> {
        const TABLE: &'static [u64; 256] = &table(POLYNOMIAL);
    }
    let next = |crc: u64, &b: &u8| Of::<POLYNOMIAL>::TABLE[usize::from(crc as u8 ^ b)] ^ (crc >> 8);
    data.iter().fold(crc, next)
}

/// `checksum.crc32c` continued from `sum`.
pub(crate) fn crc32c(sum: &Int, data: &[u8]) -> i64 {
    let sum = !(sum.low64() as u32);
    let crc = crc::<0x82f6_3b78>(sum.into(), data) as u32;
    (!crc).into()
}

/// `checksum.crc64_iso` and `checksum.crc64_ecma`, continued from `sum`.
pub(crate) fn crc64<const POLYNOMIAL: u64>(sum: &Int, data: &[u8]) -> Int {
    Int::from(!crc::<POLYNOMIAL>(!sum.low64(), data))
}

pub(crate) const ISO: u64 = 0xd800_0000_0000_0000;
pub(crate) const ECMA: u64 = 0xc96c_5795_d787_0f42;

/// `checksum.fnv1a_32` continued from `sum`.
pub(crate) fn fnv1a_32(sum: &Int, data: &[u8]) -> i64 {
    let next = |sum: u32, &b: &u8| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193);
    data.iter().fold(sum.low64() as u32, next).into()
}

/// `checksum.fnv1a_64` continued from `sum`.
pub(crate) fn fnv1a_64(sum: &Int, data: &[u8]) -> Int {
    let next = |sum: u64, &b: &u8| (sum ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    Int::from(data.iter().fold(sum.low64(), next))
}

/// `checksum.adler32` continued from `sum`.
pub(crate) fn adler32(sum: &Int, data: &[u8]) -> i64 {
    let sum = sum.low64() as u32;
    if data.is_empty() {
        return sum.into();
    }
    let mut adler = adler::Adler32::from_checksum(sum);
    adler.write_slice(data);
    adler.checksum().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hasher_that_is_kept_can_be_read_into_twice() {
        for code in 0..=12 {
            let kept = hasher(code).unwrap().update(b"a");
            let (b, c) = (kept.update(b"b"), kept.update(b"c"));
            assert_eq!(b.finish(), digest(code, b"ab").unwrap());
            assert_eq!(c.finish(), digest(code, b"ac").unwrap());
            assert_eq!(kept.finish(), digest(code, b"a").unwrap());
        }
        assert!(matches!(digest(13, b""), Err(Halt::Malformed(_))));
    }
}
