//! `std::passwords::host`: Argon2id, scrypt and bcrypt.
//!
//! `bcrypt_hash` draws its salt and is held by round trip. The rest are
//! exact, the error texts with them.

use crate::{argon2id as argon2, base64};
use blowfish::Blowfish;
use nomi_text::quote::quote;
use rand_core::CryptoRng;

/// `host.argon2id`: Argon2id version 19 of `password` and `salt`. std checks
/// the parameters, so an `Err` is a broken invariant.
pub fn argon2id(
    password: &[u8],
    salt: &[u8],
    passes: u32,
    memory_kib: u32,
    lanes: u32,
    length: u32,
) -> Result<Vec<u8>, String> {
    argon2::derive(password, salt, passes, memory_kib, lanes as u8, length)
}

/// `host.scrypt`: scrypt of `password` and `salt` with N = 2^`log_cost`, or
/// why the parameters cannot derive a key.
pub fn scrypt(
    password: &[u8],
    salt: &[u8],
    log_cost: u32,
    block_size: u32,
    parallelism: u32,
    length: u32,
) -> Result<Vec<u8>, String> {
    let (r, p) = (u64::from(block_size), u64::from(parallelism));
    let most = i64::MAX as u64;
    if !(1..=62).contains(&log_cost) {
        return Err("scrypt: N must be > 1 and a power of 2".to_string());
    }
    if r == 0 || p == 0 {
        return Err("scrypt: parameters must be > 0".to_string());
    }
    let too_large = || "scrypt: parameters are too large".to_string();
    if r * p >= 1 << 30 || 1 << log_cost > most / 128 / r {
        return Err(too_large());
    }
    let mut out = vec![0; length as usize];
    if !out.is_empty() {
        let params = scrypt::Params::new(log_cost as u8, block_size, parallelism)
            .map_err(|_| too_large())?;
        scrypt::scrypt(password, salt, &params, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

const MIN_COST: i64 = 4;
const MAX_COST: i64 = 31;
const DEFAULT_COST: i64 = 10;

/// The lengths of a stored hash's salt and hash, and of the shortest one Go
/// reads.
const SALT_TEXT: usize = 22;
const HASH_TEXT: usize = 31;
const SHORTEST: usize = 59;

const ALPHABET: &[u8; 64] = b"./ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// `host.bcrypt_hash`: `password` hashed at `cost` with a salt drawn from
/// `random`, as `$2a$<cost>$<salt><hash>`.
pub fn bcrypt_hash(
    password: &[u8],
    cost: u32,
    random: &mut dyn CryptoRng,
) -> Result<String, String> {
    if password.len() > 72 {
        return Err("bcrypt: password length exceeds 72 bytes".to_string());
    }
    let cost = match i64::from(cost) {
        cost if cost < MIN_COST => DEFAULT_COST,
        cost => checked_cost(cost)?,
    };
    let mut salt = [0u8; 16];
    random.fill_bytes(&mut salt);
    let salt = base64::encode(ALPHABET, &salt, false);
    let hash = bcrypt(password, cost, salt.as_bytes())?;
    Ok(format!("$2a${cost:02}${salt}{hash}"))
}

/// `host.bcrypt_verify`: whether `password` is the one `stored` was made
/// from, or why `stored` is not a bcrypt hash.
pub fn bcrypt_verify(password: &[u8], stored: &str) -> Result<bool, String> {
    let stored = Stored::parse(stored.as_bytes())?;
    let hash = bcrypt(password, stored.cost, stored.salt)?;
    // Go compares what a stored hash has room for, so bytes past it do not
    // count.
    let Some(kept) = stored.hash.get(..HASH_TEXT) else {
        return Ok(false);
    };
    let differing = kept
        .iter()
        .zip(hash.as_bytes())
        .fold(0, |bits, (a, b)| bits | (a ^ b));
    Ok(std::hint::black_box(differing) == 0)
}

/// `host.bcrypt_cost`: the cost `stored` was made at, or `None` when it is
/// not a bcrypt hash.
pub fn bcrypt_cost(stored: &str) -> Option<i64> {
    Stored::parse(stored.as_bytes())
        .ok()
        .map(|stored| stored.cost)
}

struct Stored<'a> {
    cost: i64,
    salt: &'a [u8],
    hash: &'a [u8],
}

impl Stored<'_> {
    fn parse(text: &[u8]) -> Result<Stored<'_>, String> {
        if text.len() < SHORTEST {
            return Err(
                "crypto/bcrypt: hashedSecret too short to be a bcrypted password".to_string(),
            );
        }
        if text[0] != b'$' {
            return Err(format!(
                "crypto/bcrypt: bcrypt hashes must start with '$', but hashedSecret started with '{}'",
                char::from(text[0])
            ));
        }
        if text[1] > b'2' {
            return Err(format!(
                "crypto/bcrypt: bcrypt algorithm version '{}' requested is newer than current version '2'",
                char::from(text[1])
            ));
        }
        let rest = &text[if text[2] == b'$' { 3 } else { 4 }..];
        let cost = checked_cost(two_digits(&rest[..2])?)?;
        let (salt, hash) = rest[3..].split_at(SALT_TEXT);
        Ok(Stored { cost, salt, hash })
    }
}

/// Two bytes as `strconv.Atoi` reads them, a sign and a digit too.
fn two_digits(text: &[u8]) -> Result<i64, String> {
    let digit = |byte: u8| byte.is_ascii_digit().then(|| i64::from(byte - b'0'));
    let number = match (text[0], digit(text[0]), digit(text[1])) {
        (_, Some(tens), Some(ones)) => Some(tens * 10 + ones),
        (b'+', _, Some(ones)) => Some(ones),
        (b'-', _, Some(ones)) => Some(-ones),
        _ => None,
    };
    number.ok_or_else(|| format!("strconv.Atoi: parsing {}: invalid syntax", quote(text)))
}

fn checked_cost(cost: i64) -> Result<i64, String> {
    if (MIN_COST..=MAX_COST).contains(&cost) {
        return Ok(cost);
    }
    Err(format!(
        "crypto/bcrypt: cost {cost} is outside allowed inclusive range {MIN_COST}..{MAX_COST}"
    ))
}

/// bcrypt's hash of `password` with a salt in bcrypt's base64. The key is the
/// password and a NUL, and 23 of the 24 bytes made are kept.
fn bcrypt(password: &[u8], cost: i64, salt: &[u8]) -> Result<String, String> {
    let padded = [salt, b"=="].concat();
    let salt = base64::decode(ALPHABET, &padded)
        .map_err(|at| format!("illegal base64 data at input byte {at}"))?;
    let key = [password, &[0]].concat();
    let mut state = Blowfish::bc_init_state();
    state.salted_expand_key(&salt, &key);
    for _ in 0..1u64 << cost {
        state.bc_expand_key(&key);
        state.bc_expand_key(&salt);
    }
    let mut out = Vec::with_capacity(24);
    for pair in b"OrpheanBeholderScryDoubt".chunks_exact(8) {
        let word =
            |at: usize| u32::from_be_bytes([pair[at], pair[at + 1], pair[at + 2], pair[at + 3]]);
        let mut words = [word(0), word(4)];
        for _ in 0..64 {
            words = state.bc_encrypt(words);
        }
        out.extend(words.iter().flat_map(|word| word.to_be_bytes()));
    }
    Ok(base64::encode(ALPHABET, &out[..23], false))
}
