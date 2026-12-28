//! std's `random`: the generator a program holds, whose functions take its
//! state and answer a value and the next state, and the bytes the operating
//! system makes (internal/stdrandom).

use getrandom::SysRng;
use nomi_crypto::rand_core::UnwrapErr;
use nomi_num::{BigInt, Int};
use nomi_rt::Halt;

use crate::value::{Outcome, Tried};
use crate::{argument, bytes, Acting, Reply};

/// The functions that ask the operating system.
pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "random.os_state" => |_, _| {
            let mut state = [0; 8];
            let read = getrandom::fill(&mut state).map(|()| i64::from_le_bytes(state));
            let failed = |error| format!("OS entropy unavailable: {error}");
            Tried(read.map_err(failed)).outcome().map(Reply::Value)
        },
        "random.secure_bytes" => |_, a| {
            let count = bytes::byte_count("random.secure_bytes", argument(a, 0)?)?;
            let mut octets = vec![0; count];
            // Go ends the process when it has none.
            let failed = |error| Halt::unsupported(format!("no secure bytes: {error}"));
            getrandom::fill(&mut octets).map_err(failed)?;
            nomi_rt::Bytes::from(&octets[..])
                .outcome()
                .map(Reply::Value)
        },
        _ => return None,
    })
}

/// Random bytes for a name that nothing else has.
pub(crate) fn drawn<const N: usize>() -> Result<[u8; N], Halt> {
    let mut octets = [0; N];
    let failed = |error| Halt::unsupported(format!("no random bytes: {error}"));
    getrandom::fill(&mut octets).map_err(failed)?;
    Ok(octets)
}

/// The operating system's random numbers, for what `nomi-crypto` makes. One
/// that it does not have ends the process, as it does in Go: there is no key to
/// answer.
pub(crate) fn machine() -> UnwrapErr<SysRng> {
    UnwrapErr(SysRng)
}

/// The generator, splitmix64: 64 bits of state, and 64 random bits a step.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = self.0;
        let z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// A number from 0 up to `n`, each as likely as another.
    fn below(&mut self, n: u64) -> u64 {
        // The numbers from the last multiple of n on are drawn again.
        let limit = u64::MAX - u64::MAX % n;
        loop {
            let z = self.next();
            if z < limit {
                return z % n;
            }
        }
    }

    /// The state, as the Int a program holds.
    fn state(&self) -> i64 {
        self.0 as i64
    }
}

/// `random.between`: a number from `from` to `to`, both included, and `from`
/// when `to` is below it.
pub(crate) fn between(state: &Int, from: &Int, to: &Int) -> (Int, i64) {
    let mut generator = SplitMix(state.low64());
    if from > to {
        return (from.clone(), generator.state());
    }
    let (Some(first), Some(last)) = (from.as_i64(), to.as_i64()) else {
        let offset = wide_below(&mut generator, &(&(to - from) + &Int::ONE));
        return (from + &offset, generator.state());
    };
    let value = match (last.wrapping_sub(first) as u64).checked_add(1) {
        Some(width) => first.wrapping_add_unsigned(generator.below(width)),
        // Every i64, so the bits drawn are the number.
        None => generator.next() as i64,
    };
    (value.into(), generator.state())
}

/// A number from 0 up to `width`, which is above 0 and of any size: as many
/// bits as it has, drawn again until they are below it.
fn wide_below(generator: &mut SplitMix, width: &Int) -> Int {
    let bits = width.bit_length();
    let mask = (BigInt::from(1) << bits) - 1;
    loop {
        let mut drawn = BigInt::ZERO;
        for _ in 0..(bits + 63) / 64 {
            drawn = (drawn << 64) + generator.next();
        }
        let drawn = Int::from(drawn & &mask);
        if drawn < *width {
            return drawn;
        }
    }
}

/// `random.unit_float`: a Float from 0 up to 1, of 53 random bits.
pub(crate) fn unit_float(state: &Int) -> (f64, i64) {
    let mut generator = SplitMix(state.low64());
    let bits = generator.next() >> 11;
    (bits as f64 / (1u64 << 53) as f64, generator.state())
}

#[cfg(test)]
mod tests {
    use crate::testing::{shown, Caller};
    use crate::value::Answer;

    #[test]
    fn the_operating_systems_bytes_differ_each_time() {
        let mut cx = Caller::default();
        let [a, b] = [(); 2].map(|()| cx.call("random.secure_bytes", &[32i64.answer()]));
        assert_eq!(shown(&a).split(", ").count(), 32);
        assert_ne!(shown(&a), shown(&b));
        let [a, b] = [(); 2].map(|()| cx.must("random.os_state", &[]));
        assert_ne!(shown(&a), shown(&b));
    }
}
