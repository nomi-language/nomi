//! `std::key_exchange::host`: Diffie-Hellman over X25519, P-256, P-384 and
//! P-521.
//!
//! `generate` is random and held by round trip. The rest are exact.

use p256::elliptic_curve::{
    group::Curve as _,
    point::AffineCoordinates,
    sec1::{FromSec1Point, ModulusSize, ToSec1Point},
    AffinePoint, CurveArithmetic, FieldBytesSize, Generate, PublicKey, SecretKey,
};
use rand_core::CryptoRng;

/// A curve as `std::key_exchange`'s `curve_number` numbers it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Curve {
    X25519,
    P256,
    P384,
    P521,
}

impl Curve {
    /// The curve `number` stands for.
    pub fn from_number(number: i64) -> Result<Curve, String> {
        match number {
            0 => Ok(Curve::X25519),
            1 => Ok(Curve::P256),
            2 => Ok(Curve::P384),
            3 => Ok(Curve::P521),
            _ => Err(format!("no curve {number}")),
        }
    }
}

const BAD_PRIVATE: &str = "crypto/ecdh: invalid private key";
const BAD_PUBLIC: &str = "crypto/ecdh: invalid public key";

/// `host.generate`: a new private key drawn from `random`, as its scalar.
pub fn generate(curve: Curve, random: &mut dyn CryptoRng) -> Vec<u8> {
    match curve {
        Curve::X25519 => {
            let mut key = [0u8; 32];
            random.fill_bytes(&mut key);
            key.to_vec()
        }
        Curve::P256 => SecretKey::<p256::NistP256>::generate_from_rng(random)
            .to_bytes()
            .to_vec(),
        Curve::P384 => SecretKey::<p384::NistP384>::generate_from_rng(random)
            .to_bytes()
            .to_vec(),
        Curve::P521 => SecretKey::<p521::NistP521>::generate_from_rng(random)
            .to_bytes()
            .to_vec(),
    }
}

/// `host.private_is_valid?`: any 32 bytes are an X25519 key; a NIST curve's
/// is its order's length, not zero and below the order.
pub fn private_is_valid(curve: Curve, data: &[u8]) -> bool {
    public_of(curve, data).is_ok()
}

/// `host.public_is_valid?`: any 32 bytes are an X25519 key; a NIST curve's is
/// an uncompressed SEC 1 point on the curve.
pub fn public_is_valid(curve: Curve, data: &[u8]) -> bool {
    match curve {
        Curve::X25519 => data.len() == 32,
        Curve::P256 => public::<p256::NistP256>(data).is_ok(),
        Curve::P384 => public::<p384::NistP384>(data).is_ok(),
        Curve::P521 => public::<p521::NistP521>(data).is_ok(),
    }
}

/// `host.public_of`: the public key of a private key `private_is_valid`
/// accepts.
pub fn public_of(curve: Curve, private: &[u8]) -> Result<Vec<u8>, String> {
    match curve {
        Curve::X25519 => {
            let key = x25519(private, "crypto/ecdh: invalid private key size")?;
            Ok(x25519_dalek::x25519(key, x25519_dalek::X25519_BASEPOINT_BYTES).to_vec())
        }
        Curve::P256 => nist_public_of::<p256::NistP256>(private),
        Curve::P384 => nist_public_of::<p384::NistP384>(private),
        Curve::P521 => nist_public_of::<p521::NistP521>(private),
    }
}

/// `host.shared_secret`: the secret of a private and a public key, or `None`
/// for an X25519 public key of low order, whose secret would be all zeros.
pub fn shared_secret(
    curve: Curve,
    private: &[u8],
    public: &[u8],
) -> Result<Option<Vec<u8>>, String> {
    match curve {
        Curve::X25519 => {
            let theirs = x25519(public, BAD_PUBLIC)?;
            let ours = x25519(private, "crypto/ecdh: invalid private key size")?;
            let secret = x25519_dalek::x25519(ours, theirs);
            Ok((secret != [0u8; 32]).then(|| secret.to_vec()))
        }
        Curve::P256 => nist_secret::<p256::NistP256>(private, public).map(Some),
        Curve::P384 => nist_secret::<p384::NistP384>(private, public).map(Some),
        Curve::P521 => nist_secret::<p521::NistP521>(private, public).map(Some),
    }
}

fn x25519(data: &[u8], refusal: &str) -> Result<[u8; 32], String> {
    data.try_into().map_err(|_| refusal.to_string())
}

/// A private scalar of exactly the order's length. `SecretKey::from_slice`
/// pads a shorter one, which is refused here.
pub(crate) fn secret<C: CurveArithmetic>(data: &[u8]) -> Result<SecretKey<C>, String> {
    let bytes = data.try_into().map_err(|_| BAD_PRIVATE.to_string())?;
    SecretKey::<C>::from_bytes(bytes).map_err(|_| BAD_PRIVATE.to_string())
}

/// An uncompressed SEC 1 point on the curve.
pub(crate) fn public<C>(data: &[u8]) -> Result<PublicKey<C>, String>
where
    C: CurveArithmetic,
    FieldBytesSize<C>: ModulusSize,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
{
    if data.first() != Some(&4) {
        return Err(BAD_PUBLIC.to_string());
    }
    PublicKey::<C>::from_sec1_bytes(data).map_err(|_| BAD_PUBLIC.to_string())
}

/// The uncompressed point of a private scalar.
pub(crate) fn nist_public_of<C>(private: &[u8]) -> Result<Vec<u8>, String>
where
    C: CurveArithmetic,
    FieldBytesSize<C>: ModulusSize,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
{
    let key = secret::<C>(private)?.public_key();
    Ok(key.as_affine().to_sec1_point(false).as_bytes().to_vec())
}

fn nist_secret<C>(private: &[u8], theirs: &[u8]) -> Result<Vec<u8>, String>
where
    C: CurveArithmetic,
    FieldBytesSize<C>: ModulusSize,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
{
    let theirs = public::<C>(theirs)?;
    let ours = secret::<C>(private)?.to_nonzero_scalar();
    // Neither is zero and the curve's order is prime, so this is a point with
    // coordinates.
    let shared = theirs.to_projective() * ours.as_ref();
    Ok(shared.to_affine().x().to_vec())
}
