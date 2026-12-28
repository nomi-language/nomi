//! `std::signatures::host`: Ed25519, ECDSA and RSA keys and signatures, and
//! RSA-OAEP.
//!
//! A key is DER here as it is in Go: a private key as PKCS #8 and a public
//! one as PKIX. The functions that take a key are given DER that
//! [`private_from_der`] or [`public_from_der`] answered, which
//! `std::signatures`'s opaque key types guarantee. An `Err` from one of them
//! is a trap in Go, with this text.
//!
//! The generators, ECDSA and PSS signing and `encrypt` are random and held by
//! round trip. The rest are exact, Ed25519 and PKCS #1 v1.5 signing
//! included.

use ecdsa::elliptic_curve::ops::Invert;
use ecdsa::elliptic_curve::sec1::{FromSec1Point, ModulusSize, ToSec1Point};
use ecdsa::elliptic_curve::subtle::CtOption;
use ecdsa::elliptic_curve::{AffinePoint, CurveArithmetic, FieldBytes, FieldBytesSize, Scalar};
use ecdsa::signature::hazmat::{PrehashVerifier, RandomizedPrehashSigner};
use ecdsa::DigestAlgorithm;
use ecdsa::EcdsaCurve;
use ed25519_dalek::{Signer, Verifier};
use nomi_num::Int;
use num_bigint::BigUint;
use p256::NistP256;
use p384::NistP384;
use p521::NistP521;
use rand_core::CryptoRng;
use rsa::traits::{PrivateKeyParts, PublicKeyParts};
use rsa::{BoxedUint, Oaep, Pkcs1v15Sign, Pss};
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::asn1::{self, strict};
use crate::key_exchange::{self, Curve};
use crate::keys::{self, PrivateKey, PublicKey};
use crate::pem;
use crate::rsa_key::{check_public, RsaKey};

/// The kinds of key, in the order `std::signatures`'s `kind_code` numbers
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyKind {
    Ed25519,
    EcdsaP256,
    EcdsaP384,
    EcdsaP521,
    Rsa,
}

impl KeyKind {
    const ALL: [KeyKind; 5] = [
        KeyKind::Ed25519,
        KeyKind::EcdsaP256,
        KeyKind::EcdsaP384,
        KeyKind::EcdsaP521,
        KeyKind::Rsa,
    ];

    /// The kind with this code.
    pub fn from_code(code: i64) -> Option<KeyKind> {
        KeyKind::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// The kind's code.
    pub fn code(self) -> i64 {
        self as i64
    }

    fn of(curve: Curve) -> Option<KeyKind> {
        match curve {
            Curve::X25519 => None,
            Curve::P256 => Some(KeyKind::EcdsaP256),
            Curve::P384 => Some(KeyKind::EcdsaP384),
            Curve::P521 => Some(KeyKind::EcdsaP521),
        }
    }

    fn curve(self) -> Option<Curve> {
        [Curve::P256, Curve::P384, Curve::P521]
            .into_iter()
            .find(|&curve| KeyKind::of(curve) == Some(self))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

/// Runs `$body` with `$Digest` naming the hash's type.
macro_rules! with_hash {
    ($hash:expr, $Digest:ident => $body:expr) => {
        match $hash {
            Hash::Sha256 => {
                type $Digest = Sha256;
                $body
            }
            Hash::Sha384 => {
                type $Digest = Sha384;
                $body
            }
            Hash::Sha512 => {
                type $Digest = Sha512;
                $body
            }
        }
    };
}

impl Hash {
    pub(crate) fn size(self) -> usize {
        with_hash!(self, D => D::output_size())
    }

    pub(crate) fn digest(self, message: &[u8]) -> Vec<u8> {
        with_hash!(self, D => D::digest(message).to_vec())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Form {
    /// Ed25519, over the message itself.
    Ed25519,
    /// ECDSA's r and s, each the size of the curve's order.
    Fixed(Hash),
    /// ECDSA's r and s in DER.
    Der(Hash),
    Pkcs1(Hash),
    /// PSS, with a salt of the hash's size.
    Pss(Hash),
}

/// A signature scheme: `std::signatures`'s `Scheme`.
#[derive(Clone, Copy)]
pub struct Scheme {
    name: &'static str,
    kind: KeyKind,
    form: Form,
}

const fn scheme(name: &'static str, kind: KeyKind, form: Form) -> Scheme {
    Scheme { name, kind, form }
}

pub(crate) const ECDSA_SHA256_DER: Scheme = scheme(
    "EcdsaSha256Der",
    KeyKind::EcdsaP256,
    Form::Der(Hash::Sha256),
);

const SCHEMES: [Scheme; 13] = [
    scheme("Ed25519", KeyKind::Ed25519, Form::Ed25519),
    scheme("EcdsaSha256", KeyKind::EcdsaP256, Form::Fixed(Hash::Sha256)),
    ECDSA_SHA256_DER,
    scheme("EcdsaSha384", KeyKind::EcdsaP384, Form::Fixed(Hash::Sha384)),
    scheme(
        "EcdsaSha384Der",
        KeyKind::EcdsaP384,
        Form::Der(Hash::Sha384),
    ),
    scheme("EcdsaSha512", KeyKind::EcdsaP521, Form::Fixed(Hash::Sha512)),
    scheme(
        "EcdsaSha512Der",
        KeyKind::EcdsaP521,
        Form::Der(Hash::Sha512),
    ),
    scheme("RsaPkcs1Sha256", KeyKind::Rsa, Form::Pkcs1(Hash::Sha256)),
    scheme("RsaPkcs1Sha384", KeyKind::Rsa, Form::Pkcs1(Hash::Sha384)),
    scheme("RsaPkcs1Sha512", KeyKind::Rsa, Form::Pkcs1(Hash::Sha512)),
    scheme("RsaPssSha256", KeyKind::Rsa, Form::Pss(Hash::Sha256)),
    scheme("RsaPssSha384", KeyKind::Rsa, Form::Pss(Hash::Sha384)),
    scheme("RsaPssSha512", KeyKind::Rsa, Form::Pss(Hash::Sha512)),
];

impl Scheme {
    /// The scheme with the code `std::signatures`'s `scheme_code` answers.
    pub fn from_code(code: i64) -> Result<Scheme, String> {
        row(&SCHEMES, code).ok_or_else(|| format!("signatures: no scheme has code {code}"))
    }
}

/// An encryption: `std::signatures`'s `Encryption`, RSA-OAEP with one hash
/// for its digest and its mask.
#[derive(Clone, Copy)]
pub struct Encryption {
    name: &'static str,
    hash: Hash,
}

const ENCRYPTIONS: [Encryption; 3] = [
    Encryption {
        name: "RsaOaepSha256",
        hash: Hash::Sha256,
    },
    Encryption {
        name: "RsaOaepSha384",
        hash: Hash::Sha384,
    },
    Encryption {
        name: "RsaOaepSha512",
        hash: Hash::Sha512,
    },
];

impl Encryption {
    /// The encryption with the code `encryption_code` answers.
    pub fn from_code(code: i64) -> Result<Encryption, String> {
        row(&ENCRYPTIONS, code).ok_or_else(|| format!("signatures: no encryption has code {code}"))
    }
}

fn row<T: Copy>(table: &[T], code: i64) -> Option<T> {
    table.get(usize::try_from(code).ok()?).copied()
}

/// `host.scheme_name`: the name of a scheme's variant.
pub fn scheme_name(scheme: Scheme) -> &'static str {
    scheme.name
}

/// `host.scheme_kind`: the kind of key a scheme signs with.
pub fn scheme_kind(scheme: Scheme) -> KeyKind {
    scheme.kind
}

/// `host.generate_ed25519`: a new Ed25519 private key.
pub fn generate_ed25519(random: &mut dyn CryptoRng) -> Result<Vec<u8>, String> {
    let mut seed = [0; 32];
    random.fill_bytes(&mut seed);
    PrivateKey::Ed25519(seed).to_der()
}

/// `host.generate_ecdsa`: a new ECDSA private key of `kind`.
pub fn generate_ecdsa(kind: KeyKind, random: &mut dyn CryptoRng) -> Result<Vec<u8>, String> {
    let curve = kind
        .curve()
        .ok_or_else(|| format!("signatures: kind {} is not ECDSA", kind.code()))?;
    let scalar = key_exchange::generate(curve, random);
    PrivateKey::Ecdsa { curve, scalar }.to_der()
}

/// `host.generate_rsa`: a new RSA private key of `bits` bits, or why there is
/// none. The refusal is the function's own `Err`, not a trap.
pub fn generate_rsa(bits: &Int, random: &mut dyn CryptoRng) -> Result<Vec<u8>, String> {
    let size = usize::try_from(bits.saturated())
        .ok()
        .filter(|size| (2048..=8192).contains(size))
        .ok_or_else(|| format!("an RSA key has 2048 to 8192 bits, got {bits}"))?;
    let key = rsa::PrivateKey::new(random, size).map_err(|refusal| refusal.to_string())?;
    let number = |number: &BoxedUint| BigUint::from_bytes_be(&number.to_be_bytes());
    let primes = key
        .primes()
        .iter()
        .map(|prime| number(prime.as_ref()))
        .collect();
    let key = RsaKey::new(
        number(key.n().as_ref()),
        65537,
        number(key.d()),
        primes,
        None,
    )?;
    PrivateKey::Rsa(Box::new(key)).to_der()
}

/// `host.private_from_der`: a private key in PKCS #8, PKCS #1 or SEC 1, as
/// PKCS #8.
pub fn private_from_der(der: &[u8]) -> Result<Vec<u8>, String> {
    keys::private_from_pkcs8(der)
        .or_else(|_| keys::private_from_pkcs1(der))
        .or_else(|_| keys::private_from_sec1(None, der))
        .map_err(|_| "not a PKCS #8, PKCS #1 or SEC 1 private key")?
        .to_der()
}

/// `host.private_from_pem`: the first private key in `text`, as PKCS #8.
pub fn private_from_pem(text: &str) -> Result<Vec<u8>, String> {
    let mut rest = text.as_bytes();
    while let Some((block, after)) = pem::decode(rest) {
        if block.encrypted || block.kind == b"ENCRYPTED PRIVATE KEY" {
            return Err("the private key is encrypted; decrypt it first \
                        (openssl pkey -in key.pem -out plain.pem)"
                .into());
        }
        let key = match &block.kind[..] {
            b"PRIVATE KEY" => keys::private_from_pkcs8(&block.bytes),
            b"RSA PRIVATE KEY" => keys::private_from_pkcs1(&block.bytes),
            b"EC PRIVATE KEY" => keys::private_from_sec1(None, &block.bytes),
            _ => {
                rest = after;
                continue;
            }
        };
        return key?.to_der();
    }
    Err("no private key PEM block".into())
}

/// `host.private_to_pem`: a private key in a `PRIVATE KEY` block.
pub fn private_to_pem(der: &[u8]) -> String {
    pem::encode("PRIVATE KEY", der)
}

/// `host.private_kind`: a private key's kind.
pub fn private_kind(der: &[u8]) -> Result<KeyKind, String> {
    kind_of_private(&private(der)?)
}

/// `host.public_of`: the public key of a private key.
pub fn public_of(der: &[u8]) -> Result<Vec<u8>, String> {
    private(der)?.public()?.to_der()
}

/// `host.public_from_der`: a public key in PKIX or PKCS #1, as PKIX.
pub fn public_from_der(der: &[u8]) -> Result<Vec<u8>, String> {
    keys::public_from_pkix(der)
        .or_else(|_| keys::public_from_pkcs1(der))
        .map_err(|_| "not a PKIX or PKCS #1 public key")?
        .to_der()
}

/// `host.public_from_pem`: the first public key in `text`, as PKIX.
pub fn public_from_pem(text: &str) -> Result<Vec<u8>, String> {
    let mut rest = text.as_bytes();
    while let Some((block, after)) = pem::decode(rest) {
        let key = match &block.kind[..] {
            b"PUBLIC KEY" => keys::public_from_pkix(&block.bytes),
            b"RSA PUBLIC KEY" => keys::public_from_pkcs1(&block.bytes),
            _ => {
                rest = after;
                continue;
            }
        };
        return key?.to_der();
    }
    Err("no public key PEM block".into())
}

/// `host.public_to_pem`: a public key in a `PUBLIC KEY` block.
pub fn public_to_pem(der: &[u8]) -> String {
    pem::encode("PUBLIC KEY", der)
}

/// `host.public_kind`: a public key's kind.
pub fn public_kind(der: &[u8]) -> Result<KeyKind, String> {
    kind_of_public(&public(der)?)
}

/// `host.ed25519_from_seed`: the Ed25519 private key with this seed. The
/// refusal is the function's own `Err`.
pub fn ed25519_from_seed(seed: &[u8]) -> Result<Vec<u8>, String> {
    let seed = seed
        .try_into()
        .map_err(|_| format!("an Ed25519 seed is 32 bytes, got {}", seed.len()))?;
    PrivateKey::Ed25519(seed).to_der()
}

/// `host.ed25519_seed`: an Ed25519 private key's seed.
pub fn ed25519_seed(der: &[u8]) -> Result<Vec<u8>, String> {
    match private(der)? {
        PrivateKey::Ed25519(seed) => Ok(seed.to_vec()),
        _ => Err("signatures: not an Ed25519 private key".into()),
    }
}

/// `host.ed25519_public_from_bytes`: the Ed25519 public key with this
/// encoding, which may name no point. The refusal is the function's own
/// `Err`.
pub fn ed25519_public_from_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    let raw = raw
        .try_into()
        .map_err(|_| format!("an Ed25519 public key is 32 bytes, got {}", raw.len()))?;
    PublicKey::Ed25519(raw).to_der()
}

/// `host.ed25519_public_bytes`: an Ed25519 public key's encoding.
pub fn ed25519_public_bytes(der: &[u8]) -> Result<Vec<u8>, String> {
    match public(der)? {
        PublicKey::Ed25519(raw) => Ok(raw.to_vec()),
        _ => Err("signatures: not an Ed25519 public key".into()),
    }
}

fn private(der: &[u8]) -> Result<PrivateKey, String> {
    keys::private_from_pkcs8(der)
        .map_err(|refusal| format!("signatures: a private key does not parse: {refusal}"))
}

fn public(der: &[u8]) -> Result<PublicKey, String> {
    keys::public_from_pkix(der)
        .map_err(|refusal| format!("signatures: a public key does not parse: {refusal}"))
}

const NOT_A_CURVE: &str = "signatures: X25519 is not an ECDSA curve";

pub(crate) fn kind_of_private(key: &PrivateKey) -> Result<KeyKind, String> {
    match key {
        PrivateKey::Ed25519(_) => Ok(KeyKind::Ed25519),
        PrivateKey::Ecdsa { curve, .. } => KeyKind::of(*curve).ok_or_else(|| NOT_A_CURVE.into()),
        PrivateKey::Rsa(_) => Ok(KeyKind::Rsa),
        PrivateKey::Unsupported(other) => Err(other.private()),
    }
}

pub(crate) fn kind_of_public(key: &PublicKey) -> Result<KeyKind, String> {
    match key {
        PublicKey::Ed25519(_) => Ok(KeyKind::Ed25519),
        PublicKey::Ecdsa { curve, .. } => KeyKind::of(*curve).ok_or_else(|| NOT_A_CURVE.into()),
        PublicKey::Rsa { .. } => Ok(KeyKind::Rsa),
        PublicKey::Unsupported(other) => Err(other.public()),
    }
}

/// `host.sign`: `message` signed with `scheme`. `random` is the salt of a PSS
/// signature and the nonce of an ECDSA one, and blinds every use of an RSA
/// key.
pub fn sign(
    der: &[u8],
    scheme: Scheme,
    message: &[u8],
    random: &mut dyn CryptoRng,
) -> Result<Vec<u8>, String> {
    let key = private(der)?;
    let kind = kind_of_private(&key)?;
    if kind != scheme.kind {
        return Err(format!(
            "signatures: {} does not sign with a {kind:?} key",
            scheme.name
        ));
    }
    let signed = match (&key, scheme.form) {
        (PrivateKey::Ed25519(seed), Form::Ed25519) => {
            let key = ed25519_dalek::SigningKey::from_bytes(seed);
            Ok(key.sign(message).to_bytes().to_vec())
        }
        (PrivateKey::Ecdsa { curve, scalar }, Form::Fixed(hash)) => {
            sign_ecdsa(*curve, scalar, &hash.digest(message), random)
        }
        (PrivateKey::Ecdsa { curve, scalar }, Form::Der(hash)) => {
            sign_ecdsa(*curve, scalar, &hash.digest(message), random).map(|fixed| {
                let (r, s) = fixed.split_at(fixed.len() / 2);
                let number = |bytes| asn1::write_natural(&BigUint::from_bytes_be(bytes));
                asn1::write_sequence(&[number(r), number(s)])
            })
        }
        (PrivateKey::Rsa(key), Form::Pkcs1(hash)) => private_rsa(key).and_then(|key| {
            let digest = hash.digest(message);
            let padding = with_hash!(hash, D => Pkcs1v15Sign::new::<D>());
            key.sign_with_rng(random, padding, &digest)
                .map_err(|_| RSA_DECRYPTION.into())
        }),
        (PrivateKey::Rsa(key), Form::Pss(hash)) => sign_pss(key, hash, message, random),
        // The kinds agree, so there is no other.
        _ => Err(NOT_A_CURVE.into()),
    };
    signed.map_err(|refusal| format!("signatures: signing: {refusal}"))
}

/// `host.valid?`: whether `signature` is `message`'s. One of the wrong shape,
/// or a scheme of another kind than the key's, is not.
pub fn is_valid(
    der: &[u8],
    scheme: Scheme,
    message: &[u8],
    signature: &[u8],
) -> Result<bool, String> {
    let key = public(der)?;
    Ok(kind_of_public(&key)? == scheme.kind
        && verify(&key, scheme.form, false, message, signature).is_ok())
}

/// Checks a signature of a form its key makes. A PSS one has a salt of the
/// hash's size when `exact`, and of any size otherwise. The refusal is what
/// Go's `crypto/x509` says of a certificate's signature.
pub(crate) fn verify(
    key: &PublicKey,
    form: Form,
    exact: bool,
    message: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let (valid, refusal) = match (key, form) {
        (PublicKey::Ed25519(raw), Form::Ed25519) => (
            verify_ed25519(raw, message, signature),
            "x509: Ed25519 verification failure",
        ),
        (PublicKey::Ecdsa { curve, point }, Form::Fixed(hash) | Form::Der(hash)) => {
            let fixed = match form {
                Form::Der(_) => fixed_from_der(signature, point.len() / 2),
                _ => Some(signature.to_vec()),
            };
            let digest = hash.digest(message);
            (
                fixed.and_then(|fixed| verify_ecdsa(*curve, point, &digest, &fixed)),
                "x509: ECDSA verification failure",
            )
        }
        (PublicKey::Rsa { n, e }, Form::Pkcs1(hash) | Form::Pss(hash)) => {
            let (key, digest) = (public_rsa(n, *e)?, hash.digest(message));
            let valid = with_hash!(hash, D => match form {
                Form::Pss(_) => key.verify(
                    // A salt of no given length has the one the padding tells.
                    Pss::<D> {
                        blinded: false,
                        digest: D::new(),
                        salt_len: exact.then(|| hash.size()),
                    },
                    &digest,
                    signature,
                ),
                _ => key.verify(Pkcs1v15Sign::new::<D>(), &digest, signature),
            });
            (valid.ok(), "crypto/rsa: verification error")
        }
        _ => (
            None,
            "x509: cannot verify signature: algorithm unimplemented",
        ),
    };
    valid.ok_or_else(|| refusal.into())
}

/// `host.encrypt`: `plaintext` encrypted to an RSA public key with `label`
/// bound to it. The inner `Err` is the function's own, a text too long for
/// the key.
pub fn encrypt(
    der: &[u8],
    encryption: Encryption,
    plaintext: &[u8],
    label: &[u8],
    random: &mut dyn CryptoRng,
) -> Result<Result<Vec<u8>, String>, String> {
    let PublicKey::Rsa { n, e } = public(der)? else {
        return Err("signatures: not an RSA public key".into());
    };
    let size = n.bits().div_ceil(8) as i64;
    let most = size - 2 * encryption.hash.size() as i64 - 2;
    if plaintext.len() as i64 > most {
        return Ok(Err(format!(
            "RSA-OAEP with this key and {} encrypts at most {} bytes, got {}",
            encryption.name,
            most.max(0),
            plaintext.len()
        )));
    }
    let trap = |refusal: String| format!("signatures: encrypting: {refusal}");
    let key = public_rsa(&n, e).map_err(trap)?;
    with_hash!(encryption.hash, D => {
        key.encrypt(random, Oaep::<D>::new_with_label(label), plaintext)
    })
    .map(Ok)
    .map_err(|refusal| trap(refusal.to_string()))
}

/// `host.decrypt`: the plaintext `ciphertext` holds under an RSA private key,
/// or `None`, which is all it says of any failure. `random` blinds the use of
/// the key.
pub fn decrypt(
    der: &[u8],
    encryption: Encryption,
    ciphertext: &[u8],
    label: &[u8],
    random: &mut dyn CryptoRng,
) -> Result<Option<Vec<u8>>, String> {
    let PrivateKey::Rsa(key) = private(der)? else {
        return Err("signatures: not an RSA private key".into());
    };
    let size = key.n.bits().div_ceil(8) as usize;
    if ciphertext.len() > size || size < 2 * encryption.hash.size() + 2 {
        return Ok(None);
    }
    let Ok(key) = private_rsa(&key) else {
        return Ok(None);
    };
    // One without its leading zeros is read as if it had them.
    let mut padded = vec![0; size - ciphertext.len()];
    padded.extend_from_slice(ciphertext);
    Ok(with_hash!(encryption.hash, D => {
        key.decrypt_blinded(random, Oaep::<D>::new_with_label(label), &padded)
    })
    .ok())
}

const RSA_DECRYPTION: &str = "crypto/rsa: decryption error";

/// Go refuses to use a key under 1024 bits, though it reads one.
fn check_size(n: &BigUint) -> Result<(), String> {
    if n.bits() < 1024 {
        return Err(format!(
            "crypto/rsa: {}-bit keys are insecure \
             (see https://go.dev/pkg/crypto/rsa#hdr-Minimum_key_size)",
            n.bits()
        ));
    }
    Ok(())
}

fn boxed(number: &BigUint) -> BoxedUint {
    BoxedUint::from_be_slice_vartime(&number.to_bytes_be())
}

fn public_rsa(n: &BigUint, e: i64) -> Result<rsa::PublicKey, String> {
    check_size(n)?;
    check_public(n, e)?;
    let e = BoxedUint::from(e.unsigned_abs());
    rsa::PublicKey::new_with_size_limits(boxed(n), e, 1024..=usize::MAX)
        .map_err(|refusal| refusal.to_string())
}

fn private_rsa(key: &RsaKey) -> Result<rsa::PrivateKey, String> {
    check_size(&key.n)?;
    let numbers = |build: fn(_, _, _, _) -> _| -> rsa::Result<rsa::PrivateKey> {
        build(
            boxed(&key.n),
            BoxedUint::from(key.e.unsigned_abs()),
            boxed(&key.d),
            key.primes.iter().map(boxed).collect::<Vec<_>>(),
        )
    };
    let half = key.n.bits().div_ceil(2);
    if key.primes.iter().all(|prime| prime.bits() <= half) {
        numbers(rsa::PrivateKey::from_components)
    } else {
        numbers(rsa::PrivateKey::from_components_with_wide_primes)
    }
    // Go reads a key of many primes without checking that they make the
    // modulus, and finds out when it uses the key.
    .map_err(|_| RSA_DECRYPTION.into())
}

fn sign_pss(
    key: &RsaKey,
    hash: Hash,
    message: &[u8],
    random: &mut dyn CryptoRng,
) -> Result<Vec<u8>, String> {
    let signing = private_rsa(key)?;
    let encoded = (key.n.bits() - 1).div_ceil(8) as usize;
    if encoded < 2 * hash.size() + 2 {
        return Err("crypto/rsa: message too long for RSA key size".into());
    }
    let digest = hash.digest(message);
    with_hash!(hash, D => signing.sign_with_rng(random, Pss::<D>::new(), &digest))
        .map_err(|_| RSA_DECRYPTION.into())
}

fn verify_ed25519(key: &[u8; 32], message: &[u8], signature: &[u8]) -> Option<()> {
    let signature = ed25519_dalek::Signature::from_slice(signature).ok()?;
    let key = ed25519_dalek::VerifyingKey::from_bytes(key).ok()?;
    key.verify(message, &signature).ok()
}

/// Runs `$function::<C>` for the curve, or answers `$none` for X25519.
macro_rules! on_curve {
    ($curve:expr, $function:ident($($argument:expr),*), $none:expr) => {
        match $curve {
            Curve::X25519 => $none,
            Curve::P256 => $function::<NistP256>($($argument),*),
            Curve::P384 => $function::<NistP384>($($argument),*),
            Curve::P521 => $function::<NistP521>($($argument),*),
        }
    };
}

/// r and s, each the size of the curve's order.
fn sign_ecdsa(
    curve: Curve,
    scalar: &[u8],
    digest: &[u8],
    random: &mut dyn CryptoRng,
) -> Result<Vec<u8>, String> {
    on_curve!(
        curve,
        sign_on(scalar, digest, random),
        Err(NOT_A_CURVE.into())
    )
}

fn sign_on<C>(scalar: &[u8], digest: &[u8], random: &mut dyn CryptoRng) -> Result<Vec<u8>, String>
where
    C: EcdsaCurve + CurveArithmetic + DigestAlgorithm,
    Scalar<C>: Invert<Output = CtOption<Scalar<C>>>,
{
    let key = ecdsa::SigningKey::<C>::from(key_exchange::secret::<C>(scalar)?);
    let signature: ecdsa::Signature<C> = key
        .sign_prehash_with_rng(random, digest)
        .map_err(|refusal| refusal.to_string())?;
    let (r, s) = signature.split_bytes();
    Ok([r.to_vec(), s.to_vec()].concat())
}

fn verify_ecdsa(curve: Curve, point: &[u8], digest: &[u8], fixed: &[u8]) -> Option<()> {
    on_curve!(curve, verify_on(point, digest, fixed), None)
}

fn verify_on<C>(point: &[u8], digest: &[u8], fixed: &[u8]) -> Option<()>
where
    C: EcdsaCurve + CurveArithmetic,
    FieldBytesSize<C>: ModulusSize,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
{
    let size = point.len() / 2;
    if fixed.len() != 2 * size {
        return None;
    }
    let half = |bytes: &[u8]| -> Option<FieldBytes<C>> { bytes.try_into().ok() };
    let (r, s) = fixed.split_at(size);
    let signature = ecdsa::Signature::<C>::from_scalars(half(r)?, half(s)?).ok()?;
    let key = ecdsa::VerifyingKey::<C>::from(key_exchange::public::<C>(point).ok()?);
    key.verify_prehash(digest, &signature).ok()
}

/// A DER signature's r and s, each `size` bytes.
fn fixed_from_der(mut der: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut fields = strict::element(&mut der, asn1::SEQUENCE)?;
    let r = strict::natural(&mut fields)?;
    let s = strict::natural(&mut fields)?;
    if !der.is_empty() || !fields.is_empty() {
        return None;
    }
    let mut fixed = vec![0; 2 * size];
    for (half, number) in fixed.chunks_mut(size).zip([r, s]) {
        let at = size.checked_sub(number.len())?;
        half[at..].copy_from_slice(number);
    }
    Some(fixed)
}
