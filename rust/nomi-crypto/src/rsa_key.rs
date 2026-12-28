//! An RSA private key's numbers, checked as Go's `crypto/rsa` checks them
//! when a key is read, with its texts.

use num_bigint::BigUint;

use crate::asn1;

pub(crate) struct RsaKey {
    pub(crate) n: BigUint,
    pub(crate) e: i64,
    pub(crate) d: BigUint,
    /// Two, or more in a key of the old multi-prime form.
    pub(crate) primes: Vec<BigUint>,
    /// d mod p-1, d mod q-1, and the inverse of q mod p.
    crt: [BigUint; 3],
    /// For each prime past two, its exponent and coefficient.
    more: Vec<[BigUint; 2]>,
}

const NOT_COPRIME: &str = "crypto/rsa: prime factors are not relatively prime";

/// Go's `bigmod.NewModulus`.
fn modulus(number: &BigUint) -> Result<(), String> {
    if number.bits() < 2 {
        return Err("modulus must be > 1".into());
    }
    Ok(())
}

/// Go's `bigmod.Nat.SetBytes`: `number` in a modulus's 64-bit words.
fn below(number: &BigUint, modulus: &BigUint) -> Result<(), String> {
    if number.bits().div_ceil(8) > modulus.bits().div_ceil(64) * 8 {
        return Err("input overflows the modulus size".into());
    }
    if number >= modulus {
        return Err("input overflows the modulus".into());
    }
    Ok(())
}

/// What Go checks of a public key before every use of it.
pub(crate) fn check_public(n: &BigUint, e: i64) -> Result<(), String> {
    let refusal = if !n.bit(0) {
        "public modulus is even"
    } else if e < 2 {
        "public exponent too small or negative"
    } else if e & 1 == 0 {
        "public exponent is even"
    } else if e > i64::from(i32::MAX) {
        "public exponent too large"
    } else {
        return Ok(());
    };
    Err(format!("crypto/rsa: {refusal}"))
}

impl RsaKey {
    /// A key of these numbers, with `crt` as the file has it, or worked out
    /// where the file leaves any of it out.
    pub(crate) fn new(
        n: BigUint,
        e: i64,
        d: BigUint,
        primes: Vec<BigUint>,
        crt: Option<[BigUint; 3]>,
    ) -> Result<RsaKey, String> {
        modulus(&n)?;
        let one = BigUint::from(1u32);
        let [p, q, rest @ ..] = &primes[..] else {
            return Err("crypto/rsa: missing primes".into());
        };
        if !rest.is_empty() {
            below(&d, &n)?;
            check_public(&n, e)?;
            if primes.iter().any(|prime| *prime <= one) {
                return Err("crypto/rsa: prime factor is <= 1".into());
            }
            let crt = [
                &d % (p - &one),
                &d % (q - &one),
                q.modinv(p).ok_or(NOT_COPRIME)?,
            ];
            let mut product = p * q;
            let mut more = Vec::new();
            for prime in rest {
                let coefficient = product.modinv(prime).ok_or(NOT_COPRIME)?;
                more.push([&d % (prime - &one), coefficient]);
                product *= prime;
            }
            return Ok(RsaKey {
                n,
                e,
                d,
                primes,
                crt,
                more,
            });
        }
        modulus(p)?;
        modulus(q)?;
        below(&d, &n)?;
        let crt = match crt {
            Some(crt) => {
                below(&crt[2], p)?;
                crt
            }
            None => {
                let (p1, q1) = (p - &one, q - &one);
                modulus(&p1)?;
                modulus(&q1)?;
                if !p.bit(0) {
                    return Err("crypto/rsa: p is even".into());
                }
                let inverse = (q % p).modpow(&(&p1 - &one), p);
                [&d % p1, &d % q1, inverse]
            }
        };
        let key = RsaKey {
            n,
            e,
            d,
            primes,
            crt,
            more: Vec::new(),
        };
        key.check()?;
        Ok(key)
    }

    /// Go's `checkPrivateKey`, for a key of two primes.
    fn check(&self) -> Result<(), String> {
        check_public(&self.n, self.e)?;
        let (p, q) = (&self.primes[0], &self.primes[1]);
        let [dp, dq, qinv] = &self.crt;
        let one = BigUint::from(1u32);
        let refuse = |text: &str| Err(format!("crypto/rsa: {text}"));
        if *p >= self.n || *q >= self.n {
            return refuse("invalid prime");
        }
        if p * q % &self.n != BigUint::ZERO {
            return refuse("p * q != n");
        }
        let e = BigUint::try_from(self.e).unwrap_or_default();
        for (prime, exponent) in [(p, dp), (q, dq)] {
            let less = prime - &one;
            if less <= one {
                return refuse("invalid prime");
            }
            if *exponent >= less || &e * exponent % less != one {
                return refuse("invalid CRT exponent");
            }
        }
        if q * qinv % p != one {
            return refuse("invalid CRT coefficient");
        }
        if &self.d % (p - &one) != *dp {
            return refuse("d does not match dP");
        }
        if &self.d % (q - &one) != *dq {
            return refuse("d does not match dQ");
        }
        if p == q {
            return refuse("p == q");
        }
        let apart = if p > q { p - q } else { q - p };
        let half = self.n.bits() / 2;
        if apart.bits() + 100 <= half {
            return refuse("|p - q| too small");
        }
        if self.d.bits() <= half {
            return refuse("d too small");
        }
        Ok(())
    }

    /// The key as PKCS #1.
    pub(crate) fn to_pkcs1(&self) -> Vec<u8> {
        let many = !self.more.is_empty();
        let mut parts = vec![
            asn1::write_int(i64::from(many)),
            asn1::write_natural(&self.n),
            asn1::write_int(self.e),
            asn1::write_natural(&self.d),
        ];
        let numbers = self.primes[..2].iter().chain(&self.crt);
        parts.extend(numbers.map(asn1::write_natural));
        if many {
            let more: Vec<Vec<u8>> = self.primes[2..]
                .iter()
                .zip(&self.more)
                .map(|(prime, [exponent, coefficient])| {
                    asn1::write_sequence(&[
                        asn1::write_natural(prime),
                        asn1::write_natural(exponent),
                        asn1::write_natural(coefficient),
                    ])
                })
                .collect();
            parts.push(asn1::write_sequence(&more));
        }
        asn1::write_sequence(&parts)
    }
}
