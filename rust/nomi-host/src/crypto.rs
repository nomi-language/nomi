//! std's `cipher`, `key_exchange`, `passwords` and `signatures`, over
//! `nomi-crypto` (internal/stdcipher, internal/stdpasswords,
//! internal/stdhttp/signatures.go).
//!
//! An error of `nomi-crypto`'s is the program's `Err` where the function
//! answers a `Result`, and a fault everywhere else.

use nomi_crypto::key_exchange::{self, Curve};
use nomi_crypto::signatures::{self, Encryption, KeyKind, Scheme};
use nomi_crypto::{cipher, passwords};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt};

use crate::random::machine;
use crate::value::{Outcome, Tried};
use crate::{argument, fault, five, four, one, six, three, two, Acting, Pure, Reply};

type Octets = Result<Vec<u8>, String>;

fn bytes(octets: Vec<u8>) -> Bytes {
    Bytes::from(&octets[..])
}

/// What a function answers that refuses nothing a program gives it.
fn must(made: Octets) -> Result<Bytes, Halt> {
    made.map(bytes).map_err(fault)
}

/// What one answers whose refusals are the program's.
fn may(made: Octets) -> Tried<Bytes, String> {
    Tried(made.map(bytes))
}

fn maybe(made: Result<Option<Vec<u8>>, String>) -> Result<Option<Bytes>, Halt> {
    made.map(|made| made.map(bytes)).map_err(fault)
}

fn curve(number: i64) -> Result<Curve, Halt> {
    Curve::from_number(number).map_err(fault)
}

fn scheme(code: i64) -> Result<Scheme, Halt> {
    Scheme::from_code(code).map_err(fault)
}

fn encryption(code: i64) -> Result<Encryption, Halt> {
    Encryption::from_code(code).map_err(fault)
}

fn kind(of: Result<KeyKind, String>) -> Result<i64, Halt> {
    of.map(KeyKind::code).map_err(fault)
}

pub(crate) fn pure(name: &str) -> Option<Pure> {
    Some(match name {
        "cipher/host.seal" => |a| {
            five(a, |engine, key, nonce, plain, associated| {
                must(cipher::seal(engine, key, nonce, plain, associated))
            })
        },
        "cipher/host.open" => |a| {
            five(a, |engine, key, nonce, sealed, associated| {
                maybe(cipher::open(engine, key, nonce, sealed, associated))
            })
        },
        "cipher/host.aes_ctr" => |a| {
            three(a, |key, counter, data| {
                must(cipher::aes_ctr(key, counter, data))
            })
        },

        "key_exchange/host.private_is_valid?" => |a| {
            two(a, |on, data| {
                Ok::<_, Halt>(key_exchange::private_is_valid(curve(on)?, data))
            })
        },
        "key_exchange/host.public_is_valid?" => |a| {
            two(a, |on, data| {
                Ok::<_, Halt>(key_exchange::public_is_valid(curve(on)?, data))
            })
        },
        "key_exchange/host.public_of" => |a| {
            two(a, |on, private| {
                must(key_exchange::public_of(curve(on)?, private))
            })
        },
        "key_exchange/host.shared_secret" => |a| {
            three(a, |on, private, public| {
                maybe(key_exchange::shared_secret(curve(on)?, private, public))
            })
        },

        "passwords/host.argon2id" => |a| {
            six(a, |password, salt, passes, memory, lanes, length| {
                must(passwords::argon2id(
                    password, salt, passes, memory, lanes, length,
                ))
            })
        },
        "passwords/host.scrypt" => |a| {
            six(a, |password, salt, cost, block, parallelism, length| {
                may(passwords::scrypt(
                    password,
                    salt,
                    cost,
                    block,
                    parallelism,
                    length,
                ))
            })
        },
        "passwords/host.bcrypt_verify" => |a| {
            two(a, |password, stored| {
                Tried(passwords::bcrypt_verify(password, stored))
            })
        },
        "passwords/host.bcrypt_cost" => |a| one(a, passwords::bcrypt_cost),

        "signatures/host.private_from_der" => {
            |a| one(a, |der| may(signatures::private_from_der(der)))
        }
        "signatures/host.private_from_pem" => {
            |a| one(a, |text| may(signatures::private_from_pem(text)))
        }
        "signatures/host.private_to_pem" => |a| one(a, signatures::private_to_pem),
        "signatures/host.private_kind" => |a| one(a, |der| kind(signatures::private_kind(der))),
        "signatures/host.public_of" => |a| one(a, |der| must(signatures::public_of(der))),
        "signatures/host.public_from_der" => {
            |a| one(a, |der| may(signatures::public_from_der(der)))
        }
        "signatures/host.public_from_pem" => {
            |a| one(a, |text| may(signatures::public_from_pem(text)))
        }
        "signatures/host.public_to_pem" => |a| one(a, signatures::public_to_pem),
        "signatures/host.public_kind" => |a| one(a, |der| kind(signatures::public_kind(der))),
        "signatures/host.ed25519_from_seed" => {
            |a| one(a, |seed| may(signatures::ed25519_from_seed(seed)))
        }
        "signatures/host.ed25519_seed" => |a| one(a, |der| must(signatures::ed25519_seed(der))),
        "signatures/host.ed25519_public_from_bytes" => {
            |a| one(a, |raw| may(signatures::ed25519_public_from_bytes(raw)))
        }
        "signatures/host.ed25519_public_bytes" => {
            |a| one(a, |der| must(signatures::ed25519_public_bytes(der)))
        }
        "signatures/host.valid?" => |a| {
            four(a, |der, code, message, signature| {
                let valid = signatures::is_valid(der, scheme(code)?, message, signature);
                valid.map_err(fault)
            })
        },
        "signatures/host.scheme_kind" => |a| {
            one(a, |code| {
                scheme(code).map(|s| signatures::scheme_kind(s).code())
            })
        },
        "signatures/host.scheme_name" => {
            |a| one(a, |code| scheme(code).map(signatures::scheme_name))
        }
        _ => return None,
    })
}

/// The functions that ask the machine for random numbers.
pub(crate) fn acting(name: &str) -> Option<Acting> {
    fn answer(made: impl Outcome) -> Result<Reply, Halt> {
        made.outcome().map(Reply::Value)
    }
    Some(match name {
        "key_exchange/host.generate" => |_, a| {
            let made = key_exchange::generate(curve(argument(a, 0)?)?, &mut machine()?);
            answer(bytes(made))
        },
        "passwords/host.bcrypt_hash" => |_, a| {
            let (password, cost) = (argument(a, 0)?, argument(a, 1)?);
            answer(Tried(passwords::bcrypt_hash(
                password,
                cost,
                &mut machine()?,
            )))
        },
        "signatures/host.generate_ed25519" => {
            |_, _| answer(must(signatures::generate_ed25519(&mut machine()?)))
        }
        "signatures/host.generate_ecdsa" => |_, a| {
            let code = argument(a, 0)?;
            let unknown = || fault(format!("signatures: kind {code} is not ECDSA"));
            let kind = KeyKind::from_code(code).ok_or_else(unknown)?;
            answer(must(signatures::generate_ecdsa(kind, &mut machine()?)))
        },
        "signatures/host.generate_rsa" => |_, a| {
            let bits: &Int = argument(a, 0)?;
            answer(may(signatures::generate_rsa(bits, &mut machine()?)))
        },
        "signatures/host.sign" => |_, a| {
            let (der, scheme) = (argument(a, 0)?, scheme(argument(a, 1)?)?);
            let message = argument(a, 2)?;
            answer(must(signatures::sign(
                der,
                scheme,
                message,
                &mut machine()?,
            )))
        },
        "signatures/host.encrypt" => |_, a| {
            let (der, encryption) = (argument(a, 0)?, encryption(argument(a, 1)?)?);
            let (plain, label) = (argument(a, 2)?, argument(a, 3)?);
            let made = signatures::encrypt(der, encryption, plain, label, &mut machine()?);
            answer(made.map(may).map_err(fault))
        },
        "signatures/host.decrypt" => |_, a| {
            let (der, encryption) = (argument(a, 0)?, encryption(argument(a, 1)?)?);
            let (sealed, label) = (argument(a, 2)?, argument(a, 3)?);
            let opened = signatures::decrypt(der, encryption, sealed, label, &mut machine()?);
            answer(maybe(opened))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use nomi_rt::Value;

    use crate::testing::{shown, Caller};
    use crate::value::Answer;

    /// What the machine's random numbers make has no answer to compare, so
    /// each is read back.
    #[test]
    fn what_is_made_at_random_can_be_read() {
        let mut cx = Caller::default();
        let number = |n: i64| n.answer();
        let message = || nomi_rt::Bytes::from(&b"a message"[..]).answer();
        let label = message;

        let rsa = cx.must("signatures/host.generate_rsa", &[number(2048)]);
        let ed25519 = cx.call("signatures/host.generate_ed25519", &[]);
        let mut keys = vec![(ed25519, 0)];
        for kind in 1..4 {
            keys.push((
                cx.call("signatures/host.generate_ecdsa", &[number(kind)]),
                kind,
            ));
        }
        let mut signed = 0;
        for scheme in 0..13 {
            let kind = cx.call("signatures/host.scheme_kind", &[number(scheme)]);
            let of = |(_, of): &&(Value, i64)| shown(&number(*of)) == shown(&kind);
            let key = keys.iter().find(of).map_or(&rsa, |(key, _)| key);
            let public = cx.call("signatures/host.public_of", std::slice::from_ref(key));
            let args = [key.clone(), number(scheme), message()];
            let signature = cx.call("signatures/host.sign", &args);
            let args = [public, number(scheme), message(), signature];
            assert!(matches!(
                cx.call("signatures/host.valid?", &args),
                Value::Bool(true)
            ));
            signed += 1;
        }
        assert_eq!(signed, 13);

        let public = cx.call("signatures/host.public_of", std::slice::from_ref(&rsa));
        let args = [public, number(0), message(), label()];
        let sealed = cx.must("signatures/host.encrypt", &args);
        let opened = cx.call(
            "signatures/host.decrypt",
            &[rsa, number(0), sealed, label()],
        );
        assert_eq!(shown(&opened), format!("Some({})", shown(&message())));

        for curve in 0..4 {
            let mut pair = || {
                let private = cx.call("key_exchange/host.generate", &[number(curve)]);
                let args = [number(curve), private.clone()];
                (private, cx.call("key_exchange/host.public_of", &args))
            };
            let ((a, for_b), (b, for_a)) = (pair(), pair());
            let mut shared = |private, public| {
                let args = [number(curve), private, public];
                shown(&cx.call("key_exchange/host.shared_secret", &args))
            };
            let secret = shared(a, for_a);
            assert!(secret.starts_with("Some("), "{secret}");
            assert_eq!(secret, shared(b, for_b));
        }

        let stored = cx.must("passwords/host.bcrypt_hash", &[message(), number(4)]);
        let same = cx.must("passwords/host.bcrypt_verify", &[message(), stored]);
        assert!(matches!(same, Value::Bool(true)));
    }
}
