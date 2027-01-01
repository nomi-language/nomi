//! Cryptography and compression: the host functions of `std::signatures`,
//! `std::cipher`, `std::key_exchange`, `std::passwords` and `std::compress`,
//! and the certificates that `std::tls` is given. `nomi-host` gives them to a
//! program.
//!
//! There is one function here for each host function, named after it, over
//! bytes, text and small enums. [`x509`] is apart: it holds a certificate, which
//! TLS asks for more of than a program does. Nothing here knows the engine, reads the
//! clock, or does any input or output. A function that needs random numbers
//! takes a [`rand_core::CryptoRng`], and the caller supplies the operating
//! system's.
//!
//! # What an `Err` is
//!
//! An `Err` is the function's own refusal where the host function answers a
//! `Result`, and otherwise the text of a fault. `encrypt` can do both, so
//! it answers one inside the other. std checks its operands before it calls,
//! so the second kind says that an invariant is broken.
//!
//! # Exact, or held by round trip
//!
//! Most functions are exact: the same operands give the same answer, refusals
//! and their texts included. Some are random, and one depends on the
//! compressor. Any reader of the format reads what these make, and these read
//! what another writer makes:
//!
//! - `signatures`: `generate_ed25519`, `generate_ecdsa`, `generate_rsa`,
//!   `encrypt`, and `sign` with an ECDSA or PSS scheme. `sign` with Ed25519 or
//!   PKCS #1 v1.5 is exact.
//! - `key_exchange`: `generate`.
//! - `passwords`: `bcrypt_hash`, whose salt is random.
//! - `compress`: `encode` and [`compress::Encoder`]. The headers and the
//!   checksums are exact. The compressed data between them differs, and so
//!   does its length.
//!
//! Their refusals are exact too.
//!
//! # What is not checked
//!
//! An RSA key of three or more primes is read without a check that they
//! multiply to its modulus. When they do not, signing reports a decryption
//! error and decrypting answers nothing. No program makes such a key by
//! accident.
//!
//! A public key that is no point on its curve is a fault of `shared_secret`.
//! std checks a key before it is used.
//!
//! [`x509`] says what of a certificate it does not look at.
//!
//! # How it is checked
//!
//! `tests/cases.rs` holds every function to the committed cases, and
//! `tests/certificates.rs` holds [`x509`] to the certificates beside it.

mod argon2id;
mod asn1;
pub mod base64;
pub mod cipher;
pub mod compress;
mod inflate;
pub mod key_exchange;
mod keys;
pub mod passwords;
mod pem;
mod rsa_key;
pub mod signatures;
pub mod x509;

pub use rand_core;

/// The SHA-256 of `octets`.
pub fn sha256(octets: &[u8]) -> Vec<u8> {
    signatures::Hash::Sha256.digest(octets)
}
