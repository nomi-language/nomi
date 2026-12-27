//! std's `hash` and `checksum`: digests and codes over the crates of
//! RustCrypto (internal/stdhash, rt/digest.go, rt/checksum.go).
//!
//! An `Algorithm` crosses as its place in the declaration. SHA-3 and BLAKE2
//! are `Unsupported`.

use hmac::digest::core_api::BlockSizeUser;
use hmac::digest::Digest;
use hmac::{Mac, SimpleHmac};
use nomi_num::Int;
use nomi_rt::{Bytes, Fault, Halt};

use crate::value::Tried;

/// The HMAC under a key of the parts, one after another.
type Hmac = fn(&[u8], &[&[u8]]) -> Result<Vec<u8>, Halt>;

/// One of std's `Algorithm`s.
struct Algorithm {
    name: &'static str,
    /// How many octets a digest has.
    size: usize,
    digest: fn(&[u8]) -> Vec<u8>,
    hmac: Hmac,
}

fn algorithm(code: i64) -> Result<Algorithm, Halt> {
    match code {
        0 => Ok(of::<sha2::Sha256>("Sha256")),
        1 => Ok(of::<sha2::Sha512>("Sha512")),
        2 => Ok(of::<sha2::Sha384>("Sha384")),
        3 => Ok(of::<sha2::Sha224>("Sha224")),
        4 => Ok(of::<sha2::Sha512_256>("Sha512With256")),
        5 => Ok(of::<sha1::Sha1>("Sha1")),
        6 => Ok(of::<md5::Md5>("Md5")),
        7..=9 => Err(Halt::unsupported("hash SHA-3")),
        10..=12 => Err(Halt::unsupported("hash BLAKE2")),
        _ => Err(Halt::malformed(format!("a hash algorithm of code {code}"))),
    }
}

fn of<D: Digest + BlockSizeUser>(name: &'static str) -> Algorithm {
    Algorithm {
        name,
        size: <D as Digest>::output_size(),
        digest: |data| D::digest(data).to_vec(),
        hmac: |key, parts| {
            // HMAC takes a key of any length.
            let mac = <SimpleHmac<D> as Mac>::new_from_slice(key);
            let mut mac = mac.map_err(|_| Halt::malformed("an HMAC key"))?;
            for part in parts {
                mac.update(part);
            }
            Ok(mac.finalize().into_bytes().to_vec())
        },
    }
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
    Ok(bytes((algorithm(code)?.digest)(data)))
}

pub(crate) fn hmac(code: i64, key: &[u8], data: &[u8]) -> Result<Bytes, Halt> {
    (algorithm(code)?.hmac)(key, &[data]).map(bytes)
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
        block = (algorithm.hmac)(key, &[&block, info, &[number]])?;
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
    let fault = |why| Halt::Fault(Fault::new(format!("hash.pbkdf2_sha256: pbkdf2: {why}")));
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
    fn an_algorithm_without_a_crate_is_refused() {
        for code in 7..=12 {
            assert!(matches!(digest(code, b""), Err(Halt::Unsupported(_))));
            assert!(matches!(hmac(code, b"", b""), Err(Halt::Unsupported(_))));
        }
        assert!(matches!(digest(13, b""), Err(Halt::Malformed(_))));
        assert!(digest(6, b"").is_ok());
    }
}
