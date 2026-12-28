//! `std::cipher::host`: the authenticated ciphers and AES-CTR.
//!
//! Every function here is exact: the nonce is an argument, so the same
//! operands give Go's bytes. std checks each length before it calls, so a
//! wrong one is a broken invariant, and its `Err` is the text Go panics with.

use aes::{Aes128, Aes192, Aes256};
use aes_gcm::AesGcm;
use aes_gcm::aead::consts::U12;
use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, StreamCipher};
use chacha20poly1305::{ChaCha20Poly1305, XChaCha20Poly1305};
use hmac::{Hmac, Mac};
use sha2::{Sha256, Sha384, Sha512};

const AES_GCM: i64 = 0;
const CHACHA20_POLY1305: i64 = 1;
const XCHACHA20_POLY1305: i64 = 2;
const AES_CBC_HMAC: i64 = 3;

/// `host.seal`: `plaintext` encrypted under `key` with `nonce`, followed by
/// the tag, which also covers `associated`.
pub fn seal(
    engine: i64,
    key: &[u8],
    nonce: &[u8],
    plaintext: &[u8],
    associated: &[u8],
) -> Result<Vec<u8>, String> {
    run(engine, key, nonce, plaintext, associated, true)?
        .ok_or_else(|| "cipher: the message is too long".to_string())
}

/// `host.open`: the plaintext `sealed` was made from, or `None` when the tag
/// does not verify.
pub fn open(
    engine: i64,
    key: &[u8],
    nonce: &[u8],
    sealed: &[u8],
    associated: &[u8],
) -> Result<Option<Vec<u8>>, String> {
    run(engine, key, nonce, sealed, associated, false)
}

/// `host.aes_ctr`: `data` XORed with the AES-CTR keystream of `key` from the
/// 16-byte `counter` block, which counts as one big-endian number and wraps.
pub fn aes_ctr(key: &[u8], counter: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    match key.len() {
        16 => ctr_with::<ctr::Ctr128BE<Aes128>>(key, counter, data),
        24 => ctr_with::<ctr::Ctr128BE<Aes192>>(key, counter, data),
        32 => ctr_with::<ctr::Ctr128BE<Aes256>>(key, counter, data),
        n => Err(aes_key_size(n)),
    }
}

fn ctr_with<C: KeyIvInit + StreamCipher>(
    key: &[u8],
    counter: &[u8],
    data: &[u8],
) -> Result<Vec<u8>, String> {
    let mut stream = C::new_from_slices(key, counter)
        .map_err(|_| "cipher.NewCTR: IV length must equal block size".to_string())?;
    let mut out = data.to_vec();
    stream
        .try_apply_keystream(&mut out)
        .map_err(|_| "cipher: the data is too long".to_string())?;
    Ok(out)
}

fn aes_key_size(n: usize) -> String {
    format!("crypto/aes: invalid key size {n}")
}

/// Seals or opens `text` with the engine's cipher. The answer is `None` when
/// the cipher refuses the text, which for opening is a tag that is wrong.
fn run(
    engine: i64,
    key: &[u8],
    nonce: &[u8],
    text: &[u8],
    associated: &[u8],
    sealing: bool,
) -> Result<Option<Vec<u8>>, String> {
    let gcm_nonce = "crypto/cipher: incorrect nonce length given to GCM";
    let chacha_key = "chacha20poly1305: bad key length";
    let chacha_nonce = if sealing {
        "chacha20poly1305: bad nonce length passed to Seal"
    } else {
        "chacha20poly1305: bad nonce length passed to Open"
    };
    match (engine, key.len()) {
        (AES_GCM, 16) => {
            aead::<AesGcm<Aes128, U12>>(key, nonce, text, associated, sealing, "", gcm_nonce)
        }
        (AES_GCM, 24) => {
            aead::<AesGcm<Aes192, U12>>(key, nonce, text, associated, sealing, "", gcm_nonce)
        }
        (AES_GCM, 32) => {
            aead::<AesGcm<Aes256, U12>>(key, nonce, text, associated, sealing, "", gcm_nonce)
        }
        (AES_GCM, n) => Err(aes_key_size(n)),
        (CHACHA20_POLY1305, _) => aead::<ChaCha20Poly1305>(
            key,
            nonce,
            text,
            associated,
            sealing,
            chacha_key,
            chacha_nonce,
        ),
        (XCHACHA20_POLY1305, _) => aead::<XChaCha20Poly1305>(
            key,
            nonce,
            text,
            associated,
            sealing,
            chacha_key,
            chacha_nonce,
        ),
        (AES_CBC_HMAC, 32) => {
            cbc_hmac::<Aes128, Hmac<Sha256>>(key, nonce, text, associated, sealing)
        }
        (AES_CBC_HMAC, 48) => {
            cbc_hmac::<Aes192, Hmac<Sha384>>(key, nonce, text, associated, sealing)
        }
        (AES_CBC_HMAC, 64) => {
            cbc_hmac::<Aes256, Hmac<Sha512>>(key, nonce, text, associated, sealing)
        }
        (AES_CBC_HMAC, n) => Err(format!(
            "an AES-CBC-HMAC key is 32, 48 or 64 bytes, got {n}"
        )),
        _ => Err(format!("no cipher engine {engine}")),
    }
}

fn aead<A: Aead + KeyInit>(
    key: &[u8],
    nonce: &[u8],
    text: &[u8],
    associated: &[u8],
    sealing: bool,
    bad_key: &str,
    bad_nonce: &str,
) -> Result<Option<Vec<u8>>, String> {
    let cipher = A::new_from_slice(key).map_err(|_| bad_key.to_string())?;
    let nonce = Nonce::<A>::try_from(nonce).map_err(|_| bad_nonce.to_string())?;
    let payload = Payload {
        msg: text,
        aad: associated,
    };
    Ok(if sealing {
        cipher.encrypt(&nonce, payload).ok()
    } else {
        cipher.decrypt(&nonce, payload).ok()
    })
}

/// AES-CBC with HMAC-SHA-2 (RFC 7518 section 5.2). The key is the MAC key
/// followed by the encryption key, of equal length, and the tag is the HMAC
/// cut to half its size. Opening checks the tag before it decrypts.
fn cbc_hmac<B, M>(
    key: &[u8],
    iv: &[u8],
    text: &[u8],
    associated: &[u8],
    sealing: bool,
) -> Result<Option<Vec<u8>>, String>
where
    B: aes::cipher::BlockCipherEncrypt + aes::cipher::BlockCipherDecrypt + KeyInit,
    cbc::Encryptor<B>: KeyIvInit + BlockModeEncrypt,
    cbc::Decryptor<B>: KeyIvInit + BlockModeDecrypt,
    M: Mac + KeyInit,
{
    let half = key.len() / 2;
    let (mac_key, enc_key) = key.split_at(half);
    let mac = |ciphertext: &[u8]| -> Result<M, String> {
        let mut mac = <M as KeyInit>::new_from_slice(mac_key).map_err(|e| e.to_string())?;
        mac.update(associated);
        mac.update(iv);
        mac.update(ciphertext);
        mac.update(&(associated.len() as u64).wrapping_mul(8).to_be_bytes());
        Ok(mac)
    };
    if sealing {
        let mode = cbc::Encryptor::<B>::new_from_slices(enc_key, iv)
            .map_err(|_| "cipher.NewCBCEncrypter: IV length must equal block size".to_string())?;
        let mut out = mode.encrypt_padded_vec::<Pkcs7>(text);
        let tag = mac(&out)?.finalize().into_bytes();
        out.extend_from_slice(&tag[..half]);
        return Ok(Some(out));
    }
    let Some(split) = text.len().checked_sub(half) else {
        return Ok(None);
    };
    let (ciphertext, tag) = text.split_at(split);
    if mac(ciphertext)?.verify_truncated_left(tag).is_err() || ciphertext.is_empty() {
        return Ok(None);
    }
    if ciphertext.len() % 16 != 0 {
        return Ok(None);
    }
    let mode = cbc::Decryptor::<B>::new_from_slices(enc_key, iv)
        .map_err(|_| "cipher.NewCBCDecrypter: IV length must equal block size".to_string())?;
    Ok(mode.decrypt_padded_vec::<Pkcs7>(ciphertext).ok())
}
