//! Private and public keys in DER, as Go's `crypto/x509` reads and writes
//! them: PKCS #8, PKCS #1 and SEC 1 for a private key, PKIX and PKCS #1 for a
//! public one. A refusal has Go's text.

use num_bigint::{BigInt, BigUint, Sign};

use crate::asn1::{self, strict, Fields};
use crate::key_exchange::{self, Curve};
use crate::rsa_key::RsaKey;

pub(crate) const RSA: &[u8] = b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x01";
pub(crate) const ECDSA: &[u8] = b"\x2a\x86\x48\xce\x3d\x02\x01";
pub(crate) const DSA: &[u8] = b"\x2a\x86\x48\xce\x38\x04\x01";
pub(crate) const X25519: &[u8] = b"\x2b\x65\x6e";
pub(crate) const ED25519: &[u8] = b"\x2b\x65\x70";

/// The ML-DSA parameter sets, and the size of each one's public key.
pub(crate) const ML_DSA: [(&[u8], usize); 3] = [
    (b"\x60\x86\x48\x01\x65\x03\x04\x03\x11", 1312),
    (b"\x60\x86\x48\x01\x65\x03\x04\x03\x12", 1952),
    (b"\x60\x86\x48\x01\x65\x03\x04\x03\x13", 2592),
];

/// A curve an ECDSA key may name. Go parses a key over P-224, which
/// `std::signatures` then refuses by name, so it is here too.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Nist {
    P224,
    P256,
    P384,
    P521,
}

/// The numbers of a curve, in hex: its field's prime, the `b` of
/// y² = x³ - 3x + b, and its order.
struct Parameters {
    oid: &'static [u8],
    size: usize,
    prime: &'static str,
    b: &'static str,
    order: &'static str,
}

impl Nist {
    const ALL: [Nist; 4] = [Nist::P224, Nist::P256, Nist::P384, Nist::P521];

    fn parameters(self) -> Parameters {
        match self {
            Nist::P224 => Parameters {
                oid: b"\x2b\x81\x04\x00\x21",
                size: 28,
                prime: "ffffffffffffffffffffffffffffffff000000000000000000000001",
                b: "b4050a850c04b3abf54132565044b0b7d7bfd8ba270b39432355ffb4",
                order: "ffffffffffffffffffffffffffff16a2e0b8f03e13dd29455c5c2a3d",
            },
            Nist::P256 => Parameters {
                oid: b"\x2a\x86\x48\xce\x3d\x03\x01\x07",
                size: 32,
                prime: "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
                b: "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
                order: "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
            },
            Nist::P384 => Parameters {
                oid: b"\x2b\x81\x04\x00\x22",
                size: 48,
                prime: "ffffffffffffffffffffffffffffffffffffffffffffffff\
                        fffffffffffffffeffffffff0000000000000000ffffffff",
                b: "b3312fa7e23ee7e4988e056be3f82d19181d9c6efe814112\
                    0314088f5013875ac656398d8a2ed19d2a85c8edd3ec2aef",
                order: "ffffffffffffffffffffffffffffffffffffffffffffffff\
                        c7634d81f4372ddf581a0db248b0a77aecec196accc52973",
            },
            Nist::P521 => Parameters {
                oid: b"\x2b\x81\x04\x00\x23",
                size: 66,
                prime: "01ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff\
                        ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                b: "0051953eb9618e1c9a1f929a21a0b68540eea2da725b99b315f3b8b489918ef109e1\
                    56193951ec7e937b1652c0bd3bb1bf073573df883d2c34f1ef451fd46b503f00",
                order: "01fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffa\
                        51868783bf2f966b7fcc0148f709a5d03bb5c9b8899c47aebb6fb71e91386409",
            },
        }
    }

    fn from_oid(oid: &[u8]) -> Option<Nist> {
        Nist::ALL
            .into_iter()
            .find(|curve| curve.parameters().oid == oid)
    }

    /// The bytes in a scalar and in a coordinate.
    pub(crate) fn size(self) -> usize {
        self.parameters().size
    }

    /// The curve `std::key_exchange` has.
    pub(crate) fn supported(self) -> Result<Curve, Other> {
        match self {
            Nist::P224 => Err(Other::P224),
            Nist::P256 => Ok(Curve::P256),
            Nist::P384 => Ok(Curve::P384),
            Nist::P521 => Ok(Curve::P521),
        }
    }

    /// An uncompressed point, checked to be on the curve.
    fn check_point(self, point: &[u8]) -> Result<(), String> {
        if point.first() != Some(&4) {
            return Err("ecdsa: invalid uncompressed public key".into());
        }
        let Parameters { size, prime, b, .. } = self.parameters();
        if point.len() != 1 + 2 * size {
            return Err(format!("invalid {self:?} point encoding"));
        }
        let prime = number(prime);
        let x = BigUint::from_bytes_be(&point[1..1 + size]);
        let y = BigUint::from_bytes_be(&point[1 + size..]);
        if x >= prime || y >= prime {
            // Go's P-256 is written apart from the other curves, and so is
            // what it says.
            return Err(match self {
                Nist::P256 => "invalid P256 element encoding".into(),
                _ => format!("invalid {self:?}Element encoding"),
            });
        }
        let right = &x * &x * &x + number(b) + (&prime - &x) * 3u32;
        if &y * &y % &prime != right % &prime {
            return Err(format!("{self:?} point not on curve"));
        }
        Ok(())
    }

    /// A scalar of the curve's size, checked to be in the order's range.
    fn check_scalar(self, scalar: &[u8]) -> Result<(), String> {
        let order = number(self.parameters().order);
        let scalar = BigUint::from_bytes_be(scalar);
        if &scalar % &order == BigUint::ZERO {
            // Go computes the public key first, and this one is no point.
            return Err("ecdsa: invalid public key encoding".into());
        }
        if scalar > order {
            return Err("input overflows the modulus".into());
        }
        Ok(())
    }
}

fn number(hex: &str) -> BigUint {
    BigUint::parse_bytes(hex.as_bytes(), 16).unwrap_or_default()
}

pub(crate) enum PrivateKey {
    Ed25519([u8; 32]),
    Ecdsa { curve: Curve, scalar: Vec<u8> },
    Rsa(Box<RsaKey>),
    Unsupported(Other),
}

#[derive(PartialEq)]
pub(crate) enum PublicKey {
    Ed25519([u8; 32]),
    Ecdsa { curve: Curve, point: Vec<u8> },
    Rsa { n: BigUint, e: i64 },
    Unsupported(Other),
}

/// A key Go reads and `std::signatures` does not take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Other {
    P224,
    X25519,
    Dsa,
    MlDsa,
}

impl Other {
    /// What `std::signatures` says of one, which is a `PrivateKey` or a
    /// `PublicKey`.
    fn refusal(self, half: &str) -> String {
        let package = match self {
            Other::P224 => {
                return "unsupported ECDSA curve P-224; P-256, P-384 and P-521 are supported".into()
            }
            Other::X25519 => "ecdh",
            Other::Dsa => "dsa",
            Other::MlDsa => "mldsa",
        };
        format!("unsupported key type *{package}.{half}")
    }

    pub(crate) fn private(self) -> String {
        self.refusal("PrivateKey")
    }

    pub(crate) fn public(self) -> String {
        self.refusal("PublicKey")
    }
}

/// `x509: failed to parse … key (use … instead for this key format)`.
fn instead(key: &str, function: &str) -> String {
    format!("x509: failed to parse {key} key (use {function} instead for this key format)")
}

const USE_PKCS8: &str = "ParsePKCS8PrivateKey";
const USE_PKCS1: &str = "ParsePKCS1PrivateKey";
const USE_SEC1: &str = "ParseECPrivateKey";

struct Pkcs8<'a> {
    algorithm: &'a [u8],
    parameters: &'a [u8],
    key: &'a [u8],
}

fn algorithm<'a>(fields: &mut Fields<'a>) -> Result<(&'a [u8], &'a [u8]), String> {
    fields.sequence("AlgorithmIdentifier", |fields| {
        Ok((fields.oid()?, fields.raw()?))
    })
}

fn read_pkcs8(der: &[u8]) -> Result<Pkcs8<'_>, String> {
    let (key, _) = asn1::unmarshal(der, "pkcs8", |fields| {
        fields.int()?;
        let (algorithm, parameters) = algorithm(fields)?;
        let key = fields.octets()?;
        Ok(Pkcs8 {
            algorithm,
            parameters,
            key,
        })
    })?;
    Ok(key)
}

struct Sec1<'a> {
    version: i64,
    scalar: &'a [u8],
    curve: Option<&'a [u8]>,
}

fn read_sec1(der: &[u8]) -> Result<Sec1<'_>, String> {
    let (key, _) = asn1::unmarshal(der, "ecPrivateKey", |fields| {
        let version = fields.int()?;
        let scalar = fields.octets()?;
        let curve = fields.explicit_oid(0)?;
        fields.explicit_bits(1)?;
        Ok(Sec1 {
            version,
            scalar,
            curve,
        })
    })?;
    Ok(key)
}

struct Pkcs1 {
    version: i64,
    n: BigInt,
    e: i64,
    d: BigInt,
    p: BigInt,
    q: BigInt,
    crt: [Option<BigInt>; 3],
    more_primes: Vec<BigInt>,
}

fn read_pkcs1(der: &[u8]) -> Result<(Pkcs1, &[u8]), String> {
    asn1::unmarshal(der, "pkcs1PrivateKey", |fields| {
        Ok(Pkcs1 {
            version: fields.int()?,
            n: fields.big()?,
            e: fields.int()?,
            d: fields.big()?,
            p: fields.big()?,
            q: fields.big()?,
            crt: [
                fields.optional_big()?,
                fields.optional_big()?,
                fields.optional_big()?,
            ],
            more_primes: fields.optional_list("pkcs1AdditionalRSAPrime", |fields| {
                let prime = fields.big()?;
                // Its exponent and coefficient, which Go works out again.
                fields.big()?;
                fields.big()?;
                Ok(prime)
            })?,
        })
    })
}

fn read_pkcs1_public(der: &[u8]) -> Result<((BigInt, i64), &[u8]), String> {
    asn1::unmarshal(der, "pkcs1PublicKey", |fields| {
        Ok((fields.big()?, fields.int()?))
    })
}

struct Pkix<'a> {
    algorithm: &'a [u8],
    parameters: &'a [u8],
    key: Vec<u8>,
}

fn read_pkix(der: &[u8]) -> Result<(Pkix<'_>, &[u8]), String> {
    asn1::unmarshal(der, "publicKeyInfo", |fields| {
        let (algorithm, parameters) = algorithm(fields)?;
        let key = fields.bits()?;
        Ok(Pkix {
            algorithm,
            parameters,
            key,
        })
    })
}

/// Go's `x509.ParsePKCS8PrivateKey`.
pub(crate) fn private_from_pkcs8(der: &[u8]) -> Result<PrivateKey, String> {
    let outer = read_pkcs8(der).map_err(|refusal| {
        if read_sec1(der).is_ok() {
            instead("private", USE_SEC1)
        } else if read_pkcs1(der).is_ok() {
            instead("private", USE_PKCS1)
        } else {
            refusal
        }
    })?;
    match outer.algorithm {
        RSA => private_from_pkcs1(outer.key).map_err(|refusal| {
            format!("x509: failed to parse RSA private key embedded in PKCS#8: {refusal}")
        }),
        ECDSA => {
            let curve = asn1::unmarshal_oid(outer.parameters).ok();
            private_from_sec1(curve, outer.key).map_err(|refusal| {
                format!("x509: failed to parse EC private key embedded in PKCS#8: {refusal}")
            })
        }
        ED25519 => {
            let seed = montgomery("Ed25519", &outer)?;
            let seed = seed
                .try_into()
                .map_err(|_| format!("x509: invalid Ed25519 private key length: {}", seed.len()))?;
            Ok(PrivateKey::Ed25519(seed))
        }
        X25519 => {
            if montgomery("X25519", &outer)?.len() != 32 {
                return Err("crypto/ecdh: invalid private key size".into());
            }
            Ok(PrivateKey::Unsupported(Other::X25519))
        }
        oid if ML_DSA.iter().any(|(named, _)| *named == oid) => {
            check_ml_dsa(&outer)?;
            Ok(PrivateKey::Unsupported(Other::MlDsa))
        }
        oid => {
            let arcs: Vec<String> = asn1::arcs(oid)?.iter().map(i64::to_string).collect();
            Err(format!(
                "x509: PKCS#8 wrapping contained private key with unknown algorithm: {}",
                arcs.join(".")
            ))
        }
    }
}

/// The scalar of an Ed25519 or X25519 key, an OCTET STRING inside the outer
/// one, for an algorithm that takes no parameters.
fn montgomery<'a>(name: &str, outer: &Pkcs8<'a>) -> Result<&'a [u8], String> {
    if !outer.parameters.is_empty() {
        return Err(format!("x509: invalid {name} private key parameters"));
    }
    asn1::unmarshal_octets(outer.key)
        .map_err(|refusal| format!("x509: invalid {name} private key: {refusal}"))
}

/// The refusals of an ML-DSA key, which is a 32-byte seed under an implicit
/// tag.
fn check_ml_dsa(outer: &Pkcs8<'_>) -> Result<(), String> {
    if !outer.parameters.is_empty() {
        return Err("x509: invalid ML-DSA private key parameters".into());
    }
    let length = outer.key.len();
    match outer.key.first() {
        Some(0x80) => {}
        None => {}
        Some(0x04) => {
            return Err(
                "x509: semi-expanded ML-DSA private keys without seed are not supported".into(),
            )
        }
        Some(0x30) => {
            return Err(
                "x509: ML-DSA private keys with both seed and expanded key are not \
                        supported, use e.g. \"openssl pkey -provparam \
                        ml-dsa.output_formats=seed-only\" to convert to a seed-only key"
                    .into(),
            )
        }
        Some(tag) => {
            return Err(format!(
                "x509: invalid ML-DSA private key: invalid ASN.1 tag {tag:02x}"
            ))
        }
    }
    if length != 34 {
        return Err(format!("x509: invalid ML-DSA private key length: {length}"));
    }
    if outer.key[1] != 32 {
        return Err("x509: invalid ML-DSA private key ASN.1 encoding".into());
    }
    Ok(())
}

/// Go's `x509.ParsePKCS1PrivateKey`.
pub(crate) fn private_from_pkcs1(der: &[u8]) -> Result<PrivateKey, String> {
    let (key, rest) = read_pkcs1(der).map_err(|refusal| {
        if read_sec1(der).is_ok() {
            instead("private", USE_SEC1)
        } else if read_pkcs8(der).is_ok() {
            instead("private", USE_PKCS8)
        } else {
            refusal
        }
    })?;
    if !rest.is_empty() {
        return Err("asn1: syntax error: trailing data".into());
    }
    if key.version > 1 {
        return Err("x509: unsupported private key version".into());
    }
    let positive = |number: BigInt| match number.into_parts() {
        (Sign::Plus, magnitude) => Ok(magnitude),
        _ => Err("x509: private key contains zero or negative value".to_string()),
    };
    let n = positive(key.n)?;
    let d = positive(key.d)?;
    let mut primes = vec![positive(key.p)?, positive(key.q)?];
    let [dp, dq, qinv] = key.crt;
    let dp = dp.map(positive).transpose()?;
    let dq = dq.map(positive).transpose()?;
    let qinv = qinv.map(positive).transpose()?;
    for prime in key.more_primes {
        let prime = positive(prime)
            .map_err(|_| "x509: private key contains zero or negative prime".to_string())?;
        primes.push(prime);
    }
    let crt = match (dp, dq, qinv) {
        (Some(dp), Some(dq), Some(qinv)) => Some([dp, dq, qinv]),
        _ => None,
    };
    let key = RsaKey::new(n, key.e, d, primes, crt)?;
    Ok(PrivateKey::Rsa(Box::new(key)))
}

/// Go's `x509.ParseECPrivateKey`. `curve` is the one a PKCS #8 wrapping
/// names, which goes before the key's own.
pub(crate) fn private_from_sec1(curve: Option<&[u8]>, der: &[u8]) -> Result<PrivateKey, String> {
    let key = read_sec1(der).map_err(|refusal| {
        if read_pkcs8(der).is_ok() {
            instead("private", USE_PKCS8)
        } else if read_pkcs1(der).is_ok() {
            instead("private", USE_PKCS1)
        } else {
            format!("x509: failed to parse EC private key: {refusal}")
        }
    })?;
    if key.version != 1 {
        return Err(format!(
            "x509: unknown EC private key version {}",
            key.version
        ));
    }
    let curve = curve
        .or(key.curve)
        .and_then(Nist::from_oid)
        .ok_or("x509: unknown elliptic curve")?;
    // A scalar with leading zeros past the curve's size, or without the ones
    // it should have, is read as if it had the right number.
    let size = curve.size();
    let mut scalar = key.scalar;
    while scalar.len() > size {
        let [0, rest @ ..] = scalar else {
            return Err("x509: invalid private key length".into());
        };
        scalar = rest;
    }
    let mut padded = vec![0; size - scalar.len()];
    padded.extend_from_slice(scalar);
    curve.check_scalar(&padded)?;
    Ok(match curve.supported() {
        Ok(curve) => PrivateKey::Ecdsa {
            curve,
            scalar: padded,
        },
        Err(other) => PrivateKey::Unsupported(other),
    })
}

/// Go's `x509.ParsePKIXPublicKey`.
pub(crate) fn public_from_pkix(der: &[u8]) -> Result<PublicKey, String> {
    let (outer, rest) = read_pkix(der).map_err(|refusal| {
        if read_pkcs1_public(der).is_ok() {
            instead("public", "ParsePKCS1PublicKey")
        } else {
            refusal
        }
    })?;
    if !rest.is_empty() {
        return Err("x509: trailing data after ASN.1 of public-key".into());
    }
    public_key(outer.algorithm, outer.parameters, outer.key)
}

/// Go's `parsePublicKey`: the key of an algorithm with these parameters, each
/// as DER has it.
pub(crate) fn public_key(
    algorithm: &[u8],
    parameters: &[u8],
    key: Vec<u8>,
) -> Result<PublicKey, String> {
    let no_parameters = |name: &str| match parameters {
        [] => Ok(()),
        _ => Err(format!("x509: {name} key encoded with illegal parameters")),
    };
    match algorithm {
        RSA => {
            if parameters != [asn1::NULL, 0] {
                return Err("x509: RSA key missing NULL parameters".into());
            }
            let mut rest = &key[..];
            let mut fields =
                strict::element(&mut rest, asn1::SEQUENCE).ok_or("x509: invalid RSA public key")?;
            let n = strict::integer(&mut fields).ok_or("x509: invalid RSA modulus")?;
            let e = strict::integer(&mut fields)
                .and_then(|e| i64::try_from(BigInt::from_signed_bytes_be(e)).ok())
                .ok_or("x509: invalid RSA public exponent")?;
            let (Sign::Plus, n) = BigInt::from_signed_bytes_be(n).into_parts() else {
                return Err("x509: RSA modulus is not a positive number".into());
            };
            if e <= 0 {
                return Err("x509: RSA public exponent is not a positive number".into());
            }
            Ok(PublicKey::Rsa { n, e })
        }
        ECDSA => {
            let mut rest = parameters;
            let oid = strict::oid(&mut rest).ok_or("x509: invalid ECDSA parameters")?;
            let curve = Nist::from_oid(oid).ok_or("x509: unsupported elliptic curve")?;
            curve.check_point(&key)?;
            Ok(match curve.supported() {
                Ok(curve) => PublicKey::Ecdsa { curve, point: key },
                Err(other) => PublicKey::Unsupported(other),
            })
        }
        ED25519 => {
            no_parameters("Ed25519")?;
            key.try_into()
                .map(PublicKey::Ed25519)
                .map_err(|_| "x509: wrong Ed25519 public key size".into())
        }
        X25519 => {
            no_parameters("X25519")?;
            if key.len() != 32 {
                return Err("crypto/ecdh: invalid public key".into());
            }
            Ok(PublicKey::Unsupported(Other::X25519))
        }
        DSA => {
            check_dsa(parameters, &key)?;
            Ok(PublicKey::Unsupported(Other::Dsa))
        }
        oid => {
            let Some((_, size)) = ML_DSA.iter().find(|(named, _)| *named == oid) else {
                return Err("x509: unknown public key algorithm".into());
            };
            no_parameters("ML-DSA")?;
            if key.len() != *size {
                return Err("mldsa: invalid public key length".into());
            }
            Ok(PublicKey::Unsupported(Other::MlDsa))
        }
    }
}

fn check_dsa(mut parameters: &[u8], mut key: &[u8]) -> Result<(), String> {
    let y = strict::integer(&mut key).ok_or("x509: invalid DSA public key")?;
    let numbers = strict::element(&mut parameters, asn1::SEQUENCE)
        .and_then(|mut fields| {
            Some([
                strict::integer(&mut fields)?,
                strict::integer(&mut fields)?,
                strict::integer(&mut fields)?,
            ])
        })
        .ok_or("x509: invalid DSA parameters")?;
    let positive = |number: &[u8]| BigInt::from_signed_bytes_be(number).sign() == Sign::Plus;
    if !positive(y) || !numbers.into_iter().all(positive) {
        return Err("x509: zero or negative DSA parameter".into());
    }
    Ok(())
}

/// Go's `x509.ParsePKCS1PublicKey`.
pub(crate) fn public_from_pkcs1(der: &[u8]) -> Result<PublicKey, String> {
    let ((n, e), rest) = read_pkcs1_public(der).map_err(|refusal| {
        if read_pkix(der).is_ok() {
            instead("public", "ParsePKIXPublicKey")
        } else {
            refusal
        }
    })?;
    if !rest.is_empty() {
        return Err("asn1: syntax error: trailing data".into());
    }
    let (Sign::Plus, n) = n.into_parts() else {
        return Err("x509: public key contains zero or negative value".into());
    };
    if e <= 0 {
        return Err("x509: public key contains zero or negative value".into());
    }
    if e > i64::from(i32::MAX) {
        return Err("x509: public key contains large public exponent".into());
    }
    Ok(PublicKey::Rsa { n, e })
}

fn curve_oid(curve: Curve) -> Vec<u8> {
    let oid = Nist::ALL
        .into_iter()
        .find(|named| named.supported() == Ok(curve))
        .map_or(&[][..], |named| named.parameters().oid);
    asn1::write(asn1::OID, oid)
}

fn write_algorithm(oid: &[u8], parameters: Vec<u8>) -> Vec<u8> {
    asn1::write_sequence(&[asn1::write(asn1::OID, oid), parameters])
}

/// An ECDSA key as SEC 1, which names its curve when `named`.
pub(crate) fn write_sec1(curve: Curve, scalar: &[u8], named: bool) -> Result<Vec<u8>, String> {
    let point = key_exchange::public_of(curve, scalar)?;
    let name = match named {
        true => asn1::write(0xa0, &curve_oid(curve)),
        false => Vec::new(),
    };
    Ok(asn1::write_sequence(&[
        asn1::write_int(1),
        asn1::write(asn1::OCTET_STRING, scalar),
        name,
        asn1::write(0xa1, &asn1::write_bits(&point)),
    ]))
}

impl PrivateKey {
    /// The key as PKCS #8.
    pub(crate) fn to_der(&self) -> Result<Vec<u8>, String> {
        let (algorithm, key) = match self {
            PrivateKey::Ed25519(seed) => (
                write_algorithm(ED25519, Vec::new()),
                asn1::write(asn1::OCTET_STRING, seed),
            ),
            PrivateKey::Ecdsa { curve, scalar } => (
                write_algorithm(ECDSA, curve_oid(*curve)),
                write_sec1(*curve, scalar, false)?,
            ),
            PrivateKey::Rsa(key) => (
                write_algorithm(RSA, asn1::write(asn1::NULL, &[])),
                key.to_pkcs1(),
            ),
            PrivateKey::Unsupported(other) => return Err(other.private()),
        };
        Ok(asn1::write_sequence(&[
            asn1::write_int(0),
            algorithm,
            asn1::write(asn1::OCTET_STRING, &key),
        ]))
    }

    pub(crate) fn public(&self) -> Result<PublicKey, String> {
        Ok(match self {
            PrivateKey::Ed25519(seed) => {
                let key = ed25519_dalek::SigningKey::from_bytes(seed);
                PublicKey::Ed25519(key.verifying_key().to_bytes())
            }
            PrivateKey::Ecdsa { curve, scalar } => PublicKey::Ecdsa {
                curve: *curve,
                point: key_exchange::public_of(*curve, scalar)?,
            },
            PrivateKey::Rsa(key) => PublicKey::Rsa {
                n: key.n.clone(),
                e: key.e,
            },
            PrivateKey::Unsupported(other) => return Err(other.private()),
        })
    }
}

impl PublicKey {
    /// The key as PKIX.
    pub(crate) fn to_der(&self) -> Result<Vec<u8>, String> {
        let (algorithm, key) = match self {
            PublicKey::Ed25519(key) => (write_algorithm(ED25519, Vec::new()), key.to_vec()),
            PublicKey::Ecdsa { curve, point } => {
                (write_algorithm(ECDSA, curve_oid(*curve)), point.clone())
            }
            PublicKey::Rsa { n, e } => (
                write_algorithm(RSA, asn1::write(asn1::NULL, &[])),
                asn1::write_sequence(&[asn1::write_natural(n), asn1::write_int(*e)]),
            ),
            PublicKey::Unsupported(other) => return Err(other.public()),
        };
        Ok(asn1::write_sequence(&[algorithm, asn1::write_bits(&key)]))
    }
}
